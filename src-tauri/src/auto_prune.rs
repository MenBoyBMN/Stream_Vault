use crate::db::Database;
use crate::library_sync::{is_path_under_dir, normalize_path_key};
use crate::models::{AppSettings, AutoPrunePreviewReport, AutoPruneResult, RecordingEntry};
use crate::preview_server::recording_thumbnail_path;
use chrono::{DateTime, Duration, Utc};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct AutoPruneContext {
    pub save_dir: String,
    pub temp_roots: Vec<std::path::PathBuf>,
    pub app_data_dir: std::path::PathBuf,
    pub max_folder_size_gb: u64,
    pub target_percent: u8,
    pub max_age_days: u32,
    pub current_used_bytes: u64,
    pub active_write_paths: HashSet<String>,
    pub export_locked_paths: HashSet<String>,
    pub upload_locked_paths: HashSet<String>,
    pub quick_merge_locked_paths: HashSet<String>,
    pub editor_open_paths: HashSet<String>,
    pub starred_channel_ids: HashSet<String>,
}

impl AutoPruneContext {
    #[allow(clippy::too_many_arguments)]
    pub fn from_settings(
        settings: &AppSettings,
        app_data_dir: std::path::PathBuf,
        current_used_bytes: u64,
        active_write_paths: HashSet<String>,
        export_locked_paths: HashSet<String>,
        upload_locked_paths: HashSet<String>,
        quick_merge_locked_paths: HashSet<String>,
        editor_open_paths: HashSet<String>,
        starred_channel_ids: HashSet<String>,
    ) -> Self {
        Self {
            save_dir: settings.save_dir.clone(),
            temp_roots: settings.all_temp_roots(),
            app_data_dir,
            max_folder_size_gb: settings.max_folder_size_gb,
            target_percent: settings.auto_prune_target_percent.clamp(50, 98),
            max_age_days: settings.auto_prune_max_age_days,
            current_used_bytes,
            active_write_paths,
            export_locked_paths,
            upload_locked_paths,
            quick_merge_locked_paths,
            editor_open_paths,
            starred_channel_ids,
        }
    }
}

fn is_recording_eligible(rec: &RecordingEntry, ctx: &AutoPruneContext) -> bool {
    if rec.is_pinned || rec.is_edited || rec.is_external {
        return false;
    }
    let save_dir_path = Path::new(&ctx.save_dir);
    let file_path = Path::new(&rec.file_path);
    if !is_path_under_dir(file_path, save_dir_path) {
        return false;
    }
    let norm = normalize_path_key(file_path);
    if norm.is_empty()
        || ctx.active_write_paths.contains(&norm)
        || ctx.export_locked_paths.contains(&norm)
        || ctx.upload_locked_paths.contains(&norm)
        || ctx.quick_merge_locked_paths.contains(&norm)
        || ctx.editor_open_paths.contains(&norm)
    {
        return false;
    }
    true
}

fn parse_recording_timestamp(rec: &RecordingEntry) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&rec.started_at)
        .or_else(|_| DateTime::parse_from_rfc3339(&rec.ended_at))
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn sort_candidates_by_priority(candidates: &mut [RecordingEntry], starred_channel_ids: &HashSet<String>) {
    candidates.sort_by(|a, b| {
        let a_starred = starred_channel_ids.contains(&a.channel_id);
        let b_starred = starred_channel_ids.contains(&b.channel_id);
        a_starred
            .cmp(&b_starred)
            .then_with(|| parse_recording_timestamp(a).cmp(&parse_recording_timestamp(b)))
    });
}

pub fn compute_preview(recordings: &[RecordingEntry], ctx: &AutoPruneContext) -> AutoPrunePreviewReport {
    let mut eligible_count = 0usize;
    let mut eligible_bytes = 0u64;
    let mut protected_count = 0usize;
    let mut protected_bytes = 0u64;
    let mut starred_eligible_count = 0usize;
    let save_dir_path = Path::new(&ctx.save_dir);

    for rec in recordings {
        if !is_path_under_dir(Path::new(&rec.file_path), save_dir_path) {
            continue;
        }
        if is_recording_eligible(rec, ctx) {
            eligible_count += 1;
            eligible_bytes = eligible_bytes.saturating_add(rec.file_size_bytes);
            if ctx.starred_channel_ids.contains(&rec.channel_id) {
                starred_eligible_count += 1;
            }
        } else {
            protected_count += 1;
            protected_bytes = protected_bytes.saturating_add(rec.file_size_bytes);
        }
    }

    let max_bytes = ctx.max_folder_size_gb.saturating_mul(1024 * 1024 * 1024);
    let target_bytes = if max_bytes > 0 {
        (max_bytes as u128 * ctx.target_percent.clamp(50, 98) as u128 / 100) as u64
    } else {
        0
    };

    AutoPrunePreviewReport {
        eligible_count,
        eligible_bytes,
        protected_count,
        protected_bytes,
        starred_eligible_count,
        current_used_bytes: ctx.current_used_bytes,
        max_bytes,
        target_bytes,
    }
}

