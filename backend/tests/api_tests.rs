use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use backend::config::AppConfig;
use backend::create_app;
use backend::db::{clean_category_text, init_pool};
use backend::job_manager::JobManager;
use backend::security::{validate_year, validate_year_input, verify_scrape_token};
use backend::state::AppState;

fn setup_test_state(temp_dir: &tempfile::TempDir) -> AppState {
    let temp_db_path = temp_dir.path().join("test.db");
    let pool = init_pool(&temp_db_path).expect("Test DB pool oluşturulamadı");

    // Test verileri ekle
    {
        let conn = pool.get().expect("Bağlantı alınamadı");
        conn.execute(
            "INSERT OR REPLACE INTO metadata_config (year, months_json, categories_json)
             VALUES (2025, '[\"Ocak\",\"Şubat\"]', '[{\"id\":\"01. Gelir Vergisi\",\"name\":\"Gelir Vergisi\"}]')",
            [],
        ).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO tax_records (year, month, category_id, category_clean, province, accrual, collection, ratio)
             VALUES (2025, 'Ocak', '01. Gelir Vergisi', 'gelir vergisi', 'Adana', 1000.0, 800.0, 80.0)",
            [],
        ).unwrap();

        conn.execute(
            "INSERT OR REPLACE INTO tax_records (year, month, category_id, category_clean, province, accrual, collection, ratio)
             VALUES (2025, 'Ocak', '01. Gelir Vergisi', 'gelir vergisi', 'Ankara', 2000.0, 1500.0, 75.0)",
            [],
        ).unwrap();
    }

    // Sahte raw_xls klasörü oluştur
    let raw_dir = temp_dir.path().join("Tahsilat Tahakkuk Excel Dosyaları").join("İllere Göre Tahsilat Tahakkuk 2025").join("raw_xls");
    std::fs::create_dir_all(&raw_dir).unwrap();
    let sample_xls = raw_dir.join("01-Adana-2025.xls");
    let mut f = File::create(&sample_xls).unwrap();
    f.write_all(b"fake-xls-content-data").unwrap();

    let config = AppConfig {
        host: "127.0.0.1".to_string(),
        port: 8080,
        allowed_origins: vec!["*".to_string()],
        scrape_token: "super-secret-scrape-token".to_string(),
        backup_dir: "".to_string(),
        data_dir: temp_dir.path().to_path_buf(),
        db_path: temp_db_path,
        geojson_path: PathBuf::from("tr.json"),
        scraper_script_path: PathBuf::from("mock_scraper.py"),
        python_bin: "python".to_string(),
    };

    AppState {
        config,
        db_pool: pool,
        job_manager: JobManager::new(),
        geojson_cache: Arc::new(bytes::Bytes::from_static(b"{\"type\": \"FeatureCollection\", \"features\": []}")),
        cache: backend::state::AppCache::new(),
    }
}

#[tokio::test]
async fn test_health_and_root_endpoints() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    // /health
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "healthy");

    // /healthz
    let resp2 = app
        .clone()
        .oneshot(Request::builder().uri("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);

    // /
    let resp3 = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp3.status(), StatusCode::OK);
    let body3 = resp3.into_body().collect().await.unwrap().to_bytes();
    let json3: Value = serde_json::from_slice(&body3).unwrap();
    assert_eq!(json3["status"], "online");
}

#[tokio::test]
async fn test_years_and_config_endpoints() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    // /api/years
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/years").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=300, stale-while-revalidate=600"
    );
    let years_etag = resp.headers().get(header::ETAG).unwrap().to_str().unwrap().to_string();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["years"], serde_json::json!([2025]));

    // /api/years If-None-Match -> 304 Not Modified
    let resp_304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/years")
                .header(header::IF_NONE_MATCH, &years_etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_304.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(resp_304.headers().get(header::ETAG).unwrap(), years_etag.as_str());
    assert_eq!(
        resp_304.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=300, stale-while-revalidate=600"
    );
    assert!(resp_304.into_body().collect().await.unwrap().to_bytes().is_empty());

    // /api/config?year=2025
    let resp2 = app
        .clone()
        .oneshot(Request::builder().uri("/api/config?year=2025").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);
    assert_eq!(
        resp2.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=300, stale-while-revalidate=600"
    );
    assert!(resp2.headers().contains_key(header::ETAG));
    let body2 = resp2.into_body().collect().await.unwrap().to_bytes();
    let json2: Value = serde_json::from_slice(&body2).unwrap();
    assert_eq!(json2["year"], 2025);
    assert_eq!(json2["months"], serde_json::json!(["Ocak", "Şubat"]));
    assert_eq!(json2["categories"][0]["name"], "Gelir Vergisi");

    // /api/config?year=1990 (Geçersiz yıl -> 400 Bad Request, cachelenmemeli)
    let resp_bad = app
        .oneshot(Request::builder().uri("/api/config?year=1990").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);
    assert!(!resp_bad.headers().contains_key(header::CACHE_CONTROL));
    assert!(!resp_bad.headers().contains_key(header::ETAG));
}

