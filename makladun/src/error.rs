use actix_web::{HttpResponse, body::BoxBody};
use thiserror::Error;

#[allow(dead_code)]
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum ServerError {
    #[error("Unknown error")]
    Unknown,
    #[error("Not found")]
    NotFound,
    #[error("Failed to parse header: {0}")]
    HeaderParseFailed(String),
    #[error("Request body exceeds limit: expected = {0}, actual = {1}")]
    RequestBodyTooLarge(u64, u64),
    #[error("Unable to find x-sha-512 header")]
    MissingSha512Header,
    #[error("DatabaseError: {0}")]
    DatabaseError(String),
    #[error("IOError: {0}")]
    IOError(String),
    #[error("Checksum failure")]
    ChecksumFailure,
    #[error("Unable to find storage for key {0}")]
    NoStorageConfig(String),
}

impl Into<HttpResponse> for ServerError {
    fn into(self) -> HttpResponse {
        HttpResponse::InternalServerError()
            .body(BoxBody::new(format!("Internal server error: {:?}", self)))
    }
}

impl From<sqlx::Error> for ServerError {
    fn from(e: sqlx::Error) -> Self {
        Self::DatabaseError(e.to_string())
    }
}

impl From<std::io::Error> for ServerError {
    fn from(e: std::io::Error) -> Self {
        Self::IOError(e.to_string())
    }
}