#[cfg(test)]
pub fn select_recordings_to_prune(
    recordings: &[RecordingEntry],
    ctx: &AutoPruneContext,
    now: DateTime<Utc>,
    include_quota: bool,
    include_age: bool,
) -> Vec<RecordingEntry> {
    let mut eligible: Vec<RecordingEntry> = recordings
        .iter()
        .filter(|r| is_recording_eligible(r, ctx))
        .cloned()
        .collect();
    sort_candidates_by_priority(&mut eligible, &ctx.starred_channel_ids);

    let mut chosen: Vec<RecordingEntry> = Vec::new();
    let mut chosen_ids: HashSet<String> = HashSet::new();
    let mut simulated_used = ctx.current_used_bytes;

    // 1. Age trigger (independent of folder quota)
    if include_age && ctx.max_age_days > 0 {
        let cutoff = now - Duration::days(ctx.max_age_days as i64);
        for rec in &eligible {
            let ended_dt = DateTime::parse_from_rfc3339(&rec.ended_at)
                .or_else(|_| DateTime::parse_from_rfc3339(&rec.started_at))
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(now);
            if ended_dt < cutoff && chosen_ids.insert(rec.id.clone()) {
                simulated_used = simulated_used.saturating_sub(rec.file_size_bytes);
                chosen.push(rec.clone());
            }
        }
    }

    // 2. Quota trigger with hysteresis target (default 90% of max_folder_size_gb)
    if include_quota && ctx.max_folder_size_gb > 0 {
        let max_bytes = ctx.max_folder_size_gb.saturating_mul(1024 * 1024 * 1024);
        if simulated_used > max_bytes {
            let target_bytes =
                (max_bytes as u128 * ctx.target_percent.clamp(50, 98) as u128 / 100) as u64;
            for rec in &eligible {
                if simulated_used <= target_bytes {
                    break;
                }
                if chosen_ids.insert(rec.id.clone()) {
                    simulated_used = simulated_used.saturating_sub(rec.file_size_bytes);
                    chosen.push(rec.clone());
                }
            }
        }
    }

    chosen
}

