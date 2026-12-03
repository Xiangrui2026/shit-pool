mod archive;
mod format;
mod latex;
mod repository;

use std::time::Duration;

use sqlx::PgPool;

pub(crate) use archive::supported;
pub(crate) use repository::{
    PublishError, Review, Summary, enqueue, image, list, publish, reject, review, status,
};

pub(crate) const MAX_UPLOAD: usize = 150 * 1024 * 1024;
const MAX_EXPANDED: usize = 192 * 1024 * 1024;

pub(crate) async fn run(pool: PgPool) {
    let mut cleanup = tokio::time::interval(Duration::from_secs(600));
    let mut check = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = cleanup.tick() => {
                if let Err(error) = repository::cleanup(&pool).await {
                    eprintln!("Question submission cleanup failed: {error}");
                }
            }
            _ = check.tick() => {
                if let Err(error) = process(&pool).await {
                    eprintln!("Question submission worker database operation failed: {error}");
                }
            }
        }
    }
}

async fn process(pool: &PgPool) -> Result<(), sqlx::Error> {
    let Some(job) = repository::claim(pool).await? else {
        return Ok(());
    };
    let input = job.read_archive(pool).await?;
    let result = match archive::unpack(input).await {
        Ok(file) => {
            tokio::task::spawn_blocking(move || format::parse(std::io::BufReader::new(file)))
                .await
                .unwrap_or_else(|_| Err("archive_processing_failed".into()))
        }
        Err(error) => Err(error),
    };
    repository::finish(pool, &job.id, job.attempt, result).await
}
