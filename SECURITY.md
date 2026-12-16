# Security Policy

## Supported versions

| Version | Status |
|---|---|
| 1.7.x | Supported |
| 1.6.x and earlier | Best effort; upgrade recommended |

## Reporting a vulnerability

Please report suspected vulnerabilities privately to the maintainers before public disclosure.
If the repository has GitHub Security Advisories enabled, use **Security → Report a vulnerability**;
otherwise contact the maintainer listed on the repository profile.

Include: affected version/commit, impact, reproduction steps, and any suggested fix.
We aim to acknowledge within a few business days.

## Deployment hardening checklist

- Set `auth.api_token` and/or JWT secret (`M7S_JWT_SECRET`); never run admin APIs open on a public network.
- Put TLS in front of HTTP/HLS/WebRTC/WebTransport (or configure TLS listeners) and secure RTMPS/WSS.
- Keep `config/*.toml` secrets out of git (`config/cert.pem`, `config/key.pem` are ignored).
- Restrict `/api/*`, `/v6/api/*`, `/config/*` to trusted networks; `/config*` write operations require admin.
- Set `M7S_MAX_CONNECTIONS` to protect against connection exhaustion where appropriate.
- Run as an unprivileged user; do not grant `CAP_NET_RAW` unless tcpdump is explicitly required.
- Keep dependencies updated; see `docs/LICENSE_AUDIT_2026-12-13.md` and `cargo audit` (where available).
- Review `docs/API_UNSUPPORTED_2026-12-13.md`: `/debug/api/tcpdump` is intentionally 501.

## Known limitations relevant to security

- Built-in auth supports API token, JWT, publish key, signed URLs, RBAC and audit; it is not a
  hardened multi-tenant billing system.
- `PUT /config/{plugin}` writes the TOML config file you launched with; ensure that path is writable
  only by the service account.
- RTSP/GB28181/ONVIF/SRT parsers are covered by unit/integration tests but have not received a
  third-party security audit.