pub fn execute_prune_blocking(
    db: &Database,
    ctx: &AutoPruneContext,
    include_quota: bool,
    include_age: bool,
) -> Result<AutoPruneResult, String> {
    let recordings = db.list_recordings()?;
    // Guard against unmounted external/NAS drives: never wipe DB metadata when save_dir is offline.
    if ctx.save_dir.trim().is_empty() || !Path::new(&ctx.save_dir).is_dir() {
        crate::logger::warn(&format!(
            "Auto-Prune skipped because save_dir '{}' is not mounted or accessible.",
            ctx.save_dir
        ));
        let preview = compute_preview(&recordings, ctx);
        return Ok(AutoPruneResult {
            deleted_count: 0,
            freed_bytes: 0,
            deleted_files: Vec::new(),
            eligible_remaining_count: preview.eligible_count,
            protected_bytes: preview.protected_bytes,
        });
    }
    let mut eligible: Vec<RecordingEntry> = recordings
        .iter()
        .filter(|r| is_recording_eligible(r, ctx))
        .cloned()
        .collect();
    sort_candidates_by_priority(&mut eligible, &ctx.starred_channel_ids);

    let now = Utc::now();
    let age_cutoff = (include_age && ctx.max_age_days > 0)
        .then(|| now - Duration::days(ctx.max_age_days as i64));
    let max_bytes = if include_quota && ctx.max_folder_size_gb > 0 {
        ctx.max_folder_size_gb.saturating_mul(1024 * 1024 * 1024)
    } else {
        0
    };
    let target_bytes = if max_bytes > 0 {
        (max_bytes as u128 * ctx.target_percent.clamp(50, 98) as u128 / 100) as u64
    } else {
        0
    };

    let mut deleted_count = 0usize;
    let mut freed_bytes = 0u64;
    let mut deleted_files = Vec::new();
    let mut remaining_used = ctx.current_used_bytes;
    let roots_vec = if ctx.temp_roots.is_empty() {
        vec![std::path::PathBuf::from(&ctx.save_dir)]
    } else {
        ctx.temp_roots.clone()
    };

    // Iterate eligible candidates directly so locked/unremovable files are skipped
    // and quota cleanup backfills from subsequent candidates.
    for rec in eligible {
        let is_age_match = age_cutoff.is_some_and(|cutoff| {
            let ended_dt = DateTime::parse_from_rfc3339(&rec.ended_at)
                .or_else(|_| DateTime::parse_from_rfc3339(&rec.started_at))
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(now);
            ended_dt < cutoff
        });
        let is_quota_match = max_bytes > 0
            && remaining_used > target_bytes
            && (ctx.current_used_bytes > max_bytes || remaining_used > max_bytes);
        if !is_age_match && !is_quota_match {
            continue;
        }
        let video_path = Path::new(&rec.file_path);
        let mut actual_size = rec.file_size_bytes;
        // Collect cached proxy paths BEFORE removing the video file (proxy hash uses size/mtime).
        let proxy_candidates =
            crate::editor::collect_proxy_candidates_in_roots_sync(&roots_vec, video_path);
        if video_path.exists() {
            if let Ok(meta) = std::fs::metadata(video_path) {
                actual_size = meta.len();
            }
            if let Err(err) = std::fs::remove_file(video_path) {
                crate::logger::warn(&format!(
                    "Auto-Prune skipped locked/unremovable file '{}': {}",
                    rec.file_path, err
                ));
                continue;
            }
        }
        let thumb_path = recording_thumbnail_path(&ctx.app_data_dir, &rec.id);
        let _ = std::fs::remove_file(&thumb_path);
        crate::editor::remove_proxy_candidates_sync(&proxy_candidates);
        if db.delete_recording(&rec.id).is_ok() {
            deleted_count += 1;
            freed_bytes = freed_bytes.saturating_add(actual_size);
            remaining_used = remaining_used.saturating_sub(actual_size);
            deleted_files.push(rec.file_name.clone());

            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Library,
                    "auto_prune_deleted",
                    format!(
                        "Auto-Prune đã xóa '{}' ({:.1} MB)",
                        rec.file_name,
                        actual_size as f64 / (1024.0 * 1024.0)
                    ),
                )
                .channel(rec.channel_id.clone(), rec.channel_name.clone(), rec.platform.as_str()),
            );
        }
    }

    let remaining_recs = db.list_recordings().unwrap_or_default();
    let mut updated_ctx = ctx.clone();
    updated_ctx.current_used_bytes = ctx.current_used_bytes.saturating_sub(freed_bytes);
    let preview = compute_preview(&remaining_recs, &updated_ctx);

    Ok(AutoPruneResult {
        deleted_count,
        freed_bytes,
        deleted_files,
        eligible_remaining_count: preview.eligible_count,
        protected_bytes: preview.protected_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Platform;

    #[allow(clippy::too_many_arguments)]
    fn make_rec(
        id: &str,
        channel_id: &str,
        save_dir: &Path,
        started_at: &str,
        size: u64,
        is_pinned: bool,
        is_edited: bool,
        is_external: bool,
    ) -> RecordingEntry {
        let fp = save_dir.join(format!("{}.mp4", id));
        RecordingEntry {
            id: id.to_string(),
            channel_id: channel_id.to_string(),
            channel_name: format!("Ch {}", channel_id),
            platform: Platform::Twitch,
            streamer_slug: channel_id.to_string(),
            file_path: fp.to_string_lossy().to_string(),
            file_name: format!("{}.mp4", id),
            part_number: 1,
            duration_secs: 60,
            file_size_bytes: size,
            resolution: Some("1080p".into()),
            started_at: started_at.to_string(),
            ended_at: started_at.to_string(),
            is_edited,
            is_external,
            is_pinned,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        }
    }

    #[test]
    fn auto_prune_protects_pinned_edited_external_and_prefers_non_starred_oldest_first() {
        let root = std::env::temp_dir().join(format!("sv_prune_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let gib = 1024 * 1024 * 1024u64;

        let recs = vec![
            make_rec("pinned", "c1", &root, "2026-01-01T00:00:00Z", 2 * gib, true, false, false),
            make_rec("edited", "c1", &root, "2026-01-02T00:00:00Z", 2 * gib, false, true, false),
            make_rec("external", "c1", &root, "2026-01-03T00:00:00Z", 2 * gib, false, false, true),
            make_rec("locked", "c1", &root, "2026-01-04T00:00:00Z", 2 * gib, false, false, false),
            make_rec("star_old", "star", &root, "2026-01-05T00:00:00Z", 2 * gib, false, false, false),
            make_rec("norm_old", "norm", &root, "2026-02-01T00:00:00Z", gib, false, false, false),
            make_rec("norm_new", "norm", &root, "2026-03-01T00:00:00Z", gib, false, false, false),
        ];

        let locked_key = normalize_path_key(&root.join("locked.mp4"));
        let ctx = AutoPruneContext {
            save_dir: root.to_string_lossy().to_string(),
            temp_roots: vec![root.clone()],
            app_data_dir: root.clone(),
            max_folder_size_gb: 10,
            target_percent: 90, // target = 9 GiB
            max_age_days: 0,
            current_used_bytes: 12 * gib, // need to free >= 3 GiB
            active_write_paths: HashSet::new(),
            export_locked_paths: HashSet::from([locked_key]),
            upload_locked_paths: HashSet::new(),
            quick_merge_locked_paths: HashSet::new(),
            editor_open_paths: HashSet::new(),
            starred_channel_ids: HashSet::from(["star".to_string()]),
        };

        let picked = select_recordings_to_prune(&recs, &ctx, Utc::now(), true, false);
        let picked_ids: Vec<&str> = picked.iter().map(|r| r.id.as_str()).collect();
        // Should delete norm_old (1G), norm_new (1G), then star_old (2G) -> remaining 8G <= 9G
        assert_eq!(picked_ids, vec!["norm_old", "norm_new", "star_old"]);

        let preview = compute_preview(&recs, &ctx);
        assert_eq!(preview.eligible_count, 3);
        assert_eq!(preview.protected_count, 4);
        assert_eq!(preview.starred_eligible_count, 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn auto_prune_age_trigger_and_execute_removes_file_thumb_and_db_row() {
        let root = std::env::temp_dir().join(format!("sv_prune_exec_{}", uuid::Uuid::new_v4()));
        let save_dir = root.join("save");
        let app_data = root.join("appdata");
        std::fs::create_dir_all(&save_dir).unwrap();
        std::fs::create_dir_all(app_data.join("recording_thumbnails")).unwrap();

        let db = Database::open_in_memory().unwrap();
        let old_ts = (Utc::now() - Duration::days(40)).to_rfc3339();
        let fresh_ts = (Utc::now() - Duration::days(5)).to_rfc3339();
        let old_rec = make_rec("old1", "c1", &save_dir, &old_ts, 5000, false, false, false);
        let fresh_rec = make_rec("fresh1", "c1", &save_dir, &fresh_ts, 5000, false, false, false);
        let pinned_old = make_rec("pin1", "c1", &save_dir, &old_ts, 5000, true, false, false);

        for r in [&old_rec, &fresh_rec, &pinned_old] {
            std::fs::write(&r.file_path, vec![1u8; 5000]).unwrap();
            db.insert_recording(r).unwrap();
        }
        let old_thumb = recording_thumbnail_path(&app_data, "old1");
        std::fs::write(&old_thumb, b"jpg").unwrap();

        let ctx = AutoPruneContext {
            save_dir: save_dir.to_string_lossy().to_string(),
            temp_roots: vec![save_dir.clone()],
            app_data_dir: app_data,
            max_folder_size_gb: 0,
            target_percent: 90,
            max_age_days: 30,
            current_used_bytes: 15000,
            active_write_paths: HashSet::new(),
            export_locked_paths: HashSet::new(),
            upload_locked_paths: HashSet::new(),
            quick_merge_locked_paths: HashSet::new(),
            editor_open_paths: HashSet::new(),
            starred_channel_ids: HashSet::new(),
        };

        let res = execute_prune_blocking(&db, &ctx, false, true).unwrap();
        assert_eq!(res.deleted_count, 1);
        assert_eq!(res.freed_bytes, 5000);
        assert!(!Path::new(&old_rec.file_path).exists());
        assert!(!old_thumb.exists());
        assert!(Path::new(&fresh_rec.file_path).exists());
        assert!(Path::new(&pinned_old.file_path).exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
