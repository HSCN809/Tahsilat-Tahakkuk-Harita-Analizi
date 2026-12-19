use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use tracing::info;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::models::{DownloadQuery, FileItem, FilesQuery, FilesResponse};
use crate::security::{is_safe_filename, validate_year, AppError, MAX_DOWNLOAD_FILES};
use crate::state::AppState;

fn get_raw_dir(data_dir: &Path, year: i64) -> PathBuf {
    let year_str = year.to_string();
    let parents = [
        data_dir.join("Tahsilat Tahakkuk Excel Dosyaları"),
        data_dir.join("İllere Göre Tahsilat Tahakkuk (Yıllara Göre)"),
        data_dir.to_path_buf(),
    ];
    let folder_names = [
        format!("İllere Göre Tahsilat Tahakkuk {}", year),
        format!("{} Yılı İllere Göre Tahsilat Tahakkuk", year),
    ];

    // 1. Bilinen klasör şablonları
    for parent in &parents {
        for name in &folder_names {
            let p = parent.join(name).join("raw_xls");
            if p.is_dir() {
                return p;
            }
        }
    }

    // 2. Aynı üst klasörlerde yılı tam sayı token'ı olarak içeren ve raw_xls barındıran klasör
    for parent in &parents {
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let matches_year = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|name| {
                        name.split(|c: char| !c.is_ascii_digit())
                            .any(|token| token == year_str)
                    })
                    .unwrap_or(false);
                if matches_year {
                    let raw = path.join("raw_xls");
                    if raw.is_dir() {
                        return raw;
                    }
                }
            }
        }
    }

    // Fallback: data_dir/raw_xls
    data_dir.join("raw_xls")
}

fn list_raw_files_from_dir(raw_dir: &Path) -> Result<Vec<FileItem>, AppError> {
    if !raw_dir.is_dir() {
        return Err(AppError::NotFound("Ham veri klasörü bulunamadı.".to_string()));
    }

    let mut files = Vec::new();
    let entries = std::fs::read_dir(raw_dir)
        .map_err(|e| AppError::Internal(format!("Dizin okunamadı: {}", e)))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                if fname.to_lowercase().ends_with(".xls") {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(fname)
                        .to_string();

                    files.push(FileItem {
                        id: stem,
                        name: fname.to_string(),
                        size,
                    });
                }
            }
        }
    }

    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

