# Tareas: Abstracción multi-proveedor musical

> Seguir RED → GREEN → REFACTOR. Comandos obligatorios tras cada GREEN: `cargo test --quiet`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt -- --check`.

- [x] 1. RED: tests de `Config::from_env_source` para `MUSIC_PROVIDER` (default, inválido, Jellyfin incompleto). Ejecutar `cargo test --quiet` y verificar fallo.
- [x] 2. GREEN: añadir campos y validación en `src/config.rs`. Verificar tests en verde.
- [x] 3. RED: tests del trait `MusicProvider` y del factory con un proveedor falso en `src/provider/mod.rs`. Ejecutar tests y verificar fallo.
- [x] 4. GREEN: definir tipos neutrales, `ProviderError`, trait y factory. `cargo check` en verde.
- [x] 5. RED: tests de paridad del adaptador Navidrome (firma, URLs y mapeo de los 10 endpoints) moviendo/adjuntando los tests actuales de `src/subsonic.rs`.
- [x] 6. GREEN: implementar `MusicProvider` para `SubsonicClient`, reexportar tipos antiguos y mantener `stream_url` idéntico.
- [x] 7. RED: tests del adaptador Jellyfin con servidor HTTP simulado: login/401, búsqueda, listados paginados, random, playlist songs, mapeo DTO.
- [x] 8. GREEN: implementar `src/provider/jellyfin.rs` verificando rutas contra el OpenAPI de Jellyfin 10.11/12.
- [x] 9. RED: tests de la ruta `GET /stream/:id` y de la URL sin secretos en `src/app.rs`/`src/alexa.rs`.
- [x] 10. GREEN: ruta de proxy con `reqwest`, cabeceras de rango y factory en `AppContext`.
- [x] 11. REFACTOR: migrar los 13 handlers y los ~53 tests a `Arc<dyn MusicProvider>`; eliminar reexports temporales.
- [x] 12. Docs: `docs/music-providers.md`, actualizar `docs/deploy-co1.md` y `HANDOFF.md`.
- [x] 13. Auditoría con `@rust-reviewer`; corregir hallazgos y repetir comandos. 145 tests en verde; ✅ APROBADA.
- [x] 14. Release `v0.2.3`, PR a `development` y `main`, deploy en co1 con `MUSIC_PROVIDER=navidrome`, verificar `/health`, `/webhook` 401 y Echo; después probar Jellyfin en entorno de staging.
- [x] 15. Archivar el change con `openspec archive music-provider-abstraction`.
