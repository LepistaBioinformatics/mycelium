-- Drop the local password hash from identity_provider (staff TOTP enforcement,
-- TOTP-12).
--
-- Password login was removed: local users authenticate through the hosted
-- login (email code + TOTP), so `Provider::Internal` carries no secret. A row
-- with `name IS NULL` is a local user; `name` set is an external IdP issuer.
-- Former password users keep their `user_id`/account and are found by email.
--
-- Hashes are discarded on purpose -- they have no remaining use. MUST BE
-- APPLIED AS THE TABLE OWNER (normally the superuser that ran up.sql). Every
-- statement is idempotent. Fresh installs get this from up.sql.

ALTER TABLE identity_provider
    DROP CONSTRAINT IF EXISTS unique_user_password_hash;

ALTER TABLE identity_provider
    DROP COLUMN IF EXISTS password_hash;
