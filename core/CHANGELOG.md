# Changelog

All notable changes to this project will be documented in this file.

## [11.1.0] - 2026-12-23

### 🚀 Features

- *(router)* Rate limit by route and service
- *(guests)* Partial flag updates and per-user profile cache eviction
- *(audit)* Record guest flag updates in the resource audit log
- *(guests)* Optional flagsEtag / ifMatch precondition on flag updates

### 🐛 Bug Fixes

- *(guests)* Map MYC00045 to invalid params and correct flag-update docs
- *(login)* Evict the cached profile when a login activates the user
- *(federation)* Revoke and evict only the guest whose flags changed
- *(openrpc)* Correct the spec defects exposed by the generated snapshot
- *(security)* Always set Secure on hosted login cookies; stop printing secrets in tests
- *(webhooks)* Accept only literal secret tokens (GHSA-m7jm-697v-3345)

## [11.1.0-rc.4] - 2026-12-11

### 🚀 Features

- *(notifications)* Support file attachments on service emails

### 🐛 Bug Fixes

- *(notifications)* Refuse invisible characters in attachment names

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.4

## [11.1.0-rc.3] - 2026-12-10

### ⚙️ Miscellaneous Tasks

- Release version 11.1.0-rc.3

## [11.1.0-rc.2] - 2026-12-10

### 🐛 Bug Fixes

