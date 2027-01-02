use crate::db::Database;
use crate::editor::proxy_cache_dir;
use crate::library_sync::normalize_path_key;
use crate::recorder::get_session_metrics;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

const AUTO_PROXY_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const AUTO_ANALYSIS_MAX_AGE: Duration = Duration::from_secs(14 * 24 * 3600);
const STALE_TMP_PROXY_AGE: Duration = Duration::from_secs(3600);
const RECENT_ASSET_GRACE: Duration = Duration::from_secs(120);
const RECENT_SESSION_GRACE: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkCategoryReport {
    pub id: String,
    pub label: String,
    pub description: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkScanReport {
    pub scanned_at: String,
    pub categories: Vec<JunkCategoryReport>,
    pub total_bytes: u64,
    pub total_files: usize,
    pub active_recordings_skipped: usize,
    pub active_export_skipped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanJunkRequest {
    pub proxies: bool,
    pub editor_jobs: bool,
    pub broken_sessions: bool,
    pub orphaned_assets: bool,
    #[serde(default)]
    pub analysis_cache: bool,
}

impl CleanJunkRequest {
    pub fn all() -> Self {
        Self {
            proxies: true,
            editor_jobs: true,
            broken_sessions: true,
            orphaned_assets: true,
            analysis_cache: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanJunkResult {
    pub cleaned_at: String,
    pub removed_files: usize,
    pub removed_dirs: usize,
    pub freed_bytes: u64,
    pub removed_proxy_paths: Vec<String>,
    pub remaining: JunkScanReport,
}

#[derive(Debug, Clone)]
pub struct CleanerContext {
    pub save_dir: String,
    pub temp_roots: Vec<PathBuf>,
    pub app_data_dir: PathBuf,
    pub active_session_ids: HashSet<String>,
    pub export_active: bool,
    pub analysis_active: bool,
    pub valid_recording_ids: HashSet<String>,
    pub valid_channel_ids: HashSet<String>,
    pub locked_thumb_ids: HashSet<String>,
}

impl CleanerContext {
    fn effective_roots(&self) -> Vec<PathBuf> {
        if !self.temp_roots.is_empty() {
            return self.temp_roots.clone();
        }
        if !self.save_dir.trim().is_empty() {
            vec![PathBuf::from(&self.save_dir)]
        } else {
            Vec::new()
        }
    }
}

#[derive(Default)]
struct CategoryBucket {
    files: Vec<(PathBuf, u64)>,
    dirs: Vec<PathBuf>,
    total_bytes: u64,
    item_count: usize,
}

fn dir_stats(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() {
                count += 1;
                if let Ok(m) = entry.metadata() {
                    bytes = bytes.saturating_add(m.len());
                }
            }
        }
    }
    (count, bytes)
}

fn is_older_than(meta: &std::fs::Metadata, age: Duration, now: SystemTime) -> bool {
    let Ok(modified) = meta.modified() else {
        return false;
    };
    now.duration_since(modified)
        .map(|d| d >= age)
        .unwrap_or(false)
}

fn unique_proxy_dirs(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    for root in roots {
        let root_str = root.to_string_lossy();
        if !root_str.trim().is_empty() {
            let primary = proxy_cache_dir(&root_str);
            let key = normalize_path_key(&primary);
            if seen.insert(key) {
                dirs.push(primary);
            }
        }
    }

    let fallback = std::env::temp_dir().join("streamvault_proxies");
    let fallback_key = normalize_path_key(&fallback);
    if seen.insert(fallback_key) {
        dirs.push(fallback);
    }

    dirs
}

fn collect_proxy_bucket(roots: &[PathBuf], smart_auto: bool, now: SystemTime) -> CategoryBucket {
    let mut bucket = CategoryBucket::default();
    for dir in unique_proxy_dirs(roots) {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let is_tmp = name.ends_with(".tmp.mp4");

            if is_tmp {
                if !is_older_than(&meta, STALE_TMP_PROXY_AGE, now) {
                    continue;
                }
            } else if smart_auto && !is_older_than(&meta, AUTO_PROXY_MAX_AGE, now) {
                continue;
            }

            let len = meta.len();
            bucket.total_bytes = bucket.total_bytes.saturating_add(len);
            bucket.item_count += 1;
            bucket.files.push((path, len));
        }
    }
    bucket
}

fn collect_editor_jobs_bucket(
    roots: &[PathBuf],
    save_dir: &str,
    export_active: bool,
) -> (CategoryBucket, bool) {
    let mut bucket = CategoryBucket::default();
    if roots.is_empty() && save_dir.trim().is_empty() {
        return (bucket, false);
    }
    if export_active {
        return (bucket, true);
    }

    let now = SystemTime::now();
    for root in roots {
        let editor_tmp = root.join(".tmp_editor");
        if let Ok(entries) = std::fs::read_dir(&editor_tmp) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.eq_ignore_ascii_case("proxies") {
                    continue;
                }
                let path = entry.path();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !is_older_than(&meta, RECENT_SESSION_GRACE, now) {
                    continue;
                }
                if path.is_dir() {
                    let (fcount, bytes) = dir_stats(&path);
                    bucket.total_bytes = bucket.total_bytes.saturating_add(bytes);
                    bucket.item_count += fcount.max(1);
                    bucket.dirs.push(path);
                } else if path.is_file() {
                    let bytes = meta.len();
                    bucket.total_bytes = bucket.total_bytes.saturating_add(bytes);
                    bucket.item_count += 1;
                    bucket.files.push((path, bytes));
                }
            }
        }
    }
    // Also clean stale hidden atomic temp files (`.*.tmp.mp4`) left in Edited/ after crashes.
    let edited_dir = PathBuf::from(save_dir).join("Edited");
    if let Ok(entries) = std::fs::read_dir(&edited_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with('.') && name.ends_with(".tmp.mp4")) {
                continue;
            }
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !is_older_than(&meta, STALE_TMP_PROXY_AGE, now) {
                continue;
            }
            let bytes = meta.len();
            bucket.total_bytes = bucket.total_bytes.saturating_add(bytes);
            bucket.item_count += 1;
            bucket.files.push((path, bytes));
        }
    }
    (bucket, false)
}

