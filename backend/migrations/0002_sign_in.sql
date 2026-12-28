-- Signing in with an authenticator app (ADR 0010, ADR 0019).
--
-- Neither table is a fact: credentials are replaced when a phone is lost and
-- sessions end. Both are working data.

-- The secret an owner's authenticator app shares with the server, and the
-- state that guards it against guessing.
--
-- A row is created only by the `enrol` command, which runs as the database
-- owner. The application reads the secret to check a code and updates the
-- guard columns; it cannot create, replace or delete a credential.
CREATE TABLE totp_credentials (
    owner_id        uuid PRIMARY KEY REFERENCES owners (id),
    -- Random bytes, not text.
    secret          bytea NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    -- The 30-second time step of the last code accepted, so that a code
    -- cannot be used twice.
    last_used_step  bigint,
    -- Wrong codes since the last correct one.
    failed_attempts integer NOT NULL DEFAULT 0 CHECK (failed_attempts >= 0),
    -- Sign-in is refused until this moment, whatever code is given.
    locked_until    timestamptz
);

-- One signed-in device. The device holds a random token; only its SHA-256
-- is stored, so reading this table does not let anyone sign in.
CREATE TABLE sessions (
    id           uuid PRIMARY KEY DEFAULT uuidv7(),
    owner_id     uuid NOT NULL REFERENCES owners (id),
    token_hash   bytea NOT NULL UNIQUE,
    created_at   timestamptz NOT NULL,
    -- A session not used for 30 days stops working.
    last_used_at timestamptz NOT NULL,
    -- Set when the device signs out.
    revoked_at   timestamptz
);

GRANT SELECT ON totp_credentials TO om_app;
GRANT UPDATE (last_used_step, failed_attempts, locked_until) ON totp_credentials TO om_app;

GRANT SELECT, INSERT ON sessions TO om_app;
GRANT UPDATE (last_used_at, revoked_at) ON sessions TO om_app;
