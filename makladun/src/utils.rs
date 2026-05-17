use std::env::temp_dir;

use actix_web::web;
use sha2::Sha512;
use time::OffsetDateTime;
use tokio::{
    fs::{File, create_dir_all},
    io::AsyncWriteExt,
};
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;

use crate::app_state::AppState;
use crate::error::ServerError;

use actix_web::{HttpRequest, http::header::HeaderName};

const HEADER_SHA256: &str = "x-sha-512";

pub async fn write_payload_to_tmp(mut payload: web::Payload) -> Result<(String, u64), ServerError> {
    let temp_folder = format!("{}/uploads", temp_dir().to_string_lossy());
    create_dir_all(&temp_folder).await.expect("Folder created");
    let temp_file = format!(
        "{}/download-{}-{}.tmp",
        temp_folder,
        OffsetDateTime::now_utc().unix_timestamp_nanos(),
        rand::random::<u64>()
    );

    let mut file = File::create(&temp_file).await.expect("File created");
    let mut total = 0u64;
    loop {
        match payload.next().await {
            Some(Ok(mut buf)) => {
                total += buf.len() as u64;
                file.write_all_buf(&mut buf).await.map_err(|e| {
                    remove_file_silently(&temp_file);
                    ServerError::from(e)
                })?;
            }
            Some(Err(e)) => {
                remove_file_silently(&temp_file);
                return Err(ServerError::IOError(e.to_string()));
            }
            None => return Ok((temp_file, total)),
        };
    }
}

pub fn remove_file_silently(path: &str) {
    match std::fs::remove_file(path) {
        Ok(_) => {}
        Err(e) => {
            tracing::warn!("Failed to remove file {}: {:?}", path, e);
        }
    }
}

pub async fn verify_checksum(filename: &str, checksum: &str) -> Result<(), ServerError> {
    let sha512_eval = eval_sum::<Sha512>(filename).await?;
    if sha512_eval != checksum {
        return Err(ServerError::ChecksumFailure);
    }
    Ok(())
}

pub async fn eval_sha512(filename: &str) -> Result<String, ServerError> {
    eval_sum::<Sha512>(filename).await
}

async fn eval_sum<D: sha2::Digest + Default>(filename: &str) -> Result<String, ServerError> {
    let file = File::open(filename).await.map_err(ServerError::from)?;

    let mut hasher = D::default();
    let mut reader = ReaderStream::with_capacity(file, 4096);
    loop {
        match reader.next().await {
            Some(Ok(buf)) => {
                hasher.update(buf);
            }
            Some(Err(e)) => return Err(e.into()),
            None => return Ok(hex::encode(hasher.finalize())),
        };
    }
}

pub fn find_sha512_header(req: &HttpRequest) -> Result<String, ServerError> {
    let sha512 = req
        .headers()
        .get(HeaderName::from_static(HEADER_SHA256))
        .ok_or(ServerError::MissingSha512Header)?
        .to_str()
        .map_err(|e| ServerError::HeaderParseFailed(e.to_string()))?;
    Ok(sha512.to_owned())
}

pub async fn check_file(
    temp_file: &str,
    sha512: &str,
    size: u64,
    app_state: &AppState,
) -> Result<(), ServerError> {
    if app_state.max_chunk_size < size {
        remove_file_silently(temp_file);
        return Err(ServerError::RequestBodyTooLarge(
            app_state.max_chunk_size,
            size,
        ));
    }

    if let Err(e) = verify_checksum(temp_file, sha512).await {
        remove_file_silently(temp_file);
        return Err(e);
    };

    Ok(())
}