#[tokio::test]
async fn test_data_endpoint_calculation() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    // /api/data?year=2025&category=Gelir%20Vergisi&month=Ocak
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/data?year=2025&category=Gelir%20Vergisi&month=Ocak")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=300, stale-while-revalidate=600"
    );
    assert!(resp.headers().contains_key(header::ETAG));
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(json["year"], 2025);
    assert_eq!(json["summary"]["total_accrual"], 3000.0);
    assert_eq!(json["summary"]["total_collection"], 2300.0);
    // (2300 / 3000) * 100 = 76.67
    assert_eq!(json["summary"]["overall_ratio"], 76.67);

    let data = json["data"].as_array().unwrap();
    assert_eq!(data.len(), 2);
    assert_eq!(data[0]["province"], "Adana");
    assert_eq!(data[0]["ratio"], 80.0);
    assert_eq!(data[1]["province"], "Ankara");
    assert_eq!(data[1]["ratio"], 75.0);
}

#[tokio::test]
async fn test_files_list_and_download_endpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    // /api/files?year=2025
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/files?year=2025").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["year"], 2025);
    let files = json["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["name"], "01-Adana-2025.xls");

    // /api/files/download?year=2025&all=true
    let resp_dl = app
        .clone()
        .oneshot(Request::builder().uri("/api/files/download?year=2025&all=true").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_dl.status(), StatusCode::OK);
    assert_eq!(resp_dl.headers().get(header::CONTENT_TYPE).unwrap(), "application/zip");
    let zip_bytes = resp_dl.into_body().collect().await.unwrap().to_bytes();
    assert!(!zip_bytes.is_empty());

    // /api/files/download?year=2025&files=01-Adana-2025 (ID / stem ile seçim)
    let resp_dl_id = app
        .clone()
        .oneshot(Request::builder().uri("/api/files/download?year=2025&files=01-Adana-2025").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_dl_id.status(), StatusCode::OK);
    assert_eq!(resp_dl_id.headers().get(header::CONTENT_TYPE).unwrap(), "application/zip");

    // /api/files/download?year=2025&files=01-Adana-2025.xls (tam dosya adı ile seçim)
    let resp_dl_name = app
        .clone()
        .oneshot(Request::builder().uri("/api/files/download?year=2025&files=01-Adana-2025.xls").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_dl_name.status(), StatusCode::OK);

    // /api/files/download?year=2025&files=01-Adana-2025,01-Adana-2025.xls (tekrar eden seçim deduplication)
    let resp_dl_dedup = app
        .clone()
        .oneshot(Request::builder().uri("/api/files/download?year=2025&files=01-Adana-2025,01-Adana-2025.xls").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_dl_dedup.status(), StatusCode::OK);

    // /api/files/download?year=2025 (seçim parametresi yok -> 400 Bad Request)
    let resp_no_sel = app
        .clone()
        .oneshot(Request::builder().uri("/api/files/download?year=2025").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_no_sel.status(), StatusCode::BAD_REQUEST);

    // /api/files/download?year=2025&files=   (boş seçim -> 400 Bad Request)
    let resp_empty_sel = app
        .clone()
        .oneshot(Request::builder().uri("/api/files/download?year=2025&files=%20%20").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_empty_sel.status(), StatusCode::BAD_REQUEST);

    // /api/files/download?year=2025&files=nonexistent.xls (olmayan dosya -> 400 Bad Request)
    let resp_invalid_sel = app
        .oneshot(Request::builder().uri("/api/files/download?year=2025&files=nonexistent.xls").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_invalid_sel.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_scrape_authentication_and_job_conflict() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    // 1. Token olmadan -> 401
    let resp_no_auth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/scrape?year_input=2025")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_no_auth.status(), StatusCode::UNAUTHORIZED);

    // 2. Yanlış token -> 401
    let resp_bad_auth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/scrape?year_input=2025")
                .header("Authorization", "Bearer invalid-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_bad_auth.status(), StatusCode::UNAUTHORIZED);

    // 3. /api/jobs/status kontrolü
    let resp_status = app
        .oneshot(Request::builder().uri("/api/jobs/status").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_status.status(), StatusCode::OK);
    let body = resp_status.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["running"], false);
}

#[tokio::test]
async fn test_security_token_verification() {
    // 1. Doğru token -> Ok
    let ok = verify_scrape_token(Some("Bearer super-secret-scrape-token"), "super-secret-scrape-token");
    assert!(ok.is_ok());

    // 2. Yanlış token -> Unauthorized
    let wrong = verify_scrape_token(Some("Bearer wrong-token"), "super-secret-scrape-token");
    assert!(wrong.is_err());

    // 3. Eksik header -> Unauthorized
    let missing = verify_scrape_token(None, "super-secret-scrape-token");
    assert!(missing.is_err());

    // 4. Yanlış şema -> Unauthorized
    let bad_scheme = verify_scrape_token(Some("Basic 12345"), "super-secret-scrape-token");
    assert!(bad_scheme.is_err());

    // 5. Sunucuda token tanımsız -> ServiceUnavailable
    let unconfigured = verify_scrape_token(Some("Bearer any"), "");
    assert!(unconfigured.is_err());
}

#[tokio::test]
async fn test_input_validation_rules() {
    // Yıl doğrulama
    assert!(validate_year(2025).is_ok());
    assert!(validate_year(1999).is_err());
    assert!(validate_year(2101).is_err());

    // Yıl girdisi regex
    assert!(validate_year_input("2024").is_ok());
    assert!(validate_year_input("2024-2025").is_ok());
    assert!(validate_year_input("2024-2025,2023").is_ok());
    assert!(validate_year_input("hepsi").is_ok());
    assert!(validate_year_input("Hepsi").is_ok());

    assert!(validate_year_input("").is_err());
    assert!(validate_year_input("DROP TABLE tax_records;").is_err());
    assert!(validate_year_input("../../../etc/passwd").is_err());
    assert!(validate_year_input("202x").is_err());
}

#[test]
fn test_category_text_cleaning() {
    assert_eq!(clean_category_text("01. Gelir Vergisi"), "gelir vergisi");
    assert_eq!(clean_category_text("01.02.   Kurumlar   Vergisi "), "02. kurumlar vergisi");
    assert_eq!(clean_category_text("Özel Tüketim Vergisi"), "özel tüketim vergisi");
}

#[tokio::test]
async fn test_security_headers_and_caching() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state.clone());

    // 1. Güvenlik başlıkları kontrolü
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let headers = resp.headers();
    assert_eq!(
        headers.get("x-content-type-options").and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        headers.get("x-frame-options").and_then(|v| v.to_str().ok()),
        Some("DENY")
    );
    assert_eq!(
        headers.get("x-xss-protection").and_then(|v| v.to_str().ok()),
        Some("1; mode=block")
    );
    assert_eq!(
        headers.get("referrer-policy").and_then(|v| v.to_str().ok()),
        Some("strict-origin-when-cross-origin")
    );
    assert!(headers.contains_key("content-security-policy"));

    // 2. Önbellek (Moka cache) kontrolü: Years, Config ve Data
    let resp_years1 = app
        .clone()
        .oneshot(Request::builder().uri("/api/years").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_years1.status(), StatusCode::OK);

    // Cache'den hızlı get kontrolü
    let cached_years = state.cache.years.get(&()).await;
    assert!(cached_years.is_some());
    assert_eq!(cached_years.unwrap(), vec![2025]);

    // Config cache kontrolü
    let resp_config = app
        .clone()
        .oneshot(Request::builder().uri("/api/config?year=2025").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_config.status(), StatusCode::OK);
    assert!(state.cache.config.get(&2025).await.is_some());

    // Data cache kontrolü
    let resp_data = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/data?year=2025&category=01.+Gelir+Vergisi&month=Ocak")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_data.status(), StatusCode::OK);
    let data_cache_key = (2025, "01. Gelir Vergisi".to_string(), Some("Ocak".to_string()));
    assert!(state.cache.data.get(&data_cache_key).await.is_some());

    // Cache invalidate_all testi (years, config, data hepsini temizlemeli)
    state.cache.invalidate_all().await;
    assert!(state.cache.years.get(&()).await.is_none());
    assert!(state.cache.config.get(&2025).await.is_none());
    assert!(state.cache.data.get(&data_cache_key).await.is_none());
}

