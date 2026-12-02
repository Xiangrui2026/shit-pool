CREATE TABLE paper_drafts (
    id INTEGER GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_issuer TEXT NOT NULL,
    owner_subject TEXT NOT NULL,
    title TEXT NOT NULL CHECK (char_length(title) <= 120),
    question_ids INTEGER[] NOT NULL DEFAULT '{}' CHECK (cardinality(question_ids) <= 40),
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX paper_drafts_owner_idx ON paper_drafts (owner_issuer, owner_subject, updated_at DESC, id DESC);
