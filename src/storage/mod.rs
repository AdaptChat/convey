pub mod fs;
pub mod s3;

use std::io::{Read, Write};

use crate::{
    config::S3,
    error::{Error, Result},
};

/// Ensures the path only refers to an object within its own directory. The request URL is already
/// percent-decoded at this point, and S3 clients normalize `..` segments.
fn validate_path(path: &str) -> Result<()> {
    let valid = path.strip_prefix('/').is_some_and(|path| {
        path.split('/').all(|segment| {
            !matches!(segment, "" | "." | "..")
                && !segment.contains(|c: char| c == '\\' || c.is_control())
        })
    });

    valid.then_some(()).ok_or(Error::NotFound)
}

pub fn compress(from: impl Read) -> Result<Vec<u8>> {
    zstd::stream::encode_all(from, 15).map_err(Into::into)
}

pub fn compress_to(from: impl Read, to: impl Write) -> Result<()> {
    zstd::stream::copy_encode(from, to, 15).map_err(Into::into)
}

pub fn decompress(from: impl Read) -> Result<Vec<u8>> {
    zstd::stream::decode_all(from).map_err(Into::into)
}

pub fn decompress_to(from: impl Read, to: impl Write) -> Result<()> {
    zstd::stream::copy_decode(from, to).map_err(Into::into)
}

pub async fn upload(buffer: Vec<u8>, file_name: impl AsRef<str>, zstd: bool) -> Result<()> {
    validate_path(file_name.as_ref())?;
    if *S3 {
        s3::upload(buffer, file_name, zstd).await
    } else {
        fs::upload(buffer, file_name.as_ref(), zstd).await
    }
}

pub async fn download(file_name: impl AsRef<str>) -> Result<Vec<u8>> {
    validate_path(file_name.as_ref())?;
    if *S3 {
        s3::download(file_name).await
    } else {
        fs::download(file_name.as_ref()).await
    }
}

pub async fn remove(file_name: impl AsRef<str>) -> Result<()> {
    validate_path(file_name.as_ref())?;
    if *S3 {
        s3::remove(file_name).await
    } else {
        fs::remove(file_name.as_ref()).await
    }
}

#[cfg(test)]
mod tests {
    use super::validate_path;

    #[test]
    fn rejects_paths_outside_of_directory() {
        for path in [
            "/attachments/../avatars/1",
            "/attachments/../../other-bucket/key",
            "/attachments/./a",
            "/attachments//etc/passwd",
            "/attachments/..\\a",
            "/attachments/a\0",
            "/attachments/",
            "attachments/a",
        ] {
            assert!(validate_path(path).is_err(), "{path:?} should be rejected");
        }
    }

    #[test]
    fn accepts_regular_paths() {
        for path in [
            "/attachments/compr/6f0e/some file (1)..tar.gz",
            "/avatars/compr/123/6f0e.png",
            "/emoji/123",
            "/attachments/6f0e/éclair.png",
        ] {
            assert!(validate_path(path).is_ok(), "{path:?} should be accepted");
        }
    }
}
