//! Jellyfin REST adapter for the shared music provider contract.

use std::sync::RwLock;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{Album, Artist, MusicProvider, Playlist, ProviderError, SearchResult, Song};

const CLIENT_HEADER: &str = "MediaBrowser Client=\"AlexaBridge\", Device=\"Alexa\", DeviceId=\"alexa-bridge\", Version=\"0.2.3\", Token=\"\"";
const TICKS_PER_SECOND: i64 = 10_000_000;

#[derive(Debug, Clone)]
struct Auth {
    token: String,
    user_id: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthUser {
    #[serde(default)]
    id: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    user: AuthUser,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BaseItemDto {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "Type", default)]
    item_type: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    album_artist: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    run_time_ticks: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ItemsResponse<T> {
    #[serde(default)]
    items: Vec<T>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlaylistDto {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    child_count: Option<i64>,
}

/// Talks to a Jellyfin server with a cached user token.
pub struct JellyfinProvider {
    base: String,
    user: String,
    password: String,
    public_base_url: String,
    client: reqwest::Client,
    stream_client: reqwest::Client,
    auth: RwLock<Option<Auth>>,
    auth_lock: Mutex<()>,
}

impl JellyfinProvider {
    /// Creates a provider for the given Jellyfin server and public bridge URL.
    pub fn new(base: String, user: String, password: String, public_base_url: String) -> Self {
        Self {
            base,
            user,
            password,
            public_base_url,
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
            // Audio streams can outlive the metadata timeout, so this client
            // only bounds the connection phase.
            stream_client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default(),
            auth: RwLock::new(None),
            auth_lock: Mutex::new(()),
        }
    }

    /// Fetches an authenticated audio stream response for Alexa's `/stream/:id`.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderError::Upstream`] when Jellyfin rejects the request,
    /// including after one reauthentication attempt.
    pub async fn open_stream(
        &self,
        id: &str,
        range: Option<&str>,
    ) -> Result<reqwest::Response, ProviderError> {
        let template = format!(
            "/Audio/{}/stream?container=mp3&audioCodec=mp3&audioBitRate=128000&audioChannels=2&userId={{userId}}",
            urlencoding::encode(id)
        );
        self.get_response(&template, range, true).await
    }

    fn cached_auth(&self) -> Result<Option<Auth>, ProviderError> {
        let guard = self
            .auth
            .read()
            .map_err(|_| ProviderError::Upstream("auth cache unavailable".into()))?;
        Ok(guard.as_ref().cloned())
    }

    async fn auth(&self) -> Result<Auth, ProviderError> {
        if let Some(auth) = self.cached_auth()? {
            return Ok(auth);
        }
        let _guard = self.auth_lock.lock().await;
        if let Some(auth) = self.cached_auth()? {
            return Ok(auth);
        }
        self.authenticate_unchecked().await
    }

    /// Reauthenticates only if no other task already replaced `stale_token`.
    async fn refresh_auth(&self, stale_token: &str) -> Result<Auth, ProviderError> {
        let _guard = self.auth_lock.lock().await;
        if let Some(auth) = self.cached_auth()? {
            if auth.token != stale_token {
                return Ok(auth);
            }
        }
        self.authenticate_unchecked().await
    }

    async fn authenticate_unchecked(&self) -> Result<Auth, ProviderError> {
        let payload = serde_json::json!({ "Username": self.user, "Pw": self.password });
        let response = self
            .client
            .post(format!(
                "{}/Users/AuthenticateByName",
                self.base.trim_end_matches('/')
            ))
            .header("X-Emby-Authorization", CLIENT_HEADER)
            .json(&payload)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| ProviderError::Upstream("authentication was rejected".into()))?;
        let body: AuthResponse = response
            .json()
            .await
            .map_err(|_| ProviderError::Upstream("authentication response was invalid".into()))?;
        if body.access_token.is_empty() {
            return Err(ProviderError::MissingField("AccessToken"));
        }
        if body.user.id.is_empty() {
            return Err(ProviderError::MissingField("User.Id"));
        }

        let auth = Auth {
            token: body.access_token,
            user_id: body.user.id,
        };
        let mut guard = self
            .auth
            .write()
            .map_err(|_| ProviderError::Upstream("auth cache unavailable".into()))?;
        *guard = Some(auth.clone());
        Ok(auth)
    }

    fn url_for(&self, template: &str, user_id: &str) -> String {
        format!(
            "{}{}",
            self.base.trim_end_matches('/'),
            template.replace("{userId}", &urlencoding::encode(user_id))
        )
    }

    fn authorized_request(
        &self,
        stream: bool,
        url: &str,
        token: &str,
        range: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let client = if stream {
            &self.stream_client
        } else {
            &self.client
        };
        let mut request = client
            .get(url)
            .header("X-Emby-Authorization", CLIENT_HEADER)
            .header("X-Emby-Token", token);
        if let Some(range) = range {
            request = request.header(reqwest::header::RANGE, range);
        }
        request
    }

    async fn get_response(
        &self,
        template: &str,
        range: Option<&str>,
        stream: bool,
    ) -> Result<reqwest::Response, ProviderError> {
        let auth = self.auth().await?;
        let url = self.url_for(template, &auth.user_id);
        let response = self
            .authorized_request(stream, &url, &auth.token, range)
            .send()
            .await
            .map_err(|_| ProviderError::Upstream("upstream request failed".into()))?;

        if response.status() == StatusCode::UNAUTHORIZED {
            let refreshed = self.refresh_auth(&auth.token).await?;
            let url = self.url_for(template, &refreshed.user_id);
            let retried = self
                .authorized_request(stream, &url, &refreshed.token, range)
                .send()
                .await
                .map_err(|_| {
                    ProviderError::Upstream("upstream request failed after reauthentication".into())
                })?;
            return checked(retried);
        }

        checked(response)
    }

    async fn get_json<T: DeserializeOwned>(&self, template: &str) -> Result<T, ProviderError> {
        self.get_response(template, None, false)
            .await?
            .json()
            .await
            .map_err(|_| ProviderError::Upstream("upstream response was invalid".into()))
    }
}

fn checked(response: reqwest::Response) -> Result<reqwest::Response, ProviderError> {
    if response.status() == StatusCode::NOT_FOUND {
        return Err(ProviderError::NotFound("song"));
    }
    response
        .error_for_status()
        .map_err(|_| ProviderError::Upstream("upstream request failed".into()))
}

fn map_song(item: BaseItemDto) -> Song {
    Song {
        id: item.id,
        title: item.name,
        artist: item
            .album_artist
            .or(item.artist)
            .unwrap_or_else(|| "Artista desconocido".into()),
        album: item.album,
        duration: item.run_time_ticks.map(|ticks| ticks / TICKS_PER_SECOND),
    }
}

fn map_album(item: BaseItemDto) -> Album {
    Album {
        id: item.id,
        name: item.name,
        artist: item.album_artist.or(item.artist),
        song: None,
    }
}

#[async_trait]
impl MusicProvider for JellyfinProvider {
    async fn search(&self, query: &str) -> Result<SearchResult, ProviderError> {
        let template = format!(
            "/Items?searchTerm={}&includeItemTypes=Audio,MusicAlbum,MusicArtist&recursive=true&limit=50&userId={{userId}}",
            urlencoding::encode(query)
        );
        let response: ItemsResponse<BaseItemDto> = self.get_json(&template).await?;
        let mut result = SearchResult::default();
        for item in response.items {
            match item.item_type.as_str() {
                "Audio" => result.songs.push(map_song(item)),
                "Album" | "MusicAlbum" => result.albums.push(map_album(item)),
                "Artist" | "MusicArtist" => result.artists.push(Artist {
                    id: item.id,
                    name: item.name,
                }),
                _ => {}
            }
        }
        Ok(result)
    }

