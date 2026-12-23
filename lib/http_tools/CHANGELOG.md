# Changelog

All notable changes to this project will be documented in this file.

## [11.1.0] - 2026-12-23

### 🚀 Features

- *(router)* Rate limit by route and service
- *(guests)* Partial flag updates and per-user profile cache eviction
- *(guests)* Optional flagsEtag / ifMatch precondition on flag updates

### 🐛 Bug Fixes

- *(openrpc)* Correct the spec defects exposed by the generated snapshot
- *(webhooks)* Accept only literal secret tokens (GHSA-m7jm-697v-3345)

## [11.1.0-rc.4] - 2026-12-11

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.4

## [11.1.0-rc.3] - 2026-12-10

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.3

## [11.1.0-rc.2] - 2026-12-10

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.2

## [11.1.0-rc.1] - 2026-12-06

### 🚀 Features

- Per-guest flags and accepted-invitation enforcement

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.1

## [11.0.0] - 2026-12-05

### 🧪 Testing

- Keep the signer's debug output out of an assert message

### ⚙️ Miscellaneous Tasks

- Release version 11.0.0

## [11.0.0-rc.1] - 2026-12-05

### 🚀 Features

- *(http-tools)* Add ML-DSA verification on aws-lc-rs
- *(http-tools)* Add the closed list of accepted token signature algorithms
- *(config)* Let a provider pin its accepted signature algorithms
- *(api)* [**breaking**] Resolve the token algorithm from the provider's key set
- [**breaking**] Sign downstream profiles with Ed25519 and ML-DSA-65
- [**breaking**] Sign federation messages with Ed25519 and ML-DSA-65

### 🐛 Bug Fixes

- *(http-tools)* Report the Ed25519 reason before a missing -pq header

### 🚜 Refactor

- *(http-tools)* Share the compact JWS segment reader

### ⚙️ Miscellaneous Tasks

- Release version 11.0.0-rc.1

## [10.0.0] - 2026-11-30

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0

## [10.0.0-rc.1] - 2026-11-30

### 🚀 Features

- *(auth)* Add [auth.totp] requiredFor policy config (T10)
- *(auth)* Refuse Telegram login for TOTP-covered accounts (T22)

### 🚜 Refactor

- *(auth)* [**breaking**] Remove temporary JWT support

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0-rc.1

## [9.1.0] - 2026-11-24

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0

## [9.1.0-rc.1] - 2026-11-23

### 🚀 Features

- *(http-tools)* Sign and verify the downstream profile signature
- *(http-tools)* Verify downstream profile signatures with the gateway JWKS
- *(notifications)* Add the foundation for downstream email notifications
- *(profile-signing)* Merge develop and derive the signing keys from hmacSecrets
- *(http-tools)* Sign and verify federation peer requests
- *(federation)* Authenticate peer requests
- *(federation)* Add the peer HTTP client
- *(federation)* Accept peer handshakes
- *(federation)* Publish the role catalog
- *(federation)* Sign and verify the link state
- *(federation)* Sign and verify assertions
- *(federation)* Ask peers for grants
- *(federation)* Queue, push and apply tombstones
- *(profile)* Carry federated grants apart from local ones
- *(federation)* Answer and read guest-role vocabularies

### 🐛 Bug Fixes

- *(deps)* Upgrade opentelemetry to 0.33 and utoipa to 6

### 🚜 Refactor

- *(http-tools)* Take the key-derivation label as a parameter
- *(federation)* Make the assertion envelope payload-agnostic

### 🧪 Testing

- *(http-tools)* Add cross-language profile signature contract vectors
- *(federation)* Two-instance trust end to end

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0-rc.1

## [9.0.1-beta.5] - 2026-10-22

### 🚀 Features

- *(auth)* Gateway-hosted email login with OAuth 2.0 code + PKCE

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.5

## [9.0.1-beta.4] - 2026-10-14

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.4

## [9.0.1-beta.3] - 2026-09-22

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.3

## [9.0.1-beta.2] - 2026-09-21

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.2

## [9.0.1-beta.1] - 2026-08-28

### ⚙️ Miscellaneous Tasks

- Back-merge 9.0.0 release commit from main into develop
- Release version 9.0.1-beta.1

## [9.0.0] - 2026-08-12

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0

## [9.0.0-rc.13] - 2026-07-29

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.13

## [9.0.0-rc.12] - 2026-07-28

### 🐛 Bug Fixes

- *(router)* Forward downstream response headers by blocklist, not allowlist
- *(router)* Strip client-supplied x-mycelium-* headers before forwarding

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.12

## [9.0.0-rc.11] - 2026-07-23

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.11

## [9.0.0-rc.10] - 2026-07-23

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.10

## [9.0.0-rc.9] - 2026-07-22

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.9

## [9.0.0-rc.7] - 2026-07-17

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.7

## [9.0.0-rc.6] - 2026-07-16

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.6

## [9.0.0-rc.5] - 2026-07-13

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.5

## [9.0.0-rc.4] - 2026-07-13

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.4

## [9.0.0-rc.3] - 2026-07-12

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.3