fn collect_broken_sessions_bucket(
    roots: &[PathBuf],
    active_session_ids: &HashSet<String>,
    now: SystemTime,
) -> (CategoryBucket, usize) {
    let mut bucket = CategoryBucket::default();
    let mut skipped_active = 0usize;
    if roots.is_empty() {
        return (bucket, 0);
    }

    for root in roots {
        let tmp_root = root.join(".tmp_sessions");
        if !tmp_root.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&tmp_root) else {
            continue;
        };
        for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_file() {
            if let Ok(meta) = entry.metadata() {
                if is_older_than(&meta, RECENT_SESSION_GRACE, now) {
                    let len = meta.len();
                    bucket.total_bytes = bucket.total_bytes.saturating_add(len);
                    bucket.item_count += 1;
                    bucket.files.push((path, len));
                }
            }
            continue;
        }
        if !path.is_dir() {
            continue;
        }
        if active_session_ids.contains(&name) {
            skipped_active += 1;
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !is_older_than(&meta, RECENT_SESSION_GRACE, now) {
            continue;
        }

        // Preserve any session directory that still holds recoverable `.ts` OR `.ts.tmp` segments.
        let (bytes_before, _dur, seg_count) = get_session_metrics(&path);
        if seg_count > 0 && bytes_before > 0 {
            continue;
        }
        let has_recoverable_tmp = std::fs::read_dir(&path)
            .ok()
            .map(|iter| {
                iter.flatten().any(|e| {
                    let fname = e.file_name().to_string_lossy().to_ascii_lowercase();
                    let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                    len >= 188
                        && (fname.ends_with(".ts.tmp")
                            || fname.ends_with(".ts")
                            || fname.ends_with(".mp4"))
                })
            })
            .unwrap_or(false);
        if has_recoverable_tmp {
            continue;
        }

        let (fcount, bytes) = dir_stats(&path);
        bucket.total_bytes = bucket.total_bytes.saturating_add(bytes);
        bucket.item_count += fcount.max(1);
        bucket.dirs.push(path);
    }
    }

    (bucket, skipped_active)
}

