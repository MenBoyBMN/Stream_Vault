use crate::models::{RecordingEntry, SessionBookmark};
use crate::monitor::AppCore;
use crate::security::RwLockExt;
use crate::tools::resolve_ffmpeg_path;
use chrono::Utc;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

pub fn select_replay_segments(
    segments: &[(u64, PathBuf)],
    window_secs: u64,
    seg_duration_secs: u64,
) -> Vec<PathBuf> {
    if segments.is_empty() {
        return Vec::new();
    }
    let seg_dur = seg_duration_secs.max(1);
    let needed = (window_secs.max(1).div_ceil(seg_dur) + 1) as usize;
    let start = segments.len().saturating_sub(needed);
    segments[start..].iter().map(|(_, p)| p.clone()).collect()
}

pub fn collect_closed_ts_segments(session_dir: &Path) -> Vec<(u64, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(session_dir) else {
        return Vec::new();
    };
    let mut out: Vec<(u64, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.starts_with("seg_") || !name.ends_with(".ts") {
            continue;
        }
        let num_str = &name[4..name.len() - 3];
        if let Ok(num) = num_str.parse::<u64>() {
            if let Ok(m) = std::fs::metadata(&p) {
                if m.len() > 0 {
                    out.push((num, p));
                }
            }
        }
    }
    out.sort_by_key(|(n, _)| *n);
    // Drop the newest segment when >1 exist so we never read/remux a segment FFmpeg is still writing.
    if out.len() > 1 {
        out.pop();
    }
    out
}

pub fn bookmark_session_key(session_id: &str, part_number: u32) -> String {
    let base = session_id.split("_split_p").next().unwrap_or(session_id);
    if part_number <= 1 {
        base.to_string()
    } else {
        format!("{}_part_{}", base, part_number)
    }
}

pub async fn add_live_bookmark(
    core: &Arc<AppCore>,
    channel_id: &str,
    label: Option<String>,
) -> Result<SessionBookmark, String> {
    let (session_id, offset_secs) = {
        let sessions = core.sessions.lock().await;
        let sess = sessions
            .get(channel_id)
            .ok_or_else(|| "Kênh hiện không trong phiên ghi hình.".to_string())?;
        // Compute offset from actual recorded segment duration in the active part rather than
        // wall-clock elapsed time, avoiding drift across GraceWait pauses and Auto-Split rollovers.
        let part_seg_count = sess
            .metrics_tracker
            .highest_seg_num
            .map(|h| h.saturating_sub(sess.split_start_seg).saturating_add(1))
            .unwrap_or(0);
        let seg_elapsed = (part_seg_count as f64) * 4.0;
        let wall_elapsed = Utc::now()
            .signed_duration_since(sess.split_started_at)
            .num_milliseconds()
            .max(0) as f64
            / 1000.0;
        let offset = if seg_elapsed > 0.0 {
            seg_elapsed
        } else {
            wall_elapsed
        };
        (bookmark_session_key(&sess.session_id, sess.part_number), offset)
    };

    let clean_label = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let secs = offset_secs as u64;
            format!(
                "Highlight {:02}:{:02}:{:02}",
                secs / 3600,
                (secs % 3600) / 60,
                secs % 60
            )
        });

    let bm = SessionBookmark {
        id: Uuid::new_v4().to_string(),
        session_id,
        recording_id: None,
        channel_id: channel_id.to_string(),
        offset_secs,
        label: clean_label,
        created_at: Utc::now().to_rfc3339(),
    };
    core.db.insert_session_bookmark(&bm)?;
    Ok(bm)
}

