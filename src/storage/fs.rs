use std::path::Path;

use tokio::io::BufReader;

use super::RawStream;
use crate::config::FILE_STORAGE_PATH;
use crate::error::Result;

fn resolve(path: &str) -> String {
    format!("{}{path}", *FILE_STORAGE_PATH)
}

pub async fn upload(buffer: &[u8], path: &str) -> Result<()> {
    let path = resolve(path);
    if let Some(parent) = Path::new(&path).parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, buffer).await.map_err(Into::into)
}

pub async fn download(path: &str) -> Result<(RawStream, Option<u64>)> {
    let file = tokio::fs::File::open(resolve(path)).await?;
    let size = file.metadata().await?.len();

    Ok((Box::pin(BufReader::new(file)), Some(size)))
}

pub async fn remove(path: &str) -> Result<()> {
    tokio::fs::remove_file(resolve(path))
        .await
        .map_err(Into::into)
}
