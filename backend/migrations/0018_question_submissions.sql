CREATE TABLE question_submissions (
    id TEXT PRIMARY KEY DEFAULT replace(gen_random_uuid()::text, '-', ''),
    status TEXT NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'processing', 'review', 'published', 'rejected', 'failed')),
    archive BYTEA,
    lease_until TIMESTAMPTZ,
    attempt SMALLINT NOT NULL DEFAULT 0,
    draft JSONB,
    question_count INTEGER NOT NULL DEFAULT 0,
    published_ids INTEGER[] NOT NULL DEFAULT '{}',
    error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((archive IS NOT NULL) = (status IN ('queued', 'processing'))),
    CHECK ((draft IS NOT NULL) = (status = 'review')),
    CHECK ((lease_until IS NOT NULL) = (status = 'processing'))
);

CREATE INDEX question_submissions_status_idx ON question_submissions (status, created_at);
CREATE INDEX question_submissions_created_idx ON question_submissions (created_at);

CREATE TABLE question_submission_images (
    submission_id TEXT NOT NULL REFERENCES question_submissions (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    data BYTEA NOT NULL,
    PRIMARY KEY (submission_id, name)
);