fn collect_orphaned_assets_bucket(ctx: &CleanerContext, now: SystemTime) -> CategoryBucket {
    let mut bucket = CategoryBucket::default();

    let thumbs_dir = ctx.app_data_dir.join("recording_thumbnails");
    if thumbs_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&thumbs_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !is_older_than(&meta, RECENT_ASSET_GRACE, now) {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_string();
                let is_orphaned = if fname.contains(".tmp.") {
                    true
                } else if let Some(stem) = fname.strip_suffix(".jpg") {
                    !ctx.valid_recording_ids.contains(stem)
                        && !ctx.locked_thumb_ids.contains(stem)
                } else {
                    true
                };

                if is_orphaned {
                    let len = meta.len();
                    bucket.total_bytes = bucket.total_bytes.saturating_add(len);
                    bucket.item_count += 1;
                    bucket.files.push((path, len));
                }
            }
        }
    }

    let ch_img_dir = ctx.app_data_dir.join("channel_images");
    if ch_img_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&ch_img_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if path.is_file() {
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    if !is_older_than(&meta, RECENT_ASSET_GRACE, now) {
                        continue;
                    }
                    let len = meta.len();
                    bucket.total_bytes = bucket.total_bytes.saturating_add(len);
                    bucket.item_count += 1;
                    bucket.files.push((path, len));
                    continue;
                }
                if !path.is_dir() || ctx.valid_channel_ids.contains(&name) {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !is_older_than(&meta, RECENT_ASSET_GRACE, now) {
                    continue;
                }
                let (fcount, bytes) = dir_stats(&path);
                bucket.total_bytes = bucket.total_bytes.saturating_add(bytes);
                bucket.item_count += fcount.max(1);
                bucket.dirs.push(path);
            }
        }
    }

    bucket
}

