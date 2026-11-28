//! Parity checks: the same neutral dataset must drive identical Alexa
//! responses through the Navidrome and Jellyfin adapters.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use alexa_navidrome_bridge::alexa::{handle_request, AlexaRequest};
use alexa_navidrome_bridge::config::{Config, MusicProviderKind};
use alexa_navidrome_bridge::provider::jellyfin::JellyfinProvider;
use alexa_navidrome_bridge::provider::navidrome::NavidromeProvider;
use alexa_navidrome_bridge::provider::MusicProvider;
use alexa_navidrome_bridge::state::{peek_queue, AppState};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

const DATASET: [(&str, &str); 2] = [("s1", "One"), ("s2", "Two")];

struct Mock {
    base: String,
    task: JoinHandle<()>,
}

impl Mock {
    async fn start(is_jellyfin: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let tracks = DATASET
                    .iter()
                    .map(|(id, title)| {
                        if is_jellyfin {
                            json!({
                                "Id": id,
                                "Name": title,
                                "Type": "Audio",
                                "AlbumArtist": "Singer",
                                "RunTimeTicks": 10_000_000_i64,
                            })
                        } else {
                            json!({"id": id, "title": title, "artist": "Singer"})
                        }
                    })
                    .collect::<Vec<_>>();
                let body = if is_jellyfin {
                    let target = read_target(&mut socket).await;
                    if target.contains("AuthenticateByName") {
                        json!({"AccessToken": "TOKEN", "User": {"Id": "user-1"}})
                    } else if target.contains("/Playlists/") {
                        json!({"Items": tracks})
                    } else {
                        json!({"Items": [{"Id": "p1", "Name": "Favoritas"}]})
                    }
                } else {
                    let target = read_target(&mut socket).await;
                    if target.contains("getPlaylists") {
                        json!({"subsonic-response": {"status": "ok", "playlists": {
                            "playlist": [{"id": "p1", "name": "Favoritas"}]
                        }}})
                    } else {
                        json!({"subsonic-response": {"status": "ok", "playlist": {"song": tracks}}})
                    }
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.to_string().len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        Self {
            base: format!("http://{addr}"),
            task,
        }
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn read_target(socket: &mut tokio::net::TcpStream) -> String {
    let mut data = Vec::new();
    let mut chunk = [0_u8; 2048];
    loop {
        let read = socket.read(&mut chunk).await.expect("read");
        if read == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..read]);
        if String::from_utf8_lossy(&data).contains("\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&data)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn config(base: &str, kind: MusicProviderKind) -> Config {
    Config {
        music_provider: kind,
        navidrome_url: base.into(),
        navidrome_user: "user".into(),
        navidrome_password: "password".into(),
        jellyfin_url: Some(base.into()),
        jellyfin_user: Some("user".into()),
        jellyfin_password: Some("password".into()),
        public_base_url: Some("https://alexa.example".into()),
        alexa_skill_id: None,
        port: 3000,
        skip_signature_verification: true,
    }
}

fn request() -> AlexaRequest {
    let payload = json!({
        "version": "1.0",
        "context": {"System": {"device": {"deviceId": "device-1"}}},
        "request": {
            "type": "IntentRequest",
            "intent": {"name": "PlayPlaylistIntent", "slots": {
                "Playlist": {"name": "Playlist", "value": "favor"}
            }}
        }
    });
    serde_json::from_value(payload).expect("request")
}

async fn play(provider: &dyn MusicProvider, cfg: &Config) -> (Value, AppState) {
    let state: AppState = Arc::new(RwLock::new(HashMap::new()));
    let response = handle_request(&request(), provider, &state, cfg).await;
    (serde_json::to_value(response).expect("response"), state)
}

fn stream(value: &Value) -> &Value {
    &value["response"]["directives"][0]["audioItem"]["stream"]
}

#[tokio::test]
async fn same_dataset_produces_same_play_directive_and_queue_with_both_providers() {
    let navidrome = Mock::start(false).await;
    let jellyfin = Mock::start(true).await;

    let (nav_response, nav_state) = play(
        &NavidromeProvider::new(navidrome.base.clone(), "user".into(), "password".into()),
        &config(&navidrome.base, MusicProviderKind::Navidrome),
    )
    .await;
    let (jf_response, jf_state) = play(
        &JellyfinProvider::new(
            jellyfin.base.clone(),
            "user".into(),
            "password".into(),
            "https://alexa.example".into(),
        ),
        &config(&jellyfin.base, MusicProviderKind::Jellyfin),
    )
    .await;

    assert_eq!(
        nav_response["response"]["outputSpeech"]["text"],
        jf_response["response"]["outputSpeech"]["text"]
    );
    assert_eq!(
        stream(&nav_response)["token"],
        stream(&jf_response)["token"]
    );
    assert!(stream(&nav_response)["url"].is_string());
    assert!(stream(&jf_response)["url"].is_string());
    assert_eq!(
        peek_queue(&nav_state, "device-1").tracks,
        peek_queue(&jf_state, "device-1").tracks
    );
    assert_eq!(
        peek_queue(&nav_state, "device-1").tracks.len(),
        DATASET.len()
    );
}
