DROP INDEX IF EXISTS login_event_created_idx;
DROP INDEX IF EXISTS login_event_user_created_idx;
DROP TABLE IF EXISTS login_event;
DROP INDEX IF EXISTS known_device_last_seen_idx;
DROP INDEX IF EXISTS known_device_user_fingerprint_idx;
DROP INDEX IF EXISTS known_device_user_digest_idx;
DROP TABLE IF EXISTS known_device;
