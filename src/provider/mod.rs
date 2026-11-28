//! Provider-agnostic music library contract shared by every backend.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;

use crate::config::{Config, MusicProviderKind};

pub mod jellyfin;
pub mod navidrome;

/// A single track, independently of the upstream music service.
#[derive(Debug, Clone, Deserialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration: Option<i64>,
}

/// An album, optionally expanded with its tracks.
#[derive(Debug, Clone, Deserialize)]
pub struct Album {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub song: Option<Vec<Song>>,
}

/// An artist summary returned by a library search.
#[derive(Debug, Clone, Deserialize)]
pub struct Artist {
    pub id: String,
    pub name: String,
}

/// A playlist summary shared by every provider.
#[derive(Debug, Clone, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default, alias = "songCount")]
    pub song_count: Option<i64>,
}

/// Normalized result of a library search.
#[derive(Debug, Clone, Default)]
pub struct SearchResult {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

/// Errors produced by a music provider.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("upstream music provider error: {0}")]
    Upstream(String),
    #[error("missing field in music provider response: {0}")]
    MissingField(&'static str),
    #[error("music provider item not found: {0}")]
    NotFound(&'static str),
    #[error("music provider is not configured: {0}")]
    NotConfigured(&'static str),
}

/// Read-only operations required from every music backend.
#[async_trait]
pub trait MusicProvider: Send + Sync {
    /// Searches songs, albums and artists.
    async fn search(&self, query: &str) -> Result<SearchResult, ProviderError>;
    /// Lists albums, paginated by `size` and `offset`.
    async fn list_albums(&self, size: usize, offset: usize) -> Result<Vec<Album>, ProviderError>;
    /// Lists all artists.
    async fn list_artists(&self) -> Result<Vec<Artist>, ProviderError>;
    /// Lists all playlists.
    async fn list_playlists(&self) -> Result<Vec<Playlist>, ProviderError>;
    /// Lists the songs of an album.
    async fn get_album_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError>;
    /// Lists the songs of an artist.
    async fn get_artist_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError>;
    /// Lists the songs of a playlist.
    async fn get_playlist_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError>;
    /// Returns a random selection of songs.
    async fn random_songs(&self, size: usize) -> Result<Vec<Song>, ProviderError>;
    /// Builds the URL used by Alexa to stream a song.
    fn stream_url(&self, song_id: &str) -> String;
    /// Opens an authenticated upstream stream for Alexa's proxy route.
    async fn open_stream(
        &self,
        _id: &str,
        _range: Option<&str>,
    ) -> Result<reqwest::Response, ProviderError> {
        Err(ProviderError::NotConfigured("stream proxy"))
    }
}

/// Builds the provider selected by [`Config`].
///
/// # Errors
///
/// Returns [`ProviderError::NotConfigured`] when the selected provider lacks
/// its required configuration values.
pub fn build_provider(config: &Config) -> Result<Arc<dyn MusicProvider>, ProviderError> {
    match config.music_provider {
        MusicProviderKind::Navidrome => Ok(Arc::new(navidrome::NavidromeProvider::new(
            config.navidrome_url.clone(),
            config.navidrome_user.clone(),
            config.navidrome_password.clone(),
        ))),
        MusicProviderKind::Jellyfin => {
            let (Some(base), Some(user), Some(password), Some(public_base_url)) = (
                config.jellyfin_url.as_deref(),
                config.jellyfin_user.as_deref(),
                config.jellyfin_password.as_deref(),
                config.public_base_url.as_deref(),
            ) else {
                return Err(ProviderError::NotConfigured("jellyfin"));
            };
            Ok(Arc::new(jellyfin::JellyfinProvider::new(
                base.to_owned(),
                user.to_owned(),
                password.to_owned(),
                public_base_url.to_owned(),
            )))
        }
    }
}
