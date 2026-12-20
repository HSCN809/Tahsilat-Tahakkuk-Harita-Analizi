use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;

use crate::handlers::data::cached_bytes_response;
use crate::security::AppError;
use crate::state::AppState;

const GEOJSON_CACHE_CONTROL: &str = "public, max-age=86400, stale-while-revalidate=604800";

pub async fn get_geojson(
    State(state): State<AppState>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    Ok(cached_bytes_response(
        &req_headers,
        (*state.geojson_cache).clone(),
        GEOJSON_CACHE_CONTROL,
    ))
}
