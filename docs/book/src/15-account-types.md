# Account Types and Roles

Mycelium uses a layered identity model:

- An **account** is the unit of identity.
- An **account type** describes the purpose and scope of that account.
- A **role** (`SystemActor`) determines which administrative operations the account can perform.
- A **guest relationship** links a `User` account to a tenant-scoped account, granting it
  contextual access with a specific permission level.

---

## Quick reference — which account type do I need?

| Scenario | Account type |
|---|---|
| Human end user logging in | `User` |
| Platform operator / superadmin | `Staff` |
| Delegated platform administrator | `Manager` |
| Service, bot, or non-human entity within a tenant | `Subscription` |
| Service account with a built-in administrative role inside a tenant | `RoleAssociated` |
| Delegated tenant administrator | `TenantManager` |
| Internal system-level actor | `ActorAssociated` |

---

## Account types

Every account in Mycelium has an `accountType` field. Its value determines what the account
can do and which management operations apply to it.

### `User`

```json
"accountType": "user"
```

A personal account belonging to a human user. The default type for end users who log in via
the hosted email-code login, OAuth, or any configured external IdP (e.g. Telegram).

- Has no administrative privileges by default.
- Can belong to multiple tenants simultaneously by being *guested* into tenant-scoped
  `Subscription` accounts (see [Tenant membership](#tenant-membership-guest-relationships) below).
- Managed by the `UsersManager` role (approval, activation, archival).

### `Staff`

```json
"accountType": "staff"
```

A platform-level administrative account for operators who control the entire Mycelium instance.
Staff accounts can create tenants, manage platform-wide guest roles, and upgrade or downgrade
other accounts. They are **not** tenant-scoped — they act across all tenants.

The first `Staff` account is claimed through the staff bootstrap page (see
[First staff account](#first-staff-account)). Staff accounts can be required to use TOTP with
`[auth.totp] requiredFor` (see [TOTP policy](./11-authentication-flows.md#totp-policy)).

### `Manager`

```json
"accountType": "manager"
```

Similar to `Staff` but intended for delegated platform management. Managers can create system
accounts and manage tenant membership at the platform level without holding the highest-privilege
`Staff` designation. Suitable for operations teams that need broad but not full superadmin access.

### `Subscription`

```json
"accountType": { "subscription": { "tenantId": "<uuid>" } }
```

A tenant-scoped account representing a service, bot, or non-human entity (e.g. an external
application, an automated pipeline, an integration). Created by a `TenantManager` within a
specific tenant.

`User` accounts join a tenant by being *guested* into a `Subscription` account with a
specific guest role and permission level (see below). The subscription account is the anchor
for all tenant-scoped permissions.

Managed by the `SubscriptionsManager` role (invite guests, update name and flags).

### `RoleAssociated`

```json
"accountType": {
  "roleAssociated": {
    "tenantId": "<uuid>",
    "roleName": "subscriptions-manager",
    "readRoleId": "<uuid>",
    "writeRoleId": "<uuid>"
  }
}
```

A `Subscription`-like account that is pinned to a specific named guest role. Used to create
service accounts that carry a built-in administrative role inside a tenant — the canonical
example is a **Subscription Manager** account, which is a `RoleAssociated` account bound to
the `SubscriptionsManager` system actor role.

This account type is created automatically when calling the
`tenant-manager/create-subscription-manager-account` endpoint. It is a system-managed type;
you rarely create it manually.

### `TenantManager`

```json
"accountType": { "tenantManager": { "tenantId": "<uuid>" } }
```

A management account scoped to a specific tenant. Created by tenant owners (`TenantOwner` role)
to delegate tenant-level administrative tasks. Tenant managers can create and delete subscription
accounts, manage tenant tags, and invite subscription managers within their tenant.

### `ActorAssociated`

```json
"accountType": { "actorAssociated": { "actor": "<SystemActor>" } }
```

An internal account bound to a specific `SystemActor` role. Used by Mycelium itself to
represent system-level actors that need a persistent identity (e.g. for audit trails).
You do not create these manually — the platform provisions them as needed.

---

## Tenant membership (guest relationships)

An account type alone does not grant access to a tenant's resources. Access is established
through **guest relationships**:

```
User account
  └── guested into → Subscription account (tenant-scoped)
                          └── with a GuestRole + Permission level
                                  └── grants access to downstream routes
```

### How a user joins a tenant

1. A `TenantManager` or `SubscriptionsManager` creates a `Subscription` account for the tenant.
2. The subscription manager invites a user by email (`guest_user_to_subscription_account`).
3. The user receives an invitation email and accepts it.
4. The user's `User` account is now a *guest* of the subscription account, holding a
   `GuestRole` at a specific permission level (`Read` or `Write`).
5. When the user sends a request with `x-mycelium-tenant-id`, Mycelium resolves their profile
   to include the tenant-scoped permissions from all subscription accounts they are guested into.

### Guesting to child accounts

If a `Subscription` account has child accounts (set up via `RoleAssociated` accounts), an
`AccountManager` can further delegate access: inviting a user into a child account
(`guest_to_children_account`) so the user operates only within the narrower scope of that
child account rather than the full subscription account.

### Permission levels within guest roles

| Permission | What it allows |
|---|---|
| `Read` | Read-only access within the scope of the role |
| `Write` | Read and write access within the scope of the role |

Downstream routes declare their required permission level in the route config:

```toml
[group]
protectedByRoles = [{ slug = "editor", permission = "write" }]
```

Users whose guest role carries only `Read` permission are rejected with `403` on write routes.

### Per-guest flags

Each guest of a subscription account can carry two lists of free-form flags: `permitFlags` and
`denyFlags`. Two guests with the same role can get different features this way. A
subscriptions manager sets them with `subscriptionsManager.guests.updateFlagsFromSubscriptionAccount`
(REST: `PATCH /_adm/subscriptions-manager/guests/accounts/{account_id}/roles/{role_id}`):

```json
{
  "jsonrpc": "2.0",
  "method": "subscriptionsManager.guests.updateFlagsFromSubscriptionAccount",
  "params": {
    "tenantId": "...",
    "accountId": "...",
    "roleId": "...",
    "email": "guest-01@example.com",
    "permitFlags": ["feature-01"],
    "denyFlags": ["feature-02"]
  },
  "id": 1
}
```

- `email` picks one guest of the role on the account. It may be omitted only when the role has
  a single guest there; with several guests the call is refused with `MYC00018`, asking for
  `email`. An unknown `email` is refused with `MYC00018` too.
- With `permitFlags` / `denyFlags` (the replacing form) the call replaces both lists. An omitted
  list is stored as empty.
- Every flag must match `^[a-z0-9][a-z0-9._:-]{0,63}$`. Otherwise the whole call is refused with
  `MYC00045` (HTTP `400`, JSON-RPC `-32602`) and nothing is stored.
- `subscriptionsManager.guests.listGuestOnSubscriptionAccount` returns each guest's
  `permitFlags` and `denyFlags` for that account (empty lists when none), and their `flagsEtag`.

#### Adding and removing single flags

To change one flag without reading the lists first, send the partial form instead:
`addPermitFlags`, `removePermitFlags`, `addDenyFlags` and `removeDenyFlags`, each optional:

```json
{
  "jsonrpc": "2.0",
  "method": "subscriptionsManager.guests.updateFlagsFromSubscriptionAccount",
  "params": {
    "tenantId": "...",
    "accountId": "...",
    "roleId": "...",
    "email": "guest-01@example.com",
    "addPermitFlags": ["feature-03"],
    "removeDenyFlags": ["feature-02"]
  },
  "id": 1
}
```

The same body on REST (`PATCH /_adm/subscriptions-manager/guests/accounts/{account_id}/roles/{role_id}`,
tenant in `x-mycelium-tenant-id`):

```json
{
  "email": "guest-01@example.com",
  "addDenyFlags": ["beta-export"],
  "removePermitFlags": ["feature-01"]
}
```

- The lists are applied to the guest's current flags. A flag already present is not added again,
  and removing an absent flag does nothing. Existing order is kept; new flags are appended in
  request order, without duplicates.
- Concurrent partial updates do not lose each other's changes: the merge runs under a lock on
  the guest's row.
- The call is refused with `MYC00048` (HTTP `400`, JSON-RPC `-32602`) when it mixes
  `permitFlags` / `denyFlags` with a partial list, names the same flag in the add and the remove
  list of one kind, or sends more than 256 items in one partial list.
- Added flags must match the flag pattern above (`MYC00045`). Removed flags are matched as
  given, with any value of 1 to 256 characters accepted, so flags stored before the pattern
  existed can still be removed.
- The response is the guest with its lists after the change and their `flagsEtag`, also when
  nothing changed. A call that changes nothing stores nothing.

A successful flag update, in either form, evicts the guest's cached profile, so the guest's next
request carries the new flags (see [Profile cache](./04-configuration.md#profile-cache)).

A flag update that changes the lists is recorded in the resource audit log as one `updated` event
of the account, with the guest's user id, the role id and the flags added and removed of each
kind. The guest's email is not recorded. An update that changes nothing records nothing.

Flags reach downstream services in `x-mycelium-profile`, as the `permitFlags` and `denyFlags`
of each license record in `licensedResources`. The SDKs filter on them with
`has_permit_flags` / `has_not_deny_flags` (Python), `hasPermitFlags` / `hasNotDenyFlags`
(JavaScript) and `HasPermitFlags` / `HasNotDenyFlags` (Go).

#### Replacing the lists without losing a concurrent change

A client that reads the lists, edits them and sends them back with `permitFlags` / `denyFlags`
can overwrite a change made in between. To refuse the call in that case, send back the
`flagsEtag` it read as `ifMatch`:

```json
{
  "jsonrpc": "2.0",
  "method": "subscriptionsManager.guests.updateFlagsFromSubscriptionAccount",
  "params": {
    "tenantId": "...",
    "accountId": "...",
    "roleId": "...",
    "email": "guest-01@example.com",
    "permitFlags": ["feature-01", "feature-03"],
    "denyFlags": [],
    "ifMatch": "43bd60be0f5fd79c9d7cc9b64f230ee1fbd386d8c3e9b07df50e56039d881aae"
  },
  "id": 1
}
```

- `flagsEtag` comes with each guest of `listGuestOnSubscriptionAccount` and with every flag
  update response. It is the lowercase hex SHA-256 of the compact JSON array
  `[permitFlags, denyFlags]` (for example `[["alpha","beta"],["gamma"]]`), so it changes
  whenever a list or its order changes. A guest with no flags has the tag of `[[],[]]`.
- The call is applied only while the guest's current lists still have that tag. The check runs
  under the same row lock as the write. When the lists changed, the call is refused with
  `MYC00049` (HTTP `412`, JSON-RPC `409`) and nothing is written: read the guest again and
  retry.
- `ifMatch` is optional and also works with the partial form. Without it, the call behaves as
  described above. A call that changes nothing with a matching `ifMatch` still succeeds.
- On REST, send `ifMatch` in the body or the `If-Match` header. The body field wins when both
  are sent. Quotes around the header value are dropped, and `If-Match: *` sets no condition.

### Pending invitations and license verification

An invitation creates the guest's license right away, marked as not yet accepted. By default
such a pending license already grants access, exactly like an accepted one. Staff can require
accepted invitations instead:

```json
{
  "jsonrpc": "2.0",
  "method": "staff.instance.setLicenseVerification",
  "params": { "requireVerifiedLicenses": true },
  "id": 1
}
```

When the policy is on:

- a pending license grants nothing on REST, JSON-RPC, MCP, downstream routes or to federation
  peers; a user whose only licenses are pending gets `403` like a user with no license;
- pending licenses are removed from `x-mycelium-profile`, so downstream services never see them;
- `beginners.profile.get` still lists pending invitations, and accepting an invitation still
  works.

`staff.instance.getLicenseVerification` returns `{ requireVerifiedLicenses, updated, updatedBy }`
(`updated` and `updatedBy` are absent while nothing was ever stored). The value is stored in `instance_settings` (key `account.requireVerifiedLicenses`) and works in
every build mode. The instance that received the call applies it at once; every other instance
picks it up within 30 seconds, without a restart.

The policy is **off** by default, and the gateway logs a deprecation warning at boot while it
is off. The next major release turns it on by default; enable it now if your clients already
expect invitations to be accepted.

### Upgrading: guest flag columns

Before this release, writing guest flags on PostgreSQL failed: the `permit_flags` and
`deny_flags` columns of `guest_user_on_account` were `JSONB[]`. Before deploying the new gateway,
apply the migration as the table owner (the superuser that ran `up.sql`), with the same
`db_role` used at install time (default `service-role-mycelium`):

```bash
psql "$DATABASE_URL" \
  -f adapters/diesel_postgres/sql/migrations/20261206_01_guest_flags_text_array.sql \
  -v db_role='service-role-mycelium'
```

It converts both columns to `TEXT[]`, keeping existing values, and recreates the
`licensed_resources` view with its grant. It is safe to run twice. Fresh installs get it from
`up.sql`; SQLite (standalone mode) needs no action.

---

## Administrative roles (SystemActor)

Every administrative route and JSON-RPC namespace is guarded by a role. In REST, the role
appears as the path segment immediately after `/_adm/`.

| Role (`SystemActor`) | URL path | Typical scope |
|---|---|---|
| `Beginners` | `/_adm/beginners/` | Any authenticated user — own profile, tokens, invitations |
| `SubscriptionsManager` | `/_adm/subscriptions-manager/` | Invite guests, manage subscription accounts within a tenant |
| `UsersManager` | `/_adm/users-manager/` | Approve, activate, archive, suspend user accounts (platform) |
| `AccountManager` | `/_adm/account-manager/` | Invite guests to child accounts |
| `GuestsManager` | `/_adm/guests-manager/` | Create, update, delete guest roles |
| `GatewayManager` | `/_adm/gateway-manager/` | Read-only inspection of routes and services |
| `SystemManager` | `/_adm/system-manager/` | Error codes, outbound webhooks (platform-wide) |
| `TenantOwner` | `/_adm/tenant-owner/` | Ownership-level operations on a specific tenant |
| `TenantManager` | `/_adm/tenant-manager/` | Delegated management within a specific tenant |

`Staff` and `Manager` accounts additionally access the `managers.*` JSON-RPC namespace and
REST paths under `/_adm/managers/`, which sit above the per-tenant role hierarchy.

`Beginners` is not an administrative role — it is the namespace for self-service operations
any authenticated user may perform.

---

## Role hierarchy

```
Staff / Manager  (platform-wide)
  └── create tenants, create system accounts, manage platform guest roles
        │
        ├── TenantOwner  (per tenant)
        │     ├── create / delete TenantManager accounts
        │     ├── manage tenant metadata, archiving, verification
        │     └── configure external IdPs (e.g. Telegram bot token)
        │
        ├── TenantManager  (per tenant)
        │     ├── create / delete Subscription accounts
        │     ├── create SubscriptionManager (RoleAssociated) accounts
        │     └── manage tenant tags
        │
        ├── SubscriptionsManager  (per tenant, via RoleAssociated account)
        │     ├── invite guests to Subscription accounts
        │     └── create RoleAssociated accounts
        │
        ├── GuestsManager  (platform or tenant)
        │     └── define guest roles and their permissions
        │
        ├── UsersManager  (platform)
        │     └── approve / activate / archive User accounts
        │
        ├── AccountManager  (per tenant)
        │     └── invite guests to child accounts
        │
        └── GatewayManager  (platform)
              └── read-only inspection of routes and services
```

---

## How roles are enforced

When a request arrives at an admin route (e.g. `POST /_adm/tenant-owner/...`), Mycelium:

1. Validates the token (JWT or connection string).
2. Resolves the caller's profile, which includes their account type, tenant memberships,
   and guest roles.
3. Checks whether the resolved profile satisfies the required `SystemActor` for that route.
4. For tenant-scoped operations, also checks the `x-mycelium-tenant-id` header.
5. Returns `403` if the role or permission is missing; forwards to the use-case layer on match.

---

## First staff account

The first `Staff` account in a fresh installation is claimed once, through a page served by
the gateway. It replaces the former CLI command `myc-cli accounts create-seed-account`, removed
in 10.0.0.

1. Set `core.accountLifeCycle.staffBootstrapSecret` in the configuration. While it is set and
   the instance is unclaimed, nobody can sign in.
2. Open `/_adm/instance/bootstrap`, enter the secret and the administrator's email, and request
   a code.
3. Enter the 6-digit code sent to that email. The account is claimed as `Staff`. No session is
   issued (`200 {}`).
4. Sign in through the hosted login. When `[auth.totp] requiredFor` covers staff, this first
   login asks the administrator to enroll an authenticator app.

See [Authentication Flows](./11-authentication-flows.md) for the login flow.
