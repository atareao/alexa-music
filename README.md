<div align="center">

<img src="assets/logo.svg" width="128" height="128" alt="alexa-music logo">

# alexa-music

**Puente autoalojado entre tu asistente Alexa y tu biblioteca de música personal (Navidrome o Jellyfin).**

Pide música en español a tu Echo y escúchala desde tu propio servidor. Sin suscripciones, sin nubes ajenas: tu música, tus datos, tu infraestructura.

[![CI](https://github.com/atareao/alexa-music/actions/workflows/ci.yml/badge.svg)](https://github.com/atareao/alexa-music/actions/workflows/ci.yml)
[![Release](https://github.com/atareao/alexa-music/actions/workflows/release.yml/badge.svg)](https://github.com/atareao/alexa-music/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/rust-1.88-orange?logo=rust)](https://www.rust-lang.org/)
[![GHCR](https://img.shields.io/badge/ghcr.io-atareao%2Falexa--music-blue?logo=docker)](https://github.com/atareao/alexa-music/pkgs/container/alexa-music)

</div>

---

`alexa-music` es un **bridge HTTP** escrito en Rust que se coloca entre una *Custom Skill* de Alexa y tu servidor de música. La skill habla con el bridge por HTTPS; el bridge traduce cada petición a la API de **[Navidrome](https://www.navidrome.org/)** (Subsonic/OpenSubsonic) o **[Jellyfin](https://jellyfin.org/)** y devuelve a Alexa una directiva `AudioPlayer.Play` con la URL de streaming correcta.

> [!NOTE]
> Esta herramienta **no** almacena ni reindexa tu música. Solo actúa como traductor entre el protocolo de Alexa y el de tu servidor. Toda la música sigue viviendo en tu Navidrome/Jellyfin.

## ✨ Qué puedes hacer

Habla con tu Echo invocando **«biblioteca musical»**:

| Le dices… | Intención | Resultado |
| --- | --- | --- |
| «biblioteca musical, pon la canción *Bohemian Rhapsody*» | `PlayMusicIntent` | Reproduce la primera coincidencia. |
| «biblioteca musical, pon la playlist *éxitos*» | `PlayPlaylistIntent` | Reproduce una lista de reproducción. |
| «biblioteca musical, pon música aleatoria» | `PlayRandomIntent` | Cola aleatoria de toda la biblioteca. |
| «biblioteca musical, pon música aleatoria de *Queen*» | `PlayRandomArtistIntent` | Cola aleatoria de un artista. |
| «biblioteca musical, pon música aleatoria de la playlist *fiesta*» | `PlayRandomPlaylistIntent` | Cola aleatoria de una lista. |
| «biblioteca musical, qué álbumes tengo» | `ListAlbumsIntent` | Enumera tus álbumes. |
| «biblioteca musical, qué artistas tengo» | `ListArtistsIntent` | Enumera tus artistas. |
| «biblioteca musical, qué playlists tengo» | `ListPlaylistsIntent` | Enumera tus listas. |
| «biblioteca musical, dime más» | `MoreListingIntent` | Página siguiente de cualquier listado. |

También funcionan los controles estándar: **pausa, reanudar, siguiente, anterior, detener, aleatorio on/off, ayuda**.

## 🧭 Arquitectura

```text
┌──────────────┐   HTTPS (JSON firmado)   ┌──────────────────────────┐
│  Dispositivo │ ───────────────────────▶ │      alexa-music         │
│  Amazon Echo │      /webhook            │      (Rust + axum)      │
│              │ ◀─────────────────────── │                          │
└──────┬───────┘   AudioPlayer.Play(url)   └────────────┬─────────────┘
       │                                                │
       │  GET /stream/:id  (audio/mpeg)                 │  API Subsonic
       │  ◀─────────────────────────────────────────────┤  o Jellyfin
       │                                                ▼
       │                                   ┌──────────────────────────┐
       └───────────── audio ───────────────│  Navidrome / Jellyfin    │
                                           │  (tu servidor de música) │
                                           └──────────────────────────┘
```

El bridge expone tres rutas públicas:

| Ruta | Método | Firma | Descripción |
| --- | --- | --- | --- |
| `/webhook` | `POST` | ✅ obligatoria | Punto de entrada de la skill Alexa. Verifica la firma RSA-SHA256. |
| `/stream/:id` | `GET` | — | Proxy autenticado al audio. Mantiene el token fuera de la URL que recibe Alexa y reenvía `Range` para el *seek*. |
| `/health` | `GET` | — | `{"status":"ok"}` para el healthcheck. |

## 📋 Requisitos

- Un servidor de música: **Navidrome** (Subsonic/OpenSubsonic) **o** **Jellyfin 10.11+**.
- Un host con **Docker/Podman** y acceso a Internet con **HTTPS público** (Alexa exige `https` y certificado de CA pública).
- Un **dominio** apuntando al bridge + un reverse proxy con TLS (Traefik, Caddy, nginx…).
- Una cuenta de desarrollador de Amazon (gratuita) para publicar la skill.

## 🚀 Inicio rápido (Docker)

**1. Descarga el compose y crea el fichero de entorno** (nunca versiones los secretos):

```bash
curl -O https://raw.githubusercontent.com/atareao/alexa-music/main/compose.yml
```

```bash
# alexabridge.env
MUSIC_PROVIDER=navidrome
NAVIDROME_URL=https://music.example.com
NAVIDROME_USER=alexa
NAVIDROME_PASSWORD=tu-password
ALEXA_SKILL_ID=amzn1.ask.skill.xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx
PORT=3000
RUST_LOG=info
```

**2. Ajusta el host de Traefik** en `compose.yml` (`traefik.http.routers.alexabridge.rule: Host(...)`) a tu dominio real.

**3. Levanta el servicio:**

```bash
docker compose up -d
docker compose ps        # debe mostrar (healthy)
curl -fsS https://alexa.example.com/health   # {"status":"ok"}
```

Para Jellyfin, cambia el proveedor y añade sus variables:

```bash
MUSIC_PROVIDER=jellyfin
JELLYFIN_URL=https://jellyfin.example.com
JELLYFIN_USER=alexa
JELLYFIN_PASSWORD=tu-password
PUBLIC_BASE_URL=https://alexa.example.com   # URL pública del bridge
```

## ⚙️ Configuración

Todas las variables se leen del entorno (o de un `env_file`).

| Variable | Proveedor | Obligatoria | Por defecto | Descripción |
| --- | --- | --- | --- | --- |
| `MUSIC_PROVIDER` | ambos | no | `navidrome` | `navidrome` o `jellyfin` (case-insensitive). |
| `NAVIDROME_URL` | Navidrome | sí¹ | — | Base URL de Navidrome (Subsonic). |
| `NAVIDROME_USER` | Navidrome | sí¹ | — | Usuario de Navidrome. |
| `NAVIDROME_PASSWORD` | Navidrome | sí¹ | — | Contraseña de Navidrome. |
| `JELLYFIN_URL` | Jellyfin | sí² | — | Base URL de Jellyfin. |
| `JELLYFIN_USER` | Jellyfin | sí² | — | Usuario de Jellyfin. |
| `JELLYFIN_PASSWORD` | Jellyfin | sí² | — | Contraseña de Jellyfin. |
| `PUBLIC_BASE_URL` | Jellyfin | sí² | — | URL HTTPS pública del bridge (sin ruta, p. ej. `https://alexa.example.com`). |
| `ALEXA_SKILL_ID` | ambos | no | — | Si se define, solo se aceptan peticiones de esa skill. |
| `PORT` | ambos | no | `3000` | Puerto interno de escucha. |
| `RUST_LOG` | ambos | no | `info` | Nivel de log (`tracing`). |
| `SKIP_SIGNATURE_VERIFICATION` | ambos | no | `false` | **Solo desarrollo.** Desactiva la verificación RSA. Nunca en producción. |

¹ Obligatorias solo si `MUSIC_PROVIDER=navidrome`. ² Obligatorias solo si `MUSIC_PROVIDER=jellyfin`.

> [!WARNING]
> En producción deja `SKIP_SIGNATURE_VERIFICATION` sin definir (equivale a `false`) y configura `ALEXA_SKILL_ID`. El bridge rechazará con **401** cualquier petición sin firma válida.

## 🗣️ Configurar la skill de Alexa (paso a paso)

Necesitas una *Custom Skill* en la [consola de Amazon Developer](https://developer.amazon.com/alexa/console/ask).

1. **Crea la skill.** *Create Skill* → nombre a tu gusto → idioma **Español (ES)** → modelo **Custom** → hosting **Provision your own**.
2. **Invocation Name.** En *Build → Invocation*, escribe exactamente `biblioteca musical` (así invocarás: «Alexa, abre biblioteca musical»).
3. **Importa el modelo de interacción.** *Build → JSON Editor* y pega el contenido de [`interaction_model.json`](./interaction_model.json). Esto define intents, slots y *sample utterances* en español. Pulsa **Save Model**.
4. **Activa Audio Player.** *Build → Interfaces → Audio Player* → **Enable**.
5. **Configura el endpoint.** *Build → Endpoint*:
   - Tipo: **HTTPS**.
   - Default Region: `https://TU-DOMINIO/webhook`.
   - Certificado: *«My development endpoint has a certificate from a trusted certificate authority»* (Let's Encrypt vale).
6. **Compila el modelo.** *Build → Build Model*. Espera a que termine.
7. **Copia el Skill ID.** En *Build → Endpoint* verás `amzn1.ask.skill.…`. Ponlo en `ALEXA_SKILL_ID` y recrea el contenedor.
8. **Prueba.** En la pestaña *Test* (modo *Development*) escribe «abre biblioteca musical» y luego «pon música aleatoria». En un Echo físico con la misma cuenta ya podrás invocarla por voz.

> [!IMPORTANT]
> `supportedInterfaces` (necesario para Audio Player) lo gestiona la propia consola de Alexa y **no** se incluye en `interaction_model.json`; no lo añadas a mano, la consola lo elimina al recompilar.

## 🐳 Despliegue en producción

### Docker Compose + Traefik

Usa [`compose.yml`](./compose.yml) como referencia: Traefik entra por la red externa `proxy.network` al puerto interno `3000`, con hardening (`read_only`, `cap_drop: ALL`, `no-new-privileges`). Define el host de tu dominio en las labels y listo.

```bash
docker compose up -d
```

### Podman / systemd (Quadlet)

Para hosts con Podman, usa [`alexabridge.container`](./alexabridge.container):

```bash
cp alexabridge.container ~/.config/containers/systemd/
systemctl --user daemon-reload
systemctl --user start alexabridge.service
```

### Actualizar a una nueva versión

```bash
docker compose pull alexabridge
docker compose up -d --force-recreate alexabridge
```

## 🛠️ Desarrollo local

Requiere **Rust 1.88+** (MSRV).

```bash
cargo run            # arranca en :3000 con las variables del entorno
cargo test           # suite completa
cargo clippy --all-targets -- -D warnings
cargo fmt -- --check
```

Para probar sin firma:

```bash
SKIP_SIGNATURE_VERIFICATION=true \
MUSIC_PROVIDER=navidrome NAVIDROME_URL=... NAVIDROME_USER=... NAVIDROME_PASSWORD=... \
cargo run
```

## 🧪 Calidad

- **146 tests** unitarios, de integración y de paridad Navidrome↔Jellyfin.
- CI en cada PR: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`.
- El release se publica automáticamente en GHCR al empujar un tag `vX.Y.Z`.

## 🔐 Seguridad

- **Verificación de firma RSA** de las peticiones de Alexa (certificado de Amazon, `SignatureCertChainUrl` + `Signature-256`).
- **Skill ID**: si defines `ALEXA_SKILL_ID`, se rechazan peticiones de otras skills.
- **Credenciales** de Navidrome/Jellyfin nunca aparecen en logs, respuestas ni en las URLs devueltas a Alexa.
- El token de Jellyfin se obtiene en el arranque y se refresca ante un `401`; la URL pública de audio es siempre `/stream/:id` del bridge.

## 🩺 Solución de problemas

<details>
<summary><strong>Alexa responde «No he reconocido esa solicitud»</strong></summary>

El intent no coincide con ningún handler. Comprueba que importaste bien [`interaction_model.json`](./interaction_model.json) y recompilaste el modelo.
</details>

<details>
<summary><strong>El webhook devuelve 401</strong></summary>

- Producción: la firma es obligatoria. Asegúrate de que el endpoint es `https`, con certificado de CA pública.
- Playlists que fallan solo en Jellyfin 10.11: resuelto en **v0.2.4** (se usa `GET /Items?includeItemTypes=Playlist` en lugar de `GET /Playlists`, que da 405).
</details>

<details>
<summary><strong>No suena nada aunque Alexa responde bien</strong></summary>

Comprueba que `GET https://TU-DOMINIO/stream/<id>` devuelve `200` con `content-type: audio/mpeg`. Si tu servidor no está accesible desde el bridge, revisa `NAVIDROME_URL` / `JELLYFIN_URL` y las credenciales.
</details>

<details>
<summary><strong>Jellyfin: «upstream request failed»</strong></summary>

Verifica que el bridge alcanza `JELLYFIN_URL`, que `JELLYFIN_USER`/`JELLYFIN_PASSWORD` son correctos y que `PUBLIC_BASE_URL` es exactamente la URL pública del bridge. Si Jellyfin vive en otra red (Tailscale, etc.), añade el mapeo con `extra_hosts` en el compose.
</details>

## 📚 Documentación

| Documento | Contenido |
| --- | --- |
| [`docs/music-providers.md`](docs/music-providers.md) | Adaptadores Navidrome y Jellyfin, endpoints y variables. |
| [`docs/deploy-co1.md`](docs/deploy-co1.md) | Despliegue con Docker + Dockge detrás de Traefik. |
| [`docs/cicd.md`](docs/cicd.md) | Pipelines de CI y publicación en GHCR. |
| [`docs/alexa-signature-playlists.md`](docs/alexa-signature-playlists.md) | Verificación de firma y playlists. |
| [`docs/biblioteca-musical-invocation.md`](docs/biblioteca-musical-invocation.md) | Configuración del invocation name. |
| [`docs/random-music.md`](docs/random-music.md) | Música aleatoria (biblioteca, artista, playlist). |
| [`docs/playlist-accent-normalization.md`](docs/playlist-accent-normalization.md) | Normalización de acentos en nombres de playlist. |

## 🛠️ Stack

Rust 1.88 · [axum](https://github.com/tokio-rs/axum) · [tokio](https://tokio.rs/) · [reqwest](https://github.com/seanmonstar/reqwest) · [rsa](https://github.com/RustCrypto/RSA) + [x509-parser](https://github.com/rusticata/x509-parser) · imagen multi-stage sobre Alpine.

---

<div align="center">

Hecho con 🔧 y 🎶 para escuchar tu propia música en tu propio servidor.

</div>
