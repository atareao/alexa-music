# Cambio: Abstracción multi-proveedor musical (Navidrome + Jellyfin)

## Why
El bridge está acoplado a la API Subsonic de Navidrome (`src/subsonic.rs`, 10 endpoints, tipos `Song`/`Album`/`Artist`/`Playlist`, firma md5+salt). El usuario ya tiene Jellyfin 10.11/12 y quiere migrar sin romper el skill validado en co1 (`v0.2.2`). Una abstracción permite seleccionar proveedor por configuración, probar Jellyfin en paralelo y hacer rollback sin recompilar ni reimportar el modelo de Alexa.

## What Changes
- Nuevo módulo `src/provider/mod.rs` con tipos neutrales, `ProviderError` y el trait `MusicProvider` (`async_trait`, `Send + Sync`).
- `src/subsonic.rs` pasa a ser el adaptador Navidrome; los DTO de Subsonic quedan confinados en él y se reexportan los tipos antiguos durante la transición.
- Nuevo adaptador `src/provider/jellyfin.rs` usando la REST API nativa de Jellyfin con token en la cabecera `X-Emby-Token`.
- `src/config.rs`: `MUSIC_PROVIDER` (por defecto `navidrome`), `JELLYFIN_URL`, `JELLYFIN_USER`, `JELLYFIN_PASSWORD`, `PUBLIC_BASE_URL`.
- `src/app.rs`: `AppContext.provider: Arc<dyn MusicProvider>` y nueva ruta `GET /stream/:id` que hace proxy autenticado a Jellyfin (el token solo vive en el servidor).
- `src/alexa.rs`: los 13 handlers dejan de llamar a `ctx.subsonic` y pasan a `ctx.provider`.
- Tests de paridad de ambos adaptadores, factory de configuración y dispatch agnóstico.
- Documentación: `docs/music-providers.md` y actualización de `docs/deploy-co1.md` y `HANDOFF.md`.

## Impact
- Sin cambios en `interaction_model.json`, verificación RSA, `sessionAttributes.listing` ni la cola de reproducción en memoria.
- Las variables `NAVIDROME_*` no cambian; por defecto co1 sigue idéntico.
- Requiere release `v0.2.3` y deploy controlado; Jellyfin queda detrás de una variable de entorno.
- Se añade un endpoint público `/stream/:id` con ID opaco: revisar posible abuso y limitar a IDs válidos del proveedor.

## Riesgos
- El token de Jellyfin caduca: refrescar automáticamente ante HTTP 401.
- El streaming de Jellyfin puede transcodificar: fijar perfil estático/MP3 compatible con Alexa AudioPlayer.
- Alexa exige HTTPS con certificado público: `PUBLIC_BASE_URL` debe apuntar al reverse proxy (`https://alexa.territoriolinux.es`).
- Se descarta el plugin Subfin: se prefiere la API nativa para control, seguridad y mantenimiento.
