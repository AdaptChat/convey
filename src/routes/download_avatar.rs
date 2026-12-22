use axum::{
    extract::{Path, Query},
    response::{IntoResponse, Response},
};

use crate::{
    error::{Error, Result},
    storage,
};

use super::{download_default_avatar::DefaultAvatarQuery, file_response};

pub async fn download_avatar(
    Path(filename): Path<String>,
    Query(query): Query<DefaultAvatarQuery>,
) -> Result<Response> {
    if filename.ends_with("default.png") {
        let user_id = filename.rsplit('/').nth(1).ok_or(Error::NotFound)?;
        return Ok(super::download_default_avatar(user_id.to_string(), query)
            .await?
            .into_response());
    }

    let file = storage::download(&format!("/avatars/{filename}")).await?;

    Ok(file_response(file))
}
