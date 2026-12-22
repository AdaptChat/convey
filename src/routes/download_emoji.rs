use axum::{extract::Path, response::Response};

use super::file_response;
use crate::{error::Result, storage};

pub async fn download_emoji(Path(id): Path<u64>) -> Result<Response> {
    let file = storage::download(&format!("/emoji/{id}")).await?;

    Ok(file_response(file))
}