- *(notifications)* Stop requiring account approval for notification issuers (#273)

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

### 🚀 Features

- *(config)* Add the postQuantumSignatures switch
- [**breaking**] Sign downstream profiles with Ed25519 and ML-DSA-65
- [**breaking**] Sign federation messages with Ed25519 and ML-DSA-65

### 🐛 Bug Fixes

- *(federation)* Record only peer keys whose kid is a key version

### 💼 Other

- *(deps)* Move core and lib/config from ring to aws-lc-rs

### ⚙️ Miscellaneous Tasks

- Release version 11.0.0-rc.1

## [10.0.0] - 2026-11-30

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0

## [10.0.0-rc.1] - 2026-11-30

### 🚀 Features

- *(auth)* [**breaking**] Remove password login and password reset (T2)
- *(auth)* [**breaking**] Make Provider::Internal a unit variant (T3)
- *(cli)* [**breaking**] Remove accounts create-seed-account (T6)
- *(bootstrap)* Email ownership code for staff bootstrap (T7)
- *(auth)* [**breaking**] Remove magic link and legacy JWT-minting endpoints (T9)
- *(auth)* Add [auth.totp] requiredFor policy config (T10)
- *(auth)* Evaluate the TOTP requirement of a user (T11)
- *(auth)* [**breaking**] Refuse disabling TOTP required by policy (T14)
- *(auth)* [**breaking**] Add hosted-login second-factor stage DTO (T15)
- *(auth)* [**breaking**] Persist the hosted-login second-factor stage (T16)
- *(auth)* [**breaking**] Decide the hosted-login second-factor stage at /code (T18)
- *(auth)* Prepare the hosted-login TOTP enrollment secret (T19)
- *(auth)* Verify the hosted-login TOTP second factor (T20)
- *(auth)* Hosted-login TOTP pages and routes (T21)
- *(auth)* Refuse replayed TOTP codes (T21b)
- *(auth)* Refuse Telegram login for TOTP-covered accounts (T22)
- *(staff)* Reset another user's TOTP (T23)
- *(auth)* [**breaking**] Remove email-confirmation activation
- *(core)* Add login tracking DTOs (L2)
- *(core)* Add [core.loginTracking] config (L3)
- *(core)* Add login tracking ports (L4)
- *(db)* Add login tracking storage on Postgres (L5)
- *(login-tracking)* Decide whether a login comes from a known device (L8)
- *(login-tracking)* Email users about sign-ins from new devices (L9)
- *(login-tracking)* Register logins and alert on new devices (L10)
- *(login-tracking)* [**breaking**] Capture the login client context on hosted login (L11)
- *(login-tracking)* Record hosted and federation-link logins (L12)
- *(login-tracking)* Record Telegram logins (L13)
- *(login-tracking)* List own login activity (L15)

### 🐛 Bug Fixes

- *(auth)* Conditional write-back of accepted TOTP codes (T21b)
- *(auth)* Activate users when hosted login proves their email
- *(login-tracking)* Decide the new-device alert before marking the device known (L10)

### 🚜 Refactor

- *(core)* [**breaking**] Rename PasswordHash to SecretHash (T1)
- *(auth)* [**breaking**] Extract shared TOTP primitives (T12)

### ⚙️ Miscellaneous Tasks

- Release version 10.0.0-rc.1

## [9.1.0] - 2026-11-24

### ⚙️ Miscellaneous Tasks

- Release version 9.1.0

## [9.1.0-rc.1] - 2026-11-23

### 🚀 Features

- *(core)* Add profile signature types and signing configuration
- *(core)* Add the profile JWKS cache lifetime setting
- *(notifications)* Add the foundation for downstream email notifications
- *(profile-signing)* Merge develop and derive the signing keys from hmacSecrets
- *(notifications)* Issue notification-scoped connection strings
- *(notifications)* Add the delivery plumbing for service emails
- *(notifications)* Add dispatch storage, quota and the recipient policy
- *(notifications)* Send service emails through the gateway
- *(core)* Add the instance settings updating port
- *(federation)* Mint a stable instance id
- *(federation)* Add the core.federation config section
- *(federation)* Describe the instance
- *(federation)* Serve the instance self-description
- *(federation)* Toggle federation at runtime behind the config guard
- *(federation)* Add peer and policy types
- *(federation)* Add peer and request-nonce ports
- *(federation)* Authenticate peer requests
- *(federation)* Add the peer HTTP client
- *(federation)* Handshake with a declared peer
- *(federation)* Add the per-peer circuit breaker
- *(federation)* Run the peer health dispatcher
- *(federation)* Quarantine peers and stop federation
- *(rpc)* Add the federation staff scope
- *(federation)* Publish the role catalog
- *(federation)* Refresh a peer's keys on an unknown key id
- *(federation)* Identity link DTOs
- *(federation)* Identity link ports
- *(federation)* Start an identity link
- *(federation)* Consumer linking pages
- *(federation)* Send linking users through the hosted login
- *(federation)* Confirm a link on the issuer
- *(federation)* Complete a link on the issuer
- *(federation)* Accept link confirmations
- *(federation)* Revoke identity links
- *(federation)* Assertion and resolution DTOs
- *(federation)* Resolution ports
- *(federation)* Answer peer resolutions
- *(federation)* Guard foreign ids
- *(federation)* Audit federated resolutions
- *(federation)* Resolve federated grants
- *(federation)* Resolve grants over RPC
- *(federation)* Assertion refresh age setting
- *(federation)* Stale outcome and forgetting stored assertions
- *(federation)* Refresh ahead and serve stale grants
- *(federation)* A local denial wins over federated grants
- *(federation)* Tombstone and subject standing DTOs
- *(federation)* Revocation ports and their Postgres implementations
- *(federation)* The issuer answers unknown for a denied subject
- *(federation)* Queue, push and apply tombstones
- *(federation)* Purge a quarantined peer's assertions
- *(profile)* Carry federated grants apart from local ones
- *(federation)* Read a subject's federated grants from the store
- *(federation)* Grant translation table
- *(federation)* Grant translation DTOs
- *(federation)* Store grant translation rules
- *(federation)* Translate federated grants into local ones
- *(federation)* Apply translation rules per request
- *(federation)* The guest-role vocabulary assertion kind
- *(federation)* Answer and read guest-role vocabularies
- *(error-codes)* Public listing and native codes without registration
- *(notifications)* List notification issuance options for the caller

### 🐛 Bug Fixes

- *(notifications)* Give staff and manager no bypass of issuerRoles
- *(notifications)* Require a verified licence to be a notification issuer
- *(notifications)* Keep template variable values out of render errors
- *(notifications)* Match Tera's missing-variable message exactly
- *(federation)* Never let a handshake lift a quarantine
- *(core)* Drop recursive port Display impls and compare the guest tenant

### ⚙️ Miscellaneous Tasks

- *(examples)* Use generic service names instead of picoclaw
- Release version 9.1.0-rc.1

## [9.0.1-beta.5] - 2026-10-22

### 🚀 Features

- *(auth)* Gateway-hosted email login with OAuth 2.0 code + PKCE
- *(router)* Retry transient downstream failures per route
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

- Prevent compact URL parser panics
- Avoid logging compact profile URLs

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.4

## [9.0.1-beta.3] - 2026-09-22

### 🚀 Features

- *(webhook)* Claim events exclusively, back off exponentially, terminate

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.3

## [9.0.1-beta.2] - 2026-09-21

### ⚙️ Miscellaneous Tasks

- Release version 9.0.1-beta.2

## [9.0.1-beta.1] - 2026-08-28

### 🚀 Features

- *(guest)* Allow granting a parentless guest role to whoever holds it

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

### 🚀 Features

- *(account-meta)* Add emergency contact and job title meta keys

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.3

## [9.0.0-rc.2] - 2026-07-12

### 🐛 Bug Fixes

- *(http-secret)* Support field-level env/vault resolution for token

### ⚙️ Miscellaneous Tasks

- Release version 9.0.0-rc.2

## [9.0.0-rc.1] - 2026-07-12

### 🚀 Features

- *(standalone-mode)* Wire standalone initialize_modules end-to-end (SM-T24)
- *(standalone-mode)* Wire internal JWT auth into the autogen-secrets flow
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
- *(hmac-rotation)* Add hmac_secret with fallback to token_secret (Etapa 1)
- *(hmac-rotation)* Add myc-cli rotate-kek command (Etapa 2)
- *(hmac-rotation)* [**breaking**] KVR versioned signing — BREAKING (Etapa 3)

### 🐛 Bug Fixes

- *(telegram)* Link identity to personal account, not subscription account
- Resolve fmt ordering and RUSTSEC-2026-0044/0048 security advisories

### 🚜 Refactor

- *(router)* Generalize body-based IdP with BodyIdpResolver trait

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.2

## [8.3.1-rc.1] - 2026-04-15

### 🚀 Features

- *(auth)* Implement magic link passwordless login (M3 GT0–GT7)
- *(tokens)* Add delete and revoke connection string use cases; refresh email templates

### 🐛 Bug Fixes

- Replace panics with MappedErrors propagation in notifier, settings, and service routing
- *(boot)* Support starting gateway without downstream services configured
- Replace app_name with domain_name in magic-link email templates
- *(rpc)* Allow unauthenticated and unregistered users to reach public dispatchers
- *(auth)* Ensure new users are created as principal and persisted correctly

### 🚜 Refactor

- *(arch)* Move display URL construction out of use-case into port layer

### 📚 Documentation

- Track changelog for version v8.3.1-rc.1

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-rc.1
- Release version 8.3.1-rc.1

## [8.3.1-beta.5] - 2026-02-08

### 🧪 Testing

- Allow plus symbol to allow group emails

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-beta.5

## [8.3.1-beta.4] - 2026-02-05

### ⚙️ Miscellaneous Tasks

- Release version 8.3.1-beta.3
- Release version 8.3.1-beta.3
- Release version 8.3.1-beta.4

## [8.3.1-beta.2] - 2026-01-17

### 🐛 Bug Fixes

- Review the information injection to sendo to callback scripts

### ⚙️ Miscellaneous Tasks

- Release {{crate_name}} version 8.3.1-beta.1
- Release {{crate_name}} version 8.3.1-beta.2

## [8.3.0] - 2026-01-15

### 🚀 Features

- Include additional fields for permit and deny flags
- Implements structural methods to filter licensed resources by permit and deny flags
- Wip - create initial files to declare flags registration before implements
- Create use-case and associated codebase to update permit and deny flags
- Include the read and write options to specify the allowed methods of router
- Create the callback dtos to be used in routes and services definitions
- Do implements the engine execution logic

### 🧪 Testing

- Do implements tests for the route dto

### ⚙️ Miscellaneous Tasks

- Release {{crate_name}} version 8.2.2-beta.2
- Release {{crate_name}} version 8.3.0

## [8.2.2-beta.1] - 2026-01-06

### 💼 Other

- Turn individual packages versions as fully independent

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1] - 2026-01-06