#[test]
fn test_smart_peer_ip_extractor() {
    use backend::security::SmartPeerIpExtractor;
    use tower_governor::key_extractor::KeyExtractor;
    use std::net::IpAddr;

    let extractor = SmartPeerIpExtractor;

    // 1. X-Real-IP öncelikli olmalı (Nginx / ters proxy tarafından sağlanan güvenilir IP)
    let req1 = Request::builder()
        .header("x-real-ip", "203.0.113.50")
        .header("x-forwarded-for", "198.51.100.25, 192.0.2.1")
        .body(())
        .unwrap();
    assert_eq!(extractor.extract(&req1).unwrap(), "203.0.113.50".parse::<IpAddr>().unwrap());

    // 1b. X-Real-IP port içeriyorsa port ayıklanarak IP döndürülmeli
    let req1b = Request::builder()
        .header("x-real-ip", "203.0.113.50:8080")
        .body(())
        .unwrap();
    assert_eq!(extractor.extract(&req1b).unwrap(), "203.0.113.50".parse::<IpAddr>().unwrap());

    // 2. X-Forwarded-For birden fazla IP ile (IP spoofing engeli: son eklenen güvenilir proxy IP'si seçilmeli)
    let req2 = Request::builder()
        .header("x-forwarded-for", "198.51.100.25, 203.0.113.195")
        .body(())
        .unwrap();
    assert_eq!(extractor.extract(&req2).unwrap(), "203.0.113.195".parse::<IpAddr>().unwrap());

    // 2b. X-Forwarded-For sondaki boşluk veya virgül durumunda güvenilir son geçerli IP seçilmeli
    let req2b = Request::builder()
        .header("x-forwarded-for", "198.51.100.25, 203.0.113.195,  ")
        .body(())
        .unwrap();
    assert_eq!(extractor.extract(&req2b).unwrap(), "203.0.113.195".parse::<IpAddr>().unwrap());

    // 2c. X-Forwarded-For port içeriyorsa (örn. 203.0.113.195:44321)
    let req2c = Request::builder()
        .header("x-forwarded-for", "198.51.100.25, 203.0.113.195:44321")
        .body(())
        .unwrap();
    assert_eq!(extractor.extract(&req2c).unwrap(), "203.0.113.195".parse::<IpAddr>().unwrap());

    // 2d. Çoklu X-Forwarded-For başlık satırı (ikinci/son başlığın son IP'si seçilmeli)
    let req2d = Request::builder()
        .header("x-forwarded-for", "198.51.100.25")
        .header("x-forwarded-for", "203.0.113.195")
        .body(())
        .unwrap();
    assert_eq!(extractor.extract(&req2d).unwrap(), "203.0.113.195".parse::<IpAddr>().unwrap());

    // 3. ConnectInfo extension
    let mut req3 = Request::builder().body(()).unwrap();
    req3.extensions_mut().insert(axum::extract::ConnectInfo(
        "192.168.1.100:12345".parse::<std::net::SocketAddr>().unwrap(),
    ));
    assert_eq!(extractor.extract(&req3).unwrap(), "192.168.1.100".parse::<IpAddr>().unwrap());

    // 4. Başlık ve extension yoksa güvenli yerel fallback (127.0.0.1)
    let req4 = Request::builder().body(()).unwrap();
    assert_eq!(extractor.extract(&req4).unwrap(), "127.0.0.1".parse::<IpAddr>().unwrap());
}