pub async fn list_files(
    State(state): State<AppState>,
    Query(query): Query<FilesQuery>,
) -> Result<Json<FilesResponse>, AppError> {
    validate_year(query.year)?;
    let data_dir = state.config.data_dir.clone();
    let year = query.year;
    let files = tokio::task::spawn_blocking(move || {
        let raw_dir = get_raw_dir(&data_dir, year);
        list_raw_files_from_dir(&raw_dir)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Dosya listeleme görevi başarısız: {}", e)))??;

    Ok(Json(FilesResponse {
        year: query.year,
        files,
    }))
}

pub async fn download_files(
    State(state): State<AppState>,
    Query(query): Query<DownloadQuery>,
) -> Result<Response, AppError> {
    validate_year(query.year)?;
    let is_all = query.all.unwrap_or(false);
    let requested_raw = query.files.clone().unwrap_or_default();

    // Seçim yapılmamışsa spawn_blocking başlatmadan hızlıca hata döndür
    if !is_all && requested_raw.split(',').all(|s| s.trim().is_empty()) {
        return Err(AppError::BadRequest("İndirilecek dosya seçilmedi.".to_string()));
    }

    let data_dir = state.config.data_dir.clone();
    let year = query.year;

    let (zip_bytes, selected_len) = tokio::task::spawn_blocking(move || -> Result<(Vec<u8>, usize), AppError> {
        let raw_dir = get_raw_dir(&data_dir, year);
        let available_files = list_raw_files_from_dir(&raw_dir)?;

        let selected: Vec<FileItem> = if is_all {
            available_files
        } else {
            let requested: Vec<&str> = requested_raw
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();

            if requested.is_empty() {
                return Err(AppError::BadRequest("İndirilecek dosya seçilmedi.".to_string()));
            }

            // Hem id (stem) hem de name (tam dosya adı) üzerinden eşleşmeyi destekle
            let mut map: HashMap<&str, &FileItem> = HashMap::with_capacity(available_files.len() * 2);
            for f in &available_files {
                map.insert(f.id.as_str(), f);
                map.insert(f.name.as_str(), f);
            }

            let mut seen = HashSet::new();
            let mut sel = Vec::new();
            for r in requested {
                if let Some(item) = map.get(r) {
                    if seen.insert(&item.name) {
                        sel.push((*item).clone());
                    }
                } else {
                    return Err(AppError::BadRequest(format!("Geçersiz dosya seçimi: {}", r)));
                }
            }
            sel
        };

        if selected.is_empty() {
            return Err(AppError::NotFound(format!(
                "{} yılı için indirilebilir ham dosya bulunamadı.",
                year
            )));
        }

        if selected.len() > MAX_DOWNLOAD_FILES {
            return Err(AppError::BadRequest(format!(
                "Tek seferde en fazla {} dosya indirilebilir.",
                MAX_DOWNLOAD_FILES
            )));
        }

        // ZIP arşivini bellekte akış kopyalama ile oluştur
        let mut zip_buffer = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut zip_buffer);
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            for file_item in &selected {
                if !is_safe_filename(&file_item.name) {
                    continue;
                }

                let file_path = raw_dir.join(&file_item.name);
                if let Ok(mut f) = File::open(&file_path) {
                    if zip.start_file(&file_item.name, options).is_ok() {
                        let _ = std::io::copy(&mut f, &mut zip);
                    }
                }
            }

            zip.finish()
                .map_err(|e| AppError::Internal(format!("ZIP arşivi oluşturulamadı: {}", e)))?;
        }

        let count = selected.len();
        Ok((zip_buffer.into_inner(), count))
    })
    .await
    .map_err(|e| AppError::Internal(format!("Dosya indirme görevi başarısız: {}", e)))??;

    let zip_name = format!("tahsilat-tahakkuk-{}-ham-veri.zip", query.year);

    info!(
        "Ham veri indirildi: yıl={} dosya_sayısı={}",
        query.year,
        selected_len
    );

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, "application/zip".parse().unwrap());
    headers.insert(
        CONTENT_DISPOSITION,
        format!("attachment; filename=\"{}\"", zip_name)
            .parse()
            .unwrap(),
    );

    Ok((headers, zip_bytes).into_response())
}

#[cfg(test)]
mod tests {
    use super::get_raw_dir;

    #[test]
    fn resolves_known_and_year_token_raw_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let excel_root = tmp.path().join("Tahsilat Tahakkuk Excel Dosyaları");

        let dir_2025 = excel_root
            .join("İllere Göre Tahsilat Tahakkuk 2025")
            .join("raw_xls");
        let dir_2026 = excel_root
            .join("2026 Yılı İllere Göre Tahsilat Tahakkuk")
            .join("raw_xls");
        let dir_2027_generic = excel_root.join("2027 Ham Veriler").join("raw_xls");
        let dir_20270 = excel_root.join("20270 Ham Veriler").join("raw_xls");

        std::fs::create_dir_all(&dir_2025).unwrap();
        std::fs::create_dir_all(&dir_2026).unwrap();
        std::fs::create_dir_all(&dir_2027_generic).unwrap();
        std::fs::create_dir_all(&dir_20270).unwrap();

        assert_eq!(get_raw_dir(tmp.path(), 2025), dir_2025);
        assert_eq!(get_raw_dir(tmp.path(), 2026), dir_2026);
        assert_eq!(get_raw_dir(tmp.path(), 2027), dir_2027_generic);

        std::fs::remove_dir_all(excel_root.join("2027 Ham Veriler")).unwrap();
        assert_eq!(get_raw_dir(tmp.path(), 2027), tmp.path().join("raw_xls"));
    }
}
