CREATE TABLE compose_login_attempts (
    browser_hash BYTEA PRIMARY KEY,
    state TEXT NOT NULL,
    nonce TEXT NOT NULL,
    verifier TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX compose_login_attempts_expiry_idx ON compose_login_attempts (expires_at);

CREATE TABLE compose_sessions (
    token_hash BYTEA PRIMARY KEY,
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX compose_sessions_expiry_idx ON compose_sessions (expires_at);

ALTER TABLE render_jobs ADD COLUMN owner_issuer TEXT, ADD COLUMN owner_subject TEXT;
ALTER TABLE render_jobs ADD CONSTRAINT render_jobs_owner_pair
    CHECK ((owner_issuer IS NULL) = (owner_subject IS NULL));
