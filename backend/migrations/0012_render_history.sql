ALTER TABLE render_jobs
    ADD COLUMN title TEXT,
    ADD COLUMN retry_of TEXT,
    ADD COLUMN artifacts_removed_at TIMESTAMPTZ;

UPDATE render_jobs SET title = snapshot->>'title';
ALTER TABLE render_jobs ALTER COLUMN title SET NOT NULL;

CREATE INDEX render_jobs_owner_history_idx
    ON render_jobs (owner_issuer, owner_subject, created_at DESC, id DESC)
    WHERE owner_issuer IS NOT NULL;

CREATE INDEX render_jobs_retry_idx ON render_jobs (retry_of) WHERE retry_of IS NOT NULL;
CREATE INDEX render_jobs_active_idx ON render_jobs (status) WHERE status IN ('queued', 'running');
CREATE INDEX render_jobs_cleanup_idx ON render_jobs (finished_at, id)
    WHERE finished_at IS NOT NULL AND artifacts_removed_at IS NULL;

CREATE VIEW render_job_history AS
SELECT id, title, owner_issuer, owner_subject, created_at, has_answers, error,
       CASE WHEN status = 'completed' AND finished_at <= now() - interval '1 hour'
            THEN 'expired' ELSE status END AS status,
       (extract(epoch FROM created_at) * 1000)::bigint AS created_at_ms,
       CASE WHEN status = 'completed'
            THEN (extract(epoch FROM finished_at + interval '1 hour') * 1000)::bigint END AS download_until_ms
FROM render_jobs;
