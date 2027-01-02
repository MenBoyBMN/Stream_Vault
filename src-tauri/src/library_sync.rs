use crate::db::Database;
use crate::editor::probe_media_file;
use crate::models::{Platform, RecordingEntry};
use crate::preview_server::{ensure_recording_thumbnail, recording_thumbnail_path};
use crate::tools::is_completed_video_file;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use crate::security::RwLockExt;
use std::sync::{Arc, RwLock};
use tokio::sync::Semaphore;
use uuid::Uuid;

pub struct ActiveWriteGuard {
    set: Arc<RwLock<HashSet<String>>>,
    keys: Vec<String>,
}

impl ActiveWriteGuard {
    pub fn new(set: Arc<RwLock<HashSet<String>>>, paths: &[&Path]) -> Self {
        let mut keys = Vec::with_capacity(paths.len());
        if let Ok(mut guard) = set.write() {
            for p in paths {
                let k = normalize_path_key(p);
                if !k.is_empty() && guard.insert(k.clone()) {
                    keys.push(k);
                }
            }
        }
        Self { set, keys }
    }

    /// Atomically chooses a non-colliding path using `picker` while holding the write lock on
    /// `active_write_paths`, then inserts all returned reserve keys before releasing the lock.
    /// Eliminates TOCTOU filename overwrite races between concurrent finalizers.
    pub fn reserve_unique<F>(
        set: Arc<RwLock<HashSet<String>>>,
        picker: F,
    ) -> (PathBuf, Self)
    where
        F: FnOnce(&HashSet<String>) -> PathBuf,
    {
        let (chosen, keys) = match set.write() {
            Ok(mut guard) => {
                let p = picker(&guard);
                let mkv = p.with_extension("mkv");
                let mut inserted = Vec::with_capacity(2);
                for path in [&p, &mkv] {
                    let k = normalize_path_key(path);
                    if !k.is_empty() && guard.insert(k.clone()) {
                        inserted.push(k);
                    }
                }
                (p, inserted)
            }
            Err(_) => {
                let p = picker(&HashSet::new());
                (p, Vec::new())
            }
        };
        (chosen, Self { set, keys })
    }

    /// Registers an additional path under this guard until the guard is dropped.
    pub fn track(&mut self, path: &Path) {
        let k = normalize_path_key(path);
        if k.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.set.write() {
            if guard.insert(k.clone()) {
                self.keys.push(k);
            }
        }
    }
}

impl Drop for ActiveWriteGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.set.write() {
            for k in &self.keys {
                guard.remove(k);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScannedVideoFile {
    pub norm_key: String,
    pub path: PathBuf,
    pub file_name: String,
    pub stem: String,
    pub file_size_bytes: u64,
    pub modified_iso: String,
}

/// Normalizes a filesystem path into a canonical comparison key (case-insensitive on Windows).
pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    let without_unc = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        trimmed.to_string()
    };

    #[cfg(windows)]
    {
        let replaced = without_unc.replace('/', "\\").to_lowercase();
        let trimmed_end = replaced.trim_end_matches('\\');
        if trimmed_end.len() == 2 && trimmed_end.as_bytes()[1] == b':' {
            format!(r"{}\", trimmed_end)
        } else {
            trimmed_end.to_string()
        }
    }

    #[cfg(not(windows))]
    {
        let trimmed_end = without_unc.trim_end_matches('/');
        if trimmed_end.is_empty() && without_unc.starts_with('/') {
            "/".to_string()
        } else {
            trimmed_end.to_string()
        }
    }
}

/// Returns true if `file_path` is located inside `dir_path` (resolving `..` and existing ancestors).
pub fn is_path_under_dir(file_path: &Path, dir_path: &Path) -> bool {
    let dir_key = normalize_path_key(dir_path);
    if dir_key.is_empty() {
        return false;
    }
    crate::security::is_path_within_dir(file_path, dir_path)
}

/// Scans `save_dir` recursively for completed video files, skipping hidden/temp folders.
pub fn scan_save_dir_videos(save_dir: &str) -> Vec<ScannedVideoFile> {
    let trimmed = save_dir.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let root = PathBuf::from(trimmed);
    if !root.is_dir() {
        return Vec::new();
    }

    let mut results = Vec::new();
    let mut stack = vec![root];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name_os = entry.file_name();
            let file_name = file_name_os.to_string_lossy().to_string();

            // Skip hidden/temp folders and temp files
            if file_name.starts_with('.') {
                continue;
            }

            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(path);
                continue;
            }
            if !ft.is_file() || !is_completed_video_file(&path) {
                continue;
            }

            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let size = meta.len();
            if size == 0 {
                continue;
            }

