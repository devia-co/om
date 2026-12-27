-- The first shape of the log. See docs/design.md and ADR 0004.
--
-- Facts (owners, blobs, entries) are append-only. Two guards enforce it:
--   1. the role the application connects as is granted INSERT and SELECT only;
--   2. a trigger rejects UPDATE, DELETE and TRUNCATE for every role.
-- Derivations and jobs are working data and may be changed.
--
-- This migration runs as the database owner.

-- The role the backend connects as. Created here, in plain SQL, so that it
-- has no privileges beyond the grants below. (A role created through Neon's
-- console or API is made a member of neon_superuser, which may write to every
-- table regardless of grants.) It cannot log in until a password is set for
-- it, which is done outside migrations so that no secret is stored here.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'om_app') THEN
        CREATE ROLE om_app NOLOGIN;
    END IF;

    -- Refuse to continue if the role is more powerful than intended, however
    -- it came to exist.
    IF EXISTS (
        SELECT FROM pg_roles
        WHERE rolname = 'om_app'
          AND (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb
               OR pg_has_role('om_app', 'pg_write_all_data', 'MEMBER'))
    ) THEN
        RAISE EXCEPTION 'role om_app has more privileges than the application may have';
    END IF;
END
$$;

-- Who an entry belongs to. One person for now.
CREATE TABLE owners (
    id         uuid PRIMARY KEY DEFAULT uuidv7(),
    created_at timestamptz NOT NULL DEFAULT now()
);

-- A stored file: recorded audio, an image. Named by the SHA-256 of its
-- content, so the same file is stored once and can be verified.
CREATE TABLE blobs (
    hash        text PRIMARY KEY CHECK (hash ~ '^[0-9a-f]{64}$'),
    mime        text NOT NULL CHECK (mime <> ''),
    bytes       bigint NOT NULL CHECK (bytes >= 0),
    -- Length of audio or video in milliseconds; NULL for anything else.
    duration_ms bigint CHECK (duration_ms >= 0),
    created_at  timestamptz NOT NULL DEFAULT now()
);

-- One fact: "at 10:12 I recorded this audio".
CREATE TABLE entries (
    -- Chosen by the client (a time-ordered UUID), so sending the same entry
    -- twice cannot create two.
    id          uuid PRIMARY KEY,
    owner_id    uuid NOT NULL REFERENCES owners (id),
    -- When it happened, and when it entered the log. They differ for
    -- anything imported after the fact.
    occurred_at timestamptz NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    -- For example 'work:researchx'. Not used by the first version of the app.
    thread      text,
    -- voice, text, image, ...
    kind        text NOT NULL CHECK (kind <> ''),
    -- How it got here: manual, or the name of an importer.
    source      text NOT NULL DEFAULT 'manual' CHECK (source <> ''),
    -- Text typed by the person, if any.
    body        text,
    -- The file, if any.
    blob_hash   text REFERENCES blobs (hash),
    -- Set when this entry annotates or corrects an earlier one. Nothing is
    -- ever edited; a correction is a new entry.
    parent_id   uuid REFERENCES entries (id),
    -- Anything not yet settled enough to deserve a column.
    meta        jsonb NOT NULL DEFAULT '{}'
);

-- The timeline: one person's entries, newest first.
CREATE INDEX entries_timeline ON entries (owner_id, occurred_at DESC, id DESC);
CREATE INDEX entries_parent ON entries (parent_id) WHERE parent_id IS NOT NULL;

-- Something computed from an entry: a transcript, a description, a diagram.
-- Disposable: it can be deleted and produced again, possibly by a better
-- model, so it records which model made it.
CREATE TABLE derivations (
    id         uuid PRIMARY KEY DEFAULT uuidv7(),
    entry_id   uuid NOT NULL REFERENCES entries (id),
    -- transcript, description, ...
    kind       text NOT NULL CHECK (kind <> ''),
    model      text NOT NULL CHECK (model <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    -- The searchable text.
    content    text NOT NULL,
    -- Structure that goes with the text: detected language, timed segments.
    detail     jsonb NOT NULL DEFAULT '{}'
);

-- The newest derivation of a kind for an entry is the one shown.
CREATE INDEX derivations_latest ON derivations (entry_id, kind, created_at DESC);

-- Background work to produce a derivation (ADR 0011). Working state: it is
-- updated as the work progresses and is neither a fact nor a derivation.
CREATE TABLE jobs (
    id         uuid PRIMARY KEY DEFAULT uuidv7(),
    entry_id   uuid NOT NULL REFERENCES entries (id),
    -- transcribe, ...
    kind       text NOT NULL CHECK (kind <> ''),
    status     text NOT NULL DEFAULT 'waiting'
               CHECK (status IN ('waiting', 'running', 'done', 'failed')),
    attempts   integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    last_error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- Finding the next job to run.
CREATE INDEX jobs_pending ON jobs (created_at) WHERE status IN ('waiting', 'running');

-- Guard 2: facts cannot be changed or removed, by any role. Removing
-- something for real (for instance when a person asks for their data to be
-- deleted) is a deliberate act by the database owner, who has to disable
-- this trigger first.
CREATE FUNCTION forbid_changing_facts() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'facts are immutable: % on "%" is not allowed', TG_OP, TG_TABLE_NAME
        USING ERRCODE = 'restrict_violation';
END
$$;

CREATE TRIGGER owners_immutable BEFORE UPDATE OR DELETE ON owners
    FOR EACH ROW EXECUTE FUNCTION forbid_changing_facts();
CREATE TRIGGER owners_no_truncate BEFORE TRUNCATE ON owners
    FOR EACH STATEMENT EXECUTE FUNCTION forbid_changing_facts();

CREATE TRIGGER blobs_immutable BEFORE UPDATE OR DELETE ON blobs
    FOR EACH ROW EXECUTE FUNCTION forbid_changing_facts();
CREATE TRIGGER blobs_no_truncate BEFORE TRUNCATE ON blobs
    FOR EACH STATEMENT EXECUTE FUNCTION forbid_changing_facts();

CREATE TRIGGER entries_immutable BEFORE UPDATE OR DELETE ON entries
    FOR EACH ROW EXECUTE FUNCTION forbid_changing_facts();
CREATE TRIGGER entries_no_truncate BEFORE TRUNCATE ON entries
    FOR EACH STATEMENT EXECUTE FUNCTION forbid_changing_facts();

-- Guard 1: what the application may do. Nothing is granted by default.
GRANT SELECT, INSERT ON owners, blobs, entries TO om_app;
GRANT SELECT, INSERT, DELETE ON derivations TO om_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON jobs TO om_app;
