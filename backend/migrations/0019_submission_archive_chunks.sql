CREATE TABLE question_submission_archive_chunks (
    submission_id TEXT NOT NULL REFERENCES question_submissions (id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
    data BYTEA NOT NULL CHECK (octet_length(data) BETWEEN 1 AND 4194304),
    PRIMARY KEY (submission_id, chunk_index)
);

-- Older pending submissions keep their bytea. New pending submissions have an
-- empty bytea marker and store the compressed file in these bounded chunks.