#[tokio::test]
async fn test_rate_limiting_governor() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    let mut hit_429 = false;
    for i in 0..120 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header("x-forwarded-for", "192.0.2.99")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            hit_429 = true;
            break;
        }
        let _ = i;
    }

    assert!(hit_429, "120 ardışık hızlı istek sonrasında rate limiter 429 Too Many Requests döndürmelidir");
}

#[tokio::test]
async fn test_geojson_endpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/api/geojson").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json"
    );
    assert_eq!(
        resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=86400, stale-while-revalidate=604800"
    );
    let etag = resp.headers().get(header::ETAG).unwrap().to_str().unwrap().to_string();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body.as_ref(), b"{\"type\": \"FeatureCollection\", \"features\": []}");

    let resp_304 = app
        .oneshot(
            Request::builder()
                .uri("/api/geojson")
                .header(header::IF_NONE_MATCH, &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_304.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(
        resp_304.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=86400, stale-while-revalidate=604800"
    );
    assert_eq!(resp_304.headers().get(header::ETAG).unwrap(), etag.as_str());
    assert!(resp_304.into_body().collect().await.unwrap().to_bytes().is_empty());
}

#[tokio::test]
async fn test_bootstrap_endpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    let resp = app
        .oneshot(Request::builder().uri("/api/bootstrap").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=300, stale-while-revalidate=600"
    );
    assert!(resp.headers().contains_key(header::ETAG));
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json.get("years").is_some());
    assert_eq!(json["years"][0], 2025);
    assert!(json.get("config").is_some());
    assert_eq!(json["config"]["year"], 2025);
    assert!(json.get("data").is_some());
    assert_eq!(json["data"]["year"], 2025);
}

