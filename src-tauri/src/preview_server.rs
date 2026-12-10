use crate::db::Database;
use crate::models::AppSettings;
use axum::body::Body;
use axum::extract::{Path as AxumPath, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tower::ServiceExt;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeFile;

#[derive(Clone)]
pub struct PreviewServerState {
    pub settings: Arc<RwLock<AppSettings>>,
    pub db: Arc<Database>,
    pub editor_media: Arc<RwLock<HashMap<String, PathBuf>>>,
}

fn is_valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_valid_hls_filename(name: &str) -> bool {
    if name == "index.m3u8" {
        return true;
    }
    let re = Regex::new(r"^seg_\d{1,8}\.ts$").expect("valid regex");
    re.is_match(name)
}

async fn serve_live_hls(
    State(state): State<PreviewServerState>,
    AxumPath((session_id, filename)): AxumPath<(String, String)>,
) -> Response {
    if !is_valid_session_id(&session_id) || !is_valid_hls_filename(&filename) {
        return (StatusCode::BAD_REQUEST, "Invalid segment path").into_response();
    }

    let save_dir = {
        let s = state.settings.read().expect("settings lock");
        s.save_dir.clone()
    };

    let file_path = PathBuf::from(save_dir)
        .join(".tmp_sessions")
        .join(&session_id)
        .join(&filename);

    let bytes = match tokio::fs::read(&file_path).await {
        Ok(b) => b,
        Err(_) => return (StatusCode::NOT_FOUND, "Not found").into_response(),
    };

    let (content_type, cache_control) = if filename == "index.m3u8" {
        (
            "application/vnd.apple.mpegurl",
            "no-store, no-cache, must-revalidate",
        )
    } else {
        ("video/mp2t", "public, max-age=3600")
    };

    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    resp
}

async fn serve_recording(
    State(state): State<PreviewServerState>,
    AxumPath(recording_id): AxumPath<String>,
    req: Request,
) -> Response {
    let rec = match state.db.get_recording(&recording_id) {
        Ok(Some(r)) => r,
        _ => return (StatusCode::NOT_FOUND, "Recording not found").into_response(),
    };

    let path = PathBuf::from(&rec.file_path);
    if !path.is_file() {
        return (StatusCode::NOT_FOUND, "Recording file missing on disk").into_response();
    }

    match ServeFile::new(path).oneshot(req).await {
        Ok(res) => res.into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to serve file").into_response(),
    }
}

async fn serve_editor_media(
    State(state): State<PreviewServerState>,
    AxumPath(token): AxumPath<String>,
    req: Request,
) -> Response {
    if !is_valid_session_id(&token) {
        return (StatusCode::BAD_REQUEST, "Invalid media token").into_response();
    }

    let path_opt = {
        let map = state.editor_media.read().expect("editor_media lock");
        map.get(&token).cloned()
    };

    let Some(path) = path_opt else {
        return (StatusCode::NOT_FOUND, "Media token not found").into_response();
    };
    if !path.is_file() {
        return (StatusCode::NOT_FOUND, "Media file missing on disk").into_response();
    }

    match ServeFile::new(path).oneshot(req).await {
        Ok(res) => res.into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to serve media").into_response(),
    }
}

pub fn build_router(state: PreviewServerState) -> Router {
    Router::new()
        .route("/live/{session_id}/{filename}", get(serve_live_hls))
        .route("/recordings/{recording_id}", get(serve_recording))
        .route("/editor-media/{token}", get(serve_editor_media))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

pub async fn start_preview_server(state: PreviewServerState) -> Result<u16, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Không mở được cổng preview HTTP cục bộ: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

    let app = build_router(state);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("Preview HTTP server error: {}", e);
        }
    });

    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::{
        finalize_session_to_mp4, start_or_resume_ffmpeg, graceful_stop_ffmpeg,
    };
    use crate::resolver::ResolvedStream;
    use crate::tools::apply_no_window_tokio;
    use std::collections::HashMap;

    #[test]
    fn validates_hls_paths_strictly() {
        assert!(is_valid_session_id("abc-123-DEF"));
        assert!(!is_valid_session_id("../etc"));
        assert!(!is_valid_session_id("a/b"));

        assert!(is_valid_hls_filename("index.m3u8"));
        assert!(is_valid_hls_filename("seg_00001.ts"));
        assert!(!is_valid_hls_filename("../index.m3u8"));
        assert!(!is_valid_hls_filename("secret.txt"));
    }

    #[tokio::test]
    async fn e2e_ffmpeg_local_hls_append_preview_and_remux_mp4() {
        // Locate ffmpeg on system PATH
        let ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
            .expect("ffmpeg.exe must be available on PATH for e2e test");

        let temp_root = std::env::temp_dir().join(format!("sv_e2e_{}", uuid::Uuid::new_v4()));
        let session_id = "test-session-01".to_string();
        let session_dir = temp_root.join(".tmp_sessions").join(&session_id);
        tokio::fs::create_dir_all(&session_dir).await.unwrap();

        // 1. Generate synthetic 3s MPEG-TS source file (H.264 + AAC) via ffmpeg
        let src_ts_1 = temp_root.join("src1.ts");
        let mut gen1 = tokio::process::Command::new(&ffmpeg);
        gen1.args([
            "-y",
            "-f", "lavfi", "-i", "testsrc=size=320x240:rate=30:duration=3",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=3",
            "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
            src_ts_1.to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut gen1);
        assert!(gen1.output().await.unwrap().status.success());

        // 2. Write initial local HLS batch via recorder::start_or_resume_ffmpeg
        let stream1 = ResolvedStream {
            stream_url: src_ts_1.to_string_lossy().to_string(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("240p".into()),
            height: Some(240),
        };
        let (mut child1, stdin1) = start_or_resume_ffmpeg(&ffmpeg, &session_dir, &stream1, None)
            .await
            .unwrap();
        let status1 = child1.wait().await.unwrap();
        drop(stdin1);
        assert!(status1.success());

        let count_after_1 = crate::recorder::count_existing_segments(&session_dir);
        assert!(count_after_1 >= 1, "Expected >=1 segments after first pass");

        // 3. Append a second batch (simulating GraceWait reconnect with discontinuity)
        let (mut child2, stdin2) = start_or_resume_ffmpeg(&ffmpeg, &session_dir, &stream1, None)
            .await
            .unwrap();
        let status2 = child2.wait().await.unwrap();
        drop(stdin2);
        assert!(status2.success());

        let count_after_2 = crate::recorder::count_existing_segments(&session_dir);
        assert!(
            count_after_2 > count_after_1,
            "Expected appended segments ({} > {})",
            count_after_2,
            count_after_1
        );

        let m3u8_text = tokio::fs::read_to_string(session_dir.join("index.m3u8"))
            .await
            .unwrap();
        assert!(m3u8_text.contains("#EXT-X-DISCONTINUITY"));
        assert!(!m3u8_text.contains("#EXT-X-ENDLIST"));

        // 4. Test graceful_stop_ffmpeg on a long-running synthetic ffmpeg process
        let (long_child, long_stdin) = start_or_resume_ffmpeg(
            &ffmpeg,
            &temp_root.join(".tmp_sessions").join("stop-test"),
            &stream1,
            None,
        )
        .await
        .unwrap();
        graceful_stop_ffmpeg(long_child, long_stdin).await;

        // 5. Spin up real preview_server and fetch index.m3u8 + first .ts over HTTP
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = Arc::new(RwLock::new(AppSettings::default_with_save_dir(
            temp_root.to_string_lossy().to_string(),
        )));
        let port = start_preview_server(PreviewServerState {
            settings,
            db,
            editor_media: Arc::new(RwLock::new(HashMap::new())),
        })
        .await
        .unwrap();

        let client = reqwest::Client::new();
        let playlist_resp = client
            .get(format!("http://127.0.0.1:{}/live/{}/index.m3u8", port, session_id))
            .send()
            .await
            .unwrap();
        assert_eq!(playlist_resp.status(), 200);
        assert_eq!(
            playlist_resp
                .headers()
                .get("cache-control")
                .unwrap()
                .to_str()
                .unwrap(),
            "no-store, no-cache, must-revalidate"
        );

        let seg_resp = client
            .get(format!("http://127.0.0.1:{}/live/{}/seg_00000.ts", port, session_id))
            .send()
            .await
            .unwrap();
        assert_eq!(seg_resp.status(), 200);
        assert!(seg_resp.bytes().await.unwrap().len() > 100);

        // 6. Finalize to MP4 and verify output file exists & is valid
        let out_mp4 = temp_root.join("final_output.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &session_dir, &out_mp4)
            .await
            .unwrap()
            .expect("Expected finalized MP4 path");
        assert!(finalized.is_file());
        let meta = std::fs::metadata(&finalized).unwrap();
        assert!(meta.len() > 1000);
        assert!(!session_dir.exists(), "Temp session dir should be cleaned up");

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
