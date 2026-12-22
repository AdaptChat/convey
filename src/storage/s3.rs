use std::{io, sync::LazyLock, time::Duration};

use futures_util::TryStreamExt;
use reqwest::{Client, StatusCode};
use tokio_util::io::StreamReader;

use super::RawStream;
use crate::config::get_s3_bucket;
use crate::error::{Error, Result};

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .expect("failed to initialize S3 client")
});

pub async fn upload(buffer: &[u8], path: &str) -> Result<()> {
    let status = get_s3_bucket()
        .put_object(path, buffer)
        .await?
        .status_code();
    ensure_success(status)
}

pub async fn download(path: &str) -> Result<(RawStream, Option<u64>)> {
    // The streams of `rust-s3` cannot be sent between threads and end silently on errors, which
    // would look like a complete file to the client.
    let url = get_s3_bucket().presign_get(path, 60, None)?;
    let response = CLIENT
        .get(url)
        .send()
        .await
        .map_err(|e| Error::S3Error(e.without_url().to_string()))?;

    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return Err(Error::NotFound);
    }
    ensure_success(status.as_u16())?;

    let size = response.content_length();
    let stream = response
        .bytes_stream()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e.without_url()));
    Ok((Box::pin(StreamReader::new(stream)), size))
}

pub async fn remove(path: &str) -> Result<()> {
    let status = get_s3_bucket().delete_object(path).await?.status_code();
    ensure_success(status)
}

fn ensure_success(status: u16) -> Result<()> {
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(Error::S3Error(format!(
            "S3 returned unsuccessful status code ({status})"
        )))
    }
}