### 🚀 Features

- Upgrade profile to trace the alow-deny decision on use fbac
- Do implements the roles propagation during the api initialization
- Convert the declared roles propagation to a use-case and implements appropriate rules

### 💼 Other

- Upgrade lock file to upgrade restrict dependencies deprecated or unmantained

### 🚜 Refactor

- Rename declared roles propagation use-case

### 📚 Documentation

- Upgrade core documentation to describe the structure and goal of the crate

### 🧪 Testing

- Fix the account-type test after refactor the custom role

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.2.1-rc.4] - 2025-12-21

### 🐛 Bug Fixes

- Aplpy clippy suggests for core package

### 🎨 Styling

- Apply rust fmt where the github job not resolved

### ⚙️ Miscellaneous Tasks

- Do implements the starter ci workflow of the project
- Release

## [8.2.1-rc.3] - 2025-12-18

### 🚀 Features

- Implements the connection string list

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1-rc.2] - 2025-12-16

### 🚀 Features

- Persist webhook method to database instead infer from the trigger

### 🧪 Testing

- Do implements tests for notification dispatching

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.1-rc.1] - 2025-12-16

### 🚀 Features

- Upgrade notifications to use tenant information during communications
- Create new standard keys for metadata
- Configure tenant id from notification user which contain this information

### ⚙️ Miscellaneous Tasks

- Release

## [8.2.0] - 2025-12-15

### 🐛 Bug Fixes

- Include services to routes

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-rc.5] - 2025-12-14

### 🚀 Features

- Replace the deprecated serde_yaml package by toml
- Implements a custom deserialization method to improve the routes definition ergonomy

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-rc.4] - 2025-11-13

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.1.1-rc.2] - 2025-11-12

### 🚀 Features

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

### 🚀 Features

- Implements email templates to portuguese
- Wip - include metadata to the profile
- Implements email templates to portuguese
- Wip - include metadata to the profile

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.1.1-beta.8] - 2025-09-22

### 🐛 Bug Fixes

- Remove header-based filtration of roles related to the account-manager endpoints

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.7] - 2025-09-17

### 🐛 Bug Fixes

- Fix the direction of the parent to children role selection

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.6] - 2025-09-17

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.5] - 2025-09-17

### 🚀 Features

- Simplify the guesting process to share accounts with child roles

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.4] - 2025-09-16

### 🐛 Bug Fixes

- Remove system account filtration during checks of the account-manager guest-roles

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.3] - 2025-09-16

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.2] - 2025-09-16

### 🚀 Features

- Create dedicated endpoints to account-maangers to list guest-users

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.1-beta.1] - 2025-09-16

### 🐛 Bug Fixes

- Remove system needs to guest to children account

### ⚙️ Miscellaneous Tasks

- Release

## [8.1.0] - 2025-09-13

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.33] - 2025-09-03

### 🚀 Features

- Implements the single step account creation flow for verified accounts

### 🚜 Refactor

- Renamt the user account creation use-case to mirror their goal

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

### 🚀 Features

- Include the account name at the role-related account creation

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.27] - 2025-08-25

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.26] - 2025-08-21

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.25] - 2025-08-21

### 🚀 Features

- Include the tenant name in profile response
- Wip - try to solve authentication into the mcp call tool

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.23] - 2025-08-17

### 🚀 Features

- Insert comprehensive identifiers to the mycelium tokens

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.21] - 2025-08-11

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.20] - 2025-08-10

### 🧪 Testing

- Fix all non passing tests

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

### 🐛 Bug Fixes

- *(profile-filtration)* Solve the profile filtration bug that completely remove the roles during connnection string usage

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.12] - 2025-07-29

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.11] - 2025-07-29

### 🐛 Bug Fixes

- Turn the tenant manager account slug immutable like the role-associated

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.10] - 2025-07-29

### 🚀 Features

- *(role-assiciated-accounts)* Do implement features that allow the role-associated accounts to be managed

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.9] - 2025-07-28

### 🚀 Features

- *(mcp)* Finish the mcp server implementation

### 🐛 Bug Fixes

- *(operation-id)* Update operation-id building to include method service name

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

### 🐛 Bug Fixes

- *(remove unused packages from actix-web and fix licensed resources fetching sql syntax)* N

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.5] - 2025-07-09

### 🚀 Features

- *(security-groups)* Reduce the security group options to include only up to the protected-by-role option

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.4] - 2025-07-09

### 🚀 Features

- *(operations-discovery)* Implements endpoints to perform operations discovery

### 🚜 Refactor