            let modified_dt: DateTime<Utc> = meta
                .modified()
                .or_else(|_| meta.created())
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(|_| Utc::now());

            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&file_name)
                .to_string();

            results.push(ScannedVideoFile {
                norm_key: normalize_path_key(&path),
                path,
                file_name,
                stem,
                file_size_bytes: size,
                modified_iso: modified_dt.to_rfc3339(),
            });
        }
    }

    results
}

async fn remove_thumbnail_file(
    app_data_dir: &Path,
    thumb_locks: &crate::preview_server::ThumbLockMap,
    recording_id: &str,
) {
    let thumb_path = recording_thumbnail_path(app_data_dir, recording_id);
    if thumb_path.is_file() {
        let _ = tokio::fs::remove_file(&thumb_path).await;
    }
    let mut locks = thumb_locks.lock().await;
    locks.remove(recording_id);
}

fn failed_external_probe_cache(
) -> &'static std::sync::Mutex<HashMap<String, (u64, u64)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, (u64, u64)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn file_mtime_secs(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_file_settled(path: &Path, min_age_secs: u64) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return true;
    };
    match std::time::SystemTime::now().duration_since(modified) {
        Ok(age) => age.as_secs() >= min_age_secs,
        Err(_) => true,
    }
}

/// Synchronizes SQLite `recordings` with the video files currently present in `save_dir`.
/// Returns `(entries_in_save_dir, changed)`.
pub async fn sync_recordings_with_save_dir(
    db: &Database,
    app_data_dir: &Path,
    ffmpeg_path: Option<&Path>,
    save_dir: &str,
    active_write_paths: &Arc<RwLock<HashSet<String>>>,
    thumb_semaphore: &Arc<Semaphore>,
    thumb_locks: &crate::preview_server::ThumbLockMap,
) -> Result<(Vec<RecordingEntry>, bool), String> {
    let save_dir_owned = save_dir.to_string();
    // Safety guard: if an external drive/NAS is temporarily unmounted or inaccessible,
    // never wipe the recordings DB.
    let dir_ok = {
        let s = save_dir_owned.clone();
        tokio::task::spawn_blocking(move || {
            let p = Path::new(&s);
            p.is_dir() && std::fs::read_dir(p).is_ok()
        })
        .await
        .unwrap_or(false)
    };
    if !dir_ok {
        let existing = db.list_recordings().unwrap_or_default();
        return Ok((existing, false));
    }
    let save_dir_path = Path::new(save_dir);
    let scanned = tokio::task::spawn_blocking(move || scan_save_dir_videos(&save_dir_owned))
        .await
        .map_err(|e| format!("Lỗi quét thư mục video: {}", e))?;

    let mut scanned_map: HashMap<String, ScannedVideoFile> = HashMap::new();
    for item in scanned {
        scanned_map.entry(item.norm_key.clone()).or_insert(item);
    }

    // Prefer keeping real recordings (!is_external) over scanned external rows when deduplicating.
    let mut db_rows = db.list_recordings()?;
    db_rows.sort_by_key(|r| r.is_external);
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut changed = false;

    let is_actively_written = |key: &str| -> bool {
        active_write_paths.read_unpoisoned().contains(key)
    };

    for rec in db_rows {
        let rec_path = Path::new(&rec.file_path);
        let key = normalize_path_key(rec_path);

        if is_actively_written(&key) {
            seen_keys.insert(key);
            continue;
        }

        if let Some(disk_file) = scanned_map.get(&key) {
            if !seen_keys.insert(key.clone()) {
                // Duplicate DB entry pointing to the same path (real rows were sorted first)
                let _ = db.delete_recording(&rec.id);
                remove_thumbnail_file(app_data_dir, thumb_locks, &rec.id).await;
                changed = true;
                continue;
            }

            let mtime = file_mtime_secs(&disk_file.path);
            let skip_failed_probe = {
                if let Ok(guard) = failed_external_probe_cache().lock() {
                    guard.get(&key).copied() == Some((disk_file.file_size_bytes, mtime))
                } else {
                    false
                }
            };

            if rec.file_size_bytes != disk_file.file_size_bytes
                || (rec.is_external
                    && rec.duration_secs == 0
                    && ffmpeg_path.is_some()
                    && !skip_failed_probe)
            {
                let (new_dur, new_res) = if rec.is_external {
                    if let Some(ff) = ffmpeg_path {
                        match probe_media_file(ff, &disk_file.path).await {
                            Ok(info) => {
                                if let Ok(mut guard) = failed_external_probe_cache().lock() {
                                    guard.remove(&key);
                                }
                                (
                                    Some(info.duration_secs.round().max(1.0) as u64),
                                    Some(Some(format!("{}p", info.height))),
                                )
                            }
                            Err(_) => {
                                if let Ok(mut guard) = failed_external_probe_cache().lock() {
                                    if guard.len() >= 512 {
                                        guard.clear();
                                    }
                                    guard.insert(key.clone(), (disk_file.file_size_bytes, mtime));
                                }
                                (None, None)
                            }
                        }
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                };

                if db
                    .update_recording_file_metadata(
                        &rec.id,
                        disk_file.file_size_bytes,
                        new_dur,
                        new_res,
                    )
                    .is_ok()
                {
                    changed = true;
                }
            }
        } else {
            let exists_on_disk = rec_path.is_file();
            let completed_on_disk = exists_on_disk && is_completed_video_file(rec_path);
            let under_save_dir = is_path_under_dir(rec_path, save_dir_path);

            // Never delete a DB row if a valid completed video file actually exists on disk
            // (prevents TOCTOU race when finalization finishes mid-scan).
            if !completed_on_disk && (!exists_on_disk || !under_save_dir || rec.is_external) {
                if !is_actively_written(&key) {
                    let _ = db.delete_recording(&rec.id);
                    remove_thumbnail_file(app_data_dir, thumb_locks, &rec.id).await;
                    changed = true;
                }
            } else if completed_on_disk {
                seen_keys.insert(key);
            }
        }
    }

    // Discover newly placed external videos in `save_dir`
    for (key, disk_file) in scanned_map {
        if seen_keys.contains(&key) || is_actively_written(&key) {
            continue;
        }

        // Skip files modified < 3s ago or currently unreadable (mid-copy/mid-finalize on Windows)
        let probe_path = disk_file.path.clone();
        let settled_and_readable = tokio::task::spawn_blocking(move || {
            is_file_settled(&probe_path, 3) && std::fs::File::open(&probe_path).is_ok()
        })
        .await
        .unwrap_or(false);
        if !settled_and_readable {
            continue;
        }
        // Re-check live active writes AND indexed DB path right before inserting as external
        if is_actively_written(&key) {
            continue;
        }
        if db
            .exists_recording_with_path(&disk_file.path.to_string_lossy())
            .unwrap_or(false)
        {
            continue;
        }

        let probed = match ffmpeg_path {
            Some(ff) => probe_media_file(ff, &disk_file.path).await.ok(),
            None => None,
        };

        let duration_secs = probed
            .as_ref()
            .map(|p| p.duration_secs.round().max(1.0) as u64)
            .unwrap_or(0);
        let resolution = probed.as_ref().map(|p| format!("{}p", p.height));

        let entry = RecordingEntry {
            id: Uuid::new_v4().to_string(),
            channel_id: "external".to_string(),
            channel_name: disk_file.stem.clone(),
            platform: Platform::Generic,
            streamer_slug: "external".to_string(),
            file_path: disk_file.path.to_string_lossy().to_string(),
            file_name: disk_file.file_name.clone(),
            part_number: 1,
            duration_secs,
            file_size_bytes: disk_file.file_size_bytes,
            resolution,
            started_at: disk_file.modified_iso.clone(),
            ended_at: disk_file.modified_iso.clone(),
            is_edited: false,
            is_external: true,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        };

        if db.insert_recording(&entry).is_ok() {
            changed = true;
            if let Some(ff) = ffmpeg_path {
                let app_data_owned = app_data_dir.to_path_buf();
                let ff_owned = ff.to_path_buf();
                let sem_cloned = Arc::clone(thumb_semaphore);
                let locks_cloned = Arc::clone(thumb_locks);
                let rec_id = entry.id.clone();
                let video_path = disk_file.path.clone();
                let dur = entry.duration_secs;
                tokio::spawn(async move {
                    let _ = ensure_recording_thumbnail(
                        &app_data_owned,
                        &ff_owned,
                        &sem_cloned,
                        &locks_cloned,
                        &rec_id,
                        &video_path,
                        dur,
                    )
                    .await;
                });
            }
        }
    }

    let save_dir_canon = std::fs::canonicalize(save_dir_path).ok();
    let filtered = db
        .list_recordings()?
        .into_iter()
        .filter(|rec| {
            let p = Path::new(&rec.file_path);
            if let Some(ref base_canon) = save_dir_canon {
                std::fs::canonicalize(p)
                    .map(|c| c.starts_with(base_canon))
                    .unwrap_or(false)
            } else {
                is_path_under_dir(p, save_dir_path)
            }
        })
        .collect();

    Ok((filtered, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Mutex;

    #[test]
    fn path_under_dir_checks_boundaries_properly() {
        #[cfg(windows)]
        {
            assert!(is_path_under_dir(
                Path::new(r"D:\Videos\StreamVault\clip.mp4"),
                Path::new(r"D:\Videos\StreamVault")
            ));
            assert!(is_path_under_dir(
                Path::new(r"d:/videos/streamvault/Sub/clip.mp4"),
                Path::new(r"D:\Videos\StreamVault\")
            ));
            assert!(!is_path_under_dir(
                Path::new(r"D:\Videos\StreamVault2\clip.mp4"),
                Path::new(r"D:\Videos\StreamVault")
            ));
        }
    }

    #[tokio::test]
    async fn sync_discovers_external_and_removes_deleted_videos() {
        let temp_root =
            std::env::temp_dir().join(format!("sv_lib_sync_{}", Uuid::new_v4()));
        let save_dir = temp_root.join("Videos");
        let tmp_dir = save_dir.join(".tmp_sessions");
        std::fs::create_dir_all(&tmp_dir).unwrap();
        std::fs::create_dir_all(save_dir.join("Edited")).unwrap();

        // Ignored temp video inside .tmp_sessions
        std::fs::write(tmp_dir.join("seg.mp4"), b"12345").unwrap();
        // External video placed directly in save_dir
        let ext_path = save_dir.join("outside_clip.mp4");
        std::fs::write(&ext_path, b"abcdef123456").unwrap();
        // App-recorded video already in DB
        let app_path = save_dir.join("Edited").join("app_edit.mp4");
        std::fs::write(&app_path, b"app-edited-content").unwrap();

        let db = Database::open_in_memory().unwrap();
        db.insert_recording(&RecordingEntry {
            id: "app-1".into(),
            channel_id: "ch-1".into(),
            channel_name: "Alpha".into(),
            platform: Platform::YouTube,
            streamer_slug: "alpha".into(),
            file_path: app_path.to_string_lossy().to_string(),
            file_name: "app_edit.mp4".into(),
            part_number: 1,
            duration_secs: 42,
            file_size_bytes: 18,
            resolution: Some("1080p".into()),
            started_at: Utc::now().to_rfc3339(),
            ended_at: Utc::now().to_rfc3339(),
            is_edited: true,
            is_external: false,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        })
        .unwrap();

        // Stale DB record whose file no longer exists
        db.insert_recording(&RecordingEntry {
            id: "gone-1".into(),
            channel_id: "ch-1".into(),
            channel_name: "Deleted".into(),
            platform: Platform::Twitch,
            streamer_slug: "del".into(),
            file_path: save_dir.join("deleted_on_disk.mp4").to_string_lossy().to_string(),
            file_name: "deleted_on_disk.mp4".into(),
            part_number: 1,
            duration_secs: 10,
            file_size_bytes: 100,
            resolution: None,
            started_at: Utc::now().to_rfc3339(),
            ended_at: Utc::now().to_rfc3339(),
            is_edited: false,
            is_external: false,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        })
        .unwrap();

        let sem = Arc::new(Semaphore::new(2));
        let locks = Arc::new(Mutex::new(HashMap::new()));
        let active = Arc::new(RwLock::new(HashSet::new()));

        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&ext_path)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let (list, changed) = sync_recordings_with_save_dir(
            &db,
            &temp_root,
            None,
            &save_dir.to_string_lossy(),
            &active,
            &sem,
            &locks,
        )
        .await
        .unwrap();

        assert!(changed);
        assert_eq!(list.len(), 2);
        assert!(!list.iter().any(|r| r.id == "gone-1"));

        let app_rec = list.iter().find(|r| r.id == "app-1").unwrap();
        assert!(app_rec.is_edited);
        assert!(!app_rec.is_external);

        let ext_rec = list.iter().find(|r| r.file_name == "outside_clip.mp4").unwrap();
        assert!(ext_rec.is_external);
        assert!(!ext_rec.is_edited);
        assert_eq!(ext_rec.channel_name, "outside_clip");

        // Deleting external file on disk removes it from library on next sync
        std::fs::remove_file(&ext_path).unwrap();
        let (list2, changed2) = sync_recordings_with_save_dir(
            &db,
            &temp_root,
            None,
            &save_dir.to_string_lossy(),
            &active,
            &sem,
            &locks,
        )
        .await
        .unwrap();
        assert!(changed2);
        assert_eq!(list2.len(), 1);
        assert_eq!(list2[0].id, "app-1");

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn sync_ignores_tmp_mp4_on_disk_and_cleans_stale_tmp_db_rows() {
        let temp_root =
            std::env::temp_dir().join(format!("sv_lib_sync_tmp_{}", Uuid::new_v4()));
        let save_dir = temp_root.join("Videos");
        std::fs::create_dir_all(&save_dir).unwrap();

        let tmp_video = save_dir.join("2026-12-15_p9.tmp.mp4");
        std::fs::write(&tmp_video, b"partial-mp4-bytes").unwrap();
        let valid_video = save_dir.join("2026-12-15_p1.mp4");
        std::fs::write(&valid_video, b"valid-mp4-bytes").unwrap();

        let db = Database::open_in_memory().unwrap();
        // Pre-existing stale DB entry pointing to a `.tmp.mp4` file
        db.insert_recording(&RecordingEntry {
            id: "stale-tmp-1".into(),
            channel_id: "external".into(),
            channel_name: "2026-12-15_p9.tmp".into(),
            platform: Platform::Generic,
            streamer_slug: "external".into(),
            file_path: tmp_video.to_string_lossy().to_string(),
            file_name: "2026-12-15_p9.tmp.mp4".into(),
            part_number: 1,
            duration_secs: 1,
            file_size_bytes: 17,
            resolution: None,
            started_at: Utc::now().to_rfc3339(),
            ended_at: Utc::now().to_rfc3339(),
            is_edited: false,
            is_external: true,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        })
        .unwrap();

        let sem = Arc::new(Semaphore::new(2));
        let locks = Arc::new(Mutex::new(HashMap::new()));
        let active = Arc::new(RwLock::new(HashSet::new()));

        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&valid_video)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let (list, changed) = sync_recordings_with_save_dir(
            &db,
            &temp_root,
            None,
            &save_dir.to_string_lossy(),
            &active,
            &sem,
            &locks,
        )
        .await
        .unwrap();

        assert!(changed);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].file_name, "2026-12-15_p1.mp4");
        assert!(!list.iter().any(|r| r.id == "stale-tmp-1"));

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn sync_preserves_db_when_save_dir_unmounted_and_prefers_real_over_external() {
        let temp_root =
            std::env::temp_dir().join(format!("sv_lib_sync_safe_{}", Uuid::new_v4()));
        let save_dir = temp_root.join("Videos");
        std::fs::create_dir_all(&save_dir).unwrap();
        let file_path = save_dir.join("real_clip.mp4");
        std::fs::write(&file_path, b"real-video-data").unwrap();

        let db = Database::open_in_memory().unwrap();
        let now = Utc::now();
        db.insert_recording(&RecordingEntry {
            id: "ext-dup".into(),
            channel_id: "external".into(),
            channel_name: "real_clip".into(),
            platform: Platform::Generic,
            streamer_slug: "external".into(),
            file_path: file_path.to_string_lossy().to_string(),
            file_name: "real_clip.mp4".into(),
            part_number: 1,
            duration_secs: 5,
            file_size_bytes: 15,
            resolution: None,
            started_at: now.to_rfc3339(),
            ended_at: now.to_rfc3339(),
            is_edited: false,
            is_external: true,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        })
        .unwrap();
        db.insert_recording(&RecordingEntry {
            id: "real-1".into(),
            channel_id: "ch-cb".into(),
            channel_name: "ModelA".into(),
            platform: Platform::Chaturbate,
            streamer_slug: "modela".into(),
            file_path: file_path.to_string_lossy().to_string(),
            file_name: "real_clip.mp4".into(),
            part_number: 2,
            duration_secs: 45,
            file_size_bytes: 15,
            resolution: Some("1080p".into()),
            started_at: (now - chrono::Duration::seconds(60)).to_rfc3339(),
            ended_at: now.to_rfc3339(),
            is_edited: false,
            is_external: false,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        })
        .unwrap();

        let sem = Arc::new(Semaphore::new(2));
        let locks = Arc::new(Mutex::new(HashMap::new()));
        let active = Arc::new(RwLock::new(HashSet::new()));

        let (list, changed) = sync_recordings_with_save_dir(
            &db,
            &temp_root,
            None,
            &save_dir.to_string_lossy(),
            &active,
            &sem,
            &locks,
        )
        .await
        .unwrap();
        assert!(changed);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "real-1");
        assert!(!list[0].is_external);

        let missing_dir = temp_root.join("UnmountedDrive");
        let (list_after, changed_after) = sync_recordings_with_save_dir(
            &db,
            &temp_root,
            None,
            &missing_dir.to_string_lossy(),
            &active,
            &sem,
            &locks,
        )
        .await
        .unwrap();
        assert!(!changed_after);
        assert_eq!(list_after.len(), 1);

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
