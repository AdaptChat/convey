use axum::{extract::Multipart, response::IntoResponse, Json};
use axum_extra::{
    headers::{authorization::Bearer, Authorization},
    TypedHeader,
};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    config::AUTH,
    error::{Error, Result},
    storage,
};

use super::extract_field;

#[derive(Serialize)]
pub struct AttachmentUploadInfo {
    id: Uuid,
    path: String,
}

pub async fn upload(
    TypedHeader(Authorization(auth)): TypedHeader<Authorization<Bearer>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse> {
    if auth.token() != *AUTH {
        return Err(Error::NotAuthorized);
    }

    if let Ok(Some(mut field)) = multipart.next_field().await {
        let buffer = extract_field(&mut field).await?;

        let file_name = sanitize_filename::sanitize_with_options(
            field.file_name().ok_or(Error::MissingFilename)?,
            sanitize_filename::Options {
                windows: false,
                truncate: true,
                replacement: "_",
            },
        );
        // sanitizing can remove the entire name
        let file_name = if file_name.is_empty() {
            "unnamed"
        } else {
            &file_name
        };
        let id = Uuid::new_v4();
        // Clients always request attachments from this directory
        let file_name = format!("/attachments/compr/{id}/{file_name}");

        storage::upload(buffer, &file_name).await?;

        Ok(Json(AttachmentUploadInfo {
            id,
            path: file_name,
        }))
    } else {
        Err(Error::MissingField)
    }
}
