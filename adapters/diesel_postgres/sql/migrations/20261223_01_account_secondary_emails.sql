-- Account secondary emails (issue #315, DATA-02 and LOGIN-05).
--
-- An account may hold several verified addresses, one `user` row each. An
-- address belongs to at most one account: the partial unique index
-- `unique_user_email_with_account` refuses a second row with the same email
-- and a non-null `account_id`. Rows without an account (hosted login started,
-- no account created yet) stay free to repeat.
--
-- The index cannot be built while duplicates exist, so the block below stops
-- the migration first and names them. List the duplicated addresses with:
--
--   SELECT email, count(*) FROM public.user
--   WHERE account_id IS NOT NULL
--   GROUP BY email HAVING count(*) > 1;
--
-- Resolve each one (keep one row per address), then apply this file again.
--
-- `login_event.email` records the address used to sign in (nullable: older
-- events keep NULL).
--
-- MUST BE APPLIED AS THE TABLE OWNER (normally the superuser that ran up.sql).
-- No -v db_role is needed: the index and the column inherit the table grants.
-- Every statement is idempotent.

DO $$
DECLARE
  duplicated BIGINT;
BEGIN
  SELECT count(*) INTO duplicated FROM (
    SELECT email FROM public.user
    WHERE account_id IS NOT NULL
    GROUP BY email HAVING count(*) > 1
  ) AS duplicates;

  IF duplicated > 0 THEN
    RAISE EXCEPTION
      '% email(s) belong to more than one account', duplicated
      USING HINT = 'List them with: SELECT email, count(*) FROM public.user '
        'WHERE account_id IS NOT NULL GROUP BY email HAVING count(*) > 1; '
        'keep one row per email, then apply this migration again.';
  END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS unique_user_email_with_account
    ON public.user (email)
    WHERE account_id IS NOT NULL;

ALTER TABLE login_event ADD COLUMN IF NOT EXISTS email TEXT;
