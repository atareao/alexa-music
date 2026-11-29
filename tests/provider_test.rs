use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use alexa_navidrome_bridge::config::{Config, MusicProviderKind};
use alexa_navidrome_bridge::provider::jellyfin::JellyfinProvider;
use alexa_navidrome_bridge::provider::navidrome::NavidromeProvider;
use alexa_navidrome_bridge::provider::{
    build_provider, Album, Artist, MusicProvider, Playlist, ProviderError, SearchResult, Song,
};
use alexa_navidrome_bridge::subsonic::SubsonicClient;
use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct FakeProvider;

#[async_trait]
impl MusicProvider for FakeProvider {
    async fn search(&self, _query: &str) -> Result<SearchResult, ProviderError> {
        Ok(SearchResult {
            songs: vec![Song {
                id: "s1".into(),
                title: "Known song".into(),
                artist: "Known artist".into(),
                album: Some("Known album".into()),
                duration: Some(123),
            }],
            albums: Vec::<Album>::new(),
            artists: Vec::<Artist>::new(),
        })
    }

    async fn list_albums(&self, _size: usize, _offset: usize) -> Result<Vec<Album>, ProviderError> {
        Ok(Vec::new())
    }

    async fn list_artists(&self) -> Result<Vec<Artist>, ProviderError> {
        Ok(Vec::new())
    }

    async fn list_playlists(&self) -> Result<Vec<Playlist>, ProviderError> {
        Ok(Vec::new())
    }

    async fn get_album_songs(&self, _id: &str) -> Result<Vec<Song>, ProviderError> {
        Ok(Vec::new())
    }

    async fn get_artist_songs(&self, _id: &str) -> Result<Vec<Song>, ProviderError> {
        Ok(Vec::new())
    }

    async fn get_playlist_songs(&self, _id: &str) -> Result<Vec<Song>, ProviderError> {
        Ok(Vec::new())
    }

    async fn random_songs(&self, _size: usize) -> Result<Vec<Song>, ProviderError> {
        Ok(Vec::new())
    }

    fn stream_url(&self, song_id: &str) -> String {
        format!("fake://{song_id}")
    }
}

async fn first_song(provider: &dyn MusicProvider) -> Song {
    let mut result = provider.search("known").await.expect("fake search");
    result.songs.remove(0)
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

fn query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?.1.split('&').find_map(|pair| {
        pair.split_once('=')
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| v)
    })
}

#[tokio::test]
async fn generic_helper_reads_the_same_song_from_a_fake_provider() {
    let provider = FakeProvider;

    let song = first_song(&provider).await;

    assert_eq!(song.id, "s1");
    assert_eq!(song.title, "Known song");
    assert_eq!(song.artist, "Known artist");
}

#[tokio::test]
async fn build_provider_for_navidrome_returns_signed_stream_url() {
    let provider = build_provider(&navidrome_config()).expect("navidrome provider");

    let url = provider.stream_url("s1");

    assert!(url.contains("/rest/stream?"));
    assert!(url.contains("format=mp3"));
    assert!(url.contains("v=1.16.1"));
}

#[test]
fn build_provider_for_jellyfin_returns_a_provider() {
    let config = Config {
        music_provider: MusicProviderKind::Jellyfin,
        jellyfin_url: Some("http://jf.internal".into()),
        jellyfin_user: Some("user".into()),
        jellyfin_password: Some("secret".into()),
        public_base_url: Some("https://alexa.example".into()),
        ..navidrome_config()
    };

    let provider = build_provider(&config).expect("jellyfin provider");

    let url = provider.stream_url("s1");
    assert!(url.starts_with("https://alexa.example/stream/"));
}

#[test]
fn navidrome_adapter_stream_url_matches_the_existing_client() {
    let adapter = NavidromeProvider::new("https://n.example".into(), "user".into(), "pw".into());
    let client = SubsonicClient::new("https://n.example".into(), "user".into(), "pw".into());

    let adapter_url = adapter.stream_url("s1");
    let client_url = client.stream_url("s1");

    for url in [&adapter_url, &client_url] {
        assert!(url.starts_with("https://n.example/rest/stream?"));
        assert_eq!(query_param(url, "id"), Some("s1"));
        assert_eq!(query_param(url, "format"), Some("mp3"));
        assert_eq!(query_param(url, "v"), Some("1.16.1"));
        assert!(query_param(url, "t").is_some_and(|token| token.len() == 32));
    }
}