pub async fn create_instant_replay_clip(
    core: &Arc<AppCore>,
    app: &tauri::AppHandle,
    channel_id: &str,
    window_secs: u64,
) -> Result<RecordingEntry, String> {
    let clamped_secs = window_secs.clamp(15, 300);
    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg để cắt nóng.".to_string())?;

    let (session_id, session_dir, ch_name, platform, slug, res_label) = {
        let sessions = core.sessions.lock().await;
        let sess = sessions
            .get(channel_id)
            .ok_or_else(|| "Kênh hiện không ghi hình để cắt nóng.".to_string())?;
        let map = core.channels.read_unpoisoned();
        let ch = map
            .get(channel_id)
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;
        (
            sess.session_id.clone(),
            sess.session_dir.clone(),
            ch.display_name.clone(),
            ch.platform,
            ch.streamer_slug.clone(),
            ch.resolved_resolution.clone(),
        )
    };

    let session_dir_clone = session_dir.clone();
    let picked = tokio::task::spawn_blocking(move || {
        let all_segs = collect_closed_ts_segments(&session_dir_clone);
        select_replay_segments(&all_segs, clamped_secs, 4)
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ đọc segment replay: {}", e))?;
    if picked.is_empty() {
        return Err("Chưa có đủ phân đoạn video đã ghi để cắt nóng.".to_string());
    }

    let clips_dir = PathBuf::from(&settings.save_dir).join("Clips");
    tokio::fs::create_dir_all(&clips_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục Clips: {}", e))?;

    let safe_slug: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let stem_base = format!(
        "{}_{}_replay{}s",
        if safe_slug.is_empty() { "clip" } else { &safe_slug },
        stamp,
        clamped_secs
    );
    let mut file_name = format!("{}.mp4", stem_base);
    let mut out_path = clips_dir.join(&file_name);
    if out_path.exists() {
        file_name = format!("{}_{}.mp4", stem_base, &Uuid::new_v4().simple().to_string()[..6]);
        out_path = clips_dir.join(&file_name);
    }
    let mkv_fallback = out_path.with_extension("mkv");
    let mut write_guard = crate::library_sync::ActiveWriteGuard::new(
        Arc::clone(&core.active_write_paths),
        &[&out_path, &mkv_fallback],
    );

    // Stage picked segments via hard-link/copy into an isolated temp dir registered in
    // `finalizing_sessions` so recovery/cleaner cannot touch it mid-remux.
    let replay_sid = format!("replay_{}", Uuid::new_v4());
    core.finalizing_sessions.lock().await.insert(replay_sid.clone());
    let staging_dir = session_dir
        .parent()
        .map(|p| p.join(&replay_sid))
        .unwrap_or_else(|| {
            PathBuf::from(settings.effective_scratch_dir())
                .join(".tmp_sessions")
                .join(&replay_sid)
        });
    let staging_clone = staging_dir.clone();
    let picked_clone = picked.clone();
    let staged_ok = tokio::task::spawn_blocking(move || -> Result<usize, String> {
        std::fs::create_dir_all(&staging_clone)
            .map_err(|e| format!("Không tạo được thư mục tạm replay: {}", e))?;
        let mut count = 0usize;
        for src in picked_clone {
            let Some(fname) = src.file_name() else {
                continue;
            };
            let dst = staging_clone.join(fname);
            if std::fs::hard_link(&src, &dst).is_err() && std::fs::copy(&src, &dst).is_err() {
                continue;
            }
            count += 1;
        }
        Ok(count)
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ chuẩn bị replay: {}", e));

    let staged_ok = match staged_ok {
        Ok(Ok(n)) => n,
        Ok(Err(e)) => {
            core.finalizing_sessions.lock().await.remove(&replay_sid);
            return Err(e);
        }
        Err(e) => {
            core.finalizing_sessions.lock().await.remove(&replay_sid);
            return Err(e);
        }
    };

    if staged_ok == 0 {
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        core.finalizing_sessions.lock().await.remove(&replay_sid);
        return Err("Không thể đọc phân đoạn nào để cắt nóng (Auto-Split có thể vừa xoay vòng).".to_string());
    }

    let finalize_res = tokio::time::timeout(
        std::time::Duration::from_secs(90),
        crate::recorder::finalize_session_to_mp4_with_guard(
            &ffmpeg,
            &staging_dir,
            &out_path,
            Some(&mut write_guard),
        ),
    )
    .await;
    let _ = tokio::fs::remove_dir_all(&staging_dir).await;
    core.finalizing_sessions.lock().await.remove(&replay_sid);

    let items = finalize_res
        .map_err(|_| "Quá thời gian đóng gói clip Instant Replay (90s).".to_string())??;
    if items.is_empty() {
        return Err("Cắt nóng thất bại: không tạo được clip video hợp lệ.".to_string());
    }

    let now_str = Utc::now().to_rfc3339();
    let mut created_entries: Vec<RecordingEntry> = Vec::with_capacity(items.len());
    for (idx, finalized) in items.into_iter().enumerate() {
        let final_path = finalized.path;
        let final_file_name = final_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| file_name.clone());
        let file_size_bytes = finalized.file_size_bytes;
        let duration_secs = finalized.duration_secs.max(1);
        let actual_res = (finalized.height > 0)
            .then(|| format!("{}p", finalized.height))
            .or_else(|| res_label.clone());
        let entry = RecordingEntry {
            id: Uuid::new_v4().to_string(),
            channel_id: channel_id.to_string(),
            channel_name: ch_name.clone(),
            platform,
            streamer_slug: slug.clone(),
            file_path: final_path.to_string_lossy().to_string(),
            file_name: final_file_name,
            part_number: (idx + 1) as u32,
            duration_secs,
            file_size_bytes,
            resolution: actual_res,
            started_at: now_str.clone(),
            ended_at: now_str.clone(),
            is_edited: true,
            is_external: false,
            is_pinned: false,
            stream_title: Some(format!("Instant Replay {}s", clamped_secs)),
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        };
        core.db.insert_recording(&entry)?;
        let app_data_dir = core.app_data_dir.clone();
        let ff = ffmpeg.clone();
        let sem = Arc::clone(&core.thumb_semaphore);
        let locks = Arc::clone(&core.thumb_locks);
        let rid = entry.id.clone();
        let vp = final_path;
        let dur = entry.duration_secs;
        tokio::spawn(async move {
            let _ = crate::preview_server::ensure_recording_thumbnail(
                &app_data_dir,
                &ff,
                &sem,
                &locks,
                &rid,
                &vp,
                dur,
            )
            .await;
        });
        created_entries.push(entry);
    }

    drop(write_guard);
    core.emit_recordings(app);
    for rec in &created_entries {
        crate::cloud_sync::maybe_trigger_post_recording_pipeline(
            Arc::clone(core),
            app.clone(),
            rec.clone(),
        );
    }
    let entry = created_entries.remove(0);
    let final_file_name = entry.file_name.clone();

    crate::activity_log::record(
        crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Info,
            crate::activity_log::LogCategory::Recording,
            "instant_replay",
            format!("Đã cắt nóng clip {}s cho kênh {}: {}", clamped_secs, ch_name, final_file_name),
        )
        .channel(channel_id.to_string(), ch_name, platform.as_str())
        .session(session_id),
    );

    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_replay_segments_picks_trailing_window() {
        let segs: Vec<(u64, PathBuf)> = (0..20)
            .map(|i| (i, PathBuf::from(format!("seg_{:05}.ts", i))))
            .collect();
        let picked = select_replay_segments(&segs, 30, 4);
        // ceil(30/4) + 1 = 8 + 1 = 9 trailing segments (11..=19)
        assert_eq!(picked.len(), 9);
        assert_eq!(picked[0], PathBuf::from("seg_00011.ts"));
        assert_eq!(picked[8], PathBuf::from("seg_00019.ts"));
    }
}
