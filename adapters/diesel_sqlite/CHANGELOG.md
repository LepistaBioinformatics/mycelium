# Changelog

All notable changes to this project will be documented in this file.

## [11.1.0] - 2026-12-23

### 🚀 Features

- *(guests)* Partial flag updates and per-user profile cache eviction
- *(audit)* Record guest flag updates in the resource audit log
- *(guests)* Optional flagsEtag / ifMatch precondition on flag updates

### 🐛 Bug Fixes

- *(federation)* Revoke and evict only the guest whose flags changed

## [11.1.0-rc.4] - 2026-12-11

### 🚀 Features

- *(notifications)* Support file attachments on service emails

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
- *(auth)* [**breaking**] Make Provider::Internal a unit variant (T3)
- *(db)* [**breaking**] Drop identity_provider.password_hash on SQLite (T5)
- *(bootstrap)* Email ownership code for staff bootstrap (T7)
- *(auth)* [**breaking**] Remove magic link and legacy JWT-minting endpoints (T9)
- *(auth)* [**breaking**] Add hosted-login second-factor stage DTO (T15)
- *(auth)* [**breaking**] Persist the hosted-login second-factor stage (T16)
- *(auth)* [**breaking**] Remove email-confirmation activation
- *(db)* Add login tracking storage on SQLite (L6)
- *(login-tracking)* [**breaking**] Capture the login client context on hosted login (L11)

### 🐛 Bug Fixes

- *(auth)* Conditional write-back of accepted TOTP codes (T21b)

### 🚜 Refactor

- *(core)* [**breaking**] Rename PasswordHash to SecretHash (T1)

### 🧪 Testing

- *(auth)* Cover the SQLite hosted-login second-factor stage (T17)

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0-rc.1

## [9.1.0] - 2026-11-24

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0

## [9.1.0-rc.1] - 2026-11-23

### 🚀 Features

- *(notifications)* Add the delivery plumbing for service emails
- *(notifications)* Add dispatch storage, quota and the recipient policy
- *(notifications)* Send service emails through the gateway
- *(federation)* Audit federated resolutions
- *(federation)* Grant translation table
- *(error-codes)* Public listing and native codes without registration

### 🐛 Bug Fixes

- *(deps)* Move diesel to 2.4 to take the patched bundled SQLite
- *(sqlite)* Set created on the tenant management account link

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0-rc.1

## [9.0.1-beta.5] - 2026-10-22

### 🚀 Features

- *(auth)* Gateway-hosted email login with OAuth 2.0 code + PKCE
- *(webhook)* Let system managers check webhook execution events

### 🐛 Bug Fixes

- Make the tenant list tag filter match tags
- *(magic-link)* Cap failed code attempts to stop brute force
- *(auth)* Count hosted login email case variants as one address
- *(guest)* Accept only the caller's own pending invitation

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.5

## [9.0.1-beta.4] - 2026-10-14

### 🐛 Bug Fixes

- Bind tenant metadata and account type filters as SQL parameters

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.4

## [9.0.1-beta.3] - 2026-09-22

### 🚀 Features

- *(webhook)* Claim events exclusively, back off exponentially, terminate

### 🐛 Bug Fixes

- *(webhook)* Stop a stored JSON null in propagations panicking the dispatcher

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.3

## [9.0.1-beta.2] - 2026-09-21

### 🐛 Bug Fixes

- *(licensed_resources)* Drop the SQL log that printed the email in the clear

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

### 🐛 Bug Fixes

- *(encryption)* Self-heal missing system tenant DEK row
- *(encryption)* Make DEK provisioning idempotent under concurrency

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.6

## [9.0.0-rc.5] - 2026-07-13

### 🚀 Features

- *(audit)* Add immutable resource audit log for mycelium-internal writes

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.5

## [9.0.0-rc.4] - 2026-07-13

### 🚀 Features

- *(staff-bootstrap)* Autonomous web onboarding for the initial staff account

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

- *(diesel-sqlite)* Wire SqlAppModule shaku registration (SM-T17)
- *(standalone-mode)* Standalone config shape (SM-T23)
- *(standalone-mode)* Wire standalone initialize_modules end-to-end (SM-T24)

### 🐛 Bug Fixes

- *(security)* Pin diesel/lettre/crossbeam-epoch past known RUSTSECs
- *(standalone-mode)* Apply busy_timeout to the SQLite migration connection

### 🚜 Refactor

- *(adapters)* Extract SQLite backend into sibling diesel_sqlite crate

### ⚙️ Miscellaneous Tasks

- *(release)* Add missing CHANGELOG.md for diesel_sqlite/moka_cache
- Release version 9.0.0-rc.1

<!-- generated by git-cliff -->
