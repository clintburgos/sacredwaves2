# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` | Yes |

## Threat Model & Local Workbench Boundaries

- **Loopback-Only HTTP Server:** `sacredwaves serve` binds strictly to `127.0.0.1` and serves an unauthenticated local HTTP/1.1 interface (`Access-Control-Allow-Origin: *`) intended for single-user desktop sessions. Do not expose `sacredwaves serve` via port-forwarding or reverse proxies to untrusted networks.
- **Upload & Request Limits:** HTTP headers are capped at 64 KiB (`MAX_HEADER_BYTES`) and HTTP request/upload bodies are capped at **50 MB** (`MAX_BODY_BYTES`).
- **Path & Slot Isolation:** Slot identifiers are restricted to `[A-Za-z0-9_-]{1,64}`. `/api/exports/<relpath>` downloads and `export:`/`fixture:` references canonicalize paths and reject traversal (`..`), backslashes, and paths escaping the configured `exports/` or `$SACREDWAVES_FIXTURES_DIR` directories.

## Media Decoding (`symphonia`) Disclosure

- `sacredwaves2` decodes `.wav`, `.m4a`, `.flac`, `.aif`/`.aiff`, and `.mp3` inputs via `hound` and `symphonia` (`0.5`), and may optionally invoke local `ffmpeg`/`afconvert` fallbacks when a container/codec fails primary decoding.
- Treat untrusted or malformed media files with standard parser caution; both CLI and Workbench decode arbitrary bytes up to the 50 MB HTTP upload limit before validating finite sample counts and sample rates.

## Reporting a Vulnerability

Please report security issues privately through GitHub Security Advisories on `clintburgos/sacredwaves2` rather than opening a public issue with exploit payloads. Include a minimal reproduction, affected version, and environment details.
