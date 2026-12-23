# Account Secondary Emails Context

**Gathered:** 2026-12-23
**Spec:** `.claude/specs/features/account-secondary-emails/spec.md`
**Status:** Ready for design

## Feature Boundary

A signed-in user adds verified addresses to their own account, signs in with any of them and
gets the same account profile; list, remove and make-principal operations; the integrity
fixes the feature depends on.

## Implementation Decisions

### MFA and devices

- The account's TOTP (on the principal user) and the principal's known devices apply to a
  login with any address. Adding an address never opens a path without the second factor.
- The new-device alert goes to the principal address and names the address used.

### Profile access

- Licensed resources and `tenants_ownership` both follow the account: grants and ownership of
  any address of the account appear whichever address signed in.

### Orphan users

- An address that exists as a user with no account is absorbed on confirmation (attached as
  non-principal, its own TOTP and devices discarded). An address on another account is
  refused without revealing it.

### Agent's Discretion

- 6-digit code (existing email-ownership token, extended with purpose and account) rather
  than a magic link.
- Limit of 10 addresses per account.
- Refusing removal of the current session's address and of tenant-owning addresses.
- A notice to the principal address on add/remove.

## Specific References

- Flow described to the user on 2026-12-23 (add → code → confirm → notice).

## Deferred Ideas

- Merging accounts; staff management of a user's addresses; webapp screens.