- *(libs)* Move auxiliary libs to a dedicated directory

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [8.0.1-beta.2] - 2025-07-06

### 🚀 Features

- Upgrade connection strings to allow roles and account-ids instead of permissioned roles
- Implements an option co create role related accounts for spurious roles

### 🐛 Bug Fixes

- Avoid to expose system message to external customers
- Set spurious role related accounts as no std

### ⚙️ Miscellaneous Tasks

- Release

## [8.0.1-beta.1] - 2025-06-30

### 🚀 Features

- *(written-by)* Include the written by field into the webhooks model
- *(subscription-manager-account)* Create a use-case to initialize the subscription manager account with role scoped account type
- *(guest-to-subs-manager-account)* Create methods to guest and revoke to subscription management accounts
- *(tenant-wide-permissions)* Upgrade use-cases to use the tenant-wide permissions checker throug profile

### ⚙️ Miscellaneous Tasks

- *(connection-string)* Encode connection strings
- Release

## [8.0.0] - 2025-06-27

### 🚀 Features

- *(delete-account)* Reduce scope of account deletions and include users account soft deletion
- *(redact-email)* Expose the redact-email function to allow redact emails from simple strings
- *(get-owner-id)* Include the owner id to the connection strings and create a getter to collect it
- *(connection-strings)* Replace the multi-type connection strings by a single user-related connection string

### 🐛 Bug Fixes

- Include deletion flag through the account management in application
- *(tenant-owner)* Remoce the tenant owner checking as a role
- *(account-status-downgrade)* Include the possibility to new users downsgrade the own account without staff position
- *(tenant-owner)* Include check for tenant ownership in all tenant-manager actions
- *(email-redaction)* Replace all direct references to the user email in use-cases tracing by the redacted version
- *(remove-owner-id)* Remove the owner id information from the public part of the connection strings
- *(account-updating)* Fix the parsing of the field update-by during account updating operations

### 🚜 Refactor

- *(connection-string)* Review the applicaiton middlewares to allow users to access the full api interface with connection strings

### ⚙️ Miscellaneous Tasks

- Release

## [7.13.3] - 2025-06-22

### 🚀 Features

- *(proxy)* Implements a proxy feature to be applied at the service level

### 🐛 Bug Fixes

- *(soft-delete)* Implements the soft deletion of accounts

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [7.13.1] - 2025-06-12

### ⚙️ Miscellaneous Tasks

- Release

## [7.13.0] - 2025-06-07

### 🚀 Features

- *(paginated-services)* Implements pagination to the services listing
- *(paginated-routes)* Include pagination in routes list endpoint
- *(tools-discoverability)* Do implements the downstream routes discoverability

### ⚙️ Miscellaneous Tasks

- Release

## [7.12.0] - 2025-05-12

### 🚀 Features

- *(allowed-sources)* Wip - move the definition of the allowed souces struct attribute from route to service
- *(allowed-sources)* Upgrade temporary structs that load services and routes do respond to the allowed-sources moving
- *(webhook events)* Register the webhook trigger for accounts update and delete

### 🐛 Bug Fixes

- *(webhook-triggers)* Reactivate the webhook triggers for put and delete actions

### 🚜 Refactor

- *(route-dto)* Rename the group struct attribute to security-group to better intent their usage

### ⚙️ Miscellaneous Tasks

- Release
- Release

## [7.10.0] - 2025-05-03

### 🚀 Features

- *(downstream-tracing)* Configure traces and attributes to track downstream routes metrics

### ⚙️ Miscellaneous Tasks

- Release

## [7.9.2] - 2025-04-27

### 🚀 Features

- *(health-check)* Replace the database based health check by a open-telemetry based health check system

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

### 🚀 Features

- *(tools)* Wip - implements changes to serve discoverable services through endpoint
- Wip - replace the lazy-static implementation of the memory database by a shaku injectable module
- Finish the migration of the lazy-static for in-memory storage of soutes to use shaku injection of in-memory data
- *(multihost-support)* Add support for multiple hosts for downstream services
- Wip - implements in memory tracking for health check metrics
- Finish the implementation of the healthcheck-logs registration in database
- Improve the tools discovery endpoint to include more information about context and capabilities

### 🐛 Bug Fixes

- *(tools)* Reduce information of the services available during discoverability
- Turn service id required field

### 💼 Other

- 7.7.13 → 7.8.0 [skip-ci]

## [7.7.13] - 2025-04-01

### 🐛 Bug Fixes

- Include a slug filtration during guest roles fetching

### 💼 Other

- 7.7.12 → 7.7.13 [skip-ci]

## [7.7.12] - 2025-03-30

### 🚀 Features

- Include the possibility to tenant-owners to request tenant details using the tenant-manager endpoint

### 🐛 Bug Fixes

- *(get-tenant-details)* Handle get-ids-or-error result dispatch to avoid young return with error on check if user is tenant-manager
- Use owner ids instead of the account id during filtration of the tenant details

### 💼 Other

- 7.7.9 → 7.7.10 [skip-ci]
- 7.7.10 → 7.7.11 [skip-ci]
- 7.7.11 → 7.7.12 [skip-ci]

## [7.7.9] - 2025-03-29

### 🐛 Bug Fixes

- *(profile)* Reconigure permissions to allow greater or equal instead to equal only on check user profile permissions

### 💼 Other

- 7.7.8 → 7.7.9 [skip-ci]

## [7.7.8] - 2025-03-29

### 🐛 Bug Fixes

- Remove the read-write option from permissions to avoid ambiguous filtering of profile options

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

### 🚀 Features

