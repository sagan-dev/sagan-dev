mod imaging;
mod network;

use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Write},
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use imaging::{Fit, Options, Slot};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use uuid::Uuid;
use zip::{write::SimpleFileOptions, ZipWriter};

const MAX_INPUT: usize = 25 * 1024 * 1024;
const MAX_CACHE: usize = 128 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Embed)]
#[folder = "frontend/"]
struct Assets;

struct Package {
    created: Instant,
    slot: Slot,
    pngs: [Vec<u8>; 2],
}

#[derive(Clone)]
struct AppState {
    packages: Arc<Mutex<HashMap<Uuid, Package>>>,
    workers: Arc<Semaphore>,
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

fn bad_request(error: impl std::fmt::Display) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, error.to_string())
}

fn internal(error: impl std::fmt::Display) -> ApiError {
    eprintln!("passforge: {error:#}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Internal processing error".into(),
    )
}

#[derive(Serialize)]
struct Variant {
    scale: u8,
    width: u32,
    height: u32,
    has_alpha: bool,
    data: String,
}

#[derive(Serialize)]
struct ProcessResponse {
    id: Uuid,
    slot: Slot,
    variants: Vec<Variant>,
}

async fn process(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<ProcessResponse>, ApiError> {
    let mut fields = HashMap::new();
    let mut file = None;
    while let Some(field) = multipart.next_field().await.map_err(bad_request)? {
        let name = field
            .name()
            .ok_or_else(|| bad_request("Missing field name"))?
            .to_owned();
        if name == "file" {
            if file.is_some() {
                return Err(bad_request("Duplicate file"));
            }
            file = Some(field.bytes().await.map_err(bad_request)?.to_vec());
        } else if ["slot", "url", "fit", "padding", "remove_bg", "tolerance"]
            .contains(&name.as_str())
        {
            let value = field.text().await.map_err(bad_request)?;
            if fields.insert(name, value).is_some() {
                return Err(bad_request("Duplicate field"));
            }
        } else {
            return Err(bad_request("Unknown field"));
        }
    }
    let slot: Slot = fields
        .get("slot")
        .ok_or_else(|| bad_request("Missing slot"))?
        .parse()
        .map_err(bad_request)?;
    let fit = match fields.get("fit").map(String::as_str) {
        None => slot.default_fit(),
        Some("contain") => Fit::Contain,
        Some("cover") => Fit::Cover,
        _ => return Err(bad_request("Invalid fit")),
    };
    let padding = parse_number(&fields, "padding", 0, 0, 30)?;
    let tolerance = parse_number(&fields, "tolerance", 20, 1, 100)?;
    let remove_bg = match fields.get("remove_bg").map(String::as_str) {
        None | Some("false") => false,
        Some("true") => true,
        _ => return Err(bad_request("Invalid remove_bg")),
    };
    let _permit = state.workers.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Server busy; please retry".into(),
        )
    })?;
    let input = match (file, fields.get("url")) {
        (Some(data), None) if !data.is_empty() => data,
        (None, Some(url)) if !url.is_empty() => {
            network::download(url).await.map_err(bad_request)?
        }
        _ => return Err(bad_request("Provide exactly one non-empty file or URL")),
    };
    let options = Options {
        fit,
        padding,
        remove_bg,
        tolerance,
    };
    let pngs = tokio::task::spawn_blocking(move || imaging::process(&input, slot, options))
        .await
        .map_err(internal)?
        .map_err(bad_request)?;
    let variants = pngs
        .iter()
        .enumerate()
        .map(|(i, bytes)| {
            let (width, height) = slot.dimensions(i);
            Variant {
                scale: (i + 2) as u8,
                width,
                height,
                has_alpha: true,
                data: format!("data:image/png;base64,{}", STANDARD.encode(bytes)),
            }
        })
        .collect();
    let id = Uuid::new_v4();
    let mut cache = state.packages.lock().map_err(internal)?;
    cache.retain(|_, package| package.created.elapsed() < TTL);
    let size = pngs.iter().map(Vec::len).sum::<usize>();
    let current = cache
        .values()
        .flat_map(|package| &package.pngs)
        .map(Vec::len)
        .sum::<usize>();
    if current + size > MAX_CACHE {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Temporary storage full; please retry later".into(),
        ));
    }
    cache.insert(
        id,
        Package {
            created: Instant::now(),
            slot,
            pngs,
        },
    );
    Ok(Json(ProcessResponse { id, slot, variants }))
}

