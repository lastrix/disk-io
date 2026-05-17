use sqlx::{PgPool, Pool, Postgres, postgres::PgConnectOptions};

use crate::{
    config::{Config, DbConfig, StorageConfig},
    error::ServerError,
};
use std::collections::HashMap;

#[derive(Clone)]
pub struct AppState {
    pub pool: Pool<Postgres>,
    pub storages: Vec<StorageConfig>,
    pub max_chunk_size: u64,
}

impl AppState {
    pub async fn create(config: Config) -> Self {
        Self {
            pool: build_pg_pool(config.db).await,
            storages: config.storages,
            max_chunk_size: config.chunk_size * 1024,
        }
    }

    pub fn random_storage(&self) -> &StorageConfig {
        let pos: usize = rand::random_range(0..self.storages.len());
        &self.storages[pos]
    }

    pub fn get_storage(&self, key: &str) -> Result<&StorageConfig, ServerError> {
        self.storages
            .iter()
            .find(|x| x.key == key)
            .ok_or_else(|| ServerError::NoStorageConfig(key.to_owned()))
    }
}

async fn build_pg_pool(db_config: DbConfig) -> Pool<Postgres> {
    let options = PgConnectOptions::new()
        .host(
            db_config
                .host
                .as_ref()
                .map(String::as_str)
                .unwrap_or("localhost"),
        )
        .port(db_config.port.unwrap_or(5432))
        .database(
            db_config
                .database
                .as_ref()
                .map(String::as_str)
                .unwrap_or("postgres"),
        )
        .username(&db_config.user)
        .password(&db_config.password)
        .options(
            db_config
                .additional_options
                .as_ref()
                .unwrap_or(&HashMap::new())
                .iter()
                .map(|x| (x.0.as_str(), x.1.as_str())),
        );

    PgPool::connect_with(options)
        .await
        .expect("Database connection failure")
}
