-- Restores the password_hash column (empty: dropped hashes are not
-- recoverable).

CREATE TABLE identity_provider_old (
    user_id TEXT NOT NULL PRIMARY KEY,
    name TEXT,
    password_hash TEXT,
    CONSTRAINT unique_user_password_hash UNIQUE (user_id, password_hash),
    CONSTRAINT unique_user_name UNIQUE (user_id, name),
    FOREIGN KEY (user_id) REFERENCES "user"(id) ON DELETE CASCADE
);

INSERT INTO identity_provider_old (user_id, name)
SELECT user_id, name FROM identity_provider;

DROP TABLE identity_provider;

ALTER TABLE identity_provider_old RENAME TO identity_provider;
