CREATE TABLE cli_access_tokens (
    id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_issuer TEXT NOT NULL,
    owner_subject TEXT NOT NULL,
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    token_hash BYTEA NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL CHECK (expires_at > created_at),
    revoked_at TIMESTAMPTZ
);

CREATE INDEX cli_access_tokens_owner_idx ON cli_access_tokens (owner_issuer, owner_subject, id DESC);
