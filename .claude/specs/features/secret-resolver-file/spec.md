# SecretResolver: file-based secrets and secret-value leak fixes

Source: https://github.com/LepistaBioinformatics/mycelium/issues/310

## Problem Statement

`SecretResolver<T>` (`lib/config/src/domain/dtos/secret_resolver.rs`) resolves a secret from a
literal value, an environment variable, or Vault. Vault needs a long-lived static token,
usually from `MYC_VAULT_TOKEN`. That token is never renewed or checked for expiry, and it shows
up in `/proc/<pid>/environ` and in the pod spec. Every deployment platform already hands secrets
to a process as files (Kubernetes Secret volumes, Docker/Swarm/Podman `/run/secrets`, systemd
`$CREDENTIALS_DIRECTORY`, Vault/OpenBao Agent templates and token sinks). The gateway cannot read
them.

Secret values also leak in two places:

- the env resolver's parse error includes the variable's value;
- `SecretResolver` derives `Debug`, so `{:?}` on any config struct prints literal secrets.

Prerequisite: GHSA-m7jm-697v-3345 (webhook secret tokens), fixed in `5f0b4b0f`
(MYC00052). It had to ship first, because a `file` variant would have widened it.

## Goals

- [ ] One resolver (`file`) covers Kubernetes, containers, systemd and agent-rendered secrets,
      with no bootstrap credential in the gateway.
- [ ] Rotated secret files apply without a restart.
- [ ] No error message or `Debug` output contains a resolved or literal secret value.
- [x] No API caller can make the gateway resolve `env`, `vault` or `file` on their behalf
      (GHSA-m7jm-697v-3345, `5f0b4b0f`).

## Out of Scope

| Item | Reason |
| --- | --- |
| Vault auth methods (Kubernetes, AppRole, JWT) and token renewal | Separate feature. With `file`, a Vault Agent token sink already gives a rotating token. |
| A KMS resolver (gateway decrypts ciphertext via a cloud KMS API) | Brings back a credential and ties the gateway to one provider. KMS belongs to the platform (for example, etcd encryption). |
| Refusing or warning on group/world-readable files | The Kubernetes Secret volume default is 0644 and Docker secrets are 0444. Refusing would break the default setups, and warning would be noise. The docs recommend `defaultMode: 0400` instead. |
| inotify / file watching | The file is read at each use (P1-3); the page cache makes that cheap. |
| A cache in front of Vault | Separate concern (Vault on the request path). |
| `rust/cleartext-transmission` (#47, Vault over http) | Dismissed by decision on 2026-12-23. |

---

## User Stories

### P1: Read a secret from a file ⭐ MVP

**User Story**: As an operator, I want to point any secret setting at a file, so that the
platform (K8s, Docker, systemd, an agent) delivers secrets and the gateway holds no credential.

**Acceptance Criteria**:

1. WHEN a setting is `{ file = "/abs/path" }` THEN the system SHALL resolve it to the file's
   content parsed as `T` (`FromStr`), in both `get_or_error` (sync) and `async_get_or_error`.
2. WHEN the path is relative THEN the system SHALL resolve it against `$CREDENTIALS_DIRECTORY`.
   WHEN that variable is unset or empty THEN it SHALL fail with an error naming the setting's
   path, not reading anything.
3. WHEN the file changes between two resolutions THEN the second SHALL return the new content.
   There is no cache: each resolution reads the file.
4. WHEN the content ends with `\n` or `\r\n` THEN the system SHALL trim exactly one line ending.
   Other whitespace is kept.
5. WHEN the file is larger than 64 KiB THEN the system SHALL fail without reading past the
   limit. It SHALL not read a FIFO or a device; only regular files, symlinks followed, as
   Kubernetes uses `..data` symlinks.
6. WHEN the content is not UTF-8, the file is missing or unreadable, or parsing as `T` fails
   THEN the error SHALL name the path and the cause (not found, permission denied, too large,
   not UTF-8, invalid value) and SHALL NOT contain any byte of the content.
7. WHEN `[vault.define].token` is `{ file = ... }` THEN Vault requests SHALL use the file's
   current content, so a Vault Agent token sink works. `config.rs` keeps refusing a `vault`
   resolver for the token and accepts `file`.
8. WHEN serialized (`Serialize`) THEN the variant SHALL round-trip as `{ "file": "<path>" }`,
   which is the TOML/JSON wire shape, `rename_all = "camelCase"`.

### P1: No secret values in errors or Debug ⭐ MVP

**User Story**: As an operator, I want logs and error messages never to contain secret values,
so that log access does not mean secret access.

**Acceptance Criteria**:

1. WHEN an env variable fails to parse as `T` THEN the error SHALL name the variable and the
   expected type, never its value. This applies to the sync and async paths, today around
   `secret_resolver.rs:84` and `:118`.
2. WHEN `SecretResolver::Value(_)` is formatted with `Debug` THEN the output SHALL be
   `Value(<redacted>)`. `Env(name)`, `Vault { path, key }` and `File(path)` SHALL print their
   reference, since these are not secret. This covers `VaultConfig`, `SmtpConfig`, `HttpSecret`
   and every struct that derives `Debug` over a resolver.
3. WHEN a test compares resolvers with `assert_eq!` THEN it SHALL still pass. `PartialEq` is
   unchanged; only the failure message is redacted.

### P1: Resolvers are operator-only ⭐ MVP

Done in GHSA-m7jm-697v-3345 (`5f0b4b0f`): webhook secrets take a literal token only (MYC00052).

### P2: Standalone mode honors `file` as an explicit override

**User Story**: As a standalone operator, I want a `file` resolver to override the
keyring/file/generate flow, like `env` does today.

**Acceptance Criteria**:

1. WHEN a standalone secret is configured as `{ file = ... }` THEN
   `resolve_standalone_secret` (`ports/api/src/override_standalone_secrets/`) SHALL use it and
   skip keyring, file and generation.
2. WHEN it is a bare `Value` THEN behavior SHALL stay as today (treated as not configured).

### P2: Documentation

**Acceptance Criteria**:

1. `docs/book/src/04-configuration.md` and `po/pt-BR.po` SHALL document `file`: absolute and
   relative paths, read on each use, trimming, size limit.
2. The docs SHALL include examples for:
   - a Kubernetes Secret volume (`defaultMode: 0400`, no `subPath`, which would block updates);
   - Docker secrets;
   - systemd `LoadCredential=` and `LoadCredentialEncrypted=`;
   - a Vault Agent token sink for `[vault.define].token`.
3. The docs SHALL fix the statement that the Vault token may come from Vault
   (`04-configuration.md:63`); the code refuses that.
4. The docs SHALL recommend `file` over `env` for production secrets and say why (environ,
   child processes, dumps).

---

## Decisions

- Size cap: 64 KiB (tokens, URLs and PEM chains fit).
- Relative path without `$CREDENTIALS_DIRECTORY`: an error, never the working directory.
- Files are read with blocking `std::fs` also on the async path: they are at most 64 KiB and
  usually on tmpfs; `lib/config` has no async runtime dependency.

## Gate

`cargo fmt --all -- --check`; workspace; `-p mycelium-api --features federation`;
postgres-only+rate-limit; standalone+rate-limit.
