-- Account secondary emails (issue #315). Mirrors the Postgres migration
-- 20261223_01:
--
-- An email belongs to at most one account: the partial unique index refuses
-- a second "user" row with the same email and a non-null account_id. Rows
-- without an account may repeat it.
--
-- `login_event.email` records the address used to sign in (NULL for older
-- events).
--
-- SQLite has no DO block for a pre-check: if one email already belongs to
-- two accounts, the index fails with a UNIQUE constraint error and the
-- migration rolls back. List them with
--   SELECT email, count(*) FROM "user" WHERE account_id IS NOT NULL
--   GROUP BY email HAVING count(*) > 1;
-- keep one row per email, then start the gateway again.

CREATE UNIQUE INDEX unique_user_email_with_account
    ON "user" (email)
    WHERE account_id IS NOT NULL;

ALTER TABLE login_event ADD COLUMN email TEXT;
