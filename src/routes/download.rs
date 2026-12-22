use axum::{extract::Path, response::Response};

use super::file_response;
use crate::{error::Result, storage};

pub async fn download(Path(filename): Path<String>) -> Result<Response> {
    let file = storage::download(&format!("/attachments/{filename}")).await?;

    Ok(file_response(file))
}