fn parse_number(
    fields: &HashMap<String, String>,
    name: &str,
    default: u8,
    min: u8,
    max: u8,
) -> Result<u8, ApiError> {
    let value = fields
        .get(name)
        .map(|v| v.parse::<u8>())
        .transpose()
        .map_err(bad_request)?
        .unwrap_or(default);
    if !(min..=max).contains(&value) {
        return Err(bad_request(format!("{name} must be {min}..{max}")));
    }
    Ok(value)
}

#[derive(Deserialize)]
struct ExportRequest {
    ids: Vec<Uuid>,
}

async fn export(
    State(state): State<AppState>,
    Json(request): Json<ExportRequest>,
) -> Result<Response, ApiError> {
    if request.ids.is_empty() || request.ids.len() > 8 {
        return Err(bad_request("Provide between 1 and 8 package IDs"));
    }
    let _permit = state.workers.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Server busy; please retry".into(),
        )
    })?;
    let files = {
        let mut cache = state.packages.lock().map_err(internal)?;
        cache.retain(|_, package| package.created.elapsed() < TTL);
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for id in request.ids {
            let package = cache.get(&id).ok_or_else(|| {
                bad_request("Package expired or not found; process the image again")
            })?;
            if !seen.insert(package.slot) {
                return Err(bad_request("Duplicate slot"));
            }
            for (i, png) in package.pngs.iter().enumerate() {
                files.push((
                    format!("{}@{}x.png", package.slot.filename(), i + 2),
                    png.clone(),
                ));
            }
        }
        files
    };
    let archive = tokio::task::spawn_blocking(move || make_zip(files))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"apple-wallet-assets.zip\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        archive,
    )
        .into_response())
}

fn make_zip(files: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        writer.start_file(name, SimpleFileOptions::default())?;
        writer.write_all(&data)?;
    }
    Ok(writer.finish()?.into_inner())
}

async fn asset(path: &str) -> Response {
    let mime = match path {
        "index.html" => "text/html; charset=utf-8",
        "style.css" => "text/css; charset=utf-8",
        "app.js" => "text/javascript; charset=utf-8",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match Assets::get(path) {
        Some(file) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::X_FRAME_OPTIONS, "DENY"),
                (header::REFERRER_POLICY, "no-referrer"),
                (header::CONTENT_SECURITY_POLICY, "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"),
            ],
            Body::from(file.data.into_owned()),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(|| asset("index.html")))
        .route("/style.css", get(|| asset("style.css")))
        .route("/app.js", get(|| asset("app.js")))
        .route("/api/process", post(process))
        .route("/api/export-zip", post(export))
        .layer(DefaultBodyLimit::max(MAX_INPUT))
        .with_state(state)
}

