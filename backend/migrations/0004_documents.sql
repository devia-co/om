-- Documents: text that is written over time, and the one thing here that
-- changes (ADR 0067). A document is an entry of kind `document`, which is
-- the fact that it was started and when, and never changes; what the
-- document says is kept here, and is replaced each time it is saved.

CREATE TABLE documents (
    entry_id   uuid PRIMARY KEY REFERENCES entries (id),
    -- Markdown. Empty until something is written.
    body       text NOT NULL DEFAULT '',
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- What a document said before it was changed: at most one copy a day for
-- each document, kept so that text lost to a mistake can be brought back.
-- Nothing shows them yet.
CREATE TABLE document_versions (
    id         uuid PRIMARY KEY DEFAULT uuidv7(),
    entry_id   uuid NOT NULL REFERENCES documents (entry_id),
    body       text NOT NULL,
    -- When the document came to say this.
    written_at timestamptz NOT NULL,
    kept_at    timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX document_versions_latest ON document_versions (entry_id, kept_at DESC);

-- The application writes documents; what they said before it only adds to.
GRANT SELECT, INSERT, UPDATE ON documents TO om_app;
GRANT SELECT, INSERT ON document_versions TO om_app;
