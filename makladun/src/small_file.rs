use actix_web::{
    HttpRequest, HttpResponse,
    body::BoxBody,
    http::header::{self},
    mime, web,
};
use tokio::fs;

use crate::{
    app_state::AppState,
    error::ServerError,
    files,
    model::{CreateFileResponse, FileTemplate, UploadSmallFileParams},
    utils::{check_file, find_sha512_header, remove_file_silently, write_payload_to_tmp},
};

pub async fn upload_small_file(
    req: HttpRequest,
    params: web::Path<UploadSmallFileParams>,
    payload: web::Payload,
    app_state: web::Data<AppState>,
) -> HttpResponse {
    match write_payload_to_tmp(payload).await {
        Ok((temp_file, size)) => {
            match upload_impl(req, params, app_state, &temp_file, size).await {
                Ok(r) => r,
                Err(e) => {
                    remove_file_silently(&temp_file);
                    e.into()
                }
            }
        }
        Err(e) => e.into(),
    }
}

async fn upload_impl(
    req: HttpRequest,
    params: web::Path<UploadSmallFileParams>,
    app_state: web::Data<AppState>,
    temp_file: &str,
    size: u64,
) -> Result<HttpResponse, ServerError> {
    let sha512 = find_sha512_header(&req)?;

    check_file(temp_file, &sha512, size, &app_state).await?;

    let storage = app_state.random_storage();

    let file_entity = FileTemplate {
        storage_key: storage.key.clone(),
        user_id: params.user_id,
        filename: params.display_file_name.clone(),
        sha512,
        size: size as i64,
        ok: true,
    };
    let file_id: i64 = files::create(file_entity, &app_state).await?;

    let (folder, target_file) = files::location(storage, file_id, true);
    fs::create_dir_all(&folder)
        .await
        .map_err(ServerError::from)?;
    fs::rename(&temp_file, &target_file)
        .await
        .map_err(ServerError::from)?;

    Ok(HttpResponse::Ok()
        .append_header(header::ContentType(mime::APPLICATION_JSON))
        .body(BoxBody::new(
            serde_json::to_string(&CreateFileResponse { file_id }).expect("Written to json"),
        )))
}
