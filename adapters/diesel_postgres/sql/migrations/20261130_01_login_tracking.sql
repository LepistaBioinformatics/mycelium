-- Login tracking (new-device login alert, NDL-09/10).
--
-- `known_device` holds one row per device a user logged in from: the SHA-256
-- digest of the device cookie (never the cookie itself) or, for logins without
-- a cookie, the browser/OS family fingerprint on a login channel. It decides
-- whether a login comes from a new device.
--
-- `login_event` holds one row per successful login, shown to the user as
-- recent activity. `ip`, `user_agent`, `country_code` and `city` are personal
-- data: events are purged after `[core.loginTracking] eventRetentionDays` and
-- devices unseen for `deviceCookieLifetimeDays`. Both cascade on user delete.
--
-- Fresh installs get both tables from `up.sql`. Existing databases must apply
-- this file, otherwise every login fails to be recorded with "relation
-- known_device does not exist" (logged; logins still succeed).
--
-- Requires -v db_role, same as 20260722_01. MUST BE APPLIED AS THE TABLE OWNER
-- (normally the superuser that ran up.sql). Every statement is idempotent.

CREATE TABLE IF NOT EXISTS known_device (
    id                UUID        PRIMARY KEY,
    user_id           UUID        NOT NULL REFERENCES public.user (id) ON DELETE CASCADE,
    device_id_digest  TEXT,
    fingerprint       TEXT        NOT NULL,
    channel           TEXT        NOT NULL,
    first_seen_at     TIMESTAMPTZ NOT NULL,
    last_seen_at      TIMESTAMPTZ NOT NULL,
    last_country_code TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS known_device_user_digest_idx
    ON known_device (user_id, device_id_digest)
    WHERE device_id_digest IS NOT NULL;

CREATE INDEX IF NOT EXISTS known_device_user_fingerprint_idx
    ON known_device (user_id, fingerprint, channel);

CREATE INDEX IF NOT EXISTS known_device_last_seen_idx
    ON known_device (last_seen_at);

CREATE TABLE IF NOT EXISTS login_event (
    id               UUID        PRIMARY KEY,
    user_id          UUID        NOT NULL REFERENCES public.user (id) ON DELETE CASCADE,
    device_id_digest TEXT,
    fingerprint      TEXT        NOT NULL,
    ip               TEXT,
    user_agent       TEXT,
    channel          TEXT        NOT NULL,
    country_code     TEXT,
    city             TEXT,
    is_new_device    BOOLEAN     NOT NULL,
    alert_sent       BOOLEAN     NOT NULL DEFAULT false,
    created_at       TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS login_event_user_created_idx
    ON login_event (user_id, created_at DESC);

CREATE INDEX IF NOT EXISTS login_event_created_idx
    ON login_event (created_at);

GRANT ALL ON known_device TO :"db_role";

GRANT ALL ON login_event TO :"db_role";