const EXPECTED_CLIENT_HEADER: &str = "MediaBrowser Client=\"AlexaBridge\", Device=\"Alexa\", DeviceId=\"alexa-bridge\", Version=\"0.2.3\", Token=\"\"";

#[derive(Debug, Clone)]
struct RecordedRequest {
    target: String,
    token: Option<String>,
    client: Option<String>,
}

#[derive(Clone, Copy)]
enum MockMode {
    Normal,
    RejectFirstToken,
    RejectAll,
    ServerError,
}

struct MockJellyfin {
    base: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    auth_calls: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

fn header(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}

impl MockJellyfin {
    async fn start(mode: MockMode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let auth_calls = Arc::new(AtomicUsize::new(0));
        let server_requests = Arc::clone(&requests);
        let server_auth_calls = Arc::clone(&auth_calls);

        let task = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let requests = Arc::clone(&server_requests);
                let auth_calls = Arc::clone(&server_auth_calls);
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buffer = [0u8; 4096];
                    loop {
                        let read = socket.read(&mut buffer).await.expect("read request");
                        if read == 0 {
                            break;
                        }
                        data.extend_from_slice(&buffer[..read]);
                        let text = String::from_utf8_lossy(&data);
                        if let Some(end) = text.find("\r\n\r\n") {
                            let content_length = text[..end]
                                .lines()
                                .find_map(|line| {
                                    let (key, value) = line.split_once(':')?;
                                    key.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().unwrap_or(0))
                                })
                                .unwrap_or(0);
                            if data.len() >= end + 4 + content_length {
                                break;
                            }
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
                    let client = header(&text, "x-emby-authorization");
                    requests.lock().expect("request log").push(RecordedRequest {
                        target: target.clone(),
                        token: token.clone(),
                        client,
                    });

                    let (status, body) = if target.starts_with("/Users/AuthenticateByName") {
                        let count = auth_calls.fetch_add(1, Ordering::SeqCst) + 1;
                        (
                            200u16,
                            serde_json::json!({
                                "AccessToken": format!("TOKEN-{count}"),
                                "User": { "Id": "user-1" },
                            })
                            .to_string(),
                        )
                    } else if matches!(mode, MockMode::RejectAll)
                        || (matches!(mode, MockMode::RejectFirstToken)
                            && token.as_deref() == Some("TOKEN-1"))
                    {
                        (401, "{}".to_owned())
                    } else if matches!(mode, MockMode::ServerError) {
                        (500, "{}".to_owned())
                    } else if target.starts_with("/Playlists/") && target.contains("/Items") {
                        (
                            200,
                            serde_json::json!({
                                "Items": [{
                                    "Id": "pl-s1",
                                    "Name": "Playlist song",
                                    "Type": "Audio",
                                    "AlbumArtist": "AA",
                                    "RunTimeTicks": 120_000_000_i64,
                                }],
                            })
                            .to_string(),
                        )
                    } else if target.starts_with("/Items") {
                        let body = if target.contains("searchTerm=") {
                            serde_json::json!({
                                "Items": [
                                    {
                                        "Id": "s1",
                                        "Name": "Song",
                                        "Type": "Audio",
                                        "AlbumArtist": "AA",
                                        "RunTimeTicks": 10_000_000_i64,
                                    },
                                    { "Id": "a1", "Name": "Album", "Type": "MusicAlbum" },
                                    { "Id": "ar1", "Name": "Artist", "Type": "MusicArtist" },
                                ],
                            })
                        } else if target.contains("includeItemTypes=MusicAlbum") {
                            serde_json::json!({
                                "Items": [{ "Id": "a1", "Name": "Album", "Type": "MusicAlbum", "AlbumArtist": "AA" }],
                            })
                        } else if target.contains("includeItemTypes=Playlist") {
                            serde_json::json!({
                                "Items": [{
                                    "Id": "p1",
                                    "Name": "Favoritas",
                                    "Type": "Playlist",
                                    "ChildCount": 7
                                }],
                                "TotalRecordCount": 1,
                                "StartIndex": 0
                            })
                        } else if target.contains("sortBy=Random") {
                            serde_json::json!({
                                "Items": [{
                                    "Id": "r1",
                                    "Name": "Random song",
                                    "Type": "Audio",
                                    "AlbumArtist": "AA",
                                    "RunTimeTicks": 10_000_000_i64,
                                }],
                            })
                        } else {
                            serde_json::json!({ "Items": [] })
                        };
                        (200, body.to_string())
                    } else if target.starts_with("/Artists") {
                        (
                            200,
                            serde_json::json!({
                                "Items": [{ "Id": "ar1", "Name": "Artist", "Type": "MusicArtist" }],
                            })
                            .to_string(),
                        )
                    } else if target.starts_with("/Playlists") {
                        (
                            200,
                            serde_json::json!({
                                "Items": [{ "Id": "p1", "Name": "Fav", "SongCount": 3 }],
                            })
                            .to_string(),
                        )
                    } else {
                        (200, "{}".to_owned())
                    };

                    let reason = match status {
                        200 => "OK",
                        401 => "Unauthorized",
                        500 => "Internal Server Error",
                        _ => "OK",
                    };
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
            auth_calls,
            task,
        }
    }