- Implements new created and updated fields and propagate this fields along the software stack
- Implements new created and updated fields and propagate this fields along the software stack
- Implements a new endpoint to serve account details to the account owners from the beginners api group
- Implements an endpoint to serve tenant information for tenant-manager accounts
- Do implements pagination when list guest users on account

### 🐛 Bug Fixes

- *(update-account-name-and-flags)* Include a logic to avoid the updating of the account slug after update account name in update-account-name-and-flags use-case
- *(create-default-account)* Upgrade the create-default-account use-case to generate the account slug from the user principal email
- *(downgrade-account-privileges)* Include a check to deny downgrade operations in non-self accounts
- *(create-management-account)* Set the is-detault flag before persist the new created account to the datastore
- Populate the created-by field during the creation of a connection between two guest-roles
- Populate the created-by field during the creation of a connection between two guest-roles

### 💼 Other

- 7.6.0 → 7.7.0 [skip-ci]

## [7.6.0] - 2025-03-14

### 🚀 Features

- Implements a system flag in guest-roles to indicate roles restricted to system accounts

### 💼 Other

- 7.5.11 → 7.6.0 [skip-ci]

## [7.5.11] - 2025-03-10

### 🐛 Bug Fixes

- Upgrade production configurations to load templates as a project artifact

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

### 🐛 Bug Fixes

- Upgrade account list to allow non tenant requests and refine the account filtering based on the user roles
- Remove lock for subscription account on list guest to account
- Include the guest role id during the guest user connection to account

### 💼 Other

- 7.5.7 → 7.5.8 [skip-ci]

## [7.5.7] - 2025-03-04

### 🚀 Features

- Implements a guest-role fetching details for subscriptions managers

### 💼 Other

- 7.5.6 → 7.5.7 [skip-ci]

## [7.5.6] - 2025-03-04

### 🚀 Features

- Implements a subscriptions-manager endpoint group to list guest roles

### 💼 Other

- 7.5.5 → 7.5.6 [skip-ci]

## [7.5.5] - 2025-03-01

### 🐛 Bug Fixes

- Turn webhooks paginated

### 💼 Other

- 7.5.4 → 7.5.5 [skip-ci]

## [7.5.4] - 2025-02-26

### 🚀 Features

- Create a new option to allow authenticated users to interact with the mycelium downstream routes rithout registration
- Do implements the public tenant fetcher

### 💼 Other

- 7.5.3 → 7.5.4 [skip-ci]

## [7.5.3] - 2025-02-19

### 💼 Other

- 7.5.2 → 7.5.3 [skip-ci]

## [7.5.2] - 2025-02-19

### 🐛 Bug Fixes

- Increase verbosity of the user creation process

### 💼 Other

- 7.5.1 → 7.5.2 [skip-ci]

## [7.5.1] - 2025-02-18

### 🐛 Bug Fixes

- Include a desynchronozation element to avoid multiple synchronous execution of email and webhook dispatcher

### 💼 Other

- 7.5.0 → 7.5.1 [skip-ci]

## [7.5.0] - 2025-02-16

### 🚀 Features

