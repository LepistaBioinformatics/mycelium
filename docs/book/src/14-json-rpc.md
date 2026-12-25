# JSON-RPC Interface

This is the API of the gateway itself. To protect your own JSON-RPC service
behind it, see [JSON-RPC Routes](./36-json-rpc-routes.md).

Mycelium exposes all administrative operations through a **JSON-RPC 2.0** interface at
`POST /_adm/rpc`. This endpoint accepts both single requests and batched arrays of requests.

The JSON-RPC interface mirrors the REST admin API — every operation available through the REST
routes is also available as a JSON-RPC method. Prefer JSON-RPC when building programmatic clients,
automation scripts, or AI agent integrations.

---

## Transport

```
POST /_adm/rpc
Authorization: Bearer <jwt>          # or x-mycelium-connection-string
Content-Type: application/json
```

Single request:

```json
{
  "jsonrpc": "2.0",
  "method": "beginners.profile.get",
  "params": {},
  "id": 1
}
```

Batch request (array):

```json
[
  { "jsonrpc": "2.0", "method": "beginners.profile.get", "params": {}, "id": 1 },
  { "jsonrpc": "2.0", "method": "gatewayManager.routes.list", "params": {}, "id": 2 }
]
```

---

## Discovery

### `rpc.discover`

Returns the OpenRPC specification for this server — the full list of methods, their parameter
schemas, and result schemas.

```json
{ "jsonrpc": "2.0", "method": "rpc.discover", "params": {}, "id": 1 }
```

Parameter schemas are generated from the gateway's parameter types, so they carry the real
types and bounds. Many result schemas are opaque on purpose: they declare `type: object`
(or `array`) with an empty `properties` map instead of listing the fields. The result types live
in the domain core, which has no JSON Schema support. The empty `properties` map is kept for code
generators such as `open-rpc-generator`. For the fields of a result, read the schema of the
matching REST operation in the OpenAPI document: a JSON-RPC result carries the same fields as the
response body of its REST mirror. Fetch methods return `null` when nothing is found, even where
the result schema does not list `null`.

---

## Method Reference

Methods are organized by namespace. The namespace corresponds to the role required to call them
(see [Account Types and Roles](./15-account-types.md)).

### `managers` — Platform-wide operations

Requires: **staff** or **manager** role.

| Method | Description |
|---|---|
| `managers.accounts.createSystemAccount` | Create a system-level account |
| `managers.guestRoles.createSystemRoles` | Create platform-wide guest roles |
| `managers.tenants.create` | Create a new tenant |
| `managers.tenants.list` | List all tenants |
| `managers.tenants.delete` | Delete a tenant |
| `managers.tenants.includeTenantOwner` | Assign a tenant owner to a tenant |
| `managers.tenants.excludeTenantOwner` | Remove a tenant owner from a tenant |

---

### `accountManager` — Account manager operations

Requires: **accounts-manager** role.

| Method | Description |
|---|---|
| `accountManager.guests.guestToChildrenAccount` | Invite a user as a guest to a child account |
| `accountManager.guestRoles.listGuestRoles` | List available guest roles |
| `accountManager.guestRoles.fetchGuestRoleDetails` | Get details of a specific guest role |

---

### `gatewayManager` — Gateway inspection

Requires: **gateway-manager** role.

| Method | Description |
|---|---|
| `gatewayManager.routes.list` | List all registered routes |
| `gatewayManager.services.list` | List all registered downstream services |
| `gatewayManager.tools.list` | List all discoverable tools exposed to AI agents |

---

### `beginners` — Self-service / user operations

Requires: **authenticated** (any logged-in user). No admin role needed.

**Accounts**

| Method | Description |
|---|---|
| `beginners.accounts.create` | Create a personal account |
| `beginners.accounts.get` | Get own account details |
| `beginners.accounts.updateName` | Update own display name |
| `beginners.accounts.delete` | Delete own account |

**Account email addresses**