    fn provider(&self) -> JellyfinProvider {
        JellyfinProvider::new(
            self.base.clone(),
            "user".into(),
            "secret".into(),
            "https://alexa.example".into(),
        )
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("request log").clone()
    }
}

impl Drop for MockJellyfin {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn two_searches_share_one_cached_auth_token() {
    let server = MockJellyfin::start(MockMode::Normal).await;
    let provider = server.provider();

    let first = provider.search("one").await.expect("first search");
    let second = provider.search("two").await.expect("second search");

    assert_eq!(first.songs[0].id, "s1");
    assert_eq!(second.songs.len(), 1);
    assert_eq!(server.auth_calls.load(Ordering::SeqCst), 1);
    let searches: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target.starts_with("/Items"))
        .collect();
    assert_eq!(searches.len(), 2);
    assert!(searches[0].target.contains("searchTerm=one"));
    assert!(searches[1].target.contains("searchTerm=two"));
    assert!(searches
        .iter()
        .all(|request| !request.target.contains("searchTerms=")));
    assert!(searches.iter().all(|request| request
        .target
        .contains("includeItemTypes=Audio,MusicAlbum,MusicArtist")));
    assert!(searches
        .iter()
        .all(|request| request.token.as_deref() == Some("TOKEN-1")));
    assert!(searches
        .iter()
        .all(|request| request.client.as_deref() == Some(EXPECTED_CLIENT_HEADER)));
}

#[tokio::test]
async fn unauthorized_response_triggers_one_reauth_and_retry() {
    let server = MockJellyfin::start(MockMode::RejectFirstToken).await;
    let provider = server.provider();

    let result = provider.search("music").await.expect("retried search");

    assert_eq!(result.songs[0].id, "s1");
    assert_eq!(server.auth_calls.load(Ordering::SeqCst), 2);
    let searches: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target.starts_with("/Items"))
        .collect();
    assert_eq!(searches.len(), 2);
    assert_eq!(searches[0].token.as_deref(), Some("TOKEN-1"));
    assert_eq!(searches[1].token.as_deref(), Some("TOKEN-2"));
}

#[tokio::test]
async fn list_albums_builds_paginated_items_query() {
    let server = MockJellyfin::start(MockMode::Normal).await;

    let albums = server.provider().list_albums(10, 20).await.expect("albums");

    assert_eq!(albums[0].name, "Album");
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Items"))
        .expect("items request");
    for parameter in [
        "includeItemTypes=MusicAlbum",
        "startIndex=20",
        "limit=10",
        "recursive=true",
        "sortBy=SortName",
    ] {
        assert!(request.target.contains(parameter), "missing {parameter}");
    }
}

#[tokio::test]
async fn random_songs_uses_random_sort_and_maps_runtime_ticks() {
    let server = MockJellyfin::start(MockMode::Normal).await;

    let songs = server.provider().random_songs(50).await.expect("songs");

    assert_eq!(songs[0].duration, Some(1));
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Items"))
        .expect("items request");
    assert!(request.target.starts_with("/Items?"));
    assert!(request.target.contains("sortBy=Random"));
    assert!(request.target.contains("includeItemTypes=Audio"));
    assert!(request.target.contains("limit=50"));
}

#[tokio::test]
async fn get_playlist_songs_requests_playlist_items_and_maps_dto() {
    let server = MockJellyfin::start(MockMode::Normal).await;

    let songs = server
        .provider()
        .get_playlist_songs("p1")
        .await
        .expect("playlist songs");

    assert_eq!(songs[0].id, "pl-s1");
    assert_eq!(songs[0].artist, "AA");
    assert_eq!(songs[0].duration, Some(12));
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Playlists/p1/Items"))
        .expect("playlist items request");
    assert!(request.target.contains("userId=user-1"));
}

