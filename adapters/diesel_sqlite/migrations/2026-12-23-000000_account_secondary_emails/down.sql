ALTER TABLE login_event DROP COLUMN email;
DROP INDEX IF EXISTS unique_user_email_with_account;
