use std::sync::Arc;

use alexa_navidrome_bridge::config::{Config, MusicProviderKind};
use alexa_navidrome_bridge::provider::navidrome::NavidromeProvider;
use alexa_navidrome_bridge::provider::{
    build_provider, Album, Artist, MusicProvider, Playlist, ProviderError, SearchResult, Song,
};
use alexa_navidrome_bridge::subsonic::SubsonicClient;
use async_trait::async_trait;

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
fn build_provider_for_jellyfin_documents_temporary_not_configured_state() {
    let config = Config {
        music_provider: MusicProviderKind::Jellyfin,
        ..navidrome_config()
    };

    let provider = build_provider(&config);

    assert!(matches!(
        provider.map(|_: Arc<dyn MusicProvider>| ()),
        Err(ProviderError::NotConfigured("jellyfin"))
    ));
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
