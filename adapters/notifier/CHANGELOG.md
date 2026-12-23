# Changelog

All notable changes to this project will be documented in this file.

## [11.1.0-rc.4] - 2026-12-11

### 🚀 Features

- *(notifications)* Support file attachments on service emails

### 🧪 Testing

- *(notifier)* Add attachments to local-transport message fixtures

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.4

## [11.1.0-rc.3] - 2026-12-10

### 🚀 Features

- *(notifier)* Allow SMTP relays without authentication

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.3

## [11.1.0-rc.2] - 2026-12-10

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.2

## [11.1.0-rc.1] - 2026-12-06

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.1

## [11.0.0] - 2026-12-05

### ⚙️ Miscellaneous Tasks

- Release version 11.0.0

## [11.0.0-rc.1] - 2026-12-05

### ⚙️ Miscellaneous Tasks

- Release version 11.0.0-rc.1

## [10.0.0] - 2026-11-30

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0

## [10.0.0-rc.1] - 2026-11-30

### 🚀 Features

- *(auth)* [**breaking**] Remove password login and password reset (T2)
- *(auth)* [**breaking**] Remove magic link and legacy JWT-minting endpoints (T9)

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0-rc.1

## [9.1.0] - 2026-11-24

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0

## [9.1.0-rc.1] - 2026-11-23

### 🚀 Features

- *(notifications)* Add the delivery plumbing for service emails

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0-rc.1

## [9.0.1-beta.5] - 2026-10-22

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

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.12

## [9.0.0-rc.11] - 2026-07-23

### 🚀 Features

- *(notifier)* Support STARTTLS for SMTP (port 587 providers like ACS, O365)

### 📚 Documentation

- *(notifier)* Address review — note hint's OpenSSL-string dependency and port-25 default

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.11

## [9.0.0-rc.10] - 2026-07-23

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.10

## [9.0.0-rc.9] - 2026-07-22

### 🚀 Features

- *(postgres-only)* Add third build mode (Postgres KV cache, no Redis)

### 🚜 Refactor

- *(features)* Rename `postgres-backend` feature to `full`

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.9

## [9.0.0-rc.7] - 2026-07-17

### 🚀 Features

- *(notifier)* Human-friendly stub email render + wire file transport (#169)

### 🚜 Refactor

- *(notifier)* Address DeepSeek review on #173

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

- *(standalone-mode)* Add local email transport (SM-T20, SM-T21)
- *(standalone-mode)* Wire standalone initialize_modules end-to-end (SM-T24)
- *(standalone-mode)* Opt-in real SMTP for standalone (SM-T29, closes SM-R8)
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

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.2

## [8.3.1-rc.1] - 2026-04-15

### 🚀 Features

- *(auth)* Implement magic link passwordless login (M3 GT0–GT7)

### 🐛 Bug Fixes

- Replace panics with MappedErrors propagation in notifier, settings, and service routing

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

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.2.1-rc.4] - 2025-12-21

### 🐛 Bug Fixes

- Solve vulnerable dependencies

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

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-rc.4] - 2025-11-13

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.1.1-rc.2] - 2025-11-12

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

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.21] - 2025-08-11

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.20] - 2025-08-10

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

## [8.0.1-beta.2] - 2025-07-06

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.1] - 2025-06-30

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.0] - 2025-06-27

### 🚀 Features

- *(connection-strings)* Replace the multi-type connection strings by a single user-related connection string

### ⚙️ Miscellaneous Tasks

- Release

## [7.13.3] - 2025-06-22

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [7.13.1] - 2025-06-12

### ⚙️ Miscellaneous Tasks

- Release

## [7.13.0] - 2025-06-07

### ⚙️ Miscellaneous Tasks

- Release

## [7.12.0] - 2025-05-12

### ⚙️ Miscellaneous Tasks

- Release
- Release
- Release

## [7.10.0] - 2025-05-03

### ⚙️ Miscellaneous Tasks

- Release

## [7.9.2] - 2025-04-27

### 💼 Other

- *(git-cliff)* Upgrade all workspace packages
- *(git-cliff)* Upgrade all workspace packages

### ⚙️ Miscellaneous Tasks

- Release
- Release
- Release

## [7.9.0] - 2025-04-23

### 🚀 Features

- *(git-cliff)* Introduce the git-cliff fot project changelog management
- *(git-cliff)* Track version upgrading into changelogs

### 💼 Other

- 7.8.1 → 7.8.2.dev1 [skip-ci]
- *(bump)* Manual fix the package version

### ⚙️ Miscellaneous Tasks

- Release

## [7.8.2] - 2025-04-22

### 💼 Other

- 7.8.1 → 7.8.2.dev1 [skip-ci]
- 7.8.2.dev1 → 8.0.0.dev2 [skip-ci]
- Upgrade version scheme to adequate to semver

### ⚙️ Miscellaneous Tasks

- Fix version of commitizen

## [7.8.1] - 2025-04-22

### 💼 Other

- 7.8.0 → 7.8.1 [skip-ci]

## [7.8.0] - 2025-04-22

### 💼 Other