    async fn list_albums(&self, size: usize, offset: usize) -> Result<Vec<Album>, ProviderError> {
        let template = format!(
            "/Items?includeItemTypes=MusicAlbum&recursive=true&sortBy=SortName&startIndex={offset}&limit={size}&userId={{userId}}"
        );
        let response: ItemsResponse<BaseItemDto> = self.get_json(&template).await?;
        Ok(response.items.into_iter().map(map_album).collect())
    }

    async fn list_artists(&self) -> Result<Vec<Artist>, ProviderError> {
        let response: ItemsResponse<BaseItemDto> = self
            .get_json("/Artists?recursive=true&userId={userId}")
            .await?;
        Ok(response
            .items
            .into_iter()
            .map(|item| Artist {
                id: item.id,
                name: item.name,
            })
            .collect())
    }

    async fn list_playlists(&self) -> Result<Vec<Playlist>, ProviderError> {
        let response: ItemsResponse<PlaylistDto> = self
            .get_json("/Items?includeItemTypes=Playlist&recursive=true&userId={userId}")
            .await?;
        Ok(response
            .items
            .into_iter()
            .map(|item| Playlist {
                id: item.id,
                name: item.name,
                song_count: item.child_count,
            })
            .collect())
    }

    async fn get_album_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError> {
        let template = format!(
            "/Items?parentId={}&includeItemTypes=Audio&recursive=true&userId={{userId}}",
            urlencoding::encode(id)
        );
        let response: ItemsResponse<BaseItemDto> = self.get_json(&template).await?;
        Ok(response.items.into_iter().map(map_song).collect())
    }

    async fn get_artist_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError> {
        let template = format!(
            "/Items?artistIds={}&includeItemTypes=Audio&recursive=true&userId={{userId}}",
            urlencoding::encode(id)
        );
        let response: ItemsResponse<BaseItemDto> = self.get_json(&template).await?;
        Ok(response.items.into_iter().map(map_song).collect())
    }

    async fn get_playlist_songs(&self, id: &str) -> Result<Vec<Song>, ProviderError> {
        let template = format!(
            "/Playlists/{}/Items?userId={{userId}}",
            urlencoding::encode(id)
        );
        let response: ItemsResponse<BaseItemDto> = self.get_json(&template).await?;
        Ok(response.items.into_iter().map(map_song).collect())
    }

    async fn random_songs(&self, size: usize) -> Result<Vec<Song>, ProviderError> {
        // The Jellyfin 10.11.0 and 12.4.0 OpenAPI specs have no /Items/Random
        // path; the documented equivalent is /Items with sortBy=Random.
        let template = format!(
            "/Items?sortBy=Random&includeItemTypes=Audio&recursive=true&limit={size}&userId={{userId}}"
        );
        let response: ItemsResponse<BaseItemDto> = self.get_json(&template).await?;
        Ok(response.items.into_iter().map(map_song).collect())
    }

    fn stream_url(&self, song_id: &str) -> String {
        format!(
            "{}/stream/{}",
            self.public_base_url.trim_end_matches('/'),
            urlencoding::encode(song_id)
        )
    }

    async fn open_stream(
        &self,
        id: &str,
        range: Option<&str>,
    ) -> Result<reqwest::Response, ProviderError> {
        JellyfinProvider::open_stream(self, id, range).await
    }
}
