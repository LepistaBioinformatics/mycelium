# CLI Reference

The `myc-cli` binary provides commands that must be run directly against the database. These
operations cannot be performed through the HTTP API because they are bootstrapping steps that
execute before any admin account exists.

---

## Installation

`myc-cli` is built alongside the gateway. After building from source:

```bash
cargo build --release
# Binary at: target/release/myc-cli
```

Or install directly:

```bash
cargo install --path ports/cli
```

---

## Database connection

All CLI commands connect directly to PostgreSQL. Provide the connection URL by setting the
`DATABASE_URL` environment variable:

```bash
export DATABASE_URL="postgres://user:pass@localhost:5432/mycelium"
```

If `DATABASE_URL` is not set, the CLI prompts you to enter it interactively (input is hidden).

---

## Commands

### Removed: `accounts create-seed-account`

The `accounts create-seed-account` command was removed in 10.0.0 together with password login.
The first `Staff` account is now claimed through the staff bootstrap page
(`/_adm/instance/bootstrap`, enabled by `core.accountLifeCycle.staffBootstrapSecret`); see
[Account Types → First staff account](./15-account-types.md#first-staff-account). Accounts that
were created by the command keep working: they sign in through the hosted login with the same
email.

---

### `native-errors init`

Seeds the database with all native Mycelium error codes. These are the error codes that the
core domain layer emits internally (prefixed `MYC`). Without this step, error responses that
carry domain codes will have no human-readable message.

```
myc-cli native-errors init
```

**No arguments.** The command reads `DATABASE_URL` (or prompts interactively) and inserts all
built-in error codes. Codes that already exist are skipped; only new codes are inserted.

**When to run:** Once, during initial installation, and again after upgrading to a new version
of Mycelium that introduces new error codes.

**Example:**

```bash
DATABASE_URL="postgres://user:pass@localhost:5432/mycelium" myc-cli native-errors init
# INFO: 42 native error codes registered
```

---

### `tls check-key-exchange`

Reports whether a TLS endpoint negotiates the hybrid post-quantum key exchange
(`X25519MLKEM768`). It needs no database and no configuration file. The
certificate is not validated. Exits with status 0 only when the hybrid group
is negotiated. See
[Post-Quantum Key Exchange in TLS](./32-post-quantum-tls.md#verifying-an-endpoint).

```bash
myc-cli tls check-key-exchange <https://host[:port] | host[:port]>
```

**Example:**

```bash
myc-cli tls check-key-exchange https://myc-01.example.com
# myc-01.example.com:443: hybrid post-quantum key exchange (X25519MLKEM768) negotiated over TLSv1.3
```

---

## Typical installation order

```bash
# 1. Apply the database schema (complete — no separate migrations to run)
psql "$DATABASE_URL" -f adapters/diesel_postgres/sql/up.sql

# 2. Seed native error codes
myc-cli native-errors init

# 3. Start the API server (with core.accountLifeCycle.staffBootstrapSecret set)
SETTINGS_PATH=settings/config.toml myc-api
```

Then claim the first staff account at `/_adm/instance/bootstrap` with the bootstrap secret and
the code emailed to the administrator, and sign in through the hosted login (see
[Account Types → First staff account](./15-account-types.md#first-staff-account)).