| Method | Params | Description |
|---|---|---|
| `beginners.accounts.emails.add` | `email` | Send an 8-digit code to an address to add to the own account; `null` whether or not the address belongs to another account |
| `beginners.accounts.emails.confirm` | `email`, `code` | Add the address as a secondary address; returns `{ userId, email, isPrincipal, created }` |
| `beginners.accounts.emails.list` | — | List the addresses of the own account, the principal first |
| `beginners.accounts.emails.remove` | `userId` | Remove a secondary address (not the principal, the session address or a tenant owner) |
| `beginners.accounts.emails.makePrincipal` | `userId` | Make a secondary address the principal; the account's TOTP and known devices move to it |

REST mirror: `POST`/`GET /_adm/beginners/accounts/emails`, `POST .../emails/confirm`,
`DELETE .../emails/{userId}`, `PATCH .../emails/{userId}/principal`. See
[Account Email Addresses](./35-account-email-addresses.md).

**Profile**

| Method | Description |
|---|---|
| `beginners.profile.get` | Get own resolved profile (tenants, roles, access scopes) |

**Tenants**

| Method | Description |
|---|---|
| `beginners.tenants.getPublicInfo` | Get public metadata for a tenant |

**Guests**

| Method | Description |
|---|---|
| `beginners.guests.acceptInvitation` | Accept a guest invitation to a tenant |

**Tokens**

| Method | Description |
|---|---|
| `beginners.tokens.create` | Create a connection string token |
| `beginners.tokens.createNotification` | Create a connection string a service uses to send emails |
| `beginners.tokens.listNotificationServices` | List the services you can issue notification strings for, and the expiration cap |
| `beginners.tokens.list` | List own active tokens |
| `beginners.tokens.revoke` | Revoke a specific token |
| `beginners.tokens.delete` | Delete a token |

**Login activity**

| Method | Params | Description |
|---|---|---|
| `beginners.loginActivity.list` | `page?` (default 1), `pageSize?` (default 10, at most 100) | List the authenticated user's own logins, newest first (time, channel, browser, OS, IP, location, new-device flag) |