#[tokio::test]
async fn list_playlists_uses_items_endpoint_and_maps_child_count() {
    let server = MockJellyfin::start(MockMode::Normal).await;

    let playlists = server.provider().list_playlists().await.expect("playlists");

    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].id, "p1");
    assert_eq!(playlists[0].name, "Favoritas");
    assert_eq!(playlists[0].song_count, Some(7));

    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Items"))
        .expect("items request");
    assert!(request.target.contains("includeItemTypes=Playlist"));
    assert!(request.target.contains("recursive=true"));
    assert!(!request.target.contains("/Playlists?"));
}

#[test]
fn stream_url_uses_public_base_without_secrets() {
    let provider = JellyfinProvider::new(
        "http://jf.internal".into(),
        "user".into(),
        "super-secret".into(),
        "https://alexa.example".into(),
    );

    let url = provider.stream_url("s1");

    assert!(url.starts_with("https://alexa.example/stream/"));
    for secret in ["api_key", "token", "super-secret"] {
        assert!(!url.contains(secret), "leaked {secret}");
    }
}

#[test]
fn stream_url_is_the_public_root_plus_the_stream_path() {
    let provider = JellyfinProvider::new(
        "http://jf.internal".into(),
        "user".into(),
        "secret".into(),
        "https://host.example".into(),
    );

    assert_eq!(provider.stream_url("s1"), "https://host.example/stream/s1");
}

#[tokio::test]
async fn open_stream_sends_the_token_in_a_header() {
    let server = MockJellyfin::start(MockMode::Normal).await;

    let _ = server
        .provider()
        .open_stream("s1", None)
        .await
        .expect("response");

    let request = server
        .requests()
        .into_iter()
        .find(|request| request.target.starts_with("/Audio/s1/stream"))
        .expect("stream request");
    assert_eq!(request.token.as_deref(), Some("TOKEN-1"));
    assert!(!request.target.contains("static=true"));
    assert!(request.target.contains("container=mp3"));
    assert!(request.target.contains("audioCodec=mp3"));
    assert!(request.target.contains("audioBitRate=128000"));
    assert!(request.target.contains("audioChannels=2"));
    assert!(!request.target.contains("api_key"));
    assert!(!request.target.contains("token"));
}

#[tokio::test]
async fn search_separates_songs_albums_and_artists() {
    let server = MockJellyfin::start(MockMode::Normal).await;

    let result = server.provider().search("music").await.expect("search");

    assert_eq!(result.songs.len(), 1);
    assert_eq!(result.songs[0].id, "s1");
    assert_eq!(result.albums.len(), 1);
    assert_eq!(result.albums[0].id, "a1");
    assert_eq!(result.artists.len(), 1);
    assert_eq!(result.artists[0].id, "ar1");
}

#[tokio::test]
async fn concurrent_searches_share_a_single_login() {
    let server = MockJellyfin::start(MockMode::Normal).await;
    let provider = Arc::new(server.provider());
    let mut tasks = Vec::new();

    for index in 0..8 {
        let provider = Arc::clone(&provider);
        let query = format!("q{index}");
        tasks.push(tokio::spawn(async move { provider.search(&query).await }));
    }
    for task in tasks {
        let result = task.await.expect("join").expect("search");
        assert_eq!(result.songs.len(), 1);
    }

    assert_eq!(server.auth_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_unauthorized_responses_refresh_the_token_once() {
    let server = MockJellyfin::start(MockMode::RejectFirstToken).await;
    let provider = Arc::new(server.provider());
    let mut tasks = Vec::new();

    for index in 0..8 {
        let provider = Arc::clone(&provider);
        let query = format!("q{index}");
        tasks.push(tokio::spawn(async move { provider.search(&query).await }));
    }
    for task in tasks {
        let result = task.await.expect("join").expect("search");
        assert_eq!(result.songs.len(), 1);
    }

    assert_eq!(server.auth_calls.load(Ordering::SeqCst), 2);
    let refreshed_requests = server
        .requests()
        .into_iter()
        .filter(|request| request.token.as_deref() == Some("TOKEN-2"))
        .count();
    assert_eq!(refreshed_requests, 8);
}

#[tokio::test]
async fn provider_errors_never_expose_credentials() {
    for mode in [MockMode::ServerError, MockMode::RejectAll] {
        let server = MockJellyfin::start(mode).await;
        let error = server
            .provider()
            .search("music")
            .await
            .expect_err("provider error");
        let message = format!("{error}");

        assert!(!message.contains("secret"), "{message}");
        assert!(!message.contains("TOKEN-"), "{message}");
    }
}