## [9.0.0-rc.2] - 2026-07-12

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.2

## [9.0.0-rc.1] - 2026-07-12

### 🚀 Features

- *(config)* Add sane defaults to tuning knobs, rewrite example configs for beginners

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.1

## [8.3.1-rc.5] - 2026-05-03

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.5

## [8.3.1-rc.4] - 2026-04-30

### ⚙️ Miscellaneous Tasks

- Merge develop — release automation, crates.io publish, GHCR Docker workflow
- Release version 8.3.1-rc.4

## [8.3.1-rc.3] - 2026-04-27

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.3

## [8.3.1-rc.2] - 2026-04-26

### 🚀 Features

- *(router)* Add RFC 7239 Forwarded header compliance alongside X-Forwarded-For
- *(telegram)* Add Telegram IdP — link, login, webhook, encrypted config
- *(encryption)* Envelope encryption with per-tenant DEKs (v2 format)

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.2

## [8.3.1-rc.1] - 2026-04-15

### 🐛 Bug Fixes

- *(auth)* Add audience validation to JWT decoding and expiration to token queries

### 📚 Documentation

- Track changelog for version v8.3.1-rc.1

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.1
- Release version 8.3.1-rc.1

## [8.3.1-beta.5] - 2026-02-08

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-beta.5

## [8.3.1-beta.4] - 2026-02-05

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-beta.3
- Release version 8.3.1-beta.3
- Release version 8.3.1-beta.3
- Release version 8.3.1-beta.4

## [8.3.1-beta.2] - 2026-01-17

### ⚙️ Miscellaneous Tasks

- Release {{crate_name}} version 8.3.1-beta.1
- Release {{crate_name}} version 8.3.1-beta.2

## [8.3.0] - 2026-01-15

### ⚙️ Miscellaneous Tasks

- Release {{crate_name}} version 8.3.0

## [8.2.2-beta.2] - 2026-01-08

### ⚙️ Miscellaneous Tasks

- Release {{crate_name}} version 8.2.2-beta.2
- Release {{crate_name}} version 8.2.2-beta.2

## [8.2.2-beta.1] - 2026-01-06

### 💼 Other

- Turn individual packages versions as fully independent

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1] - 2026-01-06

### 🚀 Features

- Upgrade api and http tools to be more verbose on take traces metrics and logs

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.2.1-rc.4] - 2025-12-21

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1-rc.3] - 2025-12-18

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1-rc.2] - 2025-12-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1-rc.1] - 2025-12-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.0] - 2025-12-15

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-rc.5] - 2025-12-14

### 🚀 Features

- Replace the deprecated serde_yaml package by toml

### 🧪 Testing

- Translate settings example to toml

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-rc.4] - 2025-11-13

### 🐛 Bug Fixes

- Return the profile on fetch profile in gateway

### 🧪 Testing

- Implements the test for the profile decompression process

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.1.1-rc.2] - 2025-11-12

### 🚀 Features

- Implements the profile compression on send if by http header
- Create a proof test to check the compression rate

### 💼 Other

- Upgrade changelogs to mirror the beta.11 version

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.1.1-beta.11] - 2025-10-27

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.10] - 2025-09-22

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.1.1-beta.8] - 2025-09-22

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.7] - 2025-09-17

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.6] - 2025-09-17

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.5] - 2025-09-17

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.4] - 2025-09-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.3] - 2025-09-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.2] - 2025-09-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.1] - 2025-09-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.0] - 2025-09-13

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.33] - 2025-09-03

### ⚙️ Miscellaneous Tasks

- Release
- Release
- Release

## [8.0.1-beta.30] - 2025-08-26

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.29] - 2025-08-25

### 🐛 Bug Fixes

- Include account-type on re-exported types from http lib

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.28] - 2025-08-25

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.27] - 2025-08-25

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.26] - 2025-08-21

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.25] - 2025-08-21

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.23] - 2025-08-17

### 🚀 Features

- Include a restriction tag to filter mcp tools before routing it to mcp server

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.21] - 2025-08-11

### 🚀 Features

- Include the security group in downstream hequest header

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.20] - 2025-08-10

### 🚀 Features

- Increase the scope of re-exportated dtos from the myc-http-tools export of myc-core

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.18] - 2025-07-31

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.17] - 2025-07-30

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.16] - 2025-07-30

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.15] - 2025-07-30

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.14] - 2025-07-30

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.13] - 2025-07-29

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.12] - 2025-07-29

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.11] - 2025-07-29

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.10] - 2025-07-29

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.9] - 2025-07-28

### 🚀 Features

- *(mcp)* Finish the mcp server implementation

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.8] - 2025-07-14

### 💼 Other

- Move all cross dependencies of the project to the workspace definition

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.7] - 2025-07-11

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.6] - 2025-07-10

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.5] - 2025-07-09

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.4] - 2025-07-09

### 🚜 Refactor

- *(libs)* Move auxiliary libs to a dedicated directory

### ⚙️ Miscellaneous Tasks

- Release
- Release

<!-- generated by git-cliff -->
