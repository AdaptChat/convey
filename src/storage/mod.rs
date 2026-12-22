pub mod fs;
pub mod s3;

use std::{io::Cursor, pin::Pin};

use async_compression::tokio::bufread::ZstdDecoder;
use axum::body::Body;
use tokio::io::{AsyncBufRead, AsyncRead, AsyncReadExt};
use tokio_util::io::ReaderStream;

use crate::{
    config::S3,
    error::{Error, Result},
};

/// How many bytes to consider for determining the type of a file.
const SNIFF_SIZE: usize = 8192;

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

/// The first bytes of any data compressed with zstd.
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// Files are compressed once while the client is waiting, higher levels are much slower and barely
/// reduce the size any further.
const COMPRESSION_LEVEL: i32 = 3;

/// The stream of a stored file, before decompression.
pub type RawStream = Pin<Box<dyn AsyncBufRead + Send>>;

/// A stored file which is read while it is being sent.
pub struct Download {
    /// The start of the file, used to determine its type. This is also part of `body`.
    pub head: Vec<u8>,
    /// The size of the file, if known.
    pub size: Option<u64>,
    pub body: Body,
}

/// Determines the MIME type of a file by its first bytes.
///
/// `tree_magic_mini` knows more types, but only if the system has a MIME database installed.
pub fn sniff_type(head: &[u8]) -> &'static str {
    let head = &head[..head.len().min(SNIFF_SIZE)];
    infer::get(head).map_or_else(|| tree_magic_mini::from_u8(head), |kind| kind.mime_type())
}

/// Whether the file is in a directory of files which may be compressed. Whether they actually are
/// can only be determined by looking at their first bytes.
fn is_compressible(path: &str) -> bool {
    path.contains("/compr/")
}

/// Whether the data is already compressed by its own format, so that compressing it again would
/// only waste time.
fn is_precompressed(buffer: &[u8]) -> bool {
    const TYPES: [&str; 12] = [
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
        "image/avif",
        "video/mp4",
        "video/webm",
        "video/quicktime",
        "audio/mpeg",
        "application/zip",
        "application/gzip",
        "application/x-7z-compressed",
    ];
    TYPES.contains(&sniff_type(buffer))
}

/// Encodes the file to be stored at the given path. In directories with compressed files, anything
/// that is not compressed must not look like it is.
fn encode(buffer: Vec<u8>, path: &str) -> Result<Vec<u8>> {
    if !is_compressible(path) || !buffer.starts_with(&ZSTD_MAGIC) && is_precompressed(&buffer) {
        return Ok(buffer);
    }

    let compressed = zstd::stream::encode_all(&buffer[..], COMPRESSION_LEVEL)?;
    Ok(
        if compressed.len() < buffer.len() || buffer.starts_with(&ZSTD_MAGIC) {
            compressed
        } else {
            buffer
        },
    )
}

/// Reads until `buffer` has at least `size` bytes, or until there is nothing more to read.
async fn read_head(reader: &mut (impl AsyncRead + Unpin), size: usize) -> Result<Vec<u8>> {
    let mut head = Vec::with_capacity(size);
    reader.take(size as u64).read_to_end(&mut head).await?;
    Ok(head)
}

/// Turns a stored file into a download, decompressing it if necessary.
async fn decode(mut raw: RawStream, size: Option<u64>, path: &str) -> Result<Download> {
    let magic = read_head(&mut raw, ZSTD_MAGIC.len()).await?;
    let compressed = is_compressible(path) && magic == ZSTD_MAGIC;
    let raw = Cursor::new(magic).chain(raw);

    let mut reader: Pin<Box<dyn AsyncRead + Send>> = if compressed {
        let mut decoder = ZstdDecoder::new(raw);
        decoder.multiple_members(true);
        Box::pin(decoder)
    } else {
        Box::pin(raw)
    };
    let head = read_head(&mut reader, SNIFF_SIZE).await?;

    Ok(Download {
        body: Body::from_stream(ReaderStream::with_capacity(
            Cursor::new(head.clone()).chain(reader),
            64 * 1024,
        )),
        size: size.filter(|_| !compressed),
        head,
    })
}

pub async fn upload(buffer: Vec<u8>, path: &str) -> Result<()> {
    validate_path(path)?;

    let owned_path = path.to_string();
    let buffer = tokio::task::spawn_blocking(move || encode(buffer, &owned_path)).await??;
    if *S3 {
        s3::upload(&buffer, path).await
    } else {
        fs::upload(&buffer, path).await
    }
}

pub async fn download(path: &str) -> Result<Download> {
    validate_path(path)?;

    let (raw, size) = if *S3 {
        s3::download(path).await?
    } else {
        fs::download(path).await?
    };
    decode(raw, size, path).await
}

pub async fn remove(path: &str) -> Result<()> {
    validate_path(path)?;

    if *S3 {
        s3::remove(path).await
    } else {
        fs::remove(path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01";

    async fn read(stored: Vec<u8>, path: &str) -> (Vec<u8>, Option<u64>) {
        let size = stored.len() as u64;
        let download = decode(Box::pin(Cursor::new(stored)), Some(size), path)
            .await
            .ok()
            .unwrap();
        let body = axum::body::to_bytes(download.body, usize::MAX).await.unwrap();
        assert!(body.starts_with(&download.head));
        (body.to_vec(), download.size)
    }

    #[test]
    fn types_are_detected() {
        assert_eq!(sniff_type(PNG), "image/png");
        assert_eq!(sniff_type(b"<!DOCTYPE html><html></html>"), "text/html");
    }

    #[tokio::test]
    async fn files_are_unchanged_after_download() {
        let text = b"hello world ".repeat(20_000);
        let zstd = zstd::stream::encode_all(&text[..], 3).unwrap();
        let empty = Vec::new();

        for original in [text, zstd, PNG.to_vec(), b"tiny".to_vec(), ZSTD_MAGIC.to_vec(), empty] {
            for path in ["/attachments/compr/a/b", "/attachments/a/b"] {
                let stored = encode(original.clone(), path).ok().unwrap();
                assert_eq!(read(stored, path).await.0, original);
            }
        }
    }

    #[tokio::test]
    async fn only_useful_compression_is_applied() {
        let path = "/attachments/compr/a/b";
        let text = b"hello world ".repeat(1000);
        assert!(encode(text.clone(), path).ok().unwrap().len() < text.len() / 10);
        assert_eq!(encode(PNG.to_vec(), path).ok().unwrap(), PNG);
        assert_eq!(read(PNG.to_vec(), path).await.1, Some(PNG.len() as u64));

        // files uploaded by older versions are always compressed
        let old = zstd::stream::encode_all(PNG, 15).unwrap();
        assert_eq!(read(old, path).await, (PNG.to_vec(), None));
    }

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