fn analysis_entry_source_missing(dir: &Path, save_dir: &Path) -> bool {
    // Guard against unmounted external/NAS drives so startup cleanup never wipes valid caches.
    if save_dir.as_os_str().is_empty() || !save_dir.is_dir() {
        return false;
    }
    #[derive(serde::Deserialize)]
    struct FilePathOnly {
        #[serde(rename = "filePath")]
        file_path: Option<String>,
    }
    let json_path = dir.join("analysis_v1.json");
    let Ok(raw) = std::fs::read_to_string(&json_path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<FilePathOnly>(&raw) else {
        return true;
    };
    match val.file_path {
        Some(fp) if !fp.trim().is_empty() => {
            let p = Path::new(fp.trim());
            // Check drive/volume root exists first so unplugged external drives aren't treated as deleted.
            if let Some(root) = p.ancestors().last() {
                if !root.as_os_str().is_empty() && !root.exists() {
                    return false;
                }
            }
            !p.exists()
        }
        _ => false,
    }
}

fn collect_analysis_cache_bucket(
    ctx: &CleanerContext,
    smart_auto: bool,
    now: SystemTime,
) -> CategoryBucket {
    let mut bucket = CategoryBucket::default();
    let root = ctx.app_data_dir.join("editor_analysis");
    if !root.is_dir() {
        return bucket;
    }
    let Ok(entries) = std::fs::read_dir(&root) else {
        return bucket;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let is_tmp = name.starts_with(".tmp_") || name.contains(".tmp") || name.contains(".old_");
        let Ok(meta) = entry.metadata() else {
            continue;
        };

        if !is_older_than(&meta, RECENT_SESSION_GRACE, now) {
            continue;
        }

        if is_tmp {
            if ctx.analysis_active && !is_older_than(&meta, STALE_TMP_PROXY_AGE, now) {
                continue;
            }
            if smart_auto && !is_older_than(&meta, STALE_TMP_PROXY_AGE, now) {
                continue;
            }
        } else if smart_auto {
            let expired = is_older_than(&meta, AUTO_ANALYSIS_MAX_AGE, now);
            let orphaned = analysis_entry_source_missing(&path, Path::new(&ctx.save_dir));
            if !expired && !orphaned {
                continue;
            }
        }

        let (fcount, bytes) = dir_stats(&path);
        bucket.total_bytes = bucket.total_bytes.saturating_add(bytes);
        bucket.item_count += fcount.max(1);
        bucket.dirs.push(path);
    }

    bucket
}

pub fn scan_junk_blocking(ctx: &CleanerContext) -> JunkScanReport {
    let now = SystemTime::now();
    let roots = ctx.effective_roots();
    let proxies = collect_proxy_bucket(&roots, false, now);
    let (editor_jobs, active_export_skipped) =
        collect_editor_jobs_bucket(&roots, &ctx.save_dir, ctx.export_active);
    let (broken_sessions, active_recordings_skipped) =
        collect_broken_sessions_bucket(&roots, &ctx.active_session_ids, now);
    let orphaned_assets = collect_orphaned_assets_bucket(ctx, now);
    let analysis_cache = collect_analysis_cache_bucket(ctx, false, now);

    let categories = vec![
        JunkCategoryReport {
            id: "proxies".to_string(),
            label: "Proxy xem trước Video Studio".to_string(),
            description: "Bản video Proxy tạm để tua mượt (.tmp_editor/proxies). Xóa xong có thể tạo lại bất cứ lúc nào.".to_string(),
            file_count: proxies.item_count,
            total_bytes: proxies.total_bytes,
        },
        JunkCategoryReport {
            id: "editorJobs".to_string(),
            label: "File tạm xuất video lỗi".to_string(),
            description: "Thư mục tạm còn sót từ các lần xuất/ghép video bị ngắt ngang trong .tmp_editor.".to_string(),
            file_count: editor_jobs.item_count,
            total_bytes: editor_jobs.total_bytes,
        },
        JunkCategoryReport {
            id: "brokenSessions".to_string(),
            label: "Phiên quay tạm rỗng / hỏng".to_string(),
            description: "Thư mục rỗng trong .tmp_sessions không chứa dữ liệu video (luôn giữ nguyên phiên có thể khôi phục).".to_string(),
            file_count: broken_sessions.item_count,
            total_bytes: broken_sessions.total_bytes,
        },
        JunkCategoryReport {
            id: "orphanedAssets".to_string(),
            label: "Thumbnail & ảnh kênh mồ côi".to_string(),
            description: "Ảnh thu nhỏ video hoặc ảnh kênh cũ còn sót trong AppData khi video/kênh đã bị xóa.".to_string(),
            file_count: orphaned_assets.item_count,
            total_bytes: orphaned_assets.total_bytes,
        },
        JunkCategoryReport {
            id: "analysisCache".to_string(),
            label: "Cache phân tích SmartCut & Storyboard".to_string(),
            description: "Dữ liệu quét chuyển động, waveform và ảnh lưới sprite sheet trong AppData/editor_analysis. Tự động dọn bản quá 14 ngày hoặc video gốc đã xóa.".to_string(),
            file_count: analysis_cache.item_count,
            total_bytes: analysis_cache.total_bytes,
        },
    ];

    let total_bytes: u64 = categories.iter().map(|c| c.total_bytes).sum();
    let total_files: usize = categories.iter().map(|c| c.file_count).sum();

    JunkScanReport {
        scanned_at: Utc::now().to_rfc3339(),
        categories,
        total_bytes,
        total_files,
        active_recordings_skipped,
        active_export_skipped,
    }
}

fn delete_bucket(bucket: CategoryBucket) -> (usize, usize, u64, Vec<String>) {
    let mut removed_files = 0usize;
    let mut removed_dirs = 0usize;
    let mut freed_bytes = 0u64;
    let mut removed_paths = Vec::new();

    for (file_path, len) in bucket.files {
        if std::fs::remove_file(&file_path).is_ok() {
            removed_files += 1;
            freed_bytes = freed_bytes.saturating_add(len);
            removed_paths.push(file_path.to_string_lossy().to_string());
        }
    }

    for dir_path in bucket.dirs {
        let (fcount, bytes) = dir_stats(&dir_path);
        if std::fs::remove_dir_all(&dir_path).is_ok() {
            removed_dirs += 1;
            removed_files += fcount;
            freed_bytes = freed_bytes.saturating_add(bytes);
        }
    }

    (removed_files, removed_dirs, freed_bytes, removed_paths)
}

pub fn clean_junk_blocking(
    ctx: &CleanerContext,
    req: &CleanJunkRequest,
    smart_auto: bool,
) -> CleanJunkResult {
    let now = SystemTime::now();
    let mut removed_files = 0usize;
    let mut removed_dirs = 0usize;
    let mut freed_bytes = 0u64;
    let mut removed_proxy_paths = Vec::new();

    let roots = ctx.effective_roots();
    if req.proxies {
        let bucket = collect_proxy_bucket(&roots, smart_auto, now);
        let (f, d, b, paths) = delete_bucket(bucket);
        removed_files += f;
        removed_dirs += d;
        freed_bytes = freed_bytes.saturating_add(b);
        removed_proxy_paths = paths;
    }

    if req.editor_jobs {
        let (bucket, _) = collect_editor_jobs_bucket(&roots, &ctx.save_dir, ctx.export_active);
        let (f, d, b, _) = delete_bucket(bucket);
        removed_files += f;
        removed_dirs += d;
        freed_bytes = freed_bytes.saturating_add(b);
    }

    if req.broken_sessions {
        let (bucket, _) =
            collect_broken_sessions_bucket(&roots, &ctx.active_session_ids, now);
        let (f, d, b, _) = delete_bucket(bucket);
        removed_files += f;
        removed_dirs += d;
        freed_bytes = freed_bytes.saturating_add(b);
    }

    if req.orphaned_assets {
        let bucket = collect_orphaned_assets_bucket(ctx, now);
        let (f, d, b, _) = delete_bucket(bucket);
        removed_files += f;
        removed_dirs += d;
        freed_bytes = freed_bytes.saturating_add(b);
    }

    if req.analysis_cache {
        let bucket = collect_analysis_cache_bucket(ctx, smart_auto, now);
        let (f, d, b, _) = delete_bucket(bucket);
        removed_files += f;
        removed_dirs += d;
        freed_bytes = freed_bytes.saturating_add(b);
    }

    let remaining = if smart_auto {
        JunkScanReport {
            scanned_at: Utc::now().to_rfc3339(),
            categories: Vec::new(),
            total_bytes: 0,
            total_files: 0,
            active_recordings_skipped: 0,
            active_export_skipped: false,
        }
    } else {
        scan_junk_blocking(ctx)
    };

    CleanJunkResult {
        cleaned_at: Utc::now().to_rfc3339(),
        removed_files,
        removed_dirs,
        freed_bytes,
        removed_proxy_paths,
        remaining,
    }
}

pub fn purge_deleted_editor_media_tokens(
    editor_media: &Arc<RwLock<HashMap<String, PathBuf>>>,
    removed_paths: &[String],
) {
    if removed_paths.is_empty() {
        return;
    }
    let removed_keys: HashSet<String> = removed_paths
        .iter()
        .map(|p| normalize_path_key(Path::new(p)))
        .collect();
    if let Ok(mut map) = editor_media.write() {
        map.retain(|_, p| !removed_keys.contains(&normalize_path_key(p)));
    }
}

pub fn collect_valid_ids_from_db(
    db: &Database,
    mem_channel_ids: HashSet<String>,
) -> (HashSet<String>, HashSet<String>) {
    let valid_recording_ids = db
        .list_recordings()
        .map(|recs| recs.into_iter().map(|r| r.id).collect())
        .unwrap_or_default();
    let mut valid_channel_ids = mem_channel_ids;
    if let Ok(chs) = db.list_channels() {
        for ch in chs {
            valid_channel_ids.insert(ch.id);
        }
    }
    (valid_recording_ids, valid_channel_ids)
}

pub async fn collect_locked_thumb_ids(
    thumb_locks: &crate::preview_server::ThumbLockMap,
) -> HashSet<String> {
    let guard = thumb_locks.lock().await;
    guard.keys().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    fn make_temp_root() -> PathBuf {
        let root = std::env::temp_dir().join(format!("sv_cleaner_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn age_file_back(path: &Path, secs: u64) {
        let past = SystemTime::now() - Duration::from_secs(secs);
        let mut opts = fs::OpenOptions::new();
        opts.write(true);
        #[cfg(windows)]
        if path.is_dir() {
            use std::os::windows::fs::OpenOptionsExt;
            opts.custom_flags(0x0200_0000); // FILE_FLAG_BACKUP_SEMANTICS
        }
        let f = opts.open(path).unwrap();
        f.set_modified(past).unwrap();
    }

    #[test]
    fn cleaner_preserves_recoverable_sessions_and_respects_smart_proxy_age() {
        let root = make_temp_root();
        let save_dir = root.join("save");
        let app_data = root.join("appdata");
        fs::create_dir_all(&save_dir).unwrap();
        fs::create_dir_all(&app_data).unwrap();

        // 1. Proxies: 1 fresh, 1 old (> 7d), 1 stale .tmp.mp4 (> 1h)
        let proxies_dir = save_dir.join(".tmp_editor").join("proxies");
        fs::create_dir_all(&proxies_dir).unwrap();
        let fresh_proxy = proxies_dir.join("proxy_fresh.mp4");
        let old_proxy = proxies_dir.join("proxy_old.mp4");
        let stale_tmp = proxies_dir.join("proxy_tmp.tmp.mp4");
        fs::write(&fresh_proxy, vec![1u8; 2048]).unwrap();
        fs::write(&old_proxy, vec![2u8; 4096]).unwrap();
        fs::write(&stale_tmp, vec![3u8; 1024]).unwrap();
        age_file_back(&old_proxy, 8 * 24 * 3600);
        age_file_back(&stale_tmp, 7200);

        // 2. Orphaned editor job dir (aged past RECENT_SESSION_GRACE)
        let job_dir = save_dir.join(".tmp_editor").join("job-123");
        fs::create_dir_all(&job_dir).unwrap();
        fs::write(job_dir.join("concat.txt"), b"file 'a.mp4'").unwrap();
        age_file_back(&job_dir, 600);

        // 3. Sessions: 1 broken empty, 1 recoverable with .ts data, 1 recoverable with .ts.tmp data
        let broken_sess = save_dir.join(".tmp_sessions").join("broken-sess");
        fs::create_dir_all(&broken_sess).unwrap();
        fs::write(broken_sess.join("session_meta.json"), b"{}").unwrap();
        age_file_back(&broken_sess, 600);

        let tmp_seg_sess = save_dir.join(".tmp_sessions").join("tmp-recoverable-sess");
        fs::create_dir_all(&tmp_seg_sess).unwrap();
        let seg_tmp = tmp_seg_sess.join("seg_00000.ts.tmp");
        fs::write(&seg_tmp, vec![0x47u8; 1024]).unwrap();
        age_file_back(&seg_tmp, 600);
        age_file_back(&tmp_seg_sess, 600);

        let rec_sess = save_dir.join(".tmp_sessions").join("recoverable-sess");
        fs::create_dir_all(&rec_sess).unwrap();
        let seg = rec_sess.join("seg_00001.ts");
        fs::write(&seg, vec![9u8; 4096]).unwrap();
        age_file_back(&seg, 600);
        age_file_back(&rec_sess, 600);

        // 4. Thumbnails: 1 valid, 1 orphaned
        let thumbs_dir = app_data.join("recording_thumbnails");
        fs::create_dir_all(&thumbs_dir).unwrap();
        let valid_thumb = thumbs_dir.join("rec-1.jpg");
        let orphan_thumb = thumbs_dir.join("rec-deleted.jpg");
        fs::write(&valid_thumb, vec![5u8; 512]).unwrap();
        fs::write(&orphan_thumb, vec![6u8; 1024]).unwrap();
        age_file_back(&valid_thumb, 300);
        age_file_back(&orphan_thumb, 300);

        let ctx = CleanerContext {
            save_dir: save_dir.to_string_lossy().to_string(),
            temp_roots: vec![save_dir.clone()],
            app_data_dir: app_data.clone(),
            active_session_ids: HashSet::new(),
            export_active: false,
            analysis_active: false,
            valid_recording_ids: HashSet::from(["rec-1".to_string()]),
            valid_channel_ids: HashSet::new(),
            locked_thumb_ids: HashSet::new(),
        };

        // Smart auto-clean keeps fresh_proxy, deletes old_proxy, stale_tmp, job_dir, broken_sess, orphan_thumb
        let auto_res = clean_junk_blocking(&ctx, &CleanJunkRequest::all(), true);
        assert!(fresh_proxy.is_file());
        assert!(!old_proxy.is_file());
        assert!(!stale_tmp.is_file());
        assert!(!job_dir.exists());
        assert!(!broken_sess.exists());
        assert!(tmp_seg_sess.is_dir(), "cleaner must preserve session with recoverable .ts.tmp segment");
        assert!(rec_sess.is_dir());
        assert!(seg.is_file());
        assert!(valid_thumb.is_file());
        assert!(!orphan_thumb.is_file());
        assert!(auto_res.freed_bytes > 0);

        // Manual clean deletes fresh_proxy as well
        let manual_res = clean_junk_blocking(&ctx, &CleanJunkRequest::all(), false);
        assert!(!fresh_proxy.is_file());
        assert_eq!(manual_res.freed_bytes, 2048);
        assert!(rec_sess.is_dir());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleaner_handles_editor_analysis_cache_auto_and_manual() {
        let root = make_temp_root();
        let save_dir = root.join("save");
        let app_data = root.join("appdata");
        fs::create_dir_all(&save_dir).unwrap();
        let existing_video = save_dir.join("real.mp4");
        fs::write(&existing_video, b"video").unwrap();

        let cache_root = app_data.join("editor_analysis");
        let fresh_dir = cache_root.join("aaaa1111bbbb2222");
        let orphan_dir = cache_root.join("cccc3333dddd4444");
        let stale_dir = cache_root.join("eeee5555ffff6666");
        let tmp_dir = cache_root.join(".tmp_scan_1234");
        for d in [&fresh_dir, &orphan_dir, &stale_dir, &tmp_dir] {
            fs::create_dir_all(d).unwrap();
        }
        let existing_json = serde_json::json!({ "filePath": existing_video.to_string_lossy() }).to_string();
        let missing_json = serde_json::json!({ "filePath": save_dir.join("deleted.mp4").to_string_lossy() }).to_string();

        fs::write(fresh_dir.join("analysis_v1.json"), &existing_json).unwrap();
        fs::write(fresh_dir.join("sprite_000.jpg"), vec![1u8; 512]).unwrap();
        fs::write(orphan_dir.join("analysis_v1.json"), &missing_json).unwrap();
        fs::write(stale_dir.join("analysis_v1.json"), &existing_json).unwrap();
        fs::write(tmp_dir.join("partial.bin"), vec![2u8; 256]).unwrap();

        // Age dirs past grace period; stale_dir > 14d, tmp_dir > 1h
        age_file_back(&fresh_dir, 600);
        age_file_back(&orphan_dir, 600);
        age_file_back(&stale_dir, 15 * 24 * 3600);
        age_file_back(&tmp_dir, 7200);

        let ctx = CleanerContext {
            save_dir: save_dir.to_string_lossy().to_string(),
            temp_roots: vec![save_dir.clone()],
            app_data_dir: app_data,
            active_session_ids: HashSet::new(),
            export_active: false,
            analysis_active: false,
            valid_recording_ids: HashSet::new(),
            valid_channel_ids: HashSet::new(),
            locked_thumb_ids: HashSet::new(),
        };

        let auto_req = CleanJunkRequest {
            proxies: false,
            editor_jobs: false,
            broken_sessions: false,
            orphaned_assets: false,
            analysis_cache: true,
        };
        let _ = clean_junk_blocking(&ctx, &auto_req, true);
        assert!(fresh_dir.is_dir(), "fresh valid analysis cache must be kept in smart auto mode");
        assert!(!orphan_dir.exists(), "orphaned analysis cache must be removed in smart auto mode");
        assert!(!stale_dir.exists(), "expired analysis cache (>14d) must be removed in smart auto mode");
        assert!(!tmp_dir.exists(), "stale tmp analysis dir must be removed in smart auto mode");

        // Manual mode removes remaining fresh cache entry too
        let manual_res = clean_junk_blocking(&ctx, &auto_req, false);
        assert!(!fresh_dir.exists());
        assert!(manual_res.freed_bytes >= 512);

        let _ = fs::remove_dir_all(&root);
    }
}
