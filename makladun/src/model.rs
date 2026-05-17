use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

#[derive(Debug, Deserialize)]
pub struct UploadSmallFileParams {
    pub user_id: i64,
    pub display_file_name: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFileResponse {
    pub file_id: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadLargeFileRequest {
    pub user_id: i64,
    pub display_file_name: String,
    pub size: u64,
    pub sha512: String,
}

#[derive(Debug, Deserialize)]
pub struct LargeFileChunkParams {
    pub file_id: i64,
    pub offset: u64,
}

#[derive(Debug, Deserialize)]
pub struct LargeFileDoneParams {
    pub file_id: i64,
}

#[allow(unused)]
#[derive(Debug, sqlx::FromRow)]
pub struct FileEntity {
    pub id: i64,
    pub storage_key: String,
    pub user_id: i64,
    pub filename: String,
    pub sha512: String,
    pub size: i64,
    pub ok: bool,
    pub created_at: OffsetDateTime,
    pub deleted_at: Option<OffsetDateTime>,
}

#[derive(Debug, Default)]
pub struct FileTemplate {
    pub storage_key: String,
    pub user_id: i64,
    pub filename: String,
    pub sha512: String,
    pub size: i64,
    pub ok: bool,
}
