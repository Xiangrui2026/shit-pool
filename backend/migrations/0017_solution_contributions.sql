ALTER TABLE question_solutions
    ADD COLUMN contributor_issuer TEXT,
    ADD COLUMN contributor_subject TEXT,
    ADD COLUMN contributor_name TEXT,
    ADD COLUMN contributed_at TIMESTAMPTZ,
    ADD CONSTRAINT solution_contributor_complete CHECK (
        num_nonnulls(contributor_issuer, contributor_subject, contributor_name, contributed_at) IN (0, 4)
    );

CREATE INDEX question_solutions_contributions_idx ON question_solutions (id DESC)
    WHERE contributor_subject IS NOT NULL AND deleted_at IS NULL;