REST mirror: `GET /_adm/beginners/users/login-activity?page=&pageSize=`. See
[Login Tracking and New-Device Alerts](./31-login-tracking.md#recent-activity).

**Metadata**

| Method | Description |
|---|---|
| `beginners.meta.create` | Create account metadata entry |
| `beginners.meta.update` | Update account metadata entry |
| `beginners.meta.delete` | Delete account metadata entry |

**Telegram**

| Method | Params | Description |
|---|---|---|
| `beginners.telegram.link` | `tenantId`, `initData` | Verify the Mini App initData against the tenant's bot and link the Telegram user to the caller's account |
| `beginners.telegram.unlink` | none | Remove the Telegram user from the caller's account |

`beginners.telegram.link` fails with `409` (`MYC00050`) when the account already has a Telegram
identity or the Telegram id is linked to another account. `beginners.telegram.unlink` fails with
`-32602` (`MYC00051`) when the account has no Telegram identity. REST mirrors: `POST` and
`DELETE /_adm/auth/telegram/link`. Logging in with Telegram and the
bot webhook are unauthenticated and stay REST only.

**Users and authentication**

| Method | Params | Description |
|---|---|---|
| `beginners.users.create` | `email`, `firstName?`, `lastName?` | Register a user bound to an external identity provider (requires a Bearer token from that provider) |
| `beginners.users.totpStartActivation` | `qrCode?` | Begin TOTP 2FA setup for the authenticated user |
| `beginners.users.totpFinishActivation` | `token` | Complete TOTP 2FA setup for the authenticated user |
| `beginners.users.totpDisable` | `token` | Disable TOTP 2FA for the authenticated user; refused with `MYC00044` when the account is covered by `[auth.totp] requiredFor` |

The `totp*` methods act on the authenticated user; they take no `email`. There is no login
method: sessions come from the hosted login (see
[Authentication Flows](./11-authentication-flows.md)). The password methods
(`checkEmailPasswordValidity`, `startPasswordRedefinition`, `checkTokenAndResetPassword`),
`totpCheckToken` and `checkTokenAndActivateUser` were removed in 10.0.0.

---

### `guestManager` — Guest role management

Requires: **guests-manager** role.

| Method | Description |
|---|---|
| `guestManager.guestRoles.create` | Create a guest role |
| `guestManager.guestRoles.list` | List guest roles |
| `guestManager.guestRoles.delete` | Delete a guest role |
| `guestManager.guestRoles.updateNameAndDescription` | Update role name and description |
| `guestManager.guestRoles.updatePermission` | Update role permission level |
| `guestManager.guestRoles.insertRoleChild` | Add a child role to a parent |
| `guestManager.guestRoles.removeRoleChild` | Remove a child role |

---

### `systemManager` — System-level management

Requires: **system-manager** role.

**Error codes**

| Method | Description |
|---|---|
| `systemManager.errorCodes.create` | Create a custom error code |
| `systemManager.errorCodes.list` | List all error codes |
| `systemManager.errorCodes.get` | Get a specific error code |
| `systemManager.errorCodes.updateMessageAndDetails` | Update error code message and details |
| `systemManager.errorCodes.delete` | Delete an error code |

**Webhooks**

| Method | Description |
|---|---|
| `systemManager.webhooks.create` | Register an outbound webhook |
| `systemManager.webhooks.list` | List registered webhooks |
| `systemManager.webhooks.update` | Update a webhook |
| `systemManager.webhooks.delete` | Delete a webhook |

---

### `subscriptionsManager` — Subscription account management

Requires: **subscriptions-manager** role.

**Accounts**

| Method | Description |
|---|---|
| `subscriptionsManager.accounts.createSubscriptionAccount` | Create a subscription account |
| `subscriptionsManager.accounts.createRoleAssociatedAccount` | Create a role-associated account |
| `subscriptionsManager.accounts.list` | List subscription accounts |
| `subscriptionsManager.accounts.get` | Get a specific subscription account |
| `subscriptionsManager.accounts.updateNameAndFlags` | Update account name and flags |
| `subscriptionsManager.accounts.propagateSubscriptionAccount` | Propagate account across tenants |

**Guests**

| Method | Description |
|---|---|
| `subscriptionsManager.guests.listLicensedAccountsOfEmail` | List licensed accounts for an email |
| `subscriptionsManager.guests.guestUserToSubscriptionAccount` | Invite a user to a subscription account |
| `subscriptionsManager.guests.updateFlagsFromSubscriptionAccount` | Replace a guest's `permitFlags` and `denyFlags`, or add and remove single flags with `addPermitFlags`, `removePermitFlags`, `addDenyFlags` and `removeDenyFlags`; `email` picks the guest and is required when several guests share the role on the account; the optional `ifMatch` applies the change only while the lists still have that `flagsEtag` (see [Per-guest flags](./15-account-types.md#per-guest-flags)) |
| `subscriptionsManager.guests.revokeUserGuestToSubscriptionAccount` | Revoke a guest invitation |
| `subscriptionsManager.guests.listGuestOnSubscriptionAccount` | List guests on a subscription account, each with its `permitFlags`, `denyFlags` and `flagsEtag` there |

**Guest roles**

| Method | Description |
|---|---|
| `subscriptionsManager.guestRoles.list` | List guest roles for a subscription |
| `subscriptionsManager.guestRoles.get` | Get a specific guest role |

**Tags**

| Method | Description |
|---|---|
| `subscriptionsManager.tags.create` | Create a tag |
| `subscriptionsManager.tags.update` | Update a tag |
| `subscriptionsManager.tags.delete` | Delete a tag |

---

### `tenantManager` — Tenant internal management

Requires: **tenant-manager** role.

**Accounts**

| Method | Description |
|---|---|
| `tenantManager.accounts.createSubscriptionManagerAccount` | Create a subscription manager account within the tenant |
| `tenantManager.accounts.deleteSubscriptionAccount` | Delete a subscription account |

**Guests**

| Method | Description |
|---|---|
| `tenantManager.guests.guestUserToSubscriptionManagerAccount` | Invite a user as subscription manager |
| `tenantManager.guests.revokeUserGuestToSubscriptionManagerAccount` | Revoke subscription manager invitation |

**Tags**

| Method | Description |
|---|---|
| `tenantManager.tags.create` | Create a tenant tag |
| `tenantManager.tags.update` | Update a tenant tag |
| `tenantManager.tags.delete` | Delete a tenant tag |

**Tenant**

| Method | Description |
|---|---|
| `tenantManager.tenant.get` | Get tenant details |

---

### `tenantOwner` — Tenant ownership operations

Requires: **tenant-owner** role.

**Accounts**

| Method | Description |
|---|---|
| `tenantOwner.accounts.createManagementAccount` | Create a management account for the tenant |
| `tenantOwner.accounts.deleteTenantManagerAccount` | Delete a tenant manager account |

**Metadata**

| Method | Description |
|---|---|
| `tenantOwner.meta.create` | Create tenant metadata |
| `tenantOwner.meta.delete` | Delete tenant metadata |

**Ownership**

| Method | Description |
|---|---|
| `tenantOwner.owner.guest` | Add a co-owner to the tenant |
| `tenantOwner.owner.revoke` | Remove a co-owner from the tenant |

**Telegram**

| Method | Params | Description |
|---|---|---|
| `tenantOwner.telegram.setConfig` | `tenantId`, `botToken`, `webhookSecret` | Store the tenant's bot token and webhook secret, encrypted |

REST mirror: `POST /_adm/tenant-owner/telegram/config`.

**Tenant**

| Method | Description |
|---|---|
| `tenantOwner.tenant.updateNameAndDescription` | Update tenant name and description |
| `tenantOwner.tenant.updateArchivingStatus` | Archive or unarchive the tenant |
| `tenantOwner.tenant.updateTrashingStatus` | Trash or restore the tenant |
| `tenantOwner.tenant.updateVerifyingStatus` | Mark the tenant as verified or unverified |

---

### `userManager` — User account lifecycle (platform admins)

Requires: **users-manager** role.

| Method | Description |
|---|---|
| `userManager.account.approve` | Approve a user account registration |
| `userManager.account.disapprove` | Disapprove a user account registration |
| `userManager.account.activate` | Re-activate a suspended user account |
| `userManager.account.deactivate` | Suspend a user account |
| `userManager.account.archive` | Archive a user account |
| `userManager.account.unarchive` | Restore an archived user account |

---

### `service` — Service discovery

Requires: authenticated.

| Method | Description |
|---|---|
| `service.listDiscoverableServices` | List all services marked as discoverable for AI agent use |

---

### `staff` — Privilege escalation and user recovery

Requires: **staff** role.

| Method | Description |
|---|---|
| `staff.accounts.upgradePrivileges` | Upgrade an account to staff privileges |
| `staff.accounts.downgradePrivileges` | Downgrade a staff account to standard privileges |
| `staff.users.resetTotp` | Reset another user's TOTP (`{ "email": "..." }`); the user enrolls again at the next login. Audited and notified by email |
| `staff.instance.getLicenseVerification` | Read the license verification policy: `{ requireVerifiedLicenses, updated, updatedBy }` |
| `staff.instance.setLicenseVerification` | Set the policy (`{ "requireVerifiedLicenses": true }`); when on, pending invitations grant nothing (see [Pending invitations and license verification](./15-account-types.md#pending-invitations-and-license-verification)) |

---

## Error responses

JSON-RPC errors follow the standard format:

```json
{
  "jsonrpc": "2.0",
  "error": {
    "code": -32600,
    "message": "Invalid request"
  },
  "id": null
}
```

Standard error codes:

| Code | Meaning |
|---|---|
| `-32700` | Parse error — invalid JSON |
| `-32600` | Invalid request — not a valid JSON-RPC 2.0 object |
| `-32601` | Method not found |
| `-32602` | Invalid params |
| `-32603` | Internal error |

Authentication failures return HTTP 401 before the JSON-RPC layer is reached. Authorization
failures (wrong role) return a JSON-RPC error with code `-32603` and a domain-specific message.
