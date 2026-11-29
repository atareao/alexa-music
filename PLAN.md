# Multi-Provider Music Abstraction — Implementation Plan

## Goals
- Permit `MUSIC_PROVIDER=navidrome|jellyfin` without modifying Alexa intents, RSA verification or the `/webhook` endpoint.
- Keep Navidrome as the default provider in co1 (no functional changes to the production deployment).
- Expose a neutral `MusicProvider` trait (`src/provider/mod.rs`) with types `Song`, `Album`, `Artist`, `Playlist`, `SearchResult` and `ProviderError`.
- Add a Jellyfin adapter (`src/provider/jellyfin.rs`) using `X-Emby-Token` header, with token caching and refresh on 401.
- Add configuration variables `MUSIC_PROVIDER`, `JELLYFIN_URL`, `JELLYFIN_USER`, `JELLYFIN_PASSWORD`, `PUBLIC_BASE_URL` in `src/config.rs`.
- Wire the selected provider into `AppContext` (`src/app.rs`) and the `GET /stream/:id` route.
- Keep the 13 Alexa handlers in `src/alexa.rs` unchanged, relying only on the trait.
- Ensure Jellyfin credentials never appear in logs, public URLs or Alexa responses.

## Architectural Map
- `src/provider/mod.rs`: contract and neutral types, `MusicProvider` trait with `async_trait`.
- `src/provider/navidrome.rs` (re‑export from `src/subsonic.rs`): Subsonic‑style adapter for Navidrome; DTOs confined here.
- `src/provider/jellyfin.rs`: native Jellyfin REST adapter; token in `X-Emby-Token`, cache + refresh on 401.
- `src/config.rs`: new config fields `MUSIC_PROVIDER`, `JELLYFIN_URL`, `JELLYFIN_USER`, `JELLYFIN_PASSWORD`, `PUBLIC_BASE_URL` with validation.
- `src/app.rs`: `AppContext.provider: Arc<dyn MusicProvider>`; route `GET /stream/:id` delegates to the active provider.
- `src/alexa.rs`: 13 handlers using only the `MusicProvider` trait; no RSA or signature changes.
- `src/lib.rs`: public re‑export of the `provider` module.
- `tests/provider_test.rs`: factory and contract tests for the trait and both adapters.
- `docs/music-providers.md`: documentation of the feature, variables, and deployment notes.
- `HANDOFF.md` and `docs/deploy-co1.md`: deployment state and post‑merge checks.
- Navidrome remains default; Jellyfin is an opt‑in switch via env var.

## Specific Technical Tasks
### Task 1: CONFIG — Add `MUSIC_PROVIDER` and Jellyfin fields
- **Files:** `src/config.rs`
- **Actions:**
  - [ ] Add enum `MusicProviderKind { Navidrome, Jellyfin }` and parser that reads `MUSIC_PROVIDER` env var (default `navidrome`).
  - [ ] Add `JELLYFIN_URL`, `JELLYFIN_USER`, `JELLYFIN_PASSWORD` with validation (non‑empty when provider is Jellyfin).
  - [ ] Ensure `PUBLIC_BASE_URL` is available for stream URLs.

### Task 2: TRAIT — Implement `MusicProvider` trait
- **Files:** `src/provider/mod.rs`
- **Actions:**
  - [ ] Define neutral types `Song`, `Album`, `Artist`, `Playlist`, `SearchResult`.
  - [ ] Define `ProviderError` enum covering network, auth, and not‑found cases.
  - [ ] Trait methods: `search`, `get_album`, `get_artist`, `get_playlist`, `list_tracks` (async).

### Task 3: NAVIDROME ADAPTER — Confine DTOs, re‑export trait types
- **Files:** `src/provider/navidrome.rs` (re‑export from `src/subsonic.rs`)
- **Actions:**
  - [ ] Ensure all Subsonic DTOs (`Search3Result`, envelopes, `SubsonicApiError`) stay inside this file.
  - [ ] Re‑export the neutral types defined in `mod.rs` for compatibility.

### Task 4: JELLYFIN ADAPTER — REST native with token handling
- **Files:** `src/provider/jellyfin.rs`
- **Actions:**
  - [ ] Implement the `MusicProvider` trait using `reqwest` client.
  - [ ] Header `X-Emby-Token` for authentication.
  - [ ] Simple in‑memory cache; refresh on 401 status.

