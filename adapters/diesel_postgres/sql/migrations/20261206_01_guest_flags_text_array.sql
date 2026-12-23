-- Guest permit/deny flags as plain text arrays (issue #264).
--
-- guest_user_on_account.permit_flags and deny_flags were JSONB[] while the
-- gateway binds text[]: every flag update failed with "column ... is of type
-- jsonb[] but expression is of type text[]", and a value written by SQL came
-- back through licensed_resources in the binary jsonb form, which never
-- matched a flag. Both columns become TEXT[].
--
-- Existing values are kept: each element becomes the string it encoded
-- ('"alpha"'::jsonb -> alpha; a non-string element becomes its JSON text),
-- order is kept, NULL stays NULL and an empty array stays empty.
--
-- ALTER COLUMN ... USING refuses subqueries, so the conversion goes through a
-- session-local function in pg_temp. licensed_resources selects both columns
-- and blocks the type change, so it is dropped inside the guarded block and
-- re-created below with the same text as up.sql. Dropping the view drops its
-- privileges; the GRANT restores what up.sql's blanket grant gave it.
--
-- Requires -v db_role, same as 20260722_01. MUST BE APPLIED AS THE TABLE OWNER
-- (normally the superuser that ran up.sql). Idempotent: the conversion only
-- runs while a column is still JSONB[]; the view and the grant are re-runnable.
-- Apply it before deploying the gateway that ships it; the previous gateway
-- keeps working on the migrated table (its writes start succeeding).

DO $$
BEGIN
  IF EXISTS (
    SELECT 1 FROM information_schema.columns
    WHERE table_schema = current_schema()
      AND table_name = 'guest_user_on_account'
      AND column_name IN ('permit_flags', 'deny_flags')
      AND udt_name = '_jsonb'
  ) THEN
    CREATE OR REPLACE FUNCTION pg_temp.jsonb_array_to_text_array(a JSONB[])
      RETURNS TEXT[]
      LANGUAGE sql IMMUTABLE AS $f$
        SELECT CASE WHEN a IS NULL THEN NULL ELSE COALESCE(
          (SELECT array_agg(e #>> '{}' ORDER BY o)
           FROM unnest(a) WITH ORDINALITY AS u(e, o)), '{}') END $f$;

    DROP VIEW IF EXISTS licensed_resources;

    ALTER TABLE guest_user_on_account
      ALTER COLUMN permit_flags TYPE TEXT[]
        USING pg_temp.jsonb_array_to_text_array(permit_flags),
      ALTER COLUMN deny_flags TYPE TEXT[]
        USING pg_temp.jsonb_array_to_text_array(deny_flags);
  END IF;
END $$;

-- Same text as up.sql
CREATE OR REPLACE VIEW licensed_resources AS
SELECT DISTINCT
	ac.id AS acc_id,
	ac.name AS acc_name,
	ac.is_default AS is_acc_std,
	gr.id AS gr_id,
	gr.slug AS gr_slug,
	gr.permission AS gr_perm,
	gu.email AS gu_email,
	gu.was_verified AS gu_verified,
	ac.tenant_id AS tenant_id,
    ga.permit_flags AS permit_flags,
    ga.deny_flags AS deny_flags
FROM
	guest_user_on_account AS ga
JOIN
	guest_user AS gu
ON
	ga.guest_user_id = gu.id
JOIN
	guest_role AS gr
ON
	gr.id = gu.guest_role_id
JOIN
	account AS ac
ON
	ac.id = ga.account_id
WHERE
	ac.is_deleted = FALSE
ORDER BY
    gu_email, gr_slug, acc_id, gr_id;

GRANT ALL ON licensed_resources TO :"db_role";
