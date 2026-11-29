# Proveedores musicales: Navidrome y Jellyfin

## Qué es

Desde `v0.2.3` el bridge Alexa puede elegir el backend musical en tiempo de despliegue mediante `MUSIC_PROVIDER`. Navidrome sigue siendo el valor por defecto; Jellyfin 10.11/12 se añade como alternativa sin tocar el modelo de Alexa, la firma RSA ni la cola de reproducción.

## Ficheros implicados

- `src/provider/mod.rs` — tipos neutrales (`Song`, `Album`, `Artist`, `Playlist`, `SearchResult`), `ProviderError`, trait `MusicProvider` y factory `build_provider`.
- `src/provider/navidrome.rs` — adaptador sobre el cliente Subsonic existente.
- `src/provider/jellyfin.rs` — adaptador REST nativo de Jellyfin con caché de token.
- `src/config.rs` — validación de `MUSIC_PROVIDER` y de las variables de cada proveedor.
- `src/app.rs` — `AppContext.provider: Arc<dyn MusicProvider>` y ruta `GET /stream/:id`.
- `src/alexa.rs` — los 13 flujos despachan contra `&dyn MusicProvider`.
- Issues/plan: #57, `plans/PLAN-008.md`, `openspec/changes/music-provider-abstraction/`.

## Cómo funciona

1. Al arrancar, `try_app_context()` llama a `build_provider(&Config)` y guarda un `Arc<dyn MusicProvider>`; `app_context()` es un wrapper para tests.
2. Los handlers de Alexa solo conocen el trait: búsqueda, listados paginados, temas de álbum/artista/playlist, aleatorios y URL de stream.
3. Con Navidrome, `stream_url` devuelve la URL firmada de siempre (`/rest/stream?...&format=mp3`).
4. Con Jellyfin, `stream_url` devuelve `{PUBLIC_BASE_URL}/stream/{id}`. Esa ruta del bridge hace proxy autenticado a `/Audio/{id}/stream?container=mp3&audioCodec=mp3&audioBitRate=128000&audioChannels=2`, reenvía `Range` y cabeceras, y mantiene el token fuera de la URL pública.

## Variables de configuración

| Variable | Proveedor | Obligatoria | Descripción |
|---|---|---|---|
| `MUSIC_PROVIDER` | ambos | no | `navidrome` (default) o `jellyfin` (case-insensitive). |
| `NAVIDROME_URL` / `NAVIDROME_USER` / `NAVIDROME_PASSWORD` | Navidrome | sí, si se usa Navidrome | Igual que en versiones anteriores. |
| `JELLYFIN_URL` / `JELLYFIN_USER` / `JELLYFIN_PASSWORD` | Jellyfin | sí, si se usa Jellyfin | Base URL y credenciales del usuario de Jellyfin. |
| `PUBLIC_BASE_URL` | Jellyfin | sí, si se usa Jellyfin | URL HTTPS pública del bridge, p. ej. `https://alexa.territoriolinux.es`. |
| `PORT`, `SKIP_SIGNATURE_VERIFICATION`, `ALEXA_SKILL_ID`, `RUST_LOG` | ambos | según despliegue | Sin cambios. |

Una configuración incompleta falla antes de abrir el puerto con un `ConfigError` descriptivo.

## Endpoints de Jellyfin usados

- `POST /Users/AuthenticateByName` → `AccessToken` y `User.Id` (cacheados en memoria).
- `GET /Items` con `searchTerm`, `includeItemTypes` (`Audio,MusicAlbum,MusicArtist`), `sortBy`, `startIndex`, `limit`, `parentId` o `artistIds`.
- `GET /Artists` (listado de artistas) y `GET /Playlists/{id}/Items` (temas de una lista).
- `GET /Items?includeItemTypes=Playlist&recursive=true&userId={userId}` — listado de listas de reproducción. El número de temas llega en `ChildCount`. **Nota v0.2.4:** en Jellyfin 10.11.5 el endpoint `GET /Playlists?userId={userId}` devuelve **HTTP 405**, así que el adaptador usa `/Items` con `includeItemTypes=Playlist`.
- `GET /Items?sortBy=Random&includeItemTypes=Audio&recursive=true&limit=N` — Jellyfin 10.11/12 no expone `/Items/Random` en su OpenAPI.
- `GET /Audio/{id}/stream?container=mp3&audioCodec=mp3&audioBitRate=128000&audioChannels=2` — solo desde el proxy `/stream/:id`, con `X-Emby-Token`. Sin `static=true` para que Jellyfin transcode a MP3.

Todas las peticiones incluyen las cabeceras de cliente `X-Emby-Authorization` y, tras la autenticación, `X-Emby-Token`. Un 401 provoca reautenticación única y reintento.

## Cómo habilitar Jellyfin

1. Desplegar la imagen `v0.2.3` o posterior.
2. Añadir `MUSIC_PROVIDER=jellyfin`, `JELLYFIN_URL`, `JELLYFIN_USER`, `JELLYFIN_PASSWORD` y `PUBLIC_BASE_URL=https://<fqdn-del-bridge>` al entorno del contenedor.
3. Recrear `alexabridge`; no hace falta reimportar `interaction_model.json`.
4. Verificar `/health` → `{"status":"ok"}`, POST sin firma a `/webhook` → 401 y reproducción real en Echo.
5. Para volver a Navidrome: quitar/cambiar `MUSIC_PROVIDER` a `navidrome` y recrear el contenedor. No hay migración de datos.

## Decisiones y seguridad

- `Arc<dyn MusicProvider>` frente a enum/genéricos: el proveedor se decide al arrancar y se puede sustituir por un fake en tests.
- Tipos neutrales fuera de los módulos de API; los DTO de Subsonic y Jellyfin quedan confinados en sus adaptadores.
- API REST nativa de Jellyfin frente al plugin Subfin: control del ciclo de token y del streaming sin dependencias de terceros.
- El token de Jellyfin nunca se escribe en logs ni en URLs devueltas a Alexa; los errores se redactan.
- `/stream/:id` está exento de la firma Alexa (el Audio Player no la envía), pero `/health` y `/webhook` mantienen su comportamiento anterior; `/webhook` sigue verificando RSA en producción.

## Verificación

- `cargo test --quiet`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt -- --check`.
- Tests de paridad Navidrome/Jellyfin, de caché de token, de refresh 401, de mapeo `RunTimeTicks` y de ausencia de secretos en la URL de stream.
- Prueba funcional en Echo con ambos proveedores antes de cambiar co1.

## Follow-ups

- Añadir rate-limiting a `/stream/:id` si se detecta uso indebido (ID opaco, hoy devuelve 404 si no existe).
- Revisar el adaptador Jellyfin cuando se actualice a una versión con `/Items/Random` oficial.
- Publicar `docs/deploy-co1.md` actualizado con la nueva imagen y la variable `MUSIC_PROVIDER` tras el deploy.
