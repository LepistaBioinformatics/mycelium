-- Drop the local password hash from identity_provider. Mirrors the Postgres
-- migration 20261129_01 (staff TOTP enforcement, TOTP-12).
--
-- Password login was removed: a row with `name IS NULL` is a local user
-- (`Provider::Internal`), `name` set is an external IdP issuer. Hashes are
-- discarded on purpose.
--
-- SQLite cannot drop a column that takes part in a UNIQUE constraint, so the
-- table is rebuilt with the remaining columns and constraints of the init
-- migration. No other table references identity_provider.

CREATE TABLE identity_provider_new (
    user_id TEXT NOT NULL PRIMARY KEY,
    name TEXT,
    CONSTRAINT unique_user_name UNIQUE (user_id, name),
    FOREIGN KEY (user_id) REFERENCES "user"(id) ON DELETE CASCADE
);

INSERT INTO identity_provider_new (user_id, name)
SELECT user_id, name FROM identity_provider;

DROP TABLE identity_provider;

ALTER TABLE identity_provider_new RENAME TO identity_provider;