- Include methods to filter ids of accounts that profile has permissions
- Update profile methods to get ids by permission to include a list of roles instead of a single role
- Replace the id type of the get method by uuid
- Replace the guest-role deletion return type from dto to uuid
- Implements the use-case and entities and their dtos to perform token registration and deregistration
- Implements the token validation data repositoryes and dependencies
- Update registration and de-registration adapter to group tokens by date allowing cleanup every day
- Implements the token cleanup entities and redis adapters and prepare injection modules into api ports
- Limit the visivility of the token-expiration-time config to crate
- Update the profile fetch use-case to include the validation token creation in the process
- Update all package dependencies to use unsufixed dtos and update fetch profile use-case to include new arguments
- Update the profile fetch api response
- Include profile response elements as the exportation elements of the api-public port
- Update the cli port that creates the seed staff account
- Implement account endpoints of the managers api group
- Refacror the manager endpoints to split routes by group
- Imlement endpoints for token management by service users
- Update seed staff creation to include is-manager flag at the created account
- Implement endpoints from shared use-cases group to manager endpoints group
- Creeate staff endpoints for accounts management
- Update profile extractor to validate token
- Update descriptions of default accounts
- Implement endpoints to get and list subscription accounts
- Implements entpoint to fetch guest-users using the subscription account id
- Implements list methods for role and guest-roles
- Create a new licensed-resources adapter to replace the guest-roles adapter used during profiles fetching
- Include an optional parameter to allow exclude the own id from from the licensed profiles list
- Split fetch profile pack use-case in two sepparate use-cases and create a new default-users endpoint to provide profiles
- Start creation of the api gateway
- Create api gateways functionalities to turn mycelium independent
- Update extractor and credentials checker to work around profiles instead profile-packs
- Create methods to fetch user information from ms graph using me route
- Implements the second step for identity checking on fetch profile from the api request
- Implements all features to list accounts by type and include archivement options to database
- Implements the endpoint to get all guests of a default account
- Implements endpoint to change account archival status
- Convert the account type from the managers account list to a flag indicating if only subscription account should be fetched
- Implements the verbose status notation to turn the status interpretation from tags to text
- Replace the accounts filtration from using flags to use accounts verbose statuses
- Implements the uninvite system for guests
- Implements the unapproval use-cases and appropriate endpoints
- Include the possibility to jump from active users to archived users in managers use-cases
- Include the account name and guest-role name into the licensed resources object
- Implement methods to update the guest-role of an existing guest
- Replace all manual error handling on use mapped-errors to infalible implementation
- Upgrade all gateway use-cases and some remaining use-cases from roles group to use infallibles
- Create the error code dto to manage code data
- Upgrade version of the clean-base error handlers at mycelium
- Implements entities for error code crud management
- Implements the error code prisma crud and include message code to prisma client
- Implement use-cases to manage error codes
- Implements the api endpoints for error-codes management
- Implements the batch creation of the native error persistence
- Create methods to check ids permissinos with error status if no licensed ids were found
- Include user names into the profile object
- Update user related dtos to include partial equals as derive and upgrade get ids elements of profile
- Turn default include-itself parameter of profile as false
- [**breaking**] Wip - implements the app interface for management and create the commitizen file for auto versioning
- [**breaking**] Remove the include-itself parameter of the profile functions that check privilegies
- Wip - implements entities for webhook management
- Wip - upgrade management use-cases to dealing with webhooks during subscription accounts creation
- Create webhook base model
- Wip - upgrade ports to work with with webhooks
- Implements the webhooks creation and deletion usecases adapters and ports
- [**breaking**] Upgrade the account model to include multiple owners allowing to work with multi-user accounts with the same real world identity
- Upgrade router to allow http2 service as downstream url for apis management
- Wip - start creation of the default account management
- Wip - start creation of the token management elements
- Create base attributes to implement password checks to users
- Move new method of user new_with_provider method allow the provider field to be required during default object creation
- Upgrade prisma adapter user model to include providers as options
- Implements the email check function to start the proccess of authentication
- Finish implementation of the user and account registrations in two independent steps
- Create is-principal field to indicate users which created the accounts
- Turn accounts creation process to possible without user registration
- Wip - start implementation of the session token management during users accounts lyfe cycle
- Wip - implements the config manager module
- Migrate session-token management from redis to postgres
- Implements configuration passthrough from api port to another application layers
- Implements new notifications and improve the accounts creation flow
- Refactores standard and managers endpoints to mirror the new actors system
- Implements the auxiliary endpoints
- Implements the collection of secret values from environment instead of to use hardcoded configurations
- Implements webhook updating and listing
- *(subscription-account)* Implements a use-case and endpoint to update accounts name and flags
- Implements the new base package to replace the clean-base package
- Upgrade webhook propagation functionalities to passthrough the bearer token together request
- Implements the slug name to allow accounts renaming without rename
- Implements the tag models into domain dtos and adapters
- Implements the tags creation endpoint entities and use-cases
- Implements a reelated account enumerator that allow users to check permissions for a specified account or itself has privileged permissions
- Replace error factories to accept generic types as the error message argument
- Upgrade the internal authentication flow to generate simple authentication tokens from mycelium
- Wip - initialize the migration from activation url to numeric token on create new user accounts
- Improve the user activation code
- Implements the base for opentelemetry in lycelium
- Replace logs from the core use-cases by tracing
- Implements the password recovery flow
- Wip - do implement the base logic fot the tenant implementation
- Wip - do implement the new tenant based accounts management
- Wip - do implement the tenant-owner functionalitie
- Do implement the tenant owner guest and revoke use-cases
- Implement the account deletion repo
- Implement use-cases for metadata management in tenant-owner modules
- Implements the abstract code for tenant tag management
- Wip - implements the prisma repository for tenant registration
- Do implements the tenant management for prisma repositories
- Re-include the myc-cli crate on the project after fixing
- Implements the tenant management endpoints
- Implements the tenant-manager endpoint related elements
- Wip - implements the guest role children insertion and deletion features
- Implements the route level filtration by role
- Implements the route filtration by permissioned roles
- Implements the guest-to-children-account use-case as a api port endpoint
- Implements the connection string elements to generate service tokens
- Implements the prisma adapter to create new connection string tokens and remove unused imports from native-errors in endpoints
- Implements the noreply and internal emails naming
- Implements the token creation endpoint of guest-manager
- Implements the prisma and api injectors for token fetching module
- Implements the totp encryption and decryption
- Implements the secret encryption during the totl registration on user mfa flow
- Implements the totp initial steps for the otp registration
- Implements the totp activation
- Implements the two setp login using totp flow
- Implements the totp disable
- Upgrade the azure authorization flow in replacement to the remote check
- Upgrade the profile management to inject licensed resources as a url instead of a json object
- Implements the fetching the connection string from the request header
- Review the full api documentation and endpoints locations to improve the development experience and usability
- Implements the invitation acceptance use cases and api
- Implements the gateway routes basic elements to check endpoints by api
- Implements the secrets service collection during the api gateway initialization
- Implements the injection of secrets through the gateway router
- Implements a new functionality to create all system roles by managers
- *(gateway-manager/service)* Implements the service listing for gateway managers
- *(user-account-creation)* Include a email notification to the new account creation workflow
- Implements the secrets collection from vault
- *(dto-profile)* Upgrade profile to include a filtration state after each filter operation
- Apply the new profile filtering validation
- Wip - review the guest system
- Implements the tenant ownership information into the profile
- Improve the profile owner filtration and apply the improvement to the tenant owner endpoints
- Implements the account metadata crud
- Implements the error code diesel repository and initialize modules for other entities
- Implements the guest_user diesel adapter
- Implements the tenant adapters for diesel
- Review the weghook trigger names to improve the user understanding of their goal
- Wip - do implements the asynchronous dispatching of webhooks
- Wip - implements the async dispatcher functionality
- Wip - implements the key profile persistence to the redis database
- *(cached-profile)* Finish the implementation for the profile caching

### 🐛 Bug Fixes

