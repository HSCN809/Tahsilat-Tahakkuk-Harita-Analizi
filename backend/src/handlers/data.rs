use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde::Serialize;

use crate::db;
use crate::models::{BootstrapResponse, CategoryItem, ConfigQuery, ConfigResponse, DataQuery, DataResponse, YearsResponse};
use crate::security::{validate_year, AppError};
use crate::state::AppState;

/// 600s Moka cache TTL ile uyumlu kısa istemci önbelleği.
pub(crate) const API_CACHE_CONTROL: &str = "public, max-age=300, stale-while-revalidate=600";

/// Süreçler arası deterministik FNV-1a tabanlı güçlü ETag üretir.
pub(crate) fn compute_etag(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x00000100000001b3);
    }
    format!("\"{hash:016x}-{}\"", bytes.len())
}

/// RFC 9110 §13.1.2 uyarınca If-None-Match başlığını zayıf karşılaştırma ile denetler.
pub(crate) fn etag_matches(req_headers: &HeaderMap, etag: &str) -> bool {
    let target = etag.strip_prefix("W/").unwrap_or(etag);
    req_headers.get_all(IF_NONE_MATCH).iter().any(|val| {
        val.to_str().ok().is_some_and(|raw| {
            raw.split(',').any(|part| {
                let candidate = part.trim();
                candidate == "*" || candidate.strip_prefix("W/").unwrap_or(candidate) == target
            })
        })
    })
}

pub(crate) fn cached_bytes_response(
    req_headers: &HeaderMap,
    body: Bytes,
    cache_control: &'static str,
) -> Response {
    let etag = compute_etag(&body);
    let etag_value = HeaderValue::from_str(&etag).expect("geçerli ETag değeri");
    let cc_value = HeaderValue::from_static(cache_control);

    if etag_matches(req_headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [(ETAG, etag_value), (CACHE_CONTROL, cc_value)],
        )
            .into_response();
    }

    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/json")),
            (CACHE_CONTROL, cc_value),
            (ETAG, etag_value),
        ],
        body,
    )
        .into_response()
}

fn json_cached_response<T: Serialize>(
    req_headers: &HeaderMap,
    value: &T,
) -> Result<Response, AppError> {
    let body = serde_json::to_vec(value)
        .map(Bytes::from)
        .map_err(|e| AppError::Internal(format!("JSON serileştirme hatası: {}", e)))?;
    Ok(cached_bytes_response(req_headers, body, API_CACHE_CONTROL))
}