#[tokio::test]
async fn test_bootstrap_returns_update_date() {
    for (sql, expected) in [
        ("INSERT INTO year_updates VALUES (2024, '2026-12-01')", Value::Null), // başka yılın tarihi karışmaz
        ("INSERT INTO year_updates VALUES (2025, '2026-12-16')", Value::from("2026-12-16")),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let state = setup_test_state(&tmp);
        state.db_pool.get().unwrap().execute(sql, []).unwrap();

        let resp = create_app(state)
            .oneshot(Request::builder().uri("/api/bootstrap").body(Body::empty()).unwrap())
            .await
            .unwrap();

        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["config"]["updated_on"], expected);
    }
}

#[tokio::test]
async fn test_bootstrap_defaults_to_tax_revenue() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    state.db_pool.get().unwrap().execute(
        "UPDATE metadata_config SET categories_json =
         '[{\"id\":\"Genel Bütçe Gelirleri\",\"name\":\"Genel Bütçe Gelirleri\"},{\"id\":\"  I-Vergi Gelirleri\",\"name\":\"I-Vergi Gelirleri\"}]'
         WHERE year = 2025",
        [],
    ).unwrap();

    let resp = create_app(state)
        .oneshot(Request::builder().uri("/api/bootstrap").body(Body::empty()).unwrap())
        .await
        .unwrap();

    let body = resp.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["data"]["category"], "  I-Vergi Gelirleri");
}

