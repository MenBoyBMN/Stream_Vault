use crate::models::{
    AppSettings, Channel, ChannelGroup, ChannelStatus, EnginePreference, NoteTag, Platform,
    QuickNote, RecordMode, RecordingEntry, ResolutionCap,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::Mutex;

pub struct Database {
    conn: Mutex<Connection>,
}

pub type PendingCloudUploadJobRow = (String, String, String, String, u32);

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Không tạo được thư mục DB: {}", e))?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| format!("Không mở được SQLite: {}", e))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -16000;
             PRAGMA temp_store = MEMORY;",
        )
        .map_err(|e| format!("Lỗi cấu hình SQLite PRAGMA: {}", e))?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("Không mở được SQLite in-memory: {}", e))?;
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS channels (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                platform TEXT NOT NULL,
                streamer_slug TEXT NOT NULL,
                display_name TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                resolution_override TEXT,
                engine_override TEXT,
                record_mode_override TEXT,
                status TEXT NOT NULL,
                status_detail TEXT,
                current_part INTEGER NOT NULL DEFAULT 0,
                last_checked_at TEXT,
                created_at TEXT NOT NULL,
                avatar_images TEXT NOT NULL DEFAULT '[]',
                screenshot_enabled_override INTEGER,
                screenshot_interval_override INTEGER,
                is_starred INTEGER NOT NULL DEFAULT 0,
                last_live_at TEXT
            );

            CREATE TABLE IF NOT EXISTS recordings (
                id TEXT PRIMARY KEY,
                channel_id TEXT NOT NULL,
                channel_name TEXT NOT NULL,
                platform TEXT NOT NULL,
                streamer_slug TEXT NOT NULL,
                file_path TEXT NOT NULL,
                file_name TEXT NOT NULL,
                part_number INTEGER NOT NULL,
                duration_secs INTEGER NOT NULL,
                file_size_bytes INTEGER NOT NULL,
                resolution TEXT,
                started_at TEXT NOT NULL,
                ended_at TEXT NOT NULL,
                is_edited INTEGER NOT NULL DEFAULT 0,
                is_external INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS notes (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                content TEXT NOT NULL,
                tag TEXT NOT NULL DEFAULT 'idea',
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_notes_pinned_updated
                ON notes(pinned DESC, updated_at DESC);

            CREATE TABLE IF NOT EXISTS session_bookmarks (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                recording_id TEXT,
                channel_id TEXT NOT NULL,
                offset_secs REAL NOT NULL,
                label TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_session_bookmarks_session
                ON session_bookmarks(session_id, offset_secs ASC);
            CREATE INDEX IF NOT EXISTS idx_session_bookmarks_recording
                ON session_bookmarks(recording_id, offset_secs ASC);
            CREATE INDEX IF NOT EXISTS idx_session_bookmarks_channel_id
                ON session_bookmarks(channel_id);

            CREATE TABLE IF NOT EXISTS cloud_upload_jobs (
                job_id TEXT PRIMARY KEY,
                recording_id TEXT NOT NULL,
                file_path TEXT NOT NULL,
                destination_label TEXT NOT NULL,
                status TEXT NOT NULL,
                retry_count INTEGER NOT NULL DEFAULT 0,
                error TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cloud_upload_jobs_status
                ON cloud_upload_jobs(status, created_at ASC);
            CREATE INDEX IF NOT EXISTS idx_cloud_upload_jobs_recording_id
                ON cloud_upload_jobs(recording_id);
            CREATE INDEX IF NOT EXISTS idx_recordings_file_path_nocase
                ON recordings(file_path COLLATE NOCASE);
            "#,
        )
        .map_err(|e| format!("Lỗi tạo schema SQLite: {}", e))?;

        // Safe migration for existing databases created before `engine_override` or `record_mode_override` existed
        let cols = {
            let mut stmt = conn
                .prepare("PRAGMA table_info(channels)")
                .map_err(|e| e.to_string())?;
            let list: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            list
        };
        if !cols.iter().any(|c| c == "engine_override") {
            conn.execute("ALTER TABLE channels ADD COLUMN engine_override TEXT", [])
                .map_err(|e| format!("Lỗi nâng cấp schema channels: {}", e))?;
        }
        if !cols.iter().any(|c| c == "record_mode_override") {
            conn.execute("ALTER TABLE channels ADD COLUMN record_mode_override TEXT", [])
                .map_err(|e| format!("Lỗi nâng cấp schema channels (record_mode_override): {}", e))?;
        }
        if !cols.iter().any(|c| c == "avatar_images") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN avatar_images TEXT NOT NULL DEFAULT '[]'",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema channels (avatar_images): {}", e))?;
        }
        if !cols.iter().any(|c| c == "screenshot_enabled_override") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN screenshot_enabled_override INTEGER",
                [],
            )
            .map_err(|e| {
                format!(
                    "Lỗi nâng cấp schema channels (screenshot_enabled_override): {}",
                    e
                )
            })?;
        }
        if !cols.iter().any(|c| c == "screenshot_interval_override") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN screenshot_interval_override INTEGER",
                [],
            )
            .map_err(|e| {
                format!(
                    "Lỗi nâng cấp schema channels (screenshot_interval_override): {}",
                    e
                )
            })?;
        }
        if !cols.iter().any(|c| c == "is_starred") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN is_starred INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema channels (is_starred): {}", e))?;
        }
        if !cols.iter().any(|c| c == "last_live_at") {
            conn.execute("ALTER TABLE channels ADD COLUMN last_live_at TEXT", [])
                .map_err(|e| format!("Lỗi nâng cấp schema channels (last_live_at): {}", e))?;
        }
        if !cols.iter().any(|c| c == "title_include_keywords") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN title_include_keywords TEXT NOT NULL DEFAULT '[]'",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema channels (title_include_keywords): {}", e))?;
        }
        if !cols.iter().any(|c| c == "title_exclude_keywords") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN title_exclude_keywords TEXT NOT NULL DEFAULT '[]'",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema channels (title_exclude_keywords): {}", e))?;
        }
        if !cols.iter().any(|c| c == "auto_split_max_minutes_override") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN auto_split_max_minutes_override INTEGER",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema channels (auto_split_max_minutes_override): {}", e))?;
        }
        if !cols.iter().any(|c| c == "auto_split_max_mb_override") {
            conn.execute(
                "ALTER TABLE channels ADD COLUMN auto_split_max_mb_override INTEGER",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema channels (auto_split_max_mb_override): {}", e))?;
        }

        // Safe migration for `recordings.is_edited`
        let rec_cols = {
            let mut stmt = conn
                .prepare("PRAGMA table_info(recordings)")
                .map_err(|e| e.to_string())?;
            let list: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| e.to_string())?
                .flatten()
                .collect();
            list
        };
        if !rec_cols.iter().any(|c| c == "is_edited") {
            conn.execute(
                "ALTER TABLE recordings ADD COLUMN is_edited INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema recordings (is_edited): {}", e))?;
        }
        if !rec_cols.iter().any(|c| c == "is_external") {
            conn.execute(
                "ALTER TABLE recordings ADD COLUMN is_external INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema recordings (is_external): {}", e))?;
        }
        if !rec_cols.iter().any(|c| c == "is_pinned") {
            conn.execute(
                "ALTER TABLE recordings ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("Lỗi nâng cấp schema recordings (is_pinned): {}", e))?;
        }
        if !rec_cols.iter().any(|c| c == "stream_title") {
            conn.execute("ALTER TABLE recordings ADD COLUMN stream_title TEXT", [])
                .map_err(|e| format!("Lỗi nâng cấp schema recordings (stream_title): {}", e))?;
        }
        if !rec_cols.iter().any(|c| c == "peak_viewers") {
            conn.execute("ALTER TABLE recordings ADD COLUMN peak_viewers INTEGER", [])
                .map_err(|e| format!("Lỗi nâng cấp schema recordings (peak_viewers): {}", e))?;
        }
        if !rec_cols.iter().any(|c| c == "cloud_synced_at") {
            conn.execute("ALTER TABLE recordings ADD COLUMN cloud_synced_at TEXT", [])
                .map_err(|e| format!("Lỗi nâng cấp schema recordings (cloud_synced_at): {}", e))?;
        }
        if !rec_cols.iter().any(|c| c == "cloud_remote_path") {
            conn.execute("ALTER TABLE recordings ADD COLUMN cloud_remote_path TEXT", [])
                .map_err(|e| format!("Lỗi nâng cấp schema recordings (cloud_remote_path): {}", e))?;
        }

        // Deduplicate any legacy duplicate channel URLs (case-insensitive) before enforcing UNIQUE index.
        let _ = conn.execute(
            "DELETE FROM channels
             WHERE rowid NOT IN (
                 SELECT MIN(rowid) FROM channels GROUP BY LOWER(url)
             )",
            [],
        );
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_recordings_started_at ON recordings(started_at DESC);
             CREATE INDEX IF NOT EXISTS idx_recordings_channel_id ON recordings(channel_id);
             CREATE UNIQUE INDEX IF NOT EXISTS idx_channels_url_unique ON channels(url COLLATE NOCASE);
             DROP INDEX IF EXISTS idx_recordings_file_path;",
        )
        .map_err(|e| format!("Lỗi tạo index SQLite: {}", e))?;

        // One-time backfill for existing channels lacking `last_live_at` using latest recording `ended_at`.
        let _ = conn.execute(
            "UPDATE channels
             SET last_live_at = (
                 SELECT MAX(r.ended_at) FROM recordings r
                 WHERE r.channel_id = channels.id AND r.is_external = 0
             )
             WHERE last_live_at IS NULL
               AND EXISTS (
                   SELECT 1 FROM recordings r
                   WHERE r.channel_id = channels.id AND r.is_external = 0
               )",
            [],
        );

        // Migrate legacy SOOP URLs from play.soop.co.kr to play.sooplive.co.kr
        // (play.soop.co.kr fails TLS and misses yt-dlp's [soop:live] extractor).
        let _ = conn.execute(
            "UPDATE channels
             SET url = REPLACE(url, 'https://play.soop.co.kr/', 'https://play.sooplive.co.kr/')
             WHERE platform = 'soop' AND url LIKE 'https://play.soop.co.kr/%'",
            [],
        );

        Ok(())
    }

    pub fn load_settings(&self, default_save_dir: &str) -> Result<AppSettings, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM kv_settings WHERE key = 'app_settings'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        match raw {
            Some(json_str) => {
                let mut parsed: AppSettings = match serde_json::from_str(&json_str) {
                    Ok(p) => p,
                    Err(e) => {
                        crate::logger::warn(&format!(
                            "Corrupted app_settings JSON backed up to app_settings_corrupt_backup: {}",
                            e
                        ));
                        let _ = conn.execute(
                            "INSERT INTO kv_settings (key, value) VALUES ('app_settings_corrupt_backup', ?1)
                             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                            params![json_str],
                        );
                        AppSettings::default_with_save_dir(default_save_dir.to_string())
                    }
                };
                if parsed.save_dir.trim().is_empty() {
                    parsed.save_dir = default_save_dir.to_string();
                }
                parsed.ensure_all_platforms();
                let mut needs_resave = Platform::REMOVED_SLUGS.iter().any(|k| {
                    let needle = format!("\"{}\"", k);
                    let needle_lower = format!("\"{}\"", k.to_ascii_lowercase());
                    json_str.contains(&needle) || json_str.contains(&needle_lower)
                });
                if !parsed.adult_impersonate_migrated {
                    for p in [Platform::BongaCams, Platform::Cam4, Platform::CamSoda] {
                        if let Some(cfg) = parsed.platforms.get_mut(&p) {
                            cfg.impersonate_browser = true;
                        }
                    }
                    parsed.adult_impersonate_migrated = true;
                    needs_resave = true;
                }
                if !parsed.platform_impersonate_v2_migrated {
                    for p in [Platform::Bigo] {
                        if let Some(cfg) = parsed.platforms.get_mut(&p) {
                            cfg.impersonate_browser = true;
                        }
                    }
                    parsed.platform_impersonate_v2_migrated = true;
                    needs_resave = true;
                }
                if needs_resave {
                    if let Ok(updated_json) = serde_json::to_string(&parsed) {
                        let _ = conn.execute(
                            "INSERT INTO kv_settings (key, value) VALUES ('app_settings', ?1)
                             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                            params![updated_json],
                        );
                    }
                }
                Ok(parsed)
            }
            None => Ok(AppSettings::default_with_save_dir(
                default_save_dir.to_string(),
            )),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let json_str = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO kv_settings (key, value) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json_str],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_channel_groups_with_conn(conn: &Connection) -> Result<Vec<ChannelGroup>, String> {
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM kv_settings WHERE key = 'channel_groups'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        match raw {
            Some(json_str) => match serde_json::from_str::<Vec<ChannelGroup>>(&json_str) {
                Ok(groups) => Ok(groups),
                Err(e) => {
                    crate::logger::warn(&format!("Failed to parse channel_groups JSON: {}", e));
                    Ok(Vec::new())
                }
            },
            None => Ok(Vec::new()),
        }
    }

    fn save_channel_groups_with_conn(
        conn: &Connection,
        groups: &[ChannelGroup],
    ) -> Result<(), String> {
        let json_str = serde_json::to_string(groups).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO kv_settings (key, value) VALUES ('channel_groups', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json_str],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn load_channel_groups(&self) -> Result<Vec<ChannelGroup>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        Self::load_channel_groups_with_conn(&conn)
    }

    pub fn save_channel_groups(&self, groups: &[ChannelGroup]) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        Self::save_channel_groups_with_conn(&conn, groups)
    }

    pub fn list_notes(&self) -> Result<Vec<QuickNote>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, content, tag, pinned, created_at, updated_at
                 FROM notes
                 ORDER BY pinned DESC, updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let tag_raw: String = row.get(3)?;
                Ok(QuickNote {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    content: row.get(2)?,
                    tag: NoteTag::from_str_lossy(&tag_raw),
                    pinned: row.get::<_, i64>(4)? != 0,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn get_note(&self, id: &str) -> Result<Option<QuickNote>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, title, content, tag, pinned, created_at, updated_at
             FROM notes
             WHERE id = ?1",
            params![id],
            |row| {
                let tag_raw: String = row.get(3)?;
                Ok(QuickNote {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    content: row.get(2)?,
                    tag: NoteTag::from_str_lossy(&tag_raw),
                    pinned: row.get::<_, i64>(4)? != 0,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn upsert_note(&self, note: &QuickNote) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO notes (id, title, content, tag, pinned, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                 title = excluded.title,
                 content = excluded.content,
                 tag = excluded.tag,
                 pinned = excluded.pinned,
                 updated_at = excluded.updated_at",
            params![
                note.id,
                note.title,
                note.content,
                note.tag.as_str(),
                if note.pinned { 1 } else { 0 },
                note.created_at,
                note.updated_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_note(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM notes WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_channels(&self) -> Result<Vec<Channel>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, url, platform, streamer_slug, display_name, enabled, resolution_override,
                        engine_override, record_mode_override, status, status_detail, current_part, last_checked_at, created_at, avatar_images,
                        screenshot_enabled_override, screenshot_interval_override, is_starred, last_live_at,
                        title_include_keywords, title_exclude_keywords, auto_split_max_minutes_override, auto_split_max_mb_override
                 FROM channels
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                let platform_str: String = row.get(2)?;
                let res_opt: Option<String> = row.get(6)?;
                let eng_opt: Option<String> = row.get(7)?;
                let rec_mode_opt: Option<String> = row.get(8)?;
                let status_str: String = row.get(9)?;
                let enabled_i: i64 = row.get(5)?;
                let avatar_json: String = row.get(14).unwrap_or_else(|_| "[]".to_string());
                let avatar_images: Vec<String> =
                    serde_json::from_str(&avatar_json).unwrap_or_default();
                let screenshot_enabled_override: Option<bool> = row
                    .get::<_, Option<i64>>(15)
                    .unwrap_or(None)
                    .map(|v| v != 0);
                let screenshot_interval_override: Option<u64> = row
                    .get::<_, Option<i64>>(16)
                    .unwrap_or(None)
                    .and_then(|v| if v >= 4 { Some(v as u64) } else { None });
                let is_starred: bool = row.get::<_, i64>(17).unwrap_or(0) != 0;
                let last_live_at: Option<String> = row.get(18).unwrap_or(None);
                let title_inc_json: String = row.get(19).unwrap_or_else(|_| "[]".to_string());
                let title_exc_json: String = row.get(20).unwrap_or_else(|_| "[]".to_string());
                let title_include_keywords: Vec<String> =
                    serde_json::from_str(&title_inc_json).unwrap_or_default();
                let title_exclude_keywords: Vec<String> =
                    serde_json::from_str(&title_exc_json).unwrap_or_default();
                let auto_split_max_minutes_override: Option<u64> = row
                    .get::<_, Option<i64>>(21)
                    .unwrap_or(None)
                    .and_then(|v| if v > 0 { Some(v as u64) } else { None });
                let auto_split_max_mb_override: Option<u64> = row
                    .get::<_, Option<i64>>(22)
                    .unwrap_or(None)
                    .and_then(|v| if v > 0 { Some(v as u64) } else { None });
                let stored_status = ChannelStatus::from_str_lossy(&status_str);
                let startup_status = if enabled_i == 0 {
                    ChannelStatus::Idle
                } else if stored_status == ChannelStatus::PausedByUser {
                    ChannelStatus::PausedByUser
                } else {
                    ChannelStatus::Monitoring
                };

                Ok(Channel {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    platform: Platform::from_str_lossy(&platform_str),
                    streamer_slug: row.get(3)?,
                    display_name: row.get(4)?,
                    enabled: enabled_i != 0,
                    resolution_override: ResolutionCap::from_str_opt(res_opt.as_deref()),
                    engine_override: EnginePreference::from_str_opt(eng_opt.as_deref()),
                    record_mode_override: RecordMode::from_str_opt(rec_mode_opt.as_deref()),
                    status: startup_status,
                    status_detail: if startup_status == ChannelStatus::PausedByUser {
                        Some("Đã tạm ngừng".to_string())
                    } else if startup_status == ChannelStatus::Idle {
                        Some("Đang tắt theo dõi".to_string())
                    } else {
                        None
                    },
                    active_session_id: None,
                    current_part: row.get::<_, u32>(11).unwrap_or(0),
                    recording_started_at: None,
                    live_detected_at: None,
                    recorded_bytes: 0,
                    recorded_duration_secs: 0,
                    resolved_resolution: None,
                    grace_until: None,
                    last_checked_at: row.get(12)?,
                    created_at: row.get(13)?,
                    avatar_images,
                    screenshot_enabled_override,
                    screenshot_interval_override,
                    last_screenshot_at: None,
                    is_starred,
                    last_live_at,
                    finalize_progress: None,
                    live_title: None,
                    live_viewer_count: None,
                    live_category: None,
                    title_include_keywords,
                    title_exclude_keywords,
                    auto_split_max_minutes_override,
                    auto_split_max_mb_override,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn upsert_channel(&self, ch: &Channel) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let avatar_json =
            serde_json::to_string(&ch.avatar_images).unwrap_or_else(|_| "[]".to_string());
        let screenshot_enabled_int: Option<i64> =
            ch.screenshot_enabled_override.map(|b| if b { 1 } else { 0 });
        let screenshot_interval_int: Option<i64> =
            ch.screenshot_interval_override.map(|v| v as i64);
        let title_inc_json =
            serde_json::to_string(&ch.title_include_keywords).unwrap_or_else(|_| "[]".to_string());
        let title_exc_json =
            serde_json::to_string(&ch.title_exclude_keywords).unwrap_or_else(|_| "[]".to_string());
        let split_min_int: Option<i64> = ch.auto_split_max_minutes_override.map(|v| v as i64);
        let split_mb_int: Option<i64> = ch.auto_split_max_mb_override.map(|v| v as i64);
        conn.execute(
            "INSERT INTO channels (id, url, platform, streamer_slug, display_name, enabled, resolution_override,
                                   engine_override, record_mode_override, status, status_detail, current_part, last_checked_at, created_at, avatar_images,
                                   screenshot_enabled_override, screenshot_interval_override, is_starred, last_live_at,
                                   title_include_keywords, title_exclude_keywords, auto_split_max_minutes_override, auto_split_max_mb_override)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)
             ON CONFLICT(id) DO UPDATE SET
                url = excluded.url,
                platform = excluded.platform,
                streamer_slug = excluded.streamer_slug,
                display_name = excluded.display_name,
                enabled = excluded.enabled,
                resolution_override = excluded.resolution_override,
                engine_override = excluded.engine_override,
                record_mode_override = excluded.record_mode_override,
                status = excluded.status,
                status_detail = excluded.status_detail,
                current_part = excluded.current_part,
                last_checked_at = excluded.last_checked_at,
                avatar_images = excluded.avatar_images,
                screenshot_enabled_override = excluded.screenshot_enabled_override,
                screenshot_interval_override = excluded.screenshot_interval_override,
                is_starred = excluded.is_starred,
                last_live_at = excluded.last_live_at,
                title_include_keywords = excluded.title_include_keywords,
                title_exclude_keywords = excluded.title_exclude_keywords,
                auto_split_max_minutes_override = excluded.auto_split_max_minutes_override,
                auto_split_max_mb_override = excluded.auto_split_max_mb_override",
            params![
                ch.id,
                ch.url,
                ch.platform.as_str(),
                ch.streamer_slug,
                ch.display_name,
                if ch.enabled { 1 } else { 0 },
                ch.resolution_override.map(|r| r.as_str().to_string()),
                ch.engine_override.map(|e| e.as_str().to_string()),
                ch.record_mode_override.map(|m| m.as_str().to_string()),
                ch.status.as_str(),
                ch.status_detail,
                ch.current_part,
                ch.last_checked_at,
                ch.created_at,
                avatar_json,
                screenshot_enabled_int,
                screenshot_interval_int,
                if ch.is_starred { 1 } else { 0 },
                ch.last_live_at,
                title_inc_json,
                title_exc_json,
                split_min_int,
                split_mb_int,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Updates an existing channel row WITHOUT inserting it if deleted concurrently
    /// (prevents background state updates from resurrecting deleted channels).
    pub fn update_channel_existing(&self, ch: &Channel) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let avatar_json = serde_json::to_string(&ch.avatar_images).unwrap_or_else(|_| "[]".to_string());
        let screenshot_enabled_int: Option<i64> =
            ch.screenshot_enabled_override.map(|b| if b { 1 } else { 0 });
        let screenshot_interval_int: Option<i64> =
            ch.screenshot_interval_override.map(|v| v as i64);
        let title_inc_json =
            serde_json::to_string(&ch.title_include_keywords).unwrap_or_else(|_| "[]".to_string());
        let title_exc_json =
            serde_json::to_string(&ch.title_exclude_keywords).unwrap_or_else(|_| "[]".to_string());
        let split_min_int: Option<i64> = ch.auto_split_max_minutes_override.map(|v| v as i64);
        let split_mb_int: Option<i64> = ch.auto_split_max_mb_override.map(|v| v as i64);
        conn.execute(
            "UPDATE channels SET
                url = ?2,
                platform = ?3,
                streamer_slug = ?4,
                display_name = ?5,
                enabled = ?6,
                resolution_override = ?7,
                engine_override = ?8,
                record_mode_override = ?9,
                status = ?10,
                status_detail = ?11,
                current_part = ?12,
                last_checked_at = ?13,
                avatar_images = ?14,
                screenshot_enabled_override = ?15,
                screenshot_interval_override = ?16,
                is_starred = ?17,
                last_live_at = ?18,
                title_include_keywords = ?19,
                title_exclude_keywords = ?20,
                auto_split_max_minutes_override = ?21,
                auto_split_max_mb_override = ?22
             WHERE id = ?1",
            params![
                ch.id,
                ch.url,
                ch.platform.as_str(),
                ch.streamer_slug,
                ch.display_name,
                if ch.enabled { 1 } else { 0 },
                ch.resolution_override.map(|r| r.as_str().to_string()),
                ch.engine_override.map(|e| e.as_str().to_string()),
                ch.record_mode_override.map(|m| m.as_str().to_string()),
                ch.status.as_str(),
                ch.status_detail,
                ch.current_part,
                ch.last_checked_at,
                avatar_json,
                screenshot_enabled_int,
                screenshot_interval_int,
                if ch.is_starred { 1 } else { 0 },
                ch.last_live_at,
                title_inc_json,
                title_exc_json,
                split_min_int,
                split_mb_int,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn purge_removed_platform_channels(&self) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let removed_ids: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id FROM channels
                     WHERE LOWER(platform) IN ('instagram', 'douyin', 'twitter', 'douyu', 'huya', 'trovo', 'vkplay', 'soop', 'rumble', 'niconico')",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };
        if removed_ids.is_empty() {
            return Ok(removed_ids);
        }

        conn.execute(
            "DELETE FROM channels
             WHERE LOWER(platform) IN ('instagram', 'douyin', 'twitter', 'douyu', 'huya', 'trovo', 'vkplay', 'soop', 'rumble', 'niconico')",
            [],
        )
        .map_err(|e| e.to_string())?;

        if let Ok(mut groups) = Self::load_channel_groups_with_conn(&conn) {
            let removed_set: std::collections::HashSet<&str> =
                removed_ids.iter().map(String::as_str).collect();
            let mut changed = false;
            for g in &mut groups {
                let before = g.channel_ids.len();
                g.channel_ids.retain(|cid| !removed_set.contains(cid.as_str()));
                if g.channel_ids.len() != before {
                    changed = true;
                }
            }
            if changed {
                let _ = Self::save_channel_groups_with_conn(&conn, &groups);
            }
        }
        Ok(removed_ids)
    }

    pub fn delete_channel(&self, id: &str) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM channels WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        let _ = tx.execute(
            "DELETE FROM session_bookmarks WHERE channel_id = ?1 AND (recording_id IS NULL OR recording_id = '')",
            params![id],
        );
        if let Ok(mut groups) = Self::load_channel_groups_with_conn(&tx) {
            let mut changed = false;
            for g in &mut groups {
                let before = g.channel_ids.len();
                g.channel_ids.retain(|cid| cid != id);
                if g.channel_ids.len() != before {
                    changed = true;
                }
            }
            if changed {
                let _ = Self::save_channel_groups_with_conn(&tx, &groups);
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_channels_batch(&self, channels: &[Channel]) -> Result<(), String> {
        if channels.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "UPDATE channels SET
                        url = ?2, platform = ?3, streamer_slug = ?4, display_name = ?5,
                        enabled = ?6, resolution_override = ?7, engine_override = ?8,
                        record_mode_override = ?9, status = ?10, status_detail = ?11,
                        current_part = ?12, last_checked_at = ?13, created_at = ?14,
                        avatar_images = ?15, screenshot_enabled_override = ?16,
                        screenshot_interval_override = ?17, is_starred = ?18, last_live_at = ?19,
                        title_include_keywords = ?20, title_exclude_keywords = ?21,
                        auto_split_max_minutes_override = ?22, auto_split_max_mb_override = ?23
                     WHERE id = ?1",
                )
                .map_err(|e| e.to_string())?;
            for ch in channels {
                let avatar_json = serde_json::to_string(&ch.avatar_images)
                    .unwrap_or_else(|_| "[]".to_string());
                let include_json = serde_json::to_string(&ch.title_include_keywords)
                    .unwrap_or_else(|_| "[]".to_string());
                let exclude_json = serde_json::to_string(&ch.title_exclude_keywords)
                    .unwrap_or_else(|_| "[]".to_string());
                stmt.execute(params![
                    ch.id,
                    ch.url,
                    ch.platform.as_str(),
                    ch.streamer_slug,
                    ch.display_name,
                    if ch.enabled { 1 } else { 0 },
                    ch.resolution_override.map(|r| serde_json::to_string(&r).unwrap_or_default().trim_matches('"').to_string()),
                    ch.engine_override.map(|e| serde_json::to_string(&e).unwrap_or_default().trim_matches('"').to_string()),
                    ch.record_mode_override.map(|m| serde_json::to_string(&m).unwrap_or_default().trim_matches('"').to_string()),
                    serde_json::to_string(&ch.status).unwrap_or_default().trim_matches('"').to_string(),
                    ch.status_detail,
                    ch.current_part,
                    ch.last_checked_at,
                    ch.created_at,
                    avatar_json,
                    ch.screenshot_enabled_override.map(|b| if b { 1i64 } else { 0i64 }),
                    ch.screenshot_interval_override.map(|v| v as i64),
                    if ch.is_starred { 1i64 } else { 0i64 },
                    ch.last_live_at,
                    include_json,
                    exclude_json,
                    ch.auto_split_max_minutes_override.map(|v| v as i64),
                    ch.auto_split_max_mb_override.map(|v| v as i64),
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_channels_batch(&self, ids: &[String]) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut removed = 0usize;
        for id in ids {
            removed += tx
                .execute("DELETE FROM channels WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            let _ = tx.execute(
                "DELETE FROM session_bookmarks WHERE channel_id = ?1 AND (recording_id IS NULL OR recording_id = '')",
                params![id],
            );
        }
        let id_set: std::collections::HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
        if let Ok(mut groups) = Self::load_channel_groups_with_conn(&tx) {
            let mut changed = false;
            for g in &mut groups {
                let before = g.channel_ids.len();
                g.channel_ids.retain(|cid| !id_set.contains(cid.as_str()));
                if g.channel_ids.len() != before {
                    changed = true;
                }
            }
            if changed {
                let _ = Self::save_channel_groups_with_conn(&tx, &groups);
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(removed)
    }

    pub fn exists_recording_with_path(&self, file_path: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM recordings WHERE file_path = ?1 COLLATE NOCASE LIMIT 1",
                params![file_path],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(found.is_some())
    }

    pub fn checkpoint_wal(&self) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }

    pub fn insert_recording(&self, rec: &RecordingEntry) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO recordings (id, channel_id, channel_name, platform, streamer_slug,
                                     file_path, file_name, part_number, duration_secs,
                                     file_size_bytes, resolution, started_at, ended_at, is_edited, is_external,
                                     is_pinned, stream_title, peak_viewers, cloud_synced_at, cloud_remote_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
             ON CONFLICT(id) DO UPDATE SET
                channel_id = excluded.channel_id,
                channel_name = excluded.channel_name,
                platform = excluded.platform,
                streamer_slug = excluded.streamer_slug,
                file_path = excluded.file_path,
                file_name = excluded.file_name,
                part_number = excluded.part_number,
                duration_secs = excluded.duration_secs,
                file_size_bytes = excluded.file_size_bytes,
                resolution = excluded.resolution,
                started_at = excluded.started_at,
                ended_at = excluded.ended_at,
                is_edited = excluded.is_edited,
                is_external = excluded.is_external,
                is_pinned = excluded.is_pinned,
                stream_title = excluded.stream_title,
                peak_viewers = excluded.peak_viewers,
                cloud_synced_at = COALESCE(excluded.cloud_synced_at, recordings.cloud_synced_at),
                cloud_remote_path = COALESCE(excluded.cloud_remote_path, recordings.cloud_remote_path)",
            params![
                rec.id,
                rec.channel_id,
                rec.channel_name,
                rec.platform.as_str(),
                rec.streamer_slug,
                rec.file_path,
                rec.file_name,
                rec.part_number,
                rec.duration_secs as i64,
                rec.file_size_bytes as i64,
                rec.resolution,
                rec.started_at,
                rec.ended_at,
                if rec.is_edited { 1 } else { 0 },
                if rec.is_external { 1 } else { 0 },
                if rec.is_pinned { 1 } else { 0 },
                rec.stream_title,
                rec.peak_viewers.map(|v| v as i64),
                rec.cloud_synced_at,
                rec.cloud_remote_path,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_recording_file_metadata(
        &self,
        id: &str,
        file_size_bytes: u64,
        duration_secs: Option<u64>,
        resolution: Option<Option<String>>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        match (duration_secs, resolution) {
            (Some(dur), Some(res)) => {
                conn.execute(
                    "UPDATE recordings SET file_size_bytes = ?1, duration_secs = ?2, resolution = ?3 WHERE id = ?4",
                    params![file_size_bytes as i64, dur as i64, res, id],
                )
                .map_err(|e| e.to_string())?;
            }
            (Some(dur), None) => {
                conn.execute(
                    "UPDATE recordings SET file_size_bytes = ?1, duration_secs = ?2 WHERE id = ?3",
                    params![file_size_bytes as i64, dur as i64, id],
                )
                .map_err(|e| e.to_string())?;
            }
            (None, Some(res)) => {
                conn.execute(
                    "UPDATE recordings SET file_size_bytes = ?1, resolution = ?2 WHERE id = ?3",
                    params![file_size_bytes as i64, res, id],
                )
                .map_err(|e| e.to_string())?;
            }
            _ => {
                conn.execute(
                    "UPDATE recordings SET file_size_bytes = ?1 WHERE id = ?2",
                    params![file_size_bytes as i64, id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn list_recordings(&self) -> Result<Vec<RecordingEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, channel_id, channel_name, platform, streamer_slug,
                        file_path, file_name, part_number, duration_secs,
                        file_size_bytes, resolution, started_at, ended_at, is_edited, is_external,
                        is_pinned, stream_title, peak_viewers, cloud_synced_at, cloud_remote_path
                 FROM recordings
                 ORDER BY started_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                let platform_str: String = row.get(3)?;
                let is_edited_i: i64 = row.get(13).unwrap_or(0);
                let is_external_i: i64 = row.get(14).unwrap_or(0);
                let is_pinned_i: i64 = row.get(15).unwrap_or(0);
                let stream_title: Option<String> = row.get(16).unwrap_or(None);
                let peak_viewers: Option<u64> = row
                    .get::<_, Option<i64>>(17)
                    .unwrap_or(None)
                    .and_then(|v| if v >= 0 { Some(v as u64) } else { None });
                let cloud_synced_at: Option<String> = row.get(18).unwrap_or(None);
                let cloud_remote_path: Option<String> = row.get(19).unwrap_or(None);
                Ok(RecordingEntry {
                    id: row.get(0)?,
                    channel_id: row.get(1)?,
                    channel_name: row.get(2)?,
                    platform: Platform::from_str_lossy(&platform_str),
                    streamer_slug: row.get(4)?,
                    file_path: row.get(5)?,
                    file_name: row.get(6)?,
                    part_number: row.get(7)?,
                    duration_secs: row.get::<_, i64>(8).unwrap_or(0).max(0) as u64,
                    file_size_bytes: row.get::<_, i64>(9).unwrap_or(0).max(0) as u64,
                    resolution: row.get(10)?,
                    started_at: row.get(11)?,
                    ended_at: row.get(12)?,
                    is_edited: is_edited_i != 0,
                    is_external: is_external_i != 0,
                    is_pinned: is_pinned_i != 0,
                    stream_title,
                    peak_viewers,
                    cloud_synced_at,
                    cloud_remote_path,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_recording(&self, id: &str) -> Result<Option<RecordingEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, channel_id, channel_name, platform, streamer_slug,
                    file_path, file_name, part_number, duration_secs,
                    file_size_bytes, resolution, started_at, ended_at, is_edited, is_external,
                    is_pinned, stream_title, peak_viewers, cloud_synced_at, cloud_remote_path
             FROM recordings WHERE id = ?1",
            params![id],
            |row| {
                let platform_str: String = row.get(3)?;
                let is_edited_i: i64 = row.get(13).unwrap_or(0);
                let is_external_i: i64 = row.get(14).unwrap_or(0);
                let is_pinned_i: i64 = row.get(15).unwrap_or(0);
                let stream_title: Option<String> = row.get(16).unwrap_or(None);
                let peak_viewers: Option<u64> = row
                    .get::<_, Option<i64>>(17)
                    .unwrap_or(None)
                    .and_then(|v| if v >= 0 { Some(v as u64) } else { None });
                let cloud_synced_at: Option<String> = row.get(18).unwrap_or(None);
                let cloud_remote_path: Option<String> = row.get(19).unwrap_or(None);
                Ok(RecordingEntry {
                    id: row.get(0)?,
                    channel_id: row.get(1)?,
                    channel_name: row.get(2)?,
                    platform: Platform::from_str_lossy(&platform_str),
                    streamer_slug: row.get(4)?,
                    file_path: row.get(5)?,
                    file_name: row.get(6)?,
                    part_number: row.get(7)?,
                    duration_secs: row.get::<_, i64>(8).unwrap_or(0).max(0) as u64,
                    file_size_bytes: row.get::<_, i64>(9).unwrap_or(0).max(0) as u64,
                    resolution: row.get(10)?,
                    started_at: row.get(11)?,
                    ended_at: row.get(12)?,
                    is_edited: is_edited_i != 0,
                    is_external: is_external_i != 0,
                    is_pinned: is_pinned_i != 0,
                    stream_title,
                    peak_viewers,
                    cloud_synced_at,
                    cloud_remote_path,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn set_recording_pinned(&self, id: &str, pinned: bool) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let changed = conn
            .execute(
                "UPDATE recordings SET is_pinned = ?1 WHERE id = ?2",
                params![if pinned { 1 } else { 0 }, id],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            return Err("Không tìm thấy video trong thư viện.".to_string());
        }
        Ok(())
    }

    pub fn mark_recording_cloud_synced(
        &self,
        recording_id: &str,
        synced_at: &str,
        remote_path: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE recordings SET cloud_synced_at = ?1, cloud_remote_path = ?2 WHERE id = ?3",
            params![synced_at, remote_path, recording_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn insert_session_bookmark(
        &self,
        bm: &crate::models::SessionBookmark,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO session_bookmarks (id, session_id, recording_id, channel_id, offset_secs, label, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                bm.id,
                bm.session_id,
                bm.recording_id,
                bm.channel_id,
                bm.offset_secs,
                bm.label,
                bm.created_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_bookmarks_for_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<crate::models::SessionBookmark>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, recording_id, channel_id, offset_secs, label, created_at
                 FROM session_bookmarks
                 WHERE session_id = ?1
                 ORDER BY offset_secs ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![session_id], |row| {
                Ok(crate::models::SessionBookmark {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    recording_id: row.get(2)?,
                    channel_id: row.get(3)?,
                    offset_secs: row.get(4)?,
                    label: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn list_bookmarks_for_recording(
        &self,
        recording_id: &str,
    ) -> Result<Vec<crate::models::SessionBookmark>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, recording_id, channel_id, offset_secs, label, created_at
                 FROM session_bookmarks
                 WHERE recording_id = ?1
                 ORDER BY offset_secs ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![recording_id], |row| {
                Ok(crate::models::SessionBookmark {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    recording_id: row.get(2)?,
                    channel_id: row.get(3)?,
                    offset_secs: row.get(4)?,
                    label: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn link_session_bookmarks_to_recording(
        &self,
        session_id: &str,
        recording_id: &str,
    ) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let updated = conn
            .execute(
                "UPDATE session_bookmarks
                 SET recording_id = ?1
                 WHERE session_id = ?2 AND (recording_id IS NULL OR recording_id = '')",
                params![recording_id, session_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(updated)
    }

    pub fn delete_session_bookmark(&self, bookmark_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM session_bookmarks WHERE id = ?1",
            params![bookmark_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_unlinked_bookmarks_for_session(&self, session_id: &str) -> Result<usize, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let count = conn
            .execute(
                "DELETE FROM session_bookmarks WHERE session_id = ?1 AND (recording_id IS NULL OR recording_id = '')",
                params![session_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(count)
    }

    pub fn delete_recording(&self, id: &str) -> Result<Option<String>, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let file_path: Option<String> = tx
            .query_row(
                "SELECT file_path FROM recordings WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if file_path.is_some() {
            tx.execute("DELETE FROM recordings WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            let _ = tx.execute(
                "DELETE FROM session_bookmarks WHERE recording_id = ?1",
                params![id],
            );
            let _ = tx.execute(
                "DELETE FROM cloud_upload_jobs WHERE recording_id = ?1",
                params![id],
            );
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(file_path)
    }

    pub fn delete_recordings_batch(&self, ids: &[String]) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut deleted = 0usize;
        for id in ids {
            deleted += tx
                .execute("DELETE FROM recordings WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            let _ = tx.execute(
                "DELETE FROM session_bookmarks WHERE recording_id = ?1",
                params![id],
            );
            let _ = tx.execute(
                "DELETE FROM cloud_upload_jobs WHERE recording_id = ?1",
                params![id],
            );
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(deleted)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_cloud_upload_job(
        &self,
        job_id: &str,
        recording_id: &str,
        file_path: &str,
        destination_label: &str,
        status: &str,
        retry_count: u32,
        error: Option<&str>,
        created_at: &str,
    ) -> Result<(), String> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO cloud_upload_jobs
                (job_id, recording_id, file_path, destination_label, status, retry_count, error, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(job_id) DO UPDATE SET
                status = excluded.status,
                retry_count = excluded.retry_count,
                error = excluded.error,
                destination_label = excluded.destination_label,
                updated_at = excluded.updated_at",
            params![
                job_id,
                recording_id,
                file_path,
                destination_label,
                status,
                retry_count as i64,
                error,
                created_at,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_pending_cloud_upload_jobs(
        &self,
    ) -> Result<Vec<PendingCloudUploadJobRow>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT job_id, recording_id, file_path, destination_label, retry_count
                 FROM cloud_upload_jobs
                 WHERE status IN ('queued', 'uploading', 'verifying')
                 ORDER BY created_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?.max(0) as u32,
                ))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_cloud_upload_job(&self, job_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM cloud_upload_jobs WHERE job_id = ?1",
            params![job_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_finished_cloud_upload_jobs(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM cloud_upload_jobs WHERE status NOT IN ('queued', 'uploading', 'verifying')",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_crud_and_legacy_migration() {
        let db = Database::open_in_memory().unwrap();
        let settings = AppSettings::default_with_save_dir("C:\\Videos\\StreamVault".to_string());
        db.save_settings(&settings).unwrap();
        let loaded = db.load_settings("fallback").unwrap();
        assert_eq!(loaded.save_dir, "C:\\Videos\\StreamVault");
        assert!(loaded.platforms.contains_key(&Platform::Kick));
        assert!(loaded.platforms.contains_key(&Platform::TikTok));

        let ch = Channel {
            id: "ch1".into(),
            url: "https://kick.com/test".into(),
            platform: Platform::Kick,
            streamer_slug: "test".into(),
            display_name: "Test".into(),
            enabled: true,
            resolution_override: Some(ResolutionCap::P720),
            engine_override: Some(EnginePreference::Streamlink),
            record_mode_override: Some(RecordMode::Auto),
            status: ChannelStatus::Monitoring,
            status_detail: None,
            active_session_id: None,
            current_part: 1,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: "2026-12-09T00:00:00Z".into(),
            avatar_images: vec!["a.jpg".into()],
            screenshot_enabled_override: Some(false),
            screenshot_interval_override: Some(30),
            last_screenshot_at: None,
            is_starred: true,
            last_live_at: Some("2026-12-10T12:00:00Z".into()),
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: vec!["ranked".into()],
            title_exclude_keywords: vec!["rerun".into()],
            auto_split_max_minutes_override: Some(60),
            auto_split_max_mb_override: Some(2048),
        };
        db.upsert_channel(&ch).unwrap();
        let list = db.list_channels().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].engine_override, Some(EnginePreference::Streamlink));
        assert_eq!(list[0].record_mode_override, Some(RecordMode::Auto));
        assert_eq!(list[0].avatar_images, vec!["a.jpg".to_string()]);
        assert_eq!(list[0].screenshot_enabled_override, Some(false));
        assert_eq!(list[0].screenshot_interval_override, Some(30));
        assert!(list[0].is_starred);
        assert_eq!(
            list[0].last_live_at.as_deref(),
            Some("2026-12-10T12:00:00Z")
        );
    }

    #[test]
    fn migrates_legacy_channels_table_without_engine_or_record_mode() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE channels (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                platform TEXT NOT NULL,
                streamer_slug TEXT NOT NULL,
                display_name TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                resolution_override TEXT,
                status TEXT NOT NULL,
                status_detail TEXT,
                current_part INTEGER NOT NULL DEFAULT 0,
                last_checked_at TEXT,
                created_at TEXT NOT NULL
            );
            INSERT INTO channels VALUES (
                'old1','https://chaturbate.com/a/','chaturbate','a','a',1,NULL,'monitoring',NULL,0,NULL,'2026-01-01T00:00:00Z'
            );
            "#,
        )
        .unwrap();
        let db = Database {
            conn: Mutex::new(conn),
        };
        db.init_schema().unwrap();
        let channels = db.list_channels().unwrap();
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].engine_override, None);
        assert_eq!(channels[0].record_mode_override, None);
        assert_eq!(channels[0].screenshot_enabled_override, None);
        assert_eq!(channels[0].screenshot_interval_override, None);
    }

    #[test]
    fn loads_legacy_settings_json_with_approval_defaults() {
        let db = Database::open_in_memory().unwrap();
        let legacy_json = r#"{
            "saveDir": "D:\\Videos\\Legacy",
            "defaultResolution": "720p",
            "pollIntervalSecs": 45,
            "gracePeriodSecs": 240,
            "maxConcurrentRecordings": 5,
            "minFreeDiskGb": 5,
            "minimizeToTray": true,
            "discreetMode": true,
            "autoStart": false,
            "globalMonitoringPaused": false,
            "ffmpegPathOverride": null,
            "ytdlpPathOverride": null,
            "streamlinkPathOverride": null,
            "platforms": {}
        }"#;
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO kv_settings (key, value) VALUES ('app_settings', ?1)",
                params![legacy_json],
            )
            .unwrap();
        }
        let loaded = db.load_settings("fallback").unwrap();
        assert_eq!(loaded.save_dir, "D:\\Videos\\Legacy");
        assert_eq!(loaded.max_folder_size_gb, 0);
        assert_eq!(loaded.default_record_mode, RecordMode::AskApproval);
        assert!(!loaded.alert_mask_details);
        assert!(!loaded.alert_sound_enabled);
        assert!(loaded.live_screenshot_enabled);
        assert_eq!(loaded.live_screenshot_interval_secs, 15);
        assert!(!loaded.ghost_mode);
    }

    #[test]
    fn migrates_legacy_recordings_table_with_is_edited_and_round_trips() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE recordings (
                id TEXT PRIMARY KEY,
                channel_id TEXT NOT NULL,
                channel_name TEXT NOT NULL,
                platform TEXT NOT NULL,
                streamer_slug TEXT NOT NULL,
                file_path TEXT NOT NULL,
                file_name TEXT NOT NULL,
                part_number INTEGER NOT NULL,
                duration_secs INTEGER NOT NULL,
                file_size_bytes INTEGER NOT NULL,
                resolution TEXT,
                started_at TEXT NOT NULL,
                ended_at TEXT NOT NULL
            );
            INSERT INTO recordings VALUES (
                'rec1', 'ch1', 'Alpha', 'youtube', 'alpha', 'C:\\v\\a.mp4', 'a.mp4',
                1, 120, 102400, '1080p', '2026-01-01T00:00:00Z', '2026-01-01T00:02:00Z'
            );
            "#,
        )
        .unwrap();

        let db = Database {
            conn: Mutex::new(conn),
        };
        db.init_schema().unwrap();

        let list = db.list_recordings().unwrap();
        assert_eq!(list.len(), 1);
        assert!(!list[0].is_edited);

        let edited = RecordingEntry {
            id: "rec2".into(),
            channel_id: "ch1".into(),
            channel_name: "Alpha".into(),
            platform: Platform::YouTube,
            streamer_slug: "alpha".into(),
            file_path: "C:\\v\\Edited\\a_edit.mp4".into(),
            file_name: "a_edit.mp4".into(),
            part_number: 1,
            duration_secs: 60,
            file_size_bytes: 51200,
            resolution: Some("1080p".into()),
            started_at: "2026-01-02T00:00:00Z".into(),
            ended_at: "2026-01-02T00:01:00Z".into(),
            is_edited: true,
            is_external: false,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        };
        db.insert_recording(&edited).unwrap();
        let fetched = db.get_recording("rec2").unwrap().unwrap();
        assert!(fetched.is_edited);
        assert!(!fetched.is_external);
    }

    #[test]
    fn file_db_enables_wal_creates_indexes_and_backs_up_corrupt_settings() {
        let dir = std::env::temp_dir().join(format!("sv_db_test_{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("test.db");
        let db = Database::open(&db_path).unwrap();

        {
            let conn = db.conn.lock().unwrap();
            let mode: String = conn
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
            assert_eq!(mode.to_ascii_lowercase(), "wal");

            let idx_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name IN (
                        'idx_recordings_started_at',
                        'idx_recordings_channel_id',
                        'idx_session_bookmarks_channel_id',
                        'idx_channels_url_unique'
                    )",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(idx_count, 4);

            let redundant_idx_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_recordings_file_path'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(redundant_idx_count, 0);

            conn.execute(
                "INSERT INTO kv_settings (key, value) VALUES ('app_settings', '{corrupt json')",
                [],
            )
            .unwrap();
        }

        let loaded = db.load_settings("D:\\Fallback").unwrap();
        assert_eq!(loaded.save_dir, "D:\\Fallback");

        {
            let conn = db.conn.lock().unwrap();
            let backup: String = conn
                .query_row(
                    "SELECT value FROM kv_settings WHERE key = 'app_settings_corrupt_backup'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(backup, "{corrupt json");
        }

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn channel_groups_round_trip_and_prune_on_delete() {
        let db = Database::open_in_memory().unwrap();
        assert!(db.load_channel_groups().unwrap().is_empty());

        let groups = vec![
            ChannelGroup {
                id: "g1".into(),
                name: "Ưu tiên".into(),
                collapsed: false,
                channel_ids: vec!["ch-a".into(), "ch-b".into()],
            },
            ChannelGroup {
                id: "g2".into(),
                name: "Khuya".into(),
                collapsed: true,
                channel_ids: vec![],
            },
        ];
        db.save_channel_groups(&groups).unwrap();
        let loaded = db.load_channel_groups().unwrap();
        assert_eq!(loaded, groups);

        db.delete_channel("ch-a").unwrap();
        let after_delete = db.load_channel_groups().unwrap();
        assert_eq!(after_delete[0].channel_ids, vec!["ch-b".to_string()]);
        assert!(after_delete[1].collapsed);
    }

    #[test]
    fn notes_crud_and_ordering() {
        let db = Database::open_in_memory().unwrap();
        assert!(db.list_notes().unwrap().is_empty());

        let n1 = QuickNote {
            id: "n1".into(),
            title: "Ý tưởng đầu".into(),
            content: "- [ ] Thêm lọc log".into(),
            tag: NoteTag::Idea,
            pinned: false,
            created_at: "2026-12-18T10:00:00Z".into(),
            updated_at: "2026-12-18T10:00:00Z".into(),
        };
        let n2 = QuickNote {
            id: "n2".into(),
            title: "Bug cần sửa".into(),
            content: "Fix remux MP4".into(),
            tag: NoteTag::Bugfix,
            pinned: true,
            created_at: "2026-12-18T09:00:00Z".into(),
            updated_at: "2026-12-18T09:30:00Z".into(),
        };
        db.upsert_note(&n1).unwrap();
        db.upsert_note(&n2).unwrap();

        let listed = db.list_notes().unwrap();
        assert_eq!(listed.len(), 2);
        // Pinned note comes first even with older updated_at
        assert_eq!(listed[0].id, "n2");
        assert_eq!(listed[1].id, "n1");

        let mut updated_n1 = n1.clone();
        updated_n1.pinned = true;
        updated_n1.updated_at = "2026-12-18T11:00:00Z".into();
        db.upsert_note(&updated_n1).unwrap();
        let listed2 = db.list_notes().unwrap();
        assert_eq!(listed2[0].id, "n1");

        db.delete_note("n2").unwrap();
        assert_eq!(db.list_notes().unwrap().len(), 1);
    }

    #[test]
    fn purge_removed_platform_channels_prunes_groups_and_preserves_recordings() {
        let db = Database::open_in_memory().unwrap();
        let make_ch = |id: &str, plat: &str| Channel {
            id: id.into(),
            url: format!("https://example.com/{}", id),
            platform: Platform::YouTube,
            streamer_slug: id.into(),
            display_name: plat.into(),
            enabled: true,
            resolution_override: None,
            engine_override: None,
            record_mode_override: None,
            status: ChannelStatus::Monitoring,
            status_detail: None,
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: "2026-12-27T00:00:00Z".into(),
            avatar_images: vec![],
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: Vec::new(),
            title_exclude_keywords: Vec::new(),
            auto_split_max_minutes_override: None,
            auto_split_max_mb_override: None,
        };
        db.upsert_channel(&make_ch("keep-yt", "youtube")).unwrap();
        db.upsert_channel(&make_ch("drop-du", "douyu")).unwrap();
        // Force legacy platform string into DB directly
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE channels SET platform = 'douyu' WHERE id = 'drop-du'",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO recordings (id, channel_id, channel_name, platform, streamer_slug, file_path, file_name, part_number, duration_secs, file_size_bytes, resolution, started_at, ended_at, is_edited, is_external)
                 VALUES ('rec-1', 'drop-du', 'Legacy Douyu', 'douyu', '12829986', 'D:\\rec.mp4', 'rec.mp4', 1, 60, 1024, '720p', '2026-12-27T00:00:00Z', '2026-12-27T00:01:00Z', 0, 0)",
                [],
            )
            .unwrap();
        }
        db.save_channel_groups(&[ChannelGroup {
            id: "g1".into(),
            name: "Test".into(),
            collapsed: false,
            channel_ids: vec!["keep-yt".into(), "drop-du".into()],
        }])
        .unwrap();

        let removed = db.purge_removed_platform_channels().unwrap();
        assert_eq!(removed, vec!["drop-du".to_string()]);
        let remaining = db.list_channels().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "keep-yt");
        let groups = db.load_channel_groups().unwrap();
        assert_eq!(groups[0].channel_ids, vec!["keep-yt".to_string()]);
        let recs = db.list_recordings().unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].platform, Platform::Generic);
    }

    #[test]
    fn load_settings_migrates_rumble_and_bigo_impersonate_to_true() {
        let db = Database::open_in_memory().unwrap();
        let legacy_json = r#"{
            "saveDir": "D:\\Videos",
            "defaultResolution": "1080p",
            "pollIntervalSecs": 45,
            "gracePeriodSecs": 240,
            "maxConcurrentRecordings": 5,
            "minFreeDiskGb": 5,
            "minimizeToTray": true,
            "discreetMode": true,
            "autoStart": false,
            "globalMonitoringPaused": false,
            "ffmpegPathOverride": null,
            "ytdlpPathOverride": null,
            "adultImpersonateMigrated": true,
            "platforms": {
                "rumble": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false },
                "bigo": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false },
                "douyu": { "cookiesPath": null, "cookiesFromBrowser": null, "proxyUrl": null, "impersonateBrowser": false }
            }
        }"#;
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO kv_settings (key, value) VALUES ('app_settings', ?1)",
                params![legacy_json],
            )
            .unwrap();
        }

        let loaded = db.load_settings("D:\\Fallback").unwrap();
        assert!(loaded.platform_impersonate_v2_migrated);
        assert!(loaded.platforms[&Platform::Bigo].impersonate_browser);
        let saved_json: String = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT value FROM kv_settings WHERE key = 'app_settings'", [], |r| r.get(0))
            .unwrap();
        assert!(!saved_json.contains("\"rumble\""));
    }

    #[test]
    fn bookmarks_crud_link_and_cloud_sync_marker() {
        let db = Database::open_in_memory().unwrap();
        let bm = crate::models::SessionBookmark {
            id: "bm-1".into(),
            session_id: "sess-1".into(),
            recording_id: None,
            channel_id: "ch-1".into(),
            offset_secs: 42.5,
            label: "Great moment".into(),
            created_at: "2026-12-28T00:00:00Z".into(),
        };
        db.insert_session_bookmark(&bm).unwrap();
        assert_eq!(db.list_bookmarks_for_session("sess-1").unwrap().len(), 1);
        assert_eq!(db.list_bookmarks_for_recording("rec-1").unwrap().len(), 0);

        let linked = db.link_session_bookmarks_to_recording("sess-1", "rec-1").unwrap();
        assert_eq!(linked, 1);
        let for_rec = db.list_bookmarks_for_recording("rec-1").unwrap();
        assert_eq!(for_rec.len(), 1);
        assert_eq!(for_rec[0].label, "Great moment");

        db.delete_session_bookmark("bm-1").unwrap();
        assert!(db.list_bookmarks_for_recording("rec-1").unwrap().is_empty());

        let rec = RecordingEntry {
            id: "rec-cloud-1".into(),
            channel_id: "ch-1".into(),
            channel_name: "Alpha".into(),
            platform: Platform::Twitch,
            streamer_slug: "alpha".into(),
            file_path: "D:\\Videos\\a.mp4".into(),
            file_name: "a.mp4".into(),
            part_number: 1,
            duration_secs: 30,
            file_size_bytes: 1024,
            resolution: Some("1080p".into()),
            started_at: "2026-12-28T00:00:00Z".into(),
            ended_at: "2026-12-28T00:00:30Z".into(),
            is_edited: true,
            is_external: false,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        };
        db.insert_recording(&rec).unwrap();
        db.mark_recording_cloud_synced(
            "rec-cloud-1",
            "2026-12-28T01:00:00Z",
            "gdrive:StreamVault/twitch/Alpha/a.mp4",
        )
        .unwrap();
        let fetched = db.get_recording("rec-cloud-1").unwrap().unwrap();
        assert_eq!(fetched.cloud_synced_at.as_deref(), Some("2026-12-28T01:00:00Z"));
        assert_eq!(
            fetched.cloud_remote_path.as_deref(),
            Some("gdrive:StreamVault/twitch/Alpha/a.mp4")
        );
    }

    #[test]
    fn cloud_upload_jobs_persistence_and_exists_recording_path() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_cloud_upload_job(
            "job-1",
            "rec-1",
            "D:\\Videos\\a.mp4",
            "gdrive:StreamVault/a.mp4",
            "uploading",
            0,
            None,
            "2026-12-29T00:00:00Z",
        )
        .unwrap();
        db.upsert_cloud_upload_job(
            "job-2",
            "rec-2",
            "D:\\Videos\\b.mp4",
            "gdrive:StreamVault/b.mp4",
            "done",
            0,
            None,
            "2026-12-29T00:01:00Z",
        )
        .unwrap();
        let pending = db.list_pending_cloud_upload_jobs().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].0, "job-1");

        db.clear_finished_cloud_upload_jobs().unwrap();
        assert_eq!(db.list_pending_cloud_upload_jobs().unwrap().len(), 1);

        let rec = RecordingEntry {
            id: "rec-path-1".into(),
            channel_id: "ch-1".into(),
            channel_name: "Alpha".into(),
            platform: Platform::Twitch,
            streamer_slug: "alpha".into(),
            file_path: "D:\\Videos\\CaseTest.mp4".into(),
            file_name: "CaseTest.mp4".into(),
            part_number: 1,
            duration_secs: 10,
            file_size_bytes: 512,
            resolution: Some("1080p".into()),
            started_at: "2026-12-29T00:00:00Z".into(),
            ended_at: "2026-12-29T00:00:10Z".into(),
            is_edited: false,
            is_external: false,
            is_pinned: false,
            stream_title: None,
            peak_viewers: None,
            cloud_synced_at: None,
            cloud_remote_path: None,
        };
        db.insert_recording(&rec).unwrap();
        assert!(db.exists_recording_with_path("d:\\videos\\casetest.mp4").unwrap());
        assert!(!db.exists_recording_with_path("d:\\videos\\missing.mp4").unwrap());
        db.checkpoint_wal();
    }
}
