//! Which API operations evict the cached profile (PCE-06, #286)
//!
//! Every JSON-RPC method of the OpenRPC document and every operation of the
//! OpenAPI document is classified here as [`Eviction::Evicts`] or
//! [`Eviction::DoesNotEvict`] with a short reason. The tests fail when a
//! method or operation is missing from these tables, or when a table lists
//! one that no longer exists, so a new mutation cannot ship without someone
//! deciding whether it changes a cached profile.
//!
//! When you add or change a handler that changes what a user's profile holds
//! (account status, name and type, guest links and flags, guest role slug and
//! permission, tenant ownership and tenant name, the owner's principal flag),
//! collect the users with `AffectedProfiles` before the use case and evict
//! them after it succeeds, then mark the entry `Evicts`. Update the entry in
//! the same change as the handler.
//!
//! For JSON-RPC a source scan also checks the dispatchers: an `Evicts`
//! method's match arm must mention `AffectedProfiles`, and a `DoesNotEvict`
//! arm must not. REST handlers get no such scan, so their entries are kept
//! right by review only.
//!
//! Handlers outside the OpenAPI document are not covered: the hosted login,
//! second-factor and federation link-callback pages (which evict when a login
//! makes the user principal), REST `accept_invitation` (which evicts), and the
//! Telegram and well-known routes. The module is compiled for tests only.

mod openapi_operations;
mod rpc_methods;
mod tests;

/// Whether an operation evicts the profiles it changes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Eviction {
    /// Evicts the cached profiles of the users it affects
    Evicts,

    /// Changes no cached profile, for the given reason
    DoesNotEvict(&'static str),
}

// ? ---------------------------------------------------------------------------
// ? Shared reasons
// ? ---------------------------------------------------------------------------

const EVICTS: Eviction = Eviction::Evicts;

const READ_ONLY: Eviction = Eviction::DoesNotEvict("read-only");

const NEW_RECORD: Eviction =
    Eviction::DoesNotEvict("creates a record no profile holds yet");

const NO_PROFILE_YET: Eviction =
    Eviction::DoesNotEvict("the caller has no profile before it");

const TOKENS: Eviction =
    Eviction::DoesNotEvict("connection strings are not in the profile");

const TOTP: Eviction =
    Eviction::DoesNotEvict("TOTP state is not in the profile");

const ACCOUNT_META: Eviction =
    Eviction::DoesNotEvict("account meta is never loaded into the profile");

const TELEGRAM: Eviction = Eviction::DoesNotEvict(
    "Telegram linking is account meta, never loaded into the profile",
);

const TENANT_META: Eviction =
    Eviction::DoesNotEvict("tenant meta is not in the profile");

const TENANT_STATUS: Eviction =
    Eviction::DoesNotEvict("tenant status is not in the profile");

const TAGS: Eviction = Eviction::DoesNotEvict("tags are not in the profile");

const WEBHOOKS: Eviction =
    Eviction::DoesNotEvict("webhooks are not in the profile");

const ERROR_CODES: Eviction =
    Eviction::DoesNotEvict("error codes are not in the profile");

const ROLE_RENAME: Eviction = Eviction::DoesNotEvict(
    "changes only the role name; the profile holds the slug",
);

const ROLE_CHILDREN: Eviction = Eviction::DoesNotEvict(
    "the licensed resources view does not join role children",
);

const WEBHOOK_SIDE_EFFECT: Eviction =
    Eviction::DoesNotEvict("only dispatches webhooks");

const SENDS_EMAIL: Eviction = Eviction::DoesNotEvict("only sends an email");

const TELEGRAM_CONFIG: Eviction =
    Eviction::DoesNotEvict("Telegram bot settings are not in the profile");

#[cfg(feature = "federation")]
const FEDERATION_SETTINGS: Eviction =
    Eviction::DoesNotEvict("federation settings are not in the profile");

#[cfg(feature = "federation")]
const FEDERATED_GRANTS: Eviction = Eviction::DoesNotEvict(
    "federated grants are attached after the cache, never cached (FED-26)",
);

const LICENSE_POLICY: Eviction = Eviction::DoesNotEvict(
    "the policy is applied after the cache, never cached (GLA-09)",
);

const TENANT_CREATION_GAP: Eviction = Eviction::DoesNotEvict(
    "known gap: the new owner's tenantsOwnership waits for profileTtl",
);