- Fix the privilegies misverification on the account activation use-case
- Update visibility of the default account creation use-case to be accessible only from crates
- Fix guest-role use-case to include role id as optional filtration argument
- Fix regex validation for email string parsing and include new tests for it
- Include a string parser on the permissions-type enumerator to allow parse permissions from api request
- Fix bug into the collection of profile during collection of the guest accounts
- Include a debug log after build and collect profile
- Upgrade version of clean-base and utoipa to fix downgrade dependencies
- Fix the profile validation and remove all code from token checking
- Fix bug during the creation of the guest users
- Fix bug repository to fetch licensed ids
- Fix bug during the approval or activation status change of an account
- Upgrade the status state checker to allow users to migrate to archived from inactive users
- Set checked as true during the creation of subscription accounts
- Resolve the error on uninvite guest to account
- Create a code field to present the concatenated prefix and error_number as the code
- Extend previous commit
- Fix account and user prisma adapters to deals with user provider models
- Finish use-cases related to session token registration and expiration
- Remove non domain logic from the session token domain dto
- Upgrade account creation use-cases to include or not profile information during accounts initializations
- Upgrade user model to remove password hash and salt information before serialize user object
- Turn provider and their password hash and salt as private fields
- Fix prisma adapter to deals with the profile field as private
- Include error handling if some exception occurred during the user registration
- Upgrade staff account creation flow to include password and hash into data persistence modules
- Fix the user fetching and registration adapters to include and omit password informations and init creation of users endpoints
- Remove unused commitizen from redis cardo toml
- *(default-account-creation)* Include identity extraction from request token on create default accounts
- Move the email notifier on generate tokens to be collected form environment
- Fix the response from account creation to return a 409 code if account exists
- Implementing serialization and deserialization into the permissions action type enumerator
- Fix action type
- *(router)* Fix http method filtragion from gateway router
- *(router)* Fix router to correctely check for all and none methods
- Upgrade all std use-cases to responds to default account on check actinos permissions from profile
- *(subscription-account-propagation)* Fix the subscription account propagation use-cases
- Fix the subscription accounts search to include tag search and a case insensitive search including uuid targeted search
- Implements related accounts filtering default methods
- Orient all internal paths dependencies to the project path instead to use directly into the workspace
- *(account-and-users)* Turn the default user and account creation process to considering email as case-insensitive
- Move the email template location and fix the email verification code generation
- Fix return tyoe of login function
- Solve the permission check for the tenant operations to include validation over the manager and staff accounts
- Fix role-related account propagation through the webhook element
- Rename revoke tenant owner wrongly named use-case function
- Migrate sql database before fix the prisma repositories
- Fix database connection between tenant and account
- Fix account and licensed resources prisma repositories
- Fix the email consumption queue processor
- Replace the guesting email template element to use the tera template
- Fix the guest process
- Fix the email processing counter and fix the child role invitation use-case to avoid guest to different roles that the target one
- Replace the myc00013 response from profile permissions check by a myc00019 code
- Include the redaction function on get webhook from database
- Fix the webhook lifecycle to live as a more verbose to the final users
- Adjust the webhook dispatching method based on the webhook trigger
- Fix the guest to default subscription account name inserted at the account name
- Remove url query string from webhook response to avoid expose secrets
- Review the account list method to allow filter directly by account-type
- Fix the service endpoints to collect the tenant id from the connection string itself
- Fix the endpoints security definition
- Include additional checks to allow routing to insecure downstream paths only if explicitly informed by users
- Review the licensed resources filtering from database
- Remove unused test
- Fix the parsing and verification of connection strings not working
- Fix the webhook dispatching to decrypt secrets befhre send request to the incoming route
- Fix the env variable collectino and migrate all auth variables to dynamically collected ones
- *(email-template)* Move the email subject to the templates file allowing the internationalization by file
- Inject the role name on guest to default account using service accounts
- Fix the permissioning system
- *(profile)* Inform about deprecation of direct filter methods of profile
- *(use-cases)* Remove unused roles from profile filtering operation
- Include tenant at the profile filtering
- Include the url option to the tenants-ownership field of the profile dto
- Improve information about the account creation status on email checking response
- Fix the accout fetching adapter for prisma
- Fix the user token invalidation on create a new one
- Fix the totp lifecycle
- Fix the tenant fetching to migrato to native orm diesel query
- Fix the tenant fetching process
- Fix the tenant operations related to the diesel database engnie
- Fix the webhook updating options to avoid updation of the url and triggers
- Review the error code life cycle
- *(subscription-accounts)* Fix the subscription accounts related operations
- Review the guest roles related operations
- Fix the meta endpoints for account meta management
- Fix the webhook async dispatch to avoid updates of the payload package and mirror important changes to database
- Remove guesting and revoke options from the webhook trigger
- Upgrade the credencials checker to dinamically load identity providers

### 💼 Other

