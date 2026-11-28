# PLAN-008 — Abstracción multi-proveedor musical (Navidrome + Jellyfin)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Issue:** #57 — `✨ feat: soporte multi-proveedor musical (Navidrome + Jellyfin)`.  
**Rama:** `feature/music-provider-abstraction` desde `development`.  
**Change OpenSpec:** `openspec/changes/music-provider-abstraction/`.  
**Goal:** permitir `MUSIC_PROVIDER=navidrome|jellyfin` sin cambiar los intents de Alexa; Navidrome sigue siendo el proveedor por defecto en co1.

## Arquitectura

- `src/provider/mod.rs`: tipos neutrales (`Song`, `Album`, `Artist`, `Playlist`, `SearchResult`), `ProviderError` y trait `MusicProvider` con `async_trait`.
- `src/subsonic.rs`: adaptador Navidrome; DTO Subsonic (`Search3Result`, envelopes, `SubsonicApiError`) confinados aquí; reexport temporal de tipos para transición.
- `src/provider/jellyfin.rs`: adaptador Jellyfin REST nativo; token en `X-Emby-Token`, caché y refresh en 401.
- `src/config.rs`: nuevas variables `MUSIC_PROVIDER`, `JELLYFIN_URL`, `JELLYFIN_USER`, `JELLYFIN_PASSWORD`, `PUBLIC_BASE_URL`.
- `src/app.rs`: `AppContext.provider: Arc<dyn MusicProvider>` y ruta `GET /stream/:id`.
- `src/alexa.rs`: 13 handlers usando solo el trait; sin cambios en firma RSA, `sessionAttributes.listing` ni cola en memoria.

## Restricciones globales

- Issue de entrada #57; ninguna feature empieza sin issue.
- No modificar `interaction_model.json`, la verificación RSA ni el endpoint `/webhook`.
- `SKIP_SIGNATURE_VERIFICATION=false` en producción.
- Navidrome por defecto: cero cambios funcionales en co1.
- El token de Jellyfin nunca debe aparecer en logs, URLs públicas ni respuestas a Alexa.
- Commits gitmoji; PR a `development` y después a `main`; sin commits directos.
- Verificación obligatoria: `cargo test --quiet`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt -- --check`.

## File Structure

- `src/provider/mod.rs` — contrato y tipos neutrales.
- `src/provider/navidrome.rs` o reexport desde `src/subsonic.rs` — adaptador Subsonic.
- `src/provider/jellyfin.rs` — adaptador Jellyfin.
- `src/config.rs` — configuración y validación.
- `src/app.rs` — `AppContext` y ruta `/stream/:id`.
- `src/alexa.rs` — handlers desacoplados.
- `src/lib.rs` — reexport público del módulo `provider`.
- `tests/provider_test.rs` — tests de factory y contrato.
- `docs/music-providers.md` — documentación de la feature.
- `docs/deploy-co1.md` y `HANDOFF.md` — actualizaciones de despliegue/estado.

## Pasos

- [ ] Step 1: RED — tests de configuración (`MUSIC_PROVIDER`).
- [ ] Step 2: GREEN — `src/config.rs` validado.
- [ ] Step 3: RED — tests del trait y proveedor falso.
- [ ] Step 4: GREEN — `src/provider/mod.rs`.
- [ ] Step 5: RED — tests de paridad Navidrome.
- [ ] Step 6: GREEN — adaptador Navidrome tras el trait.
- [ ] Step 7: RED — tests del adaptador Jellyfin.
- [ ] Step 8: GREEN — `src/provider/jellyfin.rs`.
- [ ] Step 9: RED — tests de `/stream/:id` y URL sin secretos.
- [ ] Step 10: GREEN — proxy autenticado en `src/app.rs`.
- [ ] Step 11: REFACTOR — migrar 13 handlers y ~53 tests a `Arc<dyn MusicProvider>`.
- [ ] Step 12: Docs y release `v0.2.3`.
- [ ] Step 13: Auditoría `@rust-reviewer` y correcciones.
- [ ] Step 14: Deploy en co1 con Navidrome y prueba controlada con Jellyfin; verificar Echo.
- [ ] Step 15: Archivar OpenSpec y marcar plan como `PLAN-008-ARCHIVED.md`.

## Verificación final

- `cargo test --quiet` (objetivo: >= 110 tests en verde).
- `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt -- --check`.
- `/health` → `{"status":"ok"}`; POST sin firma a `/webhook` → 401.
- Reproducción real en Echo con `MUSIC_PROVIDER=navidrome` y, en staging, con `MUSIC_PROVIDER=jellyfin`.
- Sin credenciales de Jellyfin en logs ni en URLs devueltas a Alexa.

## Estado final

Pendiente de ejecución.
