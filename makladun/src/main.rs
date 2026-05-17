mod app_state;
mod config;
mod error;
mod files;
mod large_file;
mod model;
mod small_file;
mod utils;

use actix_web::{App, HttpServer, middleware, web};
use std::path::PathBuf;

use tokio::{
    fs::{self},
    io::{self},
};
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use clap::Parser;

use crate::{
    app_state::AppState,
    config::Config,
    large_file::{create_large_file, finish_large_file, upload_large_file_chunk},
    small_file::upload_small_file,
};

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    /// Optional configuration file path by default "/etc/disk-io/makladun.yaml"
    #[arg(short, long, value_name = "CONFIG_FILE")]
    config: Option<PathBuf>,
}

#[actix_web::main]
async fn main() -> io::Result<()> {
    tracing_subscriber::registry()
        .with(fmt::layer())
        .with(
            EnvFilter::builder()
                .with_default_directive(LevelFilter::INFO.into())
                .from_env_lossy(),
        )
        .init();

    let cli = Cli::parse();
    let config_path = cli
        .config
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or("/etc/disk-io/makladun.yaml".to_owned());
    let config_yaml = &fs::read_to_string(&config_path)
        .await
        .expect("Configuration load error");
    let config: Config = serde_saphyr::from_str(&config_yaml).expect("Configuration parse failure");
    let http_port = config.http.port;
    let app_state = AppState::create(config).await;

    HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(app_state.clone()))
            // enable logger
            .wrap(middleware::Logger::default())
            .service(
                web::resource("/api/upload/small-file/{user_id}/{display_file_name:.*}")
                    .route(web::post().to(upload_small_file)),
            )
            .service(
                web::scope("/api/upload/large-file")
                    .route(
                        "new/{display_file_name:.*}",
                        web::post().to(create_large_file),
                    )
                    .route(
                        "{file_id}/chunk/{offset}",
                        web::put().to(upload_large_file_chunk),
                    )
                    .route("{file_id}/done", web::post().to(finish_large_file)),
            )
    })
    .bind(("127.0.0.1", http_port))?
    .run()
    .await
}
