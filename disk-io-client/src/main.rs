use std::{fs, os::unix::fs::MetadataExt, path::PathBuf, sync::Arc};

use bytes::Bytes;
use clap::Parser;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::Sha512;
use thiserror::Error;
use tokio::{fs::File, task::JoinSet};
use tokio_stream::StreamExt;
use tokio_util::io::ReaderStream;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

const MAX_CHUNK_SIZE: u64 = 4 * 1024 * 1024;
#[allow(dead_code)]
#[derive(Debug, Clone, Error, PartialEq, Eq)]
enum AppError {
    #[error("Unknown error")]
    Unknown,
    #[error("Http error: {0}")]
    HttpError(String),
    #[error("IO error: {0}")]
    IOError(String),
    #[error("Send failed: {0} - {1}")]
    SendFailed(StatusCode, String),
    #[error("Create large file failed: {0} - {1}")]
    CreateLargeFileFailed(StatusCode, String),
    #[error("Upload large file failed: {0} - {1}")]
    UploadLargeFileFailed(StatusCode, String),
    #[error("Upload chunk failed: {0} - {1}")]
    UploadChunkFailed(StatusCode, String),
}

impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        Self::HttpError(value.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        Self::IOError(value.to_string())
    }
}

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    /// Your user id
    #[arg(short, long, value_name = "USER_ID")]
    user_id: i64,

    /// How to name file
    #[arg(short, long, value_name = "DISPLAY_NAME")]
    display_name: String,

    /// File to upload
    #[arg(short, long, value_name = "FILE")]
    file: PathBuf,

    /// Base url to upload, default "http://localhost:8080"
    #[arg(short, long, value_name = "BASE_URL")]
    base_urls: Vec<String>,

    /// how many threads to use for upload
    #[arg(short, long, value_name = "BASE_URL")]
    parallelism: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadLargeFileRequest {
    pub user_id: i64,
    pub display_file_name: String,
    pub size: u64,
    pub sha512: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFileResponse {
    pub file_id: i64,
}

pub struct HostSelector {
    base_urls: Vec<String>,
}

impl HostSelector {
    pub fn random(&self) -> &str {
        if self.base_urls.is_empty() {
            "http://localhost:8080"
        } else {
            let pos: usize = rand::random_range(0..self.base_urls.len());
            &self.base_urls[pos]
        }
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(fmt::layer())
        .with(
            EnvFilter::builder()
                .with_default_directive(LevelFilter::INFO.into())
                .from_env_lossy(),
        )
        .init();

    let cli = Cli::parse();

    let file_size = fs::metadata(&cli.file).expect("Metadata read").size();
    if file_size <= MAX_CHUNK_SIZE {
        tracing::info!("Uploading small file...");
        match upload_small_file(cli).await {
            Ok(_) => tracing::info!("Successfully sent file to remote"),
            Err(e) => tracing::error!("Failed to upload file: {:?}", e),
        };
    } else {
        tracing::info!("Uploading large file...");
        match upload_large_file(cli, file_size).await {
            Ok(_) => tracing::info!("Successfully sent file to remote"),
            Err(e) => tracing::error!("Failed to upload file: {:?}", e),
        };
    }
}

async fn upload_large_file(cli: Cli, file_size: u64) -> Result<(), AppError> {
    let client = reqwest::Client::new();
    let host_selector = Arc::new(HostSelector {
        base_urls: cli.base_urls,
    });

    tracing::info!("Evaluating checksum...");
    let sha512 = eval_sum::<Sha512>(&cli.file.to_str().expect("Filename parse error")).await?;

    let request = UploadLargeFileRequest {
        user_id: cli.user_id,
        display_file_name: cli.display_name.clone(),
        size: file_size,
        sha512,
    };

    tracing::info!("Sending large file create request...");
    let file_id =
        send_create_large_file(&client, &host_selector, request, &cli.display_name).await?;
    tracing::info!("Created large file with id: {}", file_id);

    let parallelism = cli.parallelism.unwrap_or(1usize);
    send_chunks(&client, &host_selector, file_id, &cli.file, parallelism).await?;

    tracing::info!("Finishing file upload: {}", file_id);

    send_finish_large_file(&client, &host_selector, file_id).await
}

async fn send_finish_large_file(
    client: &reqwest::Client,
    host_selector: &Arc<HostSelector>,
    file_id: i64,
) -> Result<(), AppError> {
    let response = client
        .post(format!(
            "{}/api/upload/large-file/{}/done",
            host_selector.random(),
            file_id
        ))
        .send()
        .await
        .map_err(AppError::from)?;

    if !response.status().is_success() {
        let status = response.status();
        Err(AppError::UploadLargeFileFailed(
            status,
            to_string(response).await.unwrap_or("Empty body".to_owned()),
        ))
    } else {
        Ok(())
    }
}

async fn send_chunks(
    client: &reqwest::Client,
    host_selector: &Arc<HostSelector>,
    file_id: i64,
    file: &PathBuf,
    parallelism: usize,
) -> Result<(), AppError> {
    let file = File::open(file)
        .await
        .map_err(|e| e.to_string())
        .expect("File reading failed");
    let mut reader = ReaderStream::with_capacity(file, MAX_CHUNK_SIZE as usize);
    let mut chunk_num = 0;
    let mut offset = 0;

    let mut join_set = JoinSet::new();
    loop {
        if join_set.len() >= parallelism {
            handle_join_result(join_set.join_next().await)?
        }
        match reader.next().await {
            Some(Ok(buf)) => {
                tracing::info!("Sending chunk {} with size {}", chunk_num, buf.len());
                let buf_size = buf.len() as u64;
                join_set.spawn(upload_chunk(
                    buf,
                    client.clone(),
                    Arc::clone(host_selector),
                    file_id,
                    offset,
                ));
                offset += buf_size;
                chunk_num += 1;
            }
            Some(Err(e)) => {
                tracing::error!("Failed to read file: {:?}", e);
                return Err(AppError::IOError(e.to_string()));
            }
            None => {
                tracing::info!("File uploaded");
                break;
            }
        };
    }
    for result in join_set.join_all().await {
        if let Err(e) = result {
            return Err(e);
        }
    }

    Ok(())
}

fn handle_join_result(
    join_result: Option<Result<Result<(), AppError>, tokio::task::JoinError>>,
) -> Result<(), AppError> {
    match join_result {
        Some(Ok(res)) => {
            if let Err(e) = res {
                return Err(e);
            }
        }
        Some(Err(_)) => {
            return Err(AppError::Unknown);
        }
        None => {}
    };
    Ok(())
}

async fn send_create_large_file(
    client: &reqwest::Client,
    host_selector: &Arc<HostSelector>,
    request: UploadLargeFileRequest,
    display_name: &str,
) -> Result<i64, AppError> {
    let response = client
        .post(format!(
            "{}/api/upload/large-file/new/{}",
            host_selector.random(),
            display_name
        ))
        .header("Content-Type", "application/json")
        .body(serde_json::to_string(&request).expect("Json failure"))
        .send()
        .await
        .map_err(AppError::from)?;

    if !response.status().is_success() {
        let status = response.status();
        Err(AppError::CreateLargeFileFailed(
            status,
            to_string(response).await.unwrap_or("Empty body".to_owned()),
        ))
    } else {
        let CreateFileResponse { file_id }: CreateFileResponse =
            serde_json::from_str(&to_string(response).await.unwrap()).expect("Json parse failed");
        Ok(file_id)
    }
}

async fn upload_chunk(
    buf: Bytes,
    client: reqwest::Client,
    host_selector: Arc<HostSelector>,
    file_id: i64,
    offset: u64,
) -> Result<(), AppError> {
    let response = client
        .put(format!(
            "{}/api/upload/large-file/{}/chunk/{}",
            host_selector.random(),
            file_id,
            offset
        ))
        .header("x-sha-512", eval_sum_buf::<Sha512>(&buf).await)
        .body(buf)
        .send()
        .await
        .expect("Request failed");
    if !response.status().is_success() {
        let status = response.status();
        return Err(AppError::UploadChunkFailed(
            status,
            to_string(response).await.unwrap_or("Empty body".to_owned()),
        ));
    } else {
        Ok(())
    }
}

async fn upload_small_file(cli: Cli) -> Result<(), AppError> {
    let client = reqwest::Client::new();
    let host_selector = HostSelector {
        base_urls: cli.base_urls,
    };
    let response = client
        .post(format!(
            "{}/api/upload/small-file/{}/{}",
            host_selector.random(),
            cli.user_id,
            cli.display_name
        ))
        .header(
            "x-sha-512",
            eval_sum::<Sha512>(&cli.file.to_str().expect("Filename parse error")).await?,
        )
        .body(fs::read(&cli.file).expect("File read failed"))
        .send()
        .await
        .map_err(AppError::from)?;

    if !response.status().is_success() {
        let status = response.status();
        Err(AppError::SendFailed(
            status,
            to_string(response).await.unwrap_or("Empty body".to_owned()),
        ))
    } else {
        Ok(())
    }
}

async fn to_string(response: reqwest::Response) -> Option<String> {
    match response.bytes().await {
        Ok(b) => Some(String::from_utf8_lossy(&b).to_string()),
        Err(_) => None,
    }
}

async fn eval_sum<D: sha2::Digest + Default>(filename: &str) -> Result<String, AppError> {
    let file = File::open(filename).await.map_err(AppError::from)?;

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

async fn eval_sum_buf<D: sha2::Digest + Default>(buf: &Bytes) -> String {
    let mut hasher = D::default();
    hasher.update(buf);
    hex::encode(hasher.finalize())
}
