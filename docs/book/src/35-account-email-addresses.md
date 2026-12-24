# Account Email Addresses

A person who works with more than one email address can keep all of them on one account. Each
address signs in to the same account, with the same profile and the same access. Downstream
services see one `acc_id` whichever address was used.

Every account has one **principal** address: at first, the one that created the account. It
receives the account's notices and holds its second factor. The other addresses are **secondary**. An account
holds at most 10 addresses, the principal included, and an address belongs to at most one
account.

Only the account's own person manages its addresses. Staff and managers have no operation on
another user's addresses.

Every operation on the addresses, the list included, requires an interactive sign-in by one of
the account's addresses. A request that carries a connection string
(`x-mycelium-connection-string`) is refused with HTTP `403` (JSON-RPC `-32401`), even when it
also carries a bearer token, and so is a bearer token of an address outside the account. A
leaked connection string therefore cannot add an address to the account or change its principal.

---

## Adding an address

Adding an address takes two calls: one sends a code to the new address, the other confirms it.

1. The signed-in user asks to add the address. The gateway sends an 8-digit code to that
   address. The code is valid for `tokenExpiration` seconds (see
   [Configuration](./04-configuration.md)) and accepts at most 5 wrong attempts.
2. The user enters the code received at the new address. The gateway adds the address to the
   account as a secondary address, emails a notice to the principal address naming the added
   address, and records an audit event.

The code proves that the person controls the address. It is bound to the account that asked
for it and to the address: it cannot confirm another address or another account, and no other
code (hosted login, staff bootstrap) can confirm an addition. Requesting a new code for the same
address makes the previous one stop working.

If the address belongs to another account, the request answers exactly as if it were free and
sends no code, so nobody can use it to learn which addresses are registered. The confirmation
then fails as an invalid code (`MYC00055`).

If the address was used to start a hosted login but never created an account, confirming takes
that user into the account. Its own second factor and known devices are discarded: the
account's apply from then on.

### Limits

A request is refused with `MYC00059` (HTTP `429`), and no email is sent, when:

- a code for the same account and address was requested less than 60 seconds ago;
- 5 wrong codes were already entered against the unexpired codes of that account and address;
- the account already has 5 unexpired codes;
- the address already has, over every account, 20 unexpired codes or 20 wrong codes entered
  against its unexpired codes.

A replaced code is never accepted again but keeps counting toward these limits until it
expires, so requesting a new code does not restore spent attempts. The address-wide limits are
above what one account can reach, so one account spending its budget never blocks another
account from adding the same address.

A request is also refused when the address is already on the account (`MYC00053`) or the
account already holds 10 addresses (`MYC00054`). Both are answered with HTTP `409`.

---

## Signing in with any address

Every address of the account signs in through the hosted login like the principal does (see
[Authentication Flows](./11-authentication-flows.md#hosted-login-email-code)), and lands on the
same account. A secondary address stays secondary: signing in never creates a second account
for it.

- **Second factor.** The account has one TOTP, stored on the principal address. It is asked
  whichever address signs in, and the TOTP policy applies to the account as a whole. Enabling
  or disabling TOTP from a secondary address changes the account's TOTP.
- **Devices.** Known devices are the account's. A device seen with one address is known for
  every address of the account.
- **New-device alert.** The alert goes to the principal address and names the address that
  signed in (see [Login Tracking and New-Device Alerts](./31-login-tracking.md)).
- **Login events.** Every login event records the address used. It shows up as `email` in the
  recent activity list.

A token issued by an external identity provider for a secondary address resolves to the
account's profile as well.

---

## The profile

The profile resolved from any address of an account is the account's profile:

- `acc_id` is the account's id, and the profile is active when the account is.
- `owners` lists every address of the account, the address that signed in first. Its
  `isPrincipal` flag marks the principal.
- Licensed resources include the guest grants sent to any address of the account, without
  duplicates.
- `tenantsOwnership` includes the tenants owned by any address of the account.

Downstream services should key their data on `acc_id`, never on an email address: the
address that signed in changes from one session to the next.

Any change to the account's addresses evicts the cached profile of every address of the
account, the removed one included.

---

## Removing an address

A secondary address can be removed. Its user is deleted, the principal address receives a
notice naming the removed address, and an audit event is recorded. These are refused, with
HTTP `409`:

| Case | Code |
|---|---|
| The principal address | `MYC00056` |
| The address of the current session | `MYC00057` |
| An address that owns a tenant | `MYC00058` |

Make another address the principal before removing the principal one, sign in with another
address before removing the current one, and transfer the tenant ownership before removing a
tenant owner.

Guest grants sent to a removed address stay with that address and leave the account's profile.
If the removed address signs in again, it is an unknown address: the hosted login treats it
like any new user.

---

## Making another address the principal

A secondary address can become the principal. In one transaction, the previous principal
becomes secondary, the chosen address becomes the principal, and the account's TOTP, known
devices and login history move to it. From then on, notices and new-device alerts go to the new
principal. An audit event is recorded.

The previous and the new principal addresses both receive a notice naming the two addresses, so
a change made without the person's knowledge also reaches the address they used before.

---

## API

The REST routes live under `/_adm/beginners/accounts`. `userId` is the user that holds an
address, as returned by the list.

| Operation | REST | JSON-RPC | Result |
|---|---|---|---|
| Request a code | `POST /emails` with `{ "email" }` | `beginners.accounts.emails.add` with `email` | `202` with no body; `null` |
| Confirm | `POST /emails/confirm` with `{ "email", "code" }` | `beginners.accounts.emails.confirm` with `email`, `code` | `201` with the added address |
| List | `GET /emails` | `beginners.accounts.emails.list` | `200` with the addresses, principal first |
| Remove | `DELETE /emails/{userId}` | `beginners.accounts.emails.remove` with `userId` | `204`; `null` |
| Make principal | `PATCH /emails/{userId}/principal` | `beginners.accounts.emails.makePrincipal` with `userId` | `204`; `null` |

Each address is returned as:

```json
{
  "userId": "00000000-0000-0000-0000-000000000001",
  "email": "user-02@example.com",
  "isPrincipal": false,
  "created": "2026-12-23T10:15:00-03:00"
}
```

A caller without an account is refused as a user not found (`MYC00009`, HTTP `400`), and so is
a `userId` that is not an address of the caller's account. See [Error Codes](./17-error-codes.md)
for every code.

---

## Upgrading

The release adds a database constraint: an address belongs to at most one account. Users that
started a hosted login without creating an account are not affected.

- **PostgreSQL** (full and postgres-only modes): apply
  `adapters/diesel_postgres/sql/migrations/20261223_01_account_secondary_emails.sql` as the
  table owner (the superuser that ran `up.sql`). It also adds the `email` column of
  `login_event`. It is safe to run twice. Fresh installs get it from `up.sql`.
- **SQLite** (standalone mode): the gateway applies the migration at start.

The constraint cannot be created while one address belongs to two accounts. In that case the
PostgreSQL migration stops before changing anything, with a message
ending in `email(s) belong to more than one account`; on SQLite the gateway fails to start with a
`UNIQUE` constraint error and the migration is rolled back. List the duplicated addresses with:

```sql
SELECT email, count(*) FROM public.user
WHERE account_id IS NOT NULL
GROUP BY email HAVING count(*) > 1;
```

(on SQLite, the table is `"user"`). Keep one row per address, then apply the migration again,
or start the gateway again on SQLite.