#[tokio::test]
async fn test_cors_security_tightening() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    let app = create_app(state);

    // 1. Güvenilir origin (localhost:5173 varsayılan güvenilir listede olmalı)
    let resp_trusted = app
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/years")
                .header("Origin", "http://localhost:5173")
                .header("Access-Control-Request-Method", "GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp_trusted.status(), StatusCode::OK);
    assert_eq!(
        resp_trusted.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );
    // allow_credentials kaldırılmış olmalı (kimlik doğrulaması gerektirmeyen genel veri API'si)
    assert!(resp_trusted.headers().get("access-control-allow-credentials").is_none());

    // 2. Güvenilmeyen yabancı origin (reddedilmeli, Any/wildcard dönmemeli)
    let resp_untrusted = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/years")
                .header("Origin", "https://malicious-attacker.com")
                .header("Access-Control-Request-Method", "GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Güvenilmeyen köken için access-control-allow-origin başlığı döndürülmemeli
    assert!(resp_untrusted.headers().get("access-control-allow-origin").is_none());

    // 3. Konfigürasyonda wildcard ("*") tanımlansa bile Any açılmamalı, güvenilir kökenlere sıkılaştırılmalı
    let mut state_wildcard = setup_test_state(&tmp);
    state_wildcard.config.allowed_origins = vec!["*".to_string()];
    let app_wildcard = create_app(state_wildcard);

    let resp_wildcard_attack = app_wildcard
        .clone()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/years")
                .header("Origin", "https://malicious-attacker.com")
                .header("Access-Control-Request-Method", "GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // Wildcard ayarlı olsa bile saldırgan origin reddedilmeli
    assert!(resp_wildcard_attack.headers().get("access-control-allow-origin").is_none());

    let resp_wildcard_trusted = app_wildcard
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/years")
                .header("Origin", "http://localhost:5173")
                .header("Access-Control-Request-Method", "GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // Wildcard ayarlı olduğunda varsayılan güvenilir origin listesine dönmeli
    assert_eq!(
        resp_wildcard_trusted.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );

    // 4. Konfigürasyonda trailing slash ("/") olan kökenler normalize edilmeli (örn. "http://localhost:5173/")
    let mut state_slash = setup_test_state(&tmp);
    state_slash.config.allowed_origins = vec!["http://localhost:5173/".to_string()];
    let app_slash = create_app(state_slash);

    let resp_slash = app_slash
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/years")
                .header("Origin", "http://localhost:5173")
                .header("Access-Control-Request-Method", "GET")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp_slash.headers().get("access-control-allow-origin").and_then(|v| v.to_str().ok()),
        Some("http://localhost:5173")
    );
}


async fn get_text(app: axum::Router, uri: &str) -> (StatusCode, String) {
    let resp = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn test_province_page() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    {
        let conn = state.db_pool.get().unwrap();
        let tax = r#"{"id":"  I-Vergi Gelirleri","name":"Vergi Gelirleri"}"#;
        conn.execute_batch(&format!(
            r#"DELETE FROM metadata_config; DELETE FROM tax_records;
               INSERT INTO metadata_config VALUES (2025, '["Kasım","Aralık"]', '[{tax}]');
               INSERT INTO metadata_config VALUES (2026, '["Ekim","Kasım"]', '[{tax},{{"id":"    a) Gelir Vergisi","name":"Gelir Vergisi"}}]');
               INSERT INTO tax_records VALUES
                 (2025, 'Kasım', '', 'i-vergi gelirleri', 'Afyon_Karahisar', 40000000, 20000000, 50),
                 (2025, 'Aralık', '', 'i-vergi gelirleri', 'Afyon_Karahisar', 50000000, 25000000, 50),
                 (2026, 'Kasım', '', 'i-vergi gelirleri', 'Afyon', 40000000, 30000000, 75),
                 (2026, 'Kasım', '', 'i-vergi gelirleri', 'İzmir', 100000000, 90000000, 90),
                 (2026, 'Kasım', '', 'a) gelir vergisi', 'Afyon', 20000000, 12000000, 60);"#
        ))
        .unwrap();
    }
    let app = create_app(state);

    let (status, html) = get_text(app.clone(), "/il/afyonkarahisar").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "<h1>Afyonkarahisar vergi tahsilatı</h1>",
        "2026 yılının ilk 11 ayında",
        "<strong>30,00</strong> milyar ₺",
        // Geçen yılla aynı ay (20) kıyaslanır, yıl sonu toplamı (25) değil.
        "<b>%50,0</b> fazla",
        "<b>2. sırada</b>",
        "Her 100 liralık tahsilatın 40 lirası: gelir vergisi.",
        "<li><span>Diğer</span><i><b style=\"width:100.0%\"></b></i><strong>18,00</strong>",
        r#"<a href="/il/izmir">İzmir</a>"#,
        r#"<a href="/metodoloji">Metodoloji ve Hakkında</a>"#,
        r#"<link rel="canonical" href="https://turkiye-vergi-atlasi.up.railway.app/il/afyonkarahisar">"#,
    ] {
        assert!(html.contains(expected), "sayfada yok: {expected}");
    }

    // Listede olup verisi olmayan il ve bilinmeyen ad
    assert_eq!(get_text(app.clone(), "/il/konya").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get_text(app, "/il/%3Cscript%3E").await.0, StatusCode::NOT_FOUND);
}

/// İl listesi dört yerde duruyor; biri eksik kalırsa kırık bağlantı ya da boş harita olur.
#[test]
fn test_province_list_matches_frontend_files() {
    use backend::handlers::province::{slug, PROVINCES};
    let read_fe = |path: &str| {
        std::fs::read_to_string(format!("{}/../frontend/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    };
    let embedded_map = std::fs::read_to_string(format!(
        "{}/src/handlers/turkiye.svg",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let (sitemap, map, ts) = (
        read_fe("public/sitemap.xml"),
        read_fe("public/turkiye.svg"),
        read_fe("src/utils/provinces.ts"),
    );
    assert_eq!(embedded_map, map, "backend turkiye.svg ile frontend turkiye.svg aynı olmalı");
    assert!(sitemap.contains("/metodoloji</loc>"), "sitemap: /metodoloji eksik");
    let names: Vec<&str> = PROVINCES.iter().flat_map(|(_, n)| n.iter().copied()).collect();
    assert_eq!(names.len(), 81);
    for name in names {
        let slug = slug(name);
        assert!(sitemap.contains(&format!("/il/{slug}</loc>")), "sitemap: {name}");
        assert!(map.contains(&format!(r#"<path id="{slug}""#)), "turkiye.svg: {name}");
        assert!(ts.contains(&format!("'{name}'")), "provinces.ts: {name}");
    }
}

#[tokio::test]
async fn test_home_ssr_endpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    {
        let conn = state.db_pool.get().unwrap();
        let tax = r#"{"id":"  I-Vergi Gelirleri","name":"Vergi Gelirleri"}"#;
        conn.execute_batch(&format!(
            r#"DELETE FROM metadata_config; DELETE FROM tax_records;
               INSERT INTO metadata_config VALUES (2026, '["Ekim","Kasım"]', '[{tax}]');
               INSERT INTO tax_records VALUES
                 (2026, 'Kasım', '', 'i-vergi gelirleri', 'Afyon', 40000000, 30000000, 75),
                 (2026, 'Kasım', '', 'i-vergi gelirleri', 'KMaraş', 20000000, 18000000, 90);"#
        ))
        .unwrap();
    }
    let app = create_app(state.clone());

    let (status, html) = get_text(app.clone(), "/_ssr/home").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "<!doctype html>",
        "<h1>Türkiye Vergi Atlası</h1>",
        "Hangi il ne kadar vergi ödüyor?",
        "id=\"initial-data\"",
        "id=\"map-svg\"",
        "Afyonkarahisar",
        "Kahramanmaraş",
        r#"<a href="/il/afyonkarahisar""#,
        r#"<a href="/il/kahramanmaras""#,
        r#"href="/metodoloji""#,
    ] {
        assert!(html.contains(expected), "SSR HTML içinde yok: {expected}");
    }
    assert!(!html.contains("about-methodology-heading"));

    assert!(state.cache.home_ssr.get(&()).await.is_some());
    state.cache.invalidate_all().await;
    assert!(state.cache.home_ssr.get(&()).await.is_none());

    {
        let conn = state.db_pool.get().unwrap();
        conn.execute_batch("DELETE FROM metadata_config; DELETE FROM tax_records;")
            .unwrap();
    }
    let (empty_status, _) = get_text(app, "/_ssr/home").await;
    assert_eq!(empty_status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn test_methodology_page() {
    let tmp = tempfile::tempdir().unwrap();
    let state = setup_test_state(&tmp);
    {
        let conn = state.db_pool.get().unwrap();
        conn.execute_batch(
            r#"DELETE FROM metadata_config; DELETE FROM tax_records; DELETE FROM year_updates;
               INSERT INTO metadata_config (year, months_json, categories_json)
               VALUES (2026, '["Ekim","Kasım"]', '[]');
               INSERT INTO year_updates (year, updated_on)
               VALUES (2026, '2026-12-16');"#,
        )
        .unwrap();
    }
    let app = create_app(state.clone());

    let (status, html) = get_text(app.clone(), "/metodoloji").await;
    assert_eq!(status, StatusCode::OK);
    for expected in [
        "<h1>Metodoloji ve Veri Notları</h1>",
        r#"<link rel="canonical" href="https://turkiye-vergi-atlasi.up.railway.app/metodoloji">"#,
        r#"<link rel="stylesheet" href="/il.css">"#,
        "Kasım 2026",
        "Hüseyin Berat Özen",
        "ohuseyinberat@gmail.com",
        "çerez ve ziyaretçi izleme aracı kullanmaz",
    ] {
        assert!(html.contains(expected), "metodoloji HTML içinde yok: {expected}");
    }
    assert!(!html.contains("/il.js"));
    assert!(!html.to_lowercase().contains("csv"));

    // Boş veritabanında da 200 dönmeli
    {
        let conn = state.db_pool.get().unwrap();
        conn.execute_batch("DELETE FROM metadata_config; DELETE FROM tax_records;")
            .unwrap();
    }
    let (empty_status, empty_html) = get_text(app, "/metodoloji").await;
    assert_eq!(empty_status, StatusCode::OK);
    assert!(empty_html.contains("<h1>Metodoloji ve Veri Notları</h1>"));
}