#[tokio::main]
async fn main() -> Result<()> {
    let address: SocketAddr = std::env::var("PASSFORGE_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:3002".into())
        .parse()
        .context("Invalid PASSFORGE_ADDR")?;
    let state = AppState {
        packages: Arc::default(),
        workers: Arc::new(Semaphore::new(2)),
    };
    let cache = Arc::clone(&state.packages);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            match cache.lock() {
                Ok(mut packages) => packages.retain(|_, package| package.created.elapsed() < TTL),
                Err(error) => {
                    eprintln!("passforge: cache cleanup failed: {error}");
                    break;
                }
            }
        }
    });
    let app = router(state);
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .context("Could not bind server")?;
    println!("Passforge listening on http://{address}");
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[tokio::test]
    async fn process_and_export_all_slots_with_expected_pngs() {
        let state = AppState {
            packages: Arc::default(),
            workers: Arc::new(Semaphore::new(2)),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server =
            tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
        let client = reqwest::Client::new();
        let root = format!("http://{address}");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1" viewBox="0 0 100 50"><rect width="100" height="50" fill="#ff0000"/></svg>"##;
        let slots = [
            ("icon", (76, 76), (114, 114)),
            ("logo", (320, 100), (480, 150)),
            ("primary", (252, 60), (378, 90)),
            ("thumbnail", (180, 180), (270, 270)),
            ("background", (690, 1010), (1035, 1515)),
            ("artwork", (716, 896), (1074, 1344)),
            ("strip", (750, 246), (1125, 369)),
            ("footer", (572, 30), (858, 45)),
        ];
        let mut ids = Vec::new();
        for (slot, size2, size3) in slots {
            let body = format!("--boundary\r\nContent-Disposition: form-data; name=\"slot\"\r\n\r\n{slot}\r\n--boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.svg\"\r\nContent-Type: image/svg+xml\r\n\r\n{svg}\r\n--boundary--\r\n");
            let response = client
                .post(format!("{root}/api/process"))
                .header("content-type", "multipart/form-data; boundary=boundary")
                .body(body)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{slot}");
            let json: serde_json::Value =
                serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
            ids.push(json["id"].as_str().unwrap().to_owned());
            for (variant, expected) in json["variants"]
                .as_array()
                .unwrap()
                .iter()
                .zip([size2, size3])
            {
                let data = variant["data"]
                    .as_str()
                    .unwrap()
                    .strip_prefix("data:image/png;base64,")
                    .unwrap();
                let image = image::load_from_memory(&STANDARD.decode(data).unwrap()).unwrap();
                assert_eq!((image.width(), image.height()), expected, "{slot}");
                assert!(image.color().has_alpha(), "{slot}");
            }
        }
        let response = client
            .post(format!("{root}/api/export-zip"))
            .header("content-type", "application/json")
            .body(serde_json::json!({ "ids": ids }).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.bytes().await.unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(zip.len(), 16);
        for (slot, size2, size3) in slots {
            let name = if slot == "artwork" {
                "backgroundArtwork"
            } else {
                slot
            };
            for (scale, size) in [(2, size2), (3, size3)] {
                let mut file = zip.by_name(&format!("{name}@{scale}x.png")).unwrap();
                let mut data = Vec::new();
                file.read_to_end(&mut data).unwrap();
                let image = image::load_from_memory(&data).unwrap();
                assert_eq!((image.width(), image.height()), size);
                assert!(image.color().has_alpha());
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn process_rejects_private_url_and_invalid_options() {
        let state = AppState {
            packages: Arc::default(),
            workers: Arc::new(Semaphore::new(2)),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server =
            tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
        let client = reqwest::Client::new();
        for extra in ["url", "tolerance"] {
            let (field, value) = if extra == "url" {
                ("url", "http://127.0.0.1/")
            } else {
                ("tolerance", "101")
            };
            let body = format!("--b\r\nContent-Disposition: form-data; name=\"slot\"\r\n\r\nicon\r\n--b\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n--b--\r\n");
            let response = client
                .post(format!("http://{address}/api/process"))
                .header("content-type", "multipart/form-data; boundary=b")
                .body(body)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        server.abort();
    }

    #[tokio::test]
    async fn process_enforces_25_mib_multipart_limit() {
        let state = AppState {
            packages: Arc::default(),
            workers: Arc::new(Semaphore::new(2)),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server =
            tokio::spawn(async move { axum::serve(listener, router(state)).await.unwrap() });
        let client = reqwest::Client::new();
        let prefix = b"--b\r\nContent-Disposition: form-data; name=\"slot\"\r\n\r\nicon\r\n--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.png\"\r\nContent-Type: image/png\r\n\r\n";
        let suffix = b"\r\n--b--\r\n";
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([1, 2, 3, 255]),
        ))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
        for size in [MAX_INPUT, MAX_INPUT + 1] {
            let mut body = Vec::with_capacity(size);
            body.extend_from_slice(prefix);
            body.extend_from_slice(png.get_ref());
            body.resize(size - suffix.len(), 0);
            body.extend_from_slice(suffix);
            let response = client
                .post(format!("http://{address}/api/process"))
                .header("content-type", "multipart/form-data; boundary=b")
                .body(body)
                .send()
                .await
                .unwrap();
            if size == MAX_INPUT {
                assert_eq!(response.status(), StatusCode::OK);
            } else {
                assert!(response.status().is_client_error());
            }
        }
        server.abort();
    }
}