### Task 5: APP CONTEXT & ROUTE — Wire provider
- **Files:** `src/app.rs`
- **Actions:**
  - [ ] Add `pub provider: Arc<dyn MusicProvider>` to `AppContext`.
  - [ ] Construct provider at startup based on `MUSIC_PROVIDER` config.
  - [ ] Route `GET /stream/:id` forwards to `provider.stream(id)` (the stream endpoint).

### Task 6: ALEXA HANDLERS — Use trait only
- **Files:** `src/alexa.rs`
- **Actions:**
  - [ ] Verify that all 13 handlers call only trait methods; no direct Navidrome/Jellyfin calls.
  - [ ] Ensure `sessionAttributes.listing` usage remains unchanged.

### Task 7: TESTS — Factory, contract, and integration
- **Files:** `tests/provider_test.rs`
- **Actions:**
  - [ ] Add factory function that returns `Arc<dyn MusicProvider>` based on config.
  - [ ] Write unit tests for config parsing (happy path + invalid values).
  - [ ] Write integration tests that exercise both Navidrome and Jellyfin adapters against a real/test server (or mock).
  - [ ] Ensure `cargo test --quiet` passes with >= 110 tests green.

### Task 8: REFACTOR — Migrate handlers to trait
- **Files:** `src/alexa.rs`, `src/app.rs`
- **Actions:**
  - [ ] Replace any concrete provider references with `Arc<dyn MusicProvider>`.
  - [ ] Update all 13 handlers to go through the trait.

### Task 9: FINAL VERIFICATION
- **Actions:**
  - [ ] `cargo test --quiet` → >= 110 tests green.
  - [ ] `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt -- --check` clean.
  - [ ] `/health` → `{"status":"ok"}` HTTP 200.
  - [ ] POST without RSA signature to `/webhook` → HTTP 401 (verification active).
  - [ ] Reproduce real playback in Echo with `MUSIC_PROVIDER=navidrome`.
  - [ ] In staging, set `MUSIC_PROVIDER=jellyfin` and verify basic playback works; confirm no credentials leak in logs or URLs.

### Task 10: DOCS & RELEASE
- **Files:** `docs/music-providers.md`, `HANDOFF.md`, `docs/deploy-co1.md`
- **Actions:**
  - [ ] Document new env vars, provider switch, and stream endpoint.
  - [ ] Update `HANDOFF.md` with final status and pending items.
  - [ ] Create release `v0.2.3` and tag.

## Verification criteria
- `cargo test --quiet` passes with at least 110 tests green.
- `cargo check`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt -- --check` produce no warnings or formatting differences.
- `/health` endpoint returns `{"status":"ok"}` with HTTP 200.
- POST request without RSA signature to `/webhook` returns HTTP 401 (signature verification still enforced).
- Real Echo playback with `MUSIC_PROVIDER=navidrome` works end‑to‑end (playback started, no `no playlist matched` or 401).
- Staging with `MUSIC_PROVIDER=jellyfin` can be toggled and basic playback succeeds; Jellyfin credentials do not appear in logs or returned URLs.
- No changes to `interaction_model.json`, RSA verification code, or `/webhook` handler.

## Current Status / Pending items (referencing PLAN-008 and HANDOFF.md)
- **Completed:** All steps 1‑13 of PLAN-008 are checked (`[x]`), including config, trait, Navidrome adapter, Jellyfin adapter, app wiring, handler refactor, tests, and audit by `@rust-reviewer` (✅ approved). 145 tests green; `cargo check`, `clippy`, `fmt` clean.
- **Pending (from HANDOFF.md):**
  - Step 14: Deploy en co1 with Navidrome and test controlled Jellyfin in staging; verify Echo.
  - Step 15: Archive OpenSpec and rename PLAN-008 to `PLAN-008-ARCHIVED.md`.
- **Current branch:** `feature/music-provider-abstraction` (commits `3df2e3d`, `854ae7c`, `e5cd8c1`, `6c7a1f1`, `a256b12`, `362e00a`, `187a7d2`, `5f3cc4f`).
- **Release target:** `v0.2.3` after successful co1 deployment and Jellyfin staging test.
- **Issues linked:** #57 (feat multi‑provider), #44 (fix acentos, already closed), #52 (random music, PLAN-005 archived).
- **Documentation updates needed:** `docs/music-providers.md` (new env vars), `HANDOFF.md` (final state after step 15), `docs/deploy-co1.md` (optional refresh if Jellyfin config added).
