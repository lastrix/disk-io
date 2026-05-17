use crate::{
    app_state::AppState,
    config::StorageConfig,
    error::ServerError,
    model::{FileEntity, FileTemplate},
};

pub async fn create(
    FileTemplate {
        storage_key,
        user_id,
        filename,
        sha512,
        size,
        ok,
        ..
    }: FileTemplate,
    app_state: &AppState,
) -> Result<i64, ServerError> {
    let file_id: i64 = sqlx::query_scalar!(
        r#"INSERT INTO files(user_id, storage_key, filename, sha512, "size", ok) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id"#,
        user_id,
        &storage_key,
        &filename,
        &sha512,
        size as i64,
        ok
    )
    .fetch_one(&app_state.pool)
    .await.map_err(ServerError::from)?;

    Ok(file_id)
}

pub fn location(storage: &StorageConfig, file_id: i64, small: bool) -> (String, String) {
    if small {
        (
            storage.path.clone(),
            format!("{}/{}", storage.path, file_id),
        )
    } else {
        let base = format!("{}/{}", storage.path, file_id);
        let file = format!("{}/blob", base);
        (base, file)
    }
}

pub(crate) async fn find(
    file_id: i64,
    app_state: &AppState,
) -> Result<Option<FileEntity>, ServerError> {
    sqlx::query_as!(FileEntity, "SELECT * FROM files WHERE id = $1", file_id)
        .fetch_optional(&app_state.pool)
        .await
        .map_err(ServerError::from)
}

pub(crate) async fn finish(file_id: i64, app_state: &AppState) -> Result<(), ServerError> {
    sqlx::query!("UPDATE files SET ok = true WHERE id = $1", file_id)
        .execute(&app_state.pool)
        .await
        .map(|_| ())
        .map_err(ServerError::from)
}
