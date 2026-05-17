use actix_web::{
    HttpRequest, HttpResponse,
    body::BoxBody,
    http::header::{self},
    mime, web,
};
use tokio::{
    fs::OpenOptions,
    io::{AsyncSeekExt, AsyncWriteExt},
};

use crate::{
    app_state::AppState,
    error::ServerError,
    files,
    model::{
        CreateFileResponse, FileTemplate, LargeFileChunkParams, LargeFileDoneParams,
        UploadLargeFileRequest,
    },
    utils::{
        check_file, eval_sha512, find_sha512_header, remove_file_silently, write_payload_to_tmp,
    },
};

pub async fn create_large_file(
    request: web::Json<UploadLargeFileRequest>,
    app_state: web::Data<AppState>,
) -> HttpResponse {
    match create_large_file_impl(request, app_state).await {
        Ok(r) => r,
        Err(e) => e.into(),
    }
}

pub async fn upload_large_file_chunk(
    req: HttpRequest,
    params: web::Path<LargeFileChunkParams>,
    app_state: web::Data<AppState>,
    payload: web::Payload,
) -> HttpResponse {
    match write_payload_to_tmp(payload).await {
        Ok((temp_file, size)) => {
            match upload_large_file_chunk_impl(req, params, app_state, &temp_file, size).await {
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

pub async fn finish_large_file(
    params: web::Path<LargeFileDoneParams>,
    app_state: web::Data<AppState>,
) -> HttpResponse {
    match finish_large_file_impl(params.file_id, app_state).await {
        Ok(r) => r,
        Err(e) => e.into(),
    }
}

async fn create_large_file_impl(
    request: web::Json<UploadLargeFileRequest>,
    app_state: web::Data<AppState>,
) -> Result<HttpResponse, ServerError> {
    let storage = app_state.random_storage();

    let template = FileTemplate {
        storage_key: storage.key.clone(),
        user_id: request.user_id,
        filename: request.display_file_name.clone(),
        sha512: request.sha512.clone(),
        size: request.size as i64,
        ok: false,
    };
    let file_id = files::create(template, &app_state).await?;
    let (folder, target_file) = files::location(&storage, file_id, false);
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(ServerError::from)?;

    std::fs::File::create_new(&target_file)
        .map_err(ServerError::from)?
        .set_len(request.size)
        .map_err(ServerError::from)?;

    Ok(HttpResponse::Ok()
        .append_header(header::ContentType(mime::APPLICATION_JSON))
        .body(BoxBody::new(
            serde_json::to_string(&CreateFileResponse { file_id }).expect("Written to json"),
        )))
}

pub async fn upload_large_file_chunk_impl(
    req: HttpRequest,
    params: web::Path<LargeFileChunkParams>,
    app_state: web::Data<AppState>,
    temp_file: &str,
    size: u64,
) -> Result<HttpResponse, ServerError> {
    let file_id = params.file_id;

    let file = files::find(file_id, &app_state)
        .await?
        .ok_or(ServerError::NotFound)?;

    let sha512 = find_sha512_header(&req)?;

    check_file(temp_file, &sha512, size, &app_state).await?;

    let storage = app_state.get_storage(&file.storage_key)?;

    let (_, target_file) = files::location(storage, file_id, false);

    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .open(&target_file)
        .await
        .map_err(ServerError::from)?;
    file.seek(std::io::SeekFrom::Start(params.offset))
        .await
        .map_err(ServerError::from)?;
    let data = tokio::fs::read(&temp_file)
        .await
        .map_err(ServerError::from)?;
    remove_file_silently(&temp_file);
    file.write_all(&data).await.map_err(ServerError::from)?;
    tracing::info!("Wrote {} bytes at offset {}", data.len(), params.offset);

    Ok(HttpResponse::Ok().body(BoxBody::new("OK")))
}

async fn finish_large_file_impl(
    file_id: i64,
    app_state: web::Data<AppState>,
) -> Result<HttpResponse, ServerError> {
    let file = files::find(file_id, &app_state)
        .await?
        .ok_or(ServerError::NotFound)?;

    let storage = app_state.get_storage(&file.storage_key)?;

    let (_, target_file) = files::location(storage, file_id, false);

    let actual_sha512 = eval_sha512(&target_file).await?;

    if file.sha512 == actual_sha512 {
        files::finish(file.id, &app_state).await?;
        Ok(HttpResponse::Ok().body(BoxBody::new("OK")))
    } else {
        Ok(HttpResponse::BadRequest().body(BoxBody::new("Invalid checksum")))
    }
}
