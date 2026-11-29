# Design

## Context

Ver `proposal.md` para la motivación. Estado actual: `src/subsonic.rs` concentra el cliente y los DTO de Subsonic; `AppContext` guarda un `SubsonicClient` concreto y los 13 handlers de `src/alexa.rs` lo llaman directamente. Ya existen `async-trait`, `reqwest` y `thiserror` como dependencias, y los tests HTTP simulados usan un `TcpListener` propio (no hay `wiremock`). Ver `specs/music-provider/spec.md` para los requisitos.

## Goals / Non-Goals

**Goals:**
- Seleccionar el proveedor en tiempo de arranque mediante configuración, sin recompilar ni reimportar el modelo de Alexa.
- Mantener el comportamiento de `v0.2.2` con Navidrome como valor por defecto.
- Confinar los formatos Subsonic y Jellyfin en sus adaptadores, dejando un modelo de dominio neutral.
- Evitar que credenciales o tokens de Jellyfin lleguen a logs, URLs públicas o respuestas de Alexa.

**Non-Goals:**
- Cambiar intents, samples, slots, firma RSA, `sessionAttributes.listing` ni la cola en memoria.
- Soportar Plex, Emby o el plugin Subfin en este cambio.
- Migrar la biblioteca musical real ni desplegar Jellyfin.

## Decisions

1. **Trait `MusicProvider` con `Arc<dyn>` en lugar de enum o genéricos.** El proveedor se decide una vez al arrancar y debe poder sustituirse en tests con un fake. Un enum obligaría a añadir `match` en los 13 handlers; los genéricos propagarían parámetros de tipo por `AppContext` y por todas las firmas de test. `async_trait` ya está en `Cargo.toml`.
2. **Tipos neutrales en `src/provider/mod.rs`.** `Song`, `Album`, `Artist`, `Playlist` y `SearchResult` dejan de llevar atributos `serde` de Subsonic; cada adaptador mapea sus DTO. `Playlist` usa `song_count` (snake_case). Se reexportan temporalmente los tipos antiguos desde `src/subsonic.rs` para mantener los tests verdes durante la transición y se eliminan en el REFACTOR final.
3. **Reutilizar `SubsonicClient` como adaptador Navidrome sin reescribirlo.** Se implementa el trait encima de los métodos existentes (`search3`, `getPlaylists`, `getPlaylist`, `getAlbum`, `getArtistTopSongs`/`getArtistSongs`, `getAlbumList2`, `getArtists`, `getRandomSongs`). Es la opción de menor riesgo: la firma md5+salt, la API `1.16.1` y `stream_url` quedan intactos.
4. **API REST nativa de Jellyfin en lugar del plugin Subfin.** El plugin reduce código pero introduce una dependencia de terceros, requiere app-passwords y deja el control de firma/streaming fuera del bridge. La API nativa permite enviar el token en cabecera y decidir cómo se entrega el audio a Alexa. Alternativa considerada: Subfin, descartada por ahora.
5. **Ciclo de vida del token Jellyfin.** `POST /Users/AuthenticateByName` con cabeceras de cliente de Jellyfin; cachear `AccessToken` + `User.Id` en `RwLock<Option<Auth>>`; ante HTTP 401 invalidar, reautenticar una vez y repetir. Los errores se redactan para no imprimir tokens.
6. **Proxy de streaming en el bridge.** `GET /stream/:id` consulta al proveedor activo, añade `X-Emby-Token` en la petición saliente y reenvía `Content-Type`, `Content-Length`, `Accept-Ranges` y el header `Range`. Alternativas descartadas: devolver la URL de Jellyfin con `api_key` en query (filtra secretos a Alexa y a logs) y un 302 (depende de que Jellyfin tenga certículo público y expone la URL interna). Navidrome conserva su URL firmada actual.
7. **Factory único en el arranque.** `build_provider(&Config) -> Result<Arc<dyn MusicProvider>, ConfigError>` se llama desde `app_context()`. Una configuración incompleta falla antes de abrir el puerto, con un mensaje accionable.
8. **Estrategia de tests.** Fake `MusicProvider` para probar los handlers sin HTTP; servidor `TcpListener` simulado para cada adaptador; tests de paridad que alimentan el mismo dataset neutral a Navidrome y Jellyfin y comparan la respuesta Alexa; aserciones explícitas de que ninguna URL ni log contiene `api_key`/token. Sin dependencias de test nuevas.

## Risks / Trade-offs

- [Deriva de API entre Jellyfin 10.11 y 12] → verificar las rutas contra el OpenAPI oficial durante el paso GREEN y fijar tests de request exactos.
- [Transcodificación incompatible con Alexa AudioPlayer] → solicitar perfil estático/MP3 y validar con reproducción real en Echo.
- [Fuga de token por logs o URLs] → token solo en cabecera, errores redactados y test que inspecciona la URL devuelta.
- [Abuso de `/stream/:id` al ser público] → ID opaco, 404 para IDs inválidos, sin endpoints de listado; se puede añadir rate-limiting en una iteración posterior.
- [Superficie de cambio en ~53 tests] → migración por fases con reexports temporales y verificación de comandos completos tras cada paso.

## Migration Plan

1. Publicar `v0.2.3` con ambos adaptadores compilados y `MUSIC_PROVIDER=navidrome` en co1; verificar `/health`, `/webhook` sin firma → 401 y reproducción en Echo.
2. Levantar Jellyfin en staging con `MUSIC_PROVIDER=jellyfin` y ejecutar los mismos 10 flujos musicales.
3. Tras aceptación, cambiar solo la variable de entorno en co1. Rollback: volver a `MUSIC_PROVIDER=navidrome` y recrear `alexabridge`; no hay migración de datos ni cambios en el skill.

## Open Questions

- Confirmar durante el paso 8 si Jellyfin 10.11/12 expone `/Items/Random` o si requiere `sortBy=Random`; se resuelve consultando el OpenAPI y no altera los requisitos ni las tareas.