- 7.7.13 → 7.8.0 [skip-ci]

## [7.7.13] - 2025-04-01

### 💼 Other

- 7.7.12 → 7.7.13 [skip-ci]

## [7.7.12] - 2025-03-30

### 💼 Other

- 7.7.9 → 7.7.10 [skip-ci]
- 7.7.10 → 7.7.11 [skip-ci]
- 7.7.11 → 7.7.12 [skip-ci]

## [7.7.9] - 2025-03-29

### 💼 Other

- 7.7.8 → 7.7.9 [skip-ci]

## [7.7.8] - 2025-03-29

### 💼 Other

- 7.7.7 → 7.7.8 [skip-ci]

## [7.7.7] - 2025-03-28

### 💼 Other

- 7.7.6 → 7.7.7 [skip-ci]

## [7.7.6] - 2025-03-28

### 💼 Other

- 7.7.5 → 7.7.6 [skip-ci]

## [7.7.5] - 2025-03-27

### 💼 Other

- 7.7.4 → 7.7.5 [skip-ci]

## [7.7.4] - 2025-03-27

### 💼 Other

- 7.7.3 → 7.7.4 [skip-ci]

## [7.7.3] - 2025-03-26

### 💼 Other

- 7.7.2 → 7.7.3 [skip-ci]

## [7.7.2] - 2025-03-26

### 💼 Other

- 7.7.1 → 7.7.2 [skip-ci]

## [7.7.1] - 2025-03-26

### 💼 Other

- 7.7.0 → 7.7.1 [skip-ci]

## [7.7.0] - 2025-03-26

### 💼 Other

- 7.6.0 → 7.7.0 [skip-ci]

## [7.6.0] - 2025-03-14

### 💼 Other

- 7.5.11 → 7.6.0 [skip-ci]

## [7.5.11] - 2025-03-10

### 💼 Other

- 7.5.10 → 7.5.11 [skip-ci]

## [7.5.10] - 2025-03-10

### 🚀 Features

- Remove the redis dependency from notifier system and replace by postgres dependency

### 💼 Other

- 7.5.9 → 7.5.10 [skip-ci]

## [7.5.9] - 2025-03-10

### 🚀 Features

- Implements a ping test to the email dispatcher initialization

### 💼 Other

- 7.5.8 → 7.5.9 [skip-ci]

## [7.5.8] - 2025-03-06

### 💼 Other

- 7.5.7 → 7.5.8 [skip-ci]

## [7.5.7] - 2025-03-04

### 💼 Other

- 7.5.6 → 7.5.7 [skip-ci]

## [7.5.6] - 2025-03-04

### 💼 Other

- 7.5.5 → 7.5.6 [skip-ci]

## [7.5.5] - 2025-03-01

### 💼 Other

- 7.5.4 → 7.5.5 [skip-ci]

## [7.5.4] - 2025-02-26

### 💼 Other

- 7.5.3 → 7.5.4 [skip-ci]

## [7.5.3] - 2025-02-19

### 💼 Other

- 7.5.2 → 7.5.3 [skip-ci]

## [7.5.2] - 2025-02-19

### 💼 Other

- 7.5.1 → 7.5.2 [skip-ci]

## [7.5.1] - 2025-02-18

### 💼 Other

- 7.5.0 → 7.5.1 [skip-ci]

## [7.5.0] - 2025-02-16

### 🚀 Features

- Replace the smtp direct sender by a scheduler sender
- Implements the prisma adapter to create new connection string tokens and remove unused imports from native-errors in endpoints
- Implements the secrets collection from vault
- Turn the cert and key pem loading to use secret-resolver
- Wip - review the guest system
- Refactor the mycelium notifier to move the redis config init to a shared module
- Wip - implements the key profile persistence to the redis database

### 🐛 Bug Fixes

- Fix the email consumption queue processor
- Fix the email processing counter and fix the child role invitation use-case to avoid guest to different roles that the target one

### 💼 Other

- 5.0.8 → 6.0.0 [skip-ci]
- 6.0.0 → 6.1.0 [skip-ci]
- 6.1.0 → 6.2.0 [skip-ci]
- 6.2.0 → 6.3.0 [skip-ci]
- 6.3.0 → 6.4.0 [skip-ci]
- 6.4.0 → 6.5.0 [skip-ci]
- 6.5.0 → 6.6.0 [skip-ci]
- 6.6.0 → 7.0.0 [skip-ci]
- 7.0.0 → 7.1.0 [skip-ci]
- 7.1.0 → 7.2.0 [skip-ci]
- 7.2.0 → 7.3.0 [skip-ci]
- 7.3.0 → 7.4.0 [skip-ci]
- 7.4.0 → 7.5.0 [skip-ci]

### 🚜 Refactor

- Refactor the mycelium smtp to be a general purpose notifier
- Move the email sender to a dedicated module shared between use-cases and create a new mapped-error-to-http-response mapping handled
- Rename the env-or-value functionality by secret-resolver
- Refactor project to inject notifier module instead instance along the api port
- Split notifier models to a dedicated submodules and initialize the kv lib

<!-- generated by git-cliff -->