pub async fn get_years(
    State(state): State<AppState>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Some(years) = state.cache.years.get(&()).await {
        return json_cached_response(&req_headers, &YearsResponse { years });
    }

    let pool = state.db_pool.clone();
    let years = tokio::task::spawn_blocking(move || -> Result<Vec<i64>, AppError> {
        let conn = pool
            .get()
            .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
        db::get_years(&conn)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

    state.cache.years.insert((), years.clone()).await;
    json_cached_response(&req_headers, &YearsResponse { years })
}

pub async fn get_config(
    State(state): State<AppState>,
    Query(query): Query<ConfigQuery>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    validate_year(query.year)?;

    if let Some(config) = state.cache.config.get(&query.year).await {
        return json_cached_response(&req_headers, &config);
    }

    let pool = state.db_pool.clone();
    let year = query.year;
    let config = tokio::task::spawn_blocking(move || -> Result<ConfigResponse, AppError> {
        let conn = pool
            .get()
            .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
        db::get_config(&conn, year)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

    state.cache.config.insert(query.year, config.clone()).await;
    json_cached_response(&req_headers, &config)
}

pub async fn get_data(
    State(state): State<AppState>,
    Query(query): Query<DataQuery>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    validate_year(query.year)?;

    let cache_key = (query.year, query.category.clone(), query.month.clone());
    if let Some(response) = state.cache.data.get(&cache_key).await {
        return json_cached_response(&req_headers, &response);
    }

    let pool = state.db_pool.clone();
    let year = query.year;
    let category = query.category.clone();
    let month = query.month.clone();

    let response = tokio::task::spawn_blocking(move || -> Result<DataResponse, AppError> {
        let conn = pool
            .get()
            .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
        db::get_data(&conn, year, &category, month.as_deref())
    })
    .await
    .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

    state.cache.data.insert(cache_key, response.clone()).await;
    json_cached_response(&req_headers, &response)
}

/// Açılış kalemi: vergi gelirleri; yoksa listenin ilk kalemi.
/// Ad yıla göre değişir ("Vergi Gelirleri", "  I-Vergi Gelirleri"); frontend defaultCategoryId ile aynı kural.
pub(crate) fn default_category(categories: &[CategoryItem]) -> Option<String> {
    categories
        .iter()
        .find(|c| c.id.trim().ends_with("Vergi Gelirleri"))
        .or_else(|| categories.first())
        .map(|c| c.id.clone())
}

pub async fn get_bootstrap(
    State(state): State<AppState>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    // 1. Yılları al (varsa cache, yoksa DB)
    let years = if let Some(years) = state.cache.years.get(&()).await {
        years
    } else {
        let pool = state.db_pool.clone();
        let years = tokio::task::spawn_blocking(move || -> Result<Vec<i64>, AppError> {
            let conn = pool
                .get()
                .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
            db::get_years(&conn)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

        state.cache.years.insert((), years.clone()).await;
        years
    };

    if years.is_empty() {
        return json_cached_response(
            &req_headers,
            &BootstrapResponse {
                years,
                config: None,
                data: None,
            },
        );
    }

    let latest_year = *years.last().unwrap();

    // 2. En güncel yılın config'ini al (varsa cache, yoksa DB)
    let config = if let Some(config) = state.cache.config.get(&latest_year).await {
        config
    } else {
        let pool = state.db_pool.clone();
        let config = tokio::task::spawn_blocking(move || -> Result<ConfigResponse, AppError> {
            let conn = pool
                .get()
                .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
            db::get_config(&conn, latest_year)
        })
        .await
        .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

        state.cache.config.insert(latest_year, config.clone()).await;
        config
    };

    // 3. İlk varsayılan kategori ve son ayı belirle
    let default_category = default_category(&config.categories);
    let default_month = config.months.last().cloned();

    let data = if let (Some(category), Some(month)) = (default_category, default_month) {
        let cache_key = (latest_year, category.clone(), Some(month.clone()));
        let data = if let Some(data) = state.cache.data.get(&cache_key).await {
            data
        } else {
            let pool = state.db_pool.clone();
            let cat = category.clone();
            let m = month.clone();
            let data = tokio::task::spawn_blocking(move || -> Result<DataResponse, AppError> {
                let conn = pool
                    .get()
                    .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
                db::get_data(&conn, latest_year, &cat, Some(&m))
            })
            .await
            .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

            state.cache.data.insert(cache_key, data.clone()).await;
            data
        };
        Some(data)
    } else {
        None
    };

    json_cached_response(
        &req_headers,
        &BootstrapResponse {
            years,
            config: Some(config),
            data,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[test]
    fn test_compute_etag_deterministic_and_sensitive() {
        let a1 = compute_etag(br#"{"years":[2025]}"#);
        let a2 = compute_etag(br#"{"years":[2025]}"#);
        let b = compute_etag(br#"{"years":[2026]}"#);

        assert_eq!(a1, a2);
        assert_ne!(a1, b);
        assert!(a1.starts_with('"') && a1.ends_with("-16\""));
    }

    #[test]
    fn test_etag_matches_variants() {
        let etag = "\"0123456789abcdef-16\"";

        let header_with = |values: &[&str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append(IF_NONE_MATCH, HeaderValue::from_str(v).unwrap());
            }
            h
        };

        assert!(etag_matches(&header_with(&[etag]), etag));
        assert!(etag_matches(&header_with(&[&format!("W/{etag}")]), etag));
        assert!(etag_matches(
            &header_with(&[&format!("\"other-1\", W/{etag}, \"x-2\"")]),
            etag
        ));
        assert!(etag_matches(&header_with(&["*"]), etag));
        assert!(etag_matches(
            &header_with(&["\"other-1\"", etag]),
            etag
        ));
        assert!(!etag_matches(&header_with(&["\"other-1\""]), etag));
        assert!(!etag_matches(&header_with(&[&format!("w/{etag}")]), etag));
        assert!(!etag_matches(&header_with(&[""]), etag));
        assert!(!etag_matches(&HeaderMap::new(), etag));
    }

    #[tokio::test]
    async fn test_cached_bytes_response_200_and_304() {
        let payload = Bytes::from_static(br#"{"ok":true}"#);
        let expected_etag = compute_etag(&payload);

        let resp_200 = cached_bytes_response(&HeaderMap::new(), payload.clone(), API_CACHE_CONTROL);
        assert_eq!(resp_200.status(), StatusCode::OK);
        assert_eq!(resp_200.headers().get(CONTENT_TYPE).unwrap(), "application/json");
        assert_eq!(resp_200.headers().get(CACHE_CONTROL).unwrap(), API_CACHE_CONTROL);
        assert_eq!(resp_200.headers().get(ETAG).unwrap(), expected_etag.as_str());
        assert_eq!(to_bytes(resp_200.into_body(), usize::MAX).await.unwrap(), payload);

        let mut req_headers = HeaderMap::new();
        req_headers.insert(
            IF_NONE_MATCH,
            HeaderValue::from_str(&format!("W/{expected_etag}")).unwrap(),
        );
        let resp_304 = cached_bytes_response(&req_headers, payload, API_CACHE_CONTROL);
        assert_eq!(resp_304.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(resp_304.headers().get(CACHE_CONTROL).unwrap(), API_CACHE_CONTROL);
        assert_eq!(resp_304.headers().get(ETAG).unwrap(), expected_etag.as_str());
        assert!(resp_304.headers().get(CONTENT_TYPE).is_none());
        assert!(to_bytes(resp_304.into_body(), usize::MAX).await.unwrap().is_empty());
    }
}
