mod delete;
mod delete_emoji;
mod download;
mod download_avatar;
mod download_default_avatar;
mod download_emoji;
mod upload;
mod upload_avatar;
mod upload_emoji;

use axum::{
    extract::multipart::Field,
    http::{header, HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
pub use delete::delete;
pub use delete_emoji::delete_emoji;
pub use download::download;
pub use download_avatar::download_avatar;
pub use download_default_avatar::download_default_avatar;
pub use download_emoji::download_emoji;
pub use upload::upload;
pub use upload_avatar::upload_avatar;
pub use upload_emoji::upload_emoji;

use crate::{
    config::MAX_SIZE,
    error::{Error, Result},
    storage::{self, Download},
};

/// Whether browsers may display the file, as opposed to only downloading it. Files are uploaded by
/// users, so this must not include any type that is able to run scripts, such as HTML and SVG.
fn is_safe_to_display(mime: &str) -> bool {
    mime == "text/plain"
        || mime.starts_with("video/")
        || mime.starts_with("audio/")
        || mime.starts_with("image/") && !mime.contains("svg") && !mime.contains("xml")
}

/// Creates the response for a file uploaded by a user.
pub fn file_response(file: Download) -> Response {
    let mime = storage::sniff_type(&file.head);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public,max-age=604800,must-revalidate"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    if !is_safe_to_display(mime) {
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        );
    }
    if let Some(size) = file.size {
        headers.insert(header::CONTENT_LENGTH, size.into());
    }

    (headers, file.body).into_response()
}

pub async fn extract_field(field: &mut Field<'_>) -> Result<Vec<u8>> {
    let mut current_size = 0_u64;
    let mut buffer = Vec::new();

    while let Some(chunk) = field.chunk().await? {
        current_size += chunk.len() as u64;

        if current_size > *MAX_SIZE {
            return Err(Error::TooLarge);
        }

        buffer.extend_from_slice(&chunk);
    }

    Ok(buffer)
}

pub async fn extract_field_custom_max(field: &mut Field<'_>, max: u64) -> Result<Vec<u8>> {
    let mut current_size = 0_u64;
    let mut buffer = Vec::new();

    while let Some(chunk) = field.chunk().await? {
        current_size += chunk.len() as u64;

        if current_size > max {
            return Err(Error::TooLarge);
        }

        buffer.extend_from_slice(&chunk);
    }

    Ok(buffer)
}
