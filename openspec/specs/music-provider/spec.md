# music-provider Specification

## Purpose
TBD - created by archiving change music-provider-abstraction. Update Purpose after archive.

## Requirements

### Requirement: Configuración de proveedor
- `Config` MUST exponer `music_provider` con valores aceptados `navidrome` y `jellyfin`; el valor por defecto MUST ser `navidrome`.
- Si `MUSIC_PROVIDER=jellyfin`, las variables `JELLYFIN_URL`, `JELLYFIN_USER` y `JELLYFIN_PASSWORD` MUST estar presentes; `PUBLIC_BASE_URL` MUST ser una URL HTTPS absoluta.
- Un valor inválido de `MUSIC_PROVIDER` MUST producir un `ConfigError` descriptivo, nunca un panic.

#### Scenario: Sin configuración explícita
- GIVEN un entorno sin `MUSIC_PROVIDER`
- WHEN se carga la configuración
- THEN se selecciona `navidrome` y se mantienen las variables `NAVIDROME_*` actuales.

#### Scenario: Jellyfin incompleto
- GIVEN `MUSIC_PROVIDER=jellyfin` sin `JELLYFIN_PASSWORD`
- WHEN se carga la configuración
- THEN se devuelve `ConfigError::Missing("JELLYFIN_PASSWORD")` y el proceso no arranca.

### Requirement: Contrato MusicProvider
- El trait `MusicProvider` MUST ser `Send + Sync` y SHOULD usar `#[async_trait]`.
- Operaciones obligatorias: `search(query)`, `list_albums(size, offset)`, `list_artists()`, `list_playlists()`, `get_album_songs(id)`, `get_artist_songs(id)`, `get_playlist_songs(id)`, `random_songs(size)` y `stream_url(song_id)`.
- Los tipos neutrales `Song`, `Album`, `Artist`, `Playlist` y `SearchResult` MUST vivir en `src/provider/mod.rs`; `Playlist` MUST usar el campo `song_count`.

#### Scenario: Dispatch desacoplado
- GIVEN un `MusicProvider` falso que devuelve datos conocidos
- WHEN se invoca `handle_request` con `PlayPlaylistIntent`
- THEN el handler usa exclusivamente el trait y no referencia `SubsonicClient`.

### Requirement: Adaptador Navidrome sin regresión
- El adaptador Navidrome MUST conservar los endpoints `search3`, `getPlaylists`, `getPlaylist`, `getAlbum`, `getArtistTopSongs`/`getArtistSongs`, `getAlbumList2`, `getArtists` y `getRandomSongs`.
- La firma MUST seguir siendo `md5(password+salt)` con salt aleatorio de 8 caracteres, API `1.16.1` y cliente `alexa_navidrome_bridge`.
- `stream_url` MUST devolver la misma URL firmada con `format=mp3` que en `v0.2.2`.

#### Scenario: Paridad de URL de stream
- GIVEN el adaptador Navidrome con base, usuario y password conocidos
- WHEN se llama `stream_url("song-42")` con un salt fijo en test
- THEN la URL contiene `/rest/stream`, `id=song-42`, `format=mp3`, `v=1.16.1` y un parámetro `token` calculado con md5.

### Requirement: Adaptador Jellyfin
- El adaptador MUST autenticarse con `POST /Users/AuthenticateByName`, enviar las cabeceras de cliente de Jellyfin y conservar `AccessToken` y `User.Id` en caché.
- Toda petición posterior MUST incluir `X-Emby-Token`.
- Un HTTP 401 MUST invalidar la caché, reautenticar una vez y repetir la petición.
- Las búsquedas y listados MUST usar `/Items` con `includeItemTypes`, `recursive`, `startIndex` y `limit` según corresponda; artistas `/Artists`; playlists `/Playlists`; aleatorios `/Items/Random` (o alternativa equivalente verificada en el OpenAPI de Jellyfin 10.11/12).
- Los DTO de Jellyfin (`BaseItemDto`, fechas `RunTimeTicks`, `AlbumArtist`, `Album`) MUST mapearse a los tipos neutrales dentro del adaptador.

#### Scenario: Login y caché de token
- GIVEN un servidor Jellyfin de test que responde 200 a `AuthenticateByName`
- WHEN se hacen dos búsquedas consecutivas
- THEN se realiza una sola llamada de autenticación y ambas búsquedas incluyen el mismo token.

#### Scenario: Token caducado
- GIVEN un token en caché que Jellyfin rechaza con 401
- WHEN se reintenta una búsqueda
- THEN el adaptador se reautentica, reemplaza el token y devuelve resultados sin propagar el 401.

#### Scenario: Búsqueda paginada
- GIVEN `list_albums(10, 20)` sobre Jellyfin
- WHEN se construye la petición
- THEN incluye `includeItemTypes=Album`, `startIndex=20`, `limit=10` y `recursive=true`.

### Requirement: Streaming seguro del bridge
- Para Jellyfin, `stream_url(song_id)` MUST devolver `{PUBLIC_BASE_URL}/stream/{id}` y MUST NO incluir `api_key`, `token` ni credenciales.
- `GET /stream/:id` MUST resolver el ID con el proveedor activo, añadir la autenticación en la petición saliente y devolver el audio al cliente con `Content-Type`, `Content-Length` y soporte de `Range`.
- Para Navidrome, `stream_url` MUST permanecer igual y NO MUST usar la nueva ruta.

#### Scenario: URL entregada a Alexa
- GIVEN `MUSIC_PROVIDER=jellyfin` y `PUBLIC_BASE_URL=https://alexa.territoriolinux.es`
- WHEN un handler construye la respuesta de reproducción
- THEN el `stream.url` devuelto empieza por `https://alexa.territoriolinux.es/stream/` y no contiene secretos.

#### Scenario: Streaming autenticado
- GIVEN un ID de canción válido en Jellyfin
- WHEN Alexa pide `GET /stream/{id}`
- THEN el bridge consulta Jellyfin con el token en cabecera y devuelve HTTP 200 con audio; un ID inválido devuelve HTTP 404.

### Requirement: Paridad de intents
- Los 13 handlers actuales (`list`, `more`, `play music`, `play playlist`, `play random`, `play random artist`, `play random playlist`, `next`, `previous`, `resume`, `playback nearly finished`, etc.) MUST funcionar con ambos adaptadores sin ramas específicas de proveedor fuera de `src/provider/`.

#### Scenario: Misma respuesta con dos proveedores
- GIVEN el dataset neutral `{id: s1, title: One}, {id: s2, title: Two}` servido por Navidrome y por Jellyfin
- WHEN se envía el mismo `PlayPlaylistIntent` ("favor") a ambos adaptadores
- THEN Alexa recibe el mismo texto, el mismo `AudioPlayer.Play` (directive y token `track-s1`) y colas de la misma longitud (2 canciones).

#### Scenario: Idempotencia del dataset entre proveedores
- GIVEN `NavidromeProvider` y `JellyfinProvider` apuntando a mocks con el mismo dataset neutral
- WHEN se reproduce la misma playlist en estados independientes
- THEN `peek_queue` devuelve la misma lista de IDs en ambos casos y las URLs entregadas son válidas para cada proveedor.
