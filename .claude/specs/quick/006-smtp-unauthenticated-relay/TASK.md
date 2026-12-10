# 006 — SMTP: send through a relay without authentication

**Type:** feature (quick mode) — issue #276

## Problem

`[smtp]` always authenticated: `username`/`password` were required and `build_transport` always
set lettre credentials, so lettre ran `AUTH` and failed against relays that do not advertise it
(e.g. a Microsoft 365 inbound connector authorizing the sender by IP on port 25).

## Change

- `SmtpConfig.username` / `password` become `Option<SecretResolver<String>>` (`#[serde(default)]`).
- `build_transport` sets credentials only when both are present; exactly one is a config error.
- Existing configs (both set) keep working unchanged.
- Docs: `04-configuration.md` `[smtp]` section (security option + unauthenticated relay, port 25
  needs `security = "starttls"`), the three example configs, pt-BR catalog.

## Verification

- Unit tests in `smtp_config.rs`: both set → credentials, neither → none, only one → error.
- Full gateway gate.
