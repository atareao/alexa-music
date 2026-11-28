use std::sync::{Arc, Mutex};

use alexa_navidrome_bridge::config::{Config, MusicProviderKind};
use alexa_navidrome_bridge::{app_context, build_router, try_app_context};
use axum::body::{to_bytes, Body};
use axum::http::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE};
use axum::http::{Request, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tower::ServiceExt;

#[derive(Clone, Copy)]
enum MockReply {
    Audio,
    Missing,
    ServerError,
}

#[derive(Debug, Clone)]
struct RecordedRequest {
    target: String,
    token: Option<String>,
    range: Option<String>,
}

struct MockAudioServer {
    base: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    task: JoinHandle<()>,
}

fn header(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}

impl MockAudioServer {
    async fn start(reply: MockReply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buffer = [0u8; 4096];
                    loop {
                        let read = socket.read(&mut buffer).await.expect("read request");
                        if read == 0 {
                            break;
                        }
                        data.extend_from_slice(&buffer[..read]);
                        if String::from_utf8_lossy(&data).contains("\r\n\r\n") {
                            break;
                        }
                    }

                    let text = String::from_utf8_lossy(&data);
                    let target = text
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or_default()
                        .to_owned();
                    let token = header(&text, "x-emby-token");
                    let range = header(&text, "range");
                    log.lock().expect("request log").push(RecordedRequest {
                        target: target.clone(),
                        token: token.clone(),
                        range: range.clone(),
                    });

                    let (status, content_type, body) =
                        if target.starts_with("/Users/AuthenticateByName") {
                            (
                                200u16,
                                "application/json",
                                r#"{"AccessToken":"TOKEN-1","User":{"Id":"user-1"}}"#.to_owned(),
                            )
                        } else if matches!(reply, MockReply::ServerError) {
                            (500, "application/json", "{}".to_owned())
                        } else if matches!(reply, MockReply::Missing) {
                            (404, "application/json", "{}".to_owned())
                        } else if range.is_some() {
                            (206, "audio/mpeg", "AUDI".to_owned())
                        } else {
                            (200, "audio/mpeg", "AUDIO".to_owned())
                        };
                    let reason = match status {
                        200 => "OK",
                        206 => "Partial Content",
                        404 => "Not Found",
                        _ => "Internal Server Error",
                    };
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes 0-4/5\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        Self {
            base: format!("http://{addr}"),
            requests,
            task,
        }
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("request log").clone()
    }
}

impl Drop for MockAudioServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn navidrome_config() -> Config {
    Config {
        music_provider: MusicProviderKind::Navidrome,
        navidrome_url: "https://n.example".into(),
        navidrome_user: "user".into(),
        navidrome_password: "pw".into(),
        jellyfin_url: None,
        jellyfin_user: None,
        jellyfin_password: None,
        public_base_url: None,
        alexa_skill_id: None,
        port: 3000,
        skip_signature_verification: false,
    }
}

fn jellyfin_config(base: &str) -> Config {
    Config {
        music_provider: MusicProviderKind::Jellyfin,
        jellyfin_url: Some(base.into()),
        jellyfin_user: Some("user".into()),
        jellyfin_password: Some("secret".into()),
        public_base_url: Some("https://alexa.example".into()),
        ..navidrome_config()
    }
}

#[tokio::test]
async fn jellyfin_stream_proxies_audio_with_authentication() {
    let server = MockAudioServer::start(MockReply::Audio).await;
    let app = build_router(app_context(jellyfin_config(&server.base)), false);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/stream/s1")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get(CONTENT_TYPE).unwrap(), "audio/mpeg");
    let body = to_bytes(response.into_body(), 1024).await.expect("body");
    assert_eq!(&body[..], b"AUDIO");

    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Audio/s1/stream"))
        .expect("stream request");
    assert_eq!(request.token.as_deref(), Some("TOKEN-1"));
    assert!(!request.target.contains("api_key"));
    assert!(!request.target.contains("token"));
    assert!(!request.target.contains("static=true"));
    assert!(request.target.contains("container=mp3"));
    assert!(request.target.contains("audioCodec=mp3"));
    assert!(request.target.contains("audioBitRate=128000"));
    assert!(request.target.contains("audioChannels=2"));
}

#[tokio::test]
async fn upstream_not_found_becomes_404() {
    let server = MockAudioServer::start(MockReply::Missing).await;
    let app = build_router(app_context(jellyfin_config(&server.base)), false);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/stream/s1")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn upstream_server_error_becomes_502() {
    let server = MockAudioServer::start(MockReply::ServerError).await;
    let app = build_router(app_context(jellyfin_config(&server.base)), false);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/stream/s1")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn navidrome_stream_route_is_not_configured() {
    let app = build_router(app_context(navidrome_config()), false);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/stream/s1")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[test]
fn app_context_exposes_a_provider_for_both_kinds() {
    let jellyfin = app_context(jellyfin_config("http://jf.internal"));
    assert!(jellyfin
        .provider
        .stream_url("s1")
        .starts_with("https://alexa.example/stream/"));

    let navidrome = app_context(navidrome_config());
    assert!(navidrome
        .provider
        .stream_url("s1")
        .contains("/rest/stream?"));
}

#[tokio::test]
async fn range_header_is_forwarded_to_jellyfin() {
    let server = MockAudioServer::start(MockReply::Audio).await;
    let app = build_router(app_context(jellyfin_config(&server.base)), false);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/stream/s1")
                .header(RANGE, "bytes=0-3")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        response.headers().get(CONTENT_RANGE).unwrap(),
        "bytes 0-4/5"
    );
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Audio/s1/stream"))
        .expect("stream request");
    assert_eq!(request.range.as_deref(), Some("bytes=0-3"));
}

#[test]
fn try_app_context_rejects_incomplete_jellyfin_config() {
    let config = Config {
        music_provider: MusicProviderKind::Jellyfin,
        jellyfin_password: None,
        ..jellyfin_config("http://jf.internal")
    };

    assert!(try_app_context(config).is_err());
}
