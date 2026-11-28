//! Navidrome (Subsonic) adapter for the shared music provider contract.

use async_trait::async_trait;

use super::{Album, Artist, MusicProvider, Playlist, ProviderError, SearchResult, Song};
use crate::subsonic::{SubsonicClient, SubsonicError};

/// Adapts the existing Subsonic client to [`MusicProvider`].
pub struct NavidromeProvider {
    inner: SubsonicClient,
}

impl NavidromeProvider {
    /// Creates a provider for the given Navidrome base URL and credentials.
    pub fn new(base: String, user: String, password: String) -> Self {
        Self {
            inner: SubsonicClient::new(base, user, password),
        }
    }
}

impl From<SubsonicError> for ProviderError {
    fn from(error: SubsonicError) -> Self {
        Self::Upstream(error.to_string())
    }
}

#[async_trait]
impl MusicProvider for NavidromeProvider {
    async fn search(&self, query: &str) -> Result<SearchResult, ProviderError> {
        let result = self.inner.search3(query).await?;
        Ok(SearchResult {
            songs: result.songs,
            albums: result.albums,
            artists: result.artists,
        })
    }

    async fn list_albums(&self, size: usize, offset: usize) -> Result<Vec<Album>, ProviderError> {
        Ok(self.inner.get_album_list(size, offset).await?)
    }

    async fn list_artists(&self) -> Result<Vec<Artist>, ProviderError> {
        Ok(self.inner.get_artists().await?)
    }

    async fn list_playlists(&self) -> Result<Vec<Playlist>, ProviderError> {
        Ok(self.inner.get_playlists().await?)
    }

    async fn get_album_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError> {
        Ok(self.inner.get_album(id).await?)
    }

    async fn get_artist_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError> {
        Ok(self.inner.get_artist_songs(id).await?)
    }

    async fn get_playlist_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError> {
        Ok(self.inner.get_playlist_songs(id).await?)
    }

    async fn random_songs(&self, size: usize) -> Result<Vec<Song>, ProviderError> {
        Ok(self.inner.get_random_songs(size).await?)
    }

    fn stream_url(&self, song_id: &str) -> String {
        self.inner.stream_url(song_id)
    }
}