- Include the serde version on chrono to avoid incompatibility between the serde version used by mycelium and the chrono package
- Change the package name from mycelium to myc to avoid incompatibility with another existing crate package
- [**breaking**] Upgrade the package version
- Update categories of cargo file of myc-core
- Upgrade the crate version
- Update the myc-core crate version
- Upgrade myc-core version
- Upgrade myc-core version
- [**breaking**] Upgrade the myc-core crate version
- [**breaking**] Upgrade myc-core version
- Upgrade the myc-core package version
- Update all package versions
- Upgrade overall package versions before tag
- 1.0.0 → 2.0.0 [skip-ci]
- 2.0.0 → 3.0.0 [skip-ci]
- 3.0.0 → 3.0.1 [skip-ci]
- Synchronize package sub versions
- Upgrade from 3 to 4 the major package version
- Partial increment package versions
- 4.1.0 → 4.1.1 [skip-ci]
- 4.2.0 → 4.3.0 [skip-ci]
- 4.3.0 → 4.4.0 [skip-ci]
- 4.4.0 → 4.5.0 [skip-ci]
- 4.5.0 → 4.5.1 [skip-ci]
- 4.5.1 → 4.6.0 [skip-ci]
- 4.6.0 → 4.6.1 [skip-ci]
- 4.6.1 → 4.7.0 [skip-ci]
- 4.7.0 → 4.7.1 [skip-ci]
- 4.7.1 → 4.7.2 [skip-ci]
- 4.7.2 → 4.7.3 [skip-ci]
- 4.7.3 → 4.7.4 [skip-ci]
- 4.7.4 → 4.7.5 [skip-ci]
- 4.15.0 → 4.15.1 [skip-ci]
- 4.15.1 → 4.15.2 [skip-ci]
- 4.15.2 → 4.15.3 [skip-ci]
- 4.15.3 → 4.16.0 [skip-ci]
- 4.16.0 → 5.0.0 [skip-ci]
- 5.0.0 → 5.0.1 [skip-ci]
- 5.0.1 → 5.0.2 [skip-ci]
- 5.0.2 → 5.0.3 [skip-ci]
- 5.0.3 → 5.0.4 [skip-ci]
- 5.0.4 → 5.0.5 [skip-ci]
- 5.0.5 → 5.0.6 [skip-ci]
- 5.0.6 → 5.0.7 [skip-ci]
- 5.0.7 → 5.0.8 [skip-ci]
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

- Wip - move infra and smtp adapters to the adapters feature
- Move all antities from core packate to the root entities folder instead of seggregate by role
- [**breaking**] Re-export all entities from their parend module instead of publish their directly
- Refactore use-cases to re-export main case functions into the parent modules directelly
- Remove the dto notation from the domain dtos
- Move the upgrade and downgrade actions from shared to staff use-cases group
- Move account approval and status changes to the manager use-cases group
- Replace the default error imports from clean-base in use-case module to the new error factory import
- Rename account propagation response during webhook actions
- Rename config loading use-case to indicate that config is loaded from yaml file not json
- Move all entities to dedicated folders mirriring their role in the application
- Turn default-user endpoints and apis to mirrir the new default system actors
- Move manager use-cases to dedicated actors folders
- Move error codes to system-manager role use-cases group
- Rename accessor method of env-or-value from get to get-or-error to indicate that the mathod returns a result
- Refactor the cargo dependencies to import shared dependencies from the workspace
- Move the session_token to account-life-cycle module
- Rename the user and subscription manager roles
- Move the staff tenant management elements to manager management elements
- Move the guest to subscription-manager instead to guest-managers
- Adequate all core elements to include tenant on the profile filtering
- Rename the checked status to verified or unverified in verbose-status
- Refactor the mycelium smtp to be a general purpose notifier
- Move the guest-role to a dedicated dto module
- Rename child insertion and removal use-cases files
- Replace all crud related permissioner elements by simple read-write ones
- [**breaking**] Refactor the permissions to be a integer with read write and read-write options only
- Rename user to users and subscription by subscriptions as default actors and mirror to dependent elements
- Move the email sender to a dedicated module shared between use-cases and create a new mapped-error-to-http-response mapping handled
- Rename the token generator for the account associated connection string use-case
- Refactor webhooks to follow de main stream format widely used in web applications
- Move the shared functions from the roles module to a support module
- Centralize the platform name and the platform url as the domain config instead to inject from the request url
- Implements basic locale to the email template
- Replace the tenant id from the api route to use a x-mycelium-tenant-id header
- Refactor all routes to be more consistent
- Refactor the no-role guest endpoint to the new service route group
- Rename the use-cases to mirror the application roles
- Move the match-forward-address to the api-port-router functionality
- *(secret-dto)* Move the webhook secret dto to a independent dto named http-secret
- Refactor the route match use-case to use a correct base response from mycelium
- Rename the env-or-value functionality by secret-resolver
- Move the match forward address use-case to the gateway use-cases group
- Remove the role submodule and move chindren modules to the root parent
- Rename the standard account flag on licensed resources to a system account
- Rename use-cases to better inform users about functionality
- *(profile)* Split profile elements into independent modules
- Allow dead code for the profile fetching using telegram user use-case
- Remove prisma client adapter
- Move tracing and async dispatchers to dedicated modules
- Comment not implemented triggers options for the webhook
- Refactor project to inject notifier module instead instance along the api port

### 📚 Documentation

- Includes package metadata in all subpackages of this project
- Fix the path to the readme file into the mycelium core package
- Update packages category slugs to match valid crate categories
- Update readmes of the main project and the core package
- Annotate profile-pack as deprecated
- Upgrade the status changes diagram
- Update the profile documentation
- Documenting the check-email-registration-status use-cas
- Include note about the roles that should perform actions on tenant-owner -- tenant use-cases
- Refactor the account-scopped-connection-string-meta module doc header
- *(use-cases)* Brief documenting the use-cases mod file
- Include the tracing level for the profile fetching from request cascade

### ⚡ Performance

- Move user creation of the account creation process to a transaction into the account creation
- *(licensed-resources)* [**breaking**] Replace the licensed resources fetching to use a view instead to perform multiple joins to fetch licenses contents
- Improve the profile injection on internal roles to filter roles before send by downstream requests
- *(tenant)* Remove from serialization none fields of tenant dto
- *(account)* Remove from serialization none fields of account dto

### 🧪 Testing

- Fix test implementation error whitch try to transit between pending to inactive accounts
- Fix test broken on the previous project tag
- Include a basic test for account-type

### ⚙️ Miscellaneous Tasks

- Manual upgrade all versions of the mycelium package
- Replace all workspace reference to a single line notation

<!-- generated by git-cliff -->
