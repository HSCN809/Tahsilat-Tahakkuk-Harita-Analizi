use std::collections::HashMap;
use std::sync::OnceLock;

use axum::extract::State;
use axum::response::Html;
use rusqlite::Connection;
use serde::Serialize;

use crate::db;
use crate::handlers::data::default_category;
use crate::handlers::province::{find, long_date, percent, slug, tr, PROVINCES, SOURCE};
use crate::models::BootstrapResponse;
use crate::security::AppError;
use crate::state::AppState;

const TURKIYE_SVG: &str = include_str!("turkiye.svg");

// Devlet İstatistik Yıllığı renk rampası: Hazine kırmızısı -> sıcak okr -> Ege yeşili
const COLOR_LOW: (f64, f64, f64) = (158.0, 42.0, 43.0);
const COLOR_MID: (f64, f64, f64) = (201.0, 162.0, 94.0);
const COLOR_HIGH: (f64, f64, f64) = (27.0, 107.0, 99.0);
const COLOR_NEG_LIGHT: (f64, f64, f64) = (143.0, 164.0, 190.0);
const COLOR_NEG_DEEP: (f64, f64, f64) = (43.0, 76.0, 126.0);
const COLOR_ZERO: &str = "#B5AEA0";
const FILL_NO_DATA: &str = "url(#map-nodata-pattern)";
const ZERO_EPS: f64 = 1e-6;

fn map_paths() -> &'static [(&'static str, &'static str)] {
    static PATHS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    PATHS.get_or_init(|| {
        let mut out = Vec::with_capacity(81);
        let mut rest = TURKIYE_SVG;
        while let Some(pos) = rest.find("<path id=\"") {
            let after_id = &rest[pos + "<path id=\"".len()..];
            let Some(id_end) = after_id.find('"') else {
                break;
            };
            let id = &after_id[..id_end];
            let after_attr = &after_id[id_end..];
            let Some(d_pos) = after_attr.find(" d=\"") else {
                rest = after_attr;
                continue;
            };
            let after_d = &after_attr[d_pos + " d=\"".len()..];
            let Some(d_end) = after_d.find('"') else {
                break;
            };
            let d = &after_d[..d_end];
            out.push((id, d));
            rest = &after_d[d_end..];
        }
        out
    })
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn tr_upper(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            'i' => out.push('İ'),
            'ı' => out.push('I'),
            other => {
                for up in other.to_uppercase() {
                    out.push(up);
                }
            }
        }
    }
    out
}

fn tr_sort_key(s: &str) -> Vec<usize> {
    const ALPHABET: &str = "abcçdefgğhıijklmnoöprsştuüvyz";
    s.replace('İ', "i")
        .replace('I', "ı")
        .to_lowercase()
        .chars()
        .map(|c| ALPHABET.chars().position(|a| a == c).unwrap_or(99))
        .collect()
}

fn ratio_tone_class(ratio: Option<f64>) -> &'static str {
    match ratio {
        Some(r) if r >= 75.0 => "tone-high",
        Some(r) if r >= 50.0 => "tone-mid",
        Some(_) => "tone-low",
        None => "tone-neutral",
    }
}

fn interpolate_rgb(c1: (f64, f64, f64), c2: (f64, f64, f64), factor: f64) -> String {
    let f = factor.clamp(0.0, 1.0);
    let r = (c1.0 + f * (c2.0 - c1.0)).round() as u8;
    let g = (c1.1 + f * (c2.1 - c1.1)).round() as u8;
    let b = (c1.2 + f * (c2.2 - c1.2)).round() as u8;
    format!("rgb({r}, {g}, {b})")
}

fn choropleth_color(collection: f64, min_neg_collection: f64, max_collection: f64) -> String {
    if collection < -ZERO_EPS {
        let max_neg_abs = min_neg_collection.abs();
        let factor = if max_neg_abs > 0.0 {
            collection.abs().ln_1p() / max_neg_abs.ln_1p()
        } else {
            1.0
        };
        return interpolate_rgb(COLOR_NEG_LIGHT, COLOR_NEG_DEEP, factor);
    }
    if collection <= ZERO_EPS || max_collection <= ZERO_EPS {
        return COLOR_ZERO.to_string();
    }
    let factor = collection.ln_1p() / max_collection.ln_1p();
    if factor < 0.5 {
        interpolate_rgb(COLOR_LOW, COLOR_MID, factor * 2.0)
    } else {
        interpolate_rgb(COLOR_MID, COLOR_HIGH, (factor - 0.5) * 2.0)
    }
}

fn json_for_script<T: Serialize>(value: &T) -> Result<String, AppError> {
    let json = serde_json::to_string(value)
        .map_err(|e| AppError::Internal(format!("JSON serileştirme hatası: {}", e)))?;
    Ok(json.replace('<', "\\u003c"))
}

/// frontend/src/utils/format.ts formatCurrency ile aynı ölçek ve Türkçe biçim.
/// Kaynak tutarlar bin TL cinsindendir.
fn format_currency(raw_bin_tl: f64) -> String {
    let val = raw_bin_tl * 1000.0;
    let abs = val.abs();
    if abs >= 1_000_000_000_000.0 {
        format!("{} Trilyon ₺", tr(val / 1_000_000_000_000.0, 2))
    } else if abs >= 1_000_000_000.0 {
        format!("{} Milyar ₺", tr(val / 1_000_000_000.0, 2))
    } else if abs >= 1_000_000.0 {
        format!("{} Milyon ₺", tr(val / 1_000_000.0, 2))
    } else if abs >= 1_000.0 {
        format!("{} Bin ₺", tr(val / 1_000.0, 2))
    } else {
        format!("{} ₺", tr(val, 2))
    }
}

fn period_phrases(year: i64, month: &str) -> (String, String) {
    match month {
        "Ocak" => (format!("{year} yılının Ocak ayında"), format!("Ocak {year}")),
        "Aralık" => (format!("{year} yılında"), format!("Ocak–Aralık {year}")),
        other => (
            format!("{year} yılının Ocak–{other} döneminde"),
            format!("Ocak–{other} {year}"),
        ),
    }
}

struct HomeProvinceRow {
    slug: String,
    name: String,
    region: &'static str,
    known_province: bool,
    accrual: f64,
    collection: f64,
    ratio: Option<f64>,
    share: f64,
}

pub(crate) fn render_home_fragment(conn: &Connection) -> Result<String, AppError> {
    let no_data = || AppError::ServiceUnavailable("Henüz veri yüklenmedi.".to_string());
    let years = db::get_years(conn)?;
    let Some(&latest_year) = years.last() else {
        return Err(no_data());
    };

    let config = db::get_config(conn, latest_year)?;
    let (Some(category_id), Some(month)) = (
        default_category(&config.categories),
        config.months.last().cloned(),
    ) else {
        return Err(no_data());
    };

    let category_name = config
        .categories
        .iter()
        .find(|c| c.id == category_id)
        .map(|c| c.name.as_str())
        .unwrap_or_else(|| category_id.trim());

    let data = db::get_data(conn, latest_year, &category_id, Some(&month))?;
    if data.data.is_empty() {
        return Err(no_data());
    }

    let total_accrual = data.summary.total_accrual;
    let total_collection = data.summary.total_collection;
    let overall_ratio = data.summary.overall_ratio;

    let mut rows: Vec<HomeProvinceRow> = data
        .data
        .iter()
        .map(|r| {
            let s = slug(&r.province);
            let matched = find(&s);
            let (region, name, known_province) = match matched {
                Some((reg, canonical)) => (reg, canonical.to_string(), true),
                None => ("—", r.province.clone(), false),
            };
            let accrual = r.accrual.unwrap_or(0.0);
            let collection = r.collection.unwrap_or(0.0);
            let ratio = r.ratio;
            let share = percent(collection, total_collection);
            HomeProvinceRow {
                slug: s,
                name,
                region,
                known_province,
                accrual,
                collection,
                ratio,
                share,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.collection.total_cmp(&a.collection));

    let min_neg_collection = rows
        .iter()
        .map(|r| r.collection)
        .fold(0.0f64, f64::min);
    let max_pos_collection = rows
        .iter()
        .map(|r| r.collection)
        .fold(0.0f64, f64::max);
    let has_neg_col = min_neg_collection < -ZERO_EPS;
    let has_pos_col = max_pos_collection > ZERO_EPS;
    let max_collection = if has_pos_col { max_pos_collection } else { 0.0 };

    let row_by_slug: HashMap<&str, &HomeProvinceRow> =
        rows.iter().map(|r| (r.slug.as_str(), r)).collect();

    let (sentence_prefix, short_period) = period_phrases(latest_year, &month);
    let updated_text = config
        .updated_on
        .as_deref()
        .and_then(long_date)
        .map(|d| format!(" · Güncelleme: {d}"))
        .unwrap_or_default();
    let freshness = format!("Son veri: {} {latest_year}{updated_text}", escape_html(&month));

    let count = rows.len();
    let total_col_text = format_currency(total_collection);
    let total_acc_text = format_currency(total_accrual);
    let overall_ratio_text = format!("%{}", tr(overall_ratio, 2));
    let overall_tone = ratio_tone_class(Some(overall_ratio));

    let mut summary_sentence = format!(
        "{sentence_prefix} {count} ilde toplam {total_col_text} vergi tahsil edildi."
    );
    if let Some(top1) = rows.first() {
        let top1_name = escape_html(&top1.name);
        let top1_col = format_currency(top1.collection);
        let top1_share = tr(top1.share, 1);
        let others: Vec<String> = rows
            .iter()
            .skip(1)
            .take(4)
            .map(|r| format!("{} (%{})", escape_html(&r.name), tr(r.share, 1)))
            .collect();
        if others.is_empty() {
            summary_sentence.push_str(&format!(
                " {top1_name} {top1_col} tahsilatla Türkiye toplamının %{top1_share} payını oluşturdu."
            ));
        } else {
            let others_text = if others.len() == 1 {
                others[0].clone()
            } else {
                let last = others.last().unwrap().clone();
                let init = others[..others.len() - 1].join(", ");
                format!("{init} ve {last}")
            };
            summary_sentence.push_str(&format!(
                " {top1_name} {top1_col} tahsilatla Türkiye toplamının %{top1_share} payını oluşturdu; onu {others_text} izledi."
            ));
        }
    }
    if let Some(best) = rows
        .iter()
        .filter(|r| r.accrual > 0.0 && r.ratio.is_some())
        .max_by(|a, b| a.ratio.unwrap_or(f64::NEG_INFINITY).total_cmp(&b.ratio.unwrap_or(f64::NEG_INFINITY)))
    {
        summary_sentence.push_str(&format!(
            " Tahsilat/tahakkuk oranı en yüksek il %{} ile {} oldu.",
            tr(best.ratio.unwrap_or(0.0), 2),
            escape_html(&best.name)
        ));
    }

    let neg_col: Vec<&HomeProvinceRow> = rows.iter().filter(|r| r.collection < -1e-6).collect();
    let neg_acc: Vec<&HomeProvinceRow> = rows.iter().filter(|r| r.accrual < -1e-6).collect();
    let format_neg_count = |list: &[&HomeProvinceRow]| -> String {
        if list.len() <= 3 {
            let names = list
                .iter()
                .map(|r| escape_html(&r.name))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} ilde ({names})", list.len())
        } else {
            format!("{} ilde", list.len())
        }
    };
    let summary_note_html = if !neg_col.is_empty() && !neg_acc.is_empty() {
        format!(
            "Eksi değer notu: Bu kalemde {} ilde tahsilat, {} ilde tahakkuk eksi (negatif) değerdedir. Vergi iadesi, mahsup veya önceki dönem tahakkuk düzeltmeleri (terkin) dönem içi yeni tutarı aştığında net değerler eksiye düşer.",
            neg_col.len(),
            neg_acc.len()
        )
    } else if !neg_col.is_empty() {
        format!(
            "Eksi değer notu: Bu kalemde {} tahsilat eksi (negatif) değerdedir. Vergi iadesi, mahsup veya red-iade işlemleri dönem içi yeni tahsilatı aştığında net tahsilat eksiye düşer.",
            format_neg_count(&neg_col)
        )
    } else if !neg_acc.is_empty() {
        format!(
            "Eksi değer notu: Bu kalemde {} tahakkuk eksi (negatif) değerdedir. Önceki dönem tahakkuklarının düzeltme veya terkin yoluyla iptal edilmesi dönem içi yeni tahakkuku aştığında net tahakkuk eksiye düşer.",
            format_neg_count(&neg_acc)
        )
    } else {
        String::new()
    };
    let note_hidden_attr = if summary_note_html.is_empty() { " hidden" } else { "" };

    let safe_category = escape_html(category_name);
    let safe_period = escape_html(&short_period);
    let safe_month = escape_html(&month);
    let ledger_period = if month != "Ocak" {
        format!("Ocak–{safe_month} (kümülatif)")
    } else {
        safe_month.clone()
    };

    // Filtre seçenekleri
    let year_options: String = years
        .iter()
        .map(|y| {
            format!(
                r#"<option value="{y}"{}>{y}</option>"#,
                if *y == latest_year { " selected" } else { "" }
            )
        })
        .collect();
    let dl_year_options: String = years
        .iter()
        .map(|y| {
            format!(
                r#"<option value="{y}"{}>{y} Yılı</option>"#,
                if *y == latest_year { " selected" } else { "" }
            )
        })
        .collect();
    let month_options: String = config
        .months
        .iter()
        .map(|m| {
            let sm = escape_html(m);
            format!(
                r#"<option value="{sm}"{}>{sm}</option>"#,
                if m == &month { " selected" } else { "" }
            )
        })
        .collect();
    let region_options: String = PROVINCES
        .iter()
        .map(|(reg, _)| {
            let sr = escape_html(reg);
            format!(r#"<option value="{sr}">{sr} Bölgesi</option>"#)
        })
        .collect();
    let category_options: String = config
        .categories
        .iter()
        .map(|c| {
            let active = c.id == category_id;
            let sid = escape_html(&c.id);
            let sname = escape_html(&c.name);
            let check = if active {
                r#"<svg class="cat-check" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>"#
            } else {
                ""
            };
            format!(
                r#"<button type="button" role="option" data-category-id="{sid}" aria-selected="{active}" class="cat-option{cls}"><span class="truncate">{sname}</span>{check}</button>"#,
                cls = if active { " is-active" } else { "" }
            )
        })
        .collect();

    // Harita SVG yolları (81 il önceden boyalı)
    let mut map_has_zero = false;
    let mut map_has_nodata = false;
    let mut map_paths_html = String::with_capacity(64 * 1024);
    for &(id, d) in map_paths() {
        let display_name = find(id).map_or(id, |(_, n)| n);
        let safe_name = escape_html(display_name);
        let (fill, metric_aria) = match row_by_slug.get(id) {
            Some(row) => {
                if row.collection.abs() <= ZERO_EPS {
                    map_has_zero = true;
                }
                (
                    choropleth_color(row.collection, min_neg_collection, max_collection),
                    format_currency(row.collection),
                )
            }
            None => {
                map_has_nodata = true;
                (FILL_NO_DATA.to_string(), "veri yok".to_string())
            }
        };
        map_paths_html.push_str(&format!(
            r##"<path data-slug="{id}" data-name="{safe_name}" d="{d}" tabindex="0" role="button" aria-pressed="false" aria-label="{safe_name}: {metric_aria}" aria-describedby="map-interaction-hint" fill="{fill}" fill-opacity="1" stroke="#FFFFFF" stroke-width="0.85" class="map-province-path"/>"##
        ));
    }

    // Mobil küçük il hızlı seçici
    let mut sorted_opts: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r.slug.as_str(), r.name.as_str()))
        .collect();
    sorted_opts.sort_by_key(|(_, name)| tr_sort_key(name));
    let mobile_province_options: String = sorted_opts
        .iter()
        .map(|(s, n)| format!(r#"<option value="{}">{}</option>"#, escape_html(s), escape_html(n)))
        .collect();

    // 81 il kütüğü satırları
    let mut ledger_rows_html = String::with_capacity(rows.len() * 480);
    for (idx, r) in rows.iter().enumerate() {
        let safe_slug = escape_html(&r.slug);
        let safe_name = escape_html(&r.name);
        let upper_name = escape_html(&tr_upper(&r.name));
        let acc_text = format_currency(r.accrual);
        let col_text = format_currency(r.collection);
        let share_text = if total_collection > 0.0 {
            format!("%{}", tr(r.share, 2))
        } else {
            "—".to_string()
        };
        let (ratio_text, ratio_tone) = match r.ratio {
            Some(v) => (format!("%{}", tr(v, 2)), ratio_tone_class(Some(v))),
            None => ("—".to_string(), ratio_tone_class(None)),
        };
        let name_cell = if r.known_province {
            format!(r#"<a href="/il/{safe_slug}" class="ledger-link">{upper_name}</a>"#)
        } else {
            format!(r#"<span>{upper_name}</span>"#)
        };
        ledger_rows_html.push_str(&format!(
            r#"<tr data-slug="{safe_slug}" class="ledger-row"><td class="col-rank">{rank}</td><td class="col-province"><div class="prov-cell"><button type="button" data-pin-slug="{safe_slug}" aria-pressed="false" aria-label="{safe_name} ilini haritada seç" class="pin-btn"><svg class="pin-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg></button>{name_cell}</div><span class="mobile-sub">Tahakkuk: <span class="nowrap">{acc_text}</span></span></td><td class="col-region">{region}</td><td class="col-accrual">{acc_text}</td><td class="col-collection">{col_text}<span class="mobile-pay">Pay: {share_text}</span></td><td class="col-share">{share_text}</td><td class="col-ratio {ratio_tone}">{ratio_text}</td></tr>"#,
            rank = idx + 1,
            region = escape_html(r.region),
        ));
    }

    // 7 bölge / 81 il bağlantısı
    let mut region_nav_html = String::new();
    for (region, names) in PROVINCES {
        let safe_region = escape_html(region);
        let links: String = names
            .iter()
            .map(|n| format!(r#"<li><a href="/il/{}" class="prov-nav-link">{}</a></li>"#, slug(n), escape_html(n)))
            .collect();
        region_nav_html.push_str(&format!(
            r#"<div><h3 class="prov-nav-region">{safe_region}</h3><ul class="prov-nav-list">{links}</ul></div>"#
        ));
    }

    let bootstrap = BootstrapResponse {
        years: years.clone(),
        config: Some(config.clone()),
        data: Some(data),
    };
    let bootstrap_json = json_for_script(&bootstrap)?;
    let is_diverging_map = has_neg_col && has_pos_col;
    let legend_scale_cls = if is_diverging_map { "legend-scale has-zero-tick" } else { "legend-scale" };
    let legend_bar_cls = if is_diverging_map {
        "legend-bar forced-colors-data is-diverging"
    } else if has_neg_col {
        "legend-bar forced-colors-data is-negative-only"
    } else if !has_pos_col {
        "legend-bar forced-colors-data is-zero-only"
    } else {
        "legend-bar forced-colors-data"
    };
    let legend_min_cls = if has_neg_col { "legend-bound tabular-nums is-negative" } else { "legend-bound tabular-nums" };
    let legend_min_text = if has_neg_col { format_currency(min_neg_collection) } else { "0 ₺".to_string() };
    let max_collection_text = if has_pos_col { format_currency(max_collection) } else { "0 ₺".to_string() };
    let legend_zero_hidden = if is_diverging_map { "" } else { " hidden" };
    let swatch_neg_hidden = if has_neg_col { "" } else { " hidden" };
    let swatch_zero_hidden = if map_has_zero { "" } else { " hidden" };
    let swatch_nodata_hidden = if map_has_nodata { "" } else { " hidden" };
    let swatches_hidden = if has_neg_col || map_has_zero || map_has_nodata { "" } else { " hidden" };
    let cat_count = config.categories.len();

    Ok(format!(
        r##"<!doctype html>
<html lang="tr">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>İllere Göre Vergi Tahsilatı ve Tahakkuk Haritası (2004–2026) | Türkiye Vergi Atlası</title>

    <!-- Temel SEO Meta Etiketleri -->
    <meta name="description" content="Hangi il ne kadar vergi ödüyor? 81 ilin vergi tahsilatı, tahakkuku ve tahsilat oranı interaktif haritada. Muhasebat verisi, 2004–2026, Excel indirme." />
    <meta name="keywords" content="türkiye vergi atlası, vergi atlası, tahsilat tahakkuk, vergi gelirleri analizi, il bazında vergi, türkiye vergi haritası, maliye bakanlığı istatistikleri, 81 il vergi tahsilatı, bütçe gelirleri, vergi performans analizi, interaktif türkiye haritası, hazine maliye verileri" />
    <meta name="author" content="Türkiye Vergi Atlası" />
    <meta name="publisher" content="Türkiye Vergi Atlası" />
    <meta name="robots" content="index, follow, max-snippet:-1, max-image-preview:large, max-video-preview:-1" />
    <meta name="googlebot" content="index, follow, max-snippet:-1, max-image-preview:large, max-video-preview:-1" />
    <meta name="bingbot" content="index, follow, max-snippet:-1, max-image-preview:large, max-video-preview:-1" />
    <link rel="canonical" href="https://turkiye-vergi-atlasi.up.railway.app/" />

    <!-- Tarayıcı & Cihaz Ayarları -->
    <meta name="theme-color" content="#F7F5F0" />
    <meta name="color-scheme" content="light" />
    <meta name="format-detection" content="telephone=no" />
    <meta name="application-name" content="Vergi Atlası" />
    <meta name="apple-mobile-web-app-title" content="Vergi Atlası" />
    <meta name="apple-mobile-web-app-capable" content="yes" />
    <meta name="apple-mobile-web-app-status-bar-style" content="default" />

    <!-- İkonlar & PWA Manifest -->
    <link rel="icon" type="image/svg+xml" href="/favicon.svg?v=2" />
    <link rel="icon" type="image/png" sizes="192x192" href="/icon-192.png?v=2" />
    <link rel="apple-touch-icon" sizes="180x180" href="/icon-192.png?v=2" />
    <link rel="manifest" href="/site.webmanifest?v=2" />

    <!-- Open Graph / Facebook / LinkedIn / WhatsApp -->
    <meta property="og:type" content="website" />
    <meta property="og:url" content="https://turkiye-vergi-atlasi.up.railway.app/" />
    <meta property="og:title" content="İllere Göre Vergi Tahsilatı ve Tahakkuk Haritası (2004–2026) | Türkiye Vergi Atlası" />
    <meta property="og:description" content="Hangi il ne kadar vergi ödüyor? 81 ilin vergi tahsilatı ve tahakkuk oranları interaktif haritada (2004–2026)." />
    <meta property="og:image" content="https://turkiye-vergi-atlasi.up.railway.app/og-image.jpg" />
    <meta property="og:image:secure_url" content="https://turkiye-vergi-atlasi.up.railway.app/og-image.jpg" />
    <meta property="og:image:type" content="image/jpeg" />
    <meta property="og:image:width" content="1200" />
    <meta property="og:image:height" content="630" />
    <meta property="og:image:alt" content="Türkiye Vergi Atlası - 81 İl Vergi Gelirleri Tahsilat ve Tahakkuk Analizi" />
    <meta property="og:locale" content="tr_TR" />
    <meta property="og:site_name" content="Türkiye Vergi Atlası" />

    <!-- Twitter Kartı -->
    <meta name="twitter:card" content="summary_large_image" />
    <meta name="twitter:title" content="İllere Göre Vergi Tahsilatı ve Tahakkuk Haritası (2004–2026) | Türkiye Vergi Atlası" />
    <meta name="twitter:description" content="Hangi il ne kadar vergi ödüyor? 81 ilin vergi tahsilatı ve tahakkuk oranları interaktif haritada (2004–2026)." />
    <meta name="twitter:image" content="https://turkiye-vergi-atlasi.up.railway.app/og-image.jpg" />
    <meta name="twitter:image:alt" content="Türkiye Vergi Atlası Önizleme" />

    <!-- Yapısal Veri (JSON-LD) - Schema.org Arama Motoru Zengin Sonuçları -->
    <script type="application/ld+json">
    {{
      "@context": "https://schema.org",
      "@graph": [
        {{
          "@type": "Organization",
          "@id": "https://turkiye-vergi-atlasi.up.railway.app/#organization",
          "name": "Türkiye Vergi Atlası",
          "url": "https://turkiye-vergi-atlasi.up.railway.app/",
          "logo": {{
            "@type": "ImageObject",
            "@id": "https://turkiye-vergi-atlasi.up.railway.app/#logo",
            "url": "https://turkiye-vergi-atlasi.up.railway.app/icon-512.png",
            "contentUrl": "https://turkiye-vergi-atlasi.up.railway.app/icon-512.png",
            "width": 512,
            "height": 512
          }}
        }},
        {{
          "@type": "WebSite",
          "@id": "https://turkiye-vergi-atlasi.up.railway.app/#website",
          "url": "https://turkiye-vergi-atlasi.up.railway.app/",
          "name": "Türkiye Vergi Atlası",
          "alternateName": ["Vergi Atlası", "Turkiye Vergi Atlasi"],
          "description": "Türkiye il bazında vergi gelirleri tahsilat ve tahakkuk oranlarının interaktif harita ve grafik analiz platformu.",
          "inLanguage": "tr-TR",
          "publisher": {{ "@id": "https://turkiye-vergi-atlasi.up.railway.app/#organization" }}
        }},
        {{
          "@type": "WebPage",
          "@id": "https://turkiye-vergi-atlasi.up.railway.app/#webpage",
          "url": "https://turkiye-vergi-atlasi.up.railway.app/",
          "name": "İllere Göre Vergi Tahsilatı ve Tahakkuk Haritası (2004–2026) | Türkiye Vergi Atlası",
          "inLanguage": "tr-TR",
          "isPartOf": {{ "@id": "https://turkiye-vergi-atlasi.up.railway.app/#website" }},
          "mainEntity": {{ "@id": "https://turkiye-vergi-atlasi.up.railway.app/#webapp" }},
          "about": {{ "@id": "https://turkiye-vergi-atlasi.up.railway.app/#dataset" }}
        }},
        {{
          "@type": "WebApplication",
          "@id": "https://turkiye-vergi-atlasi.up.railway.app/#webapp",
          "name": "Türkiye Vergi Atlası",
          "url": "https://turkiye-vergi-atlasi.up.railway.app/",
          "description": "Türkiye genelinde 81 ilin vergi tahsilat ve tahakkuk verilerini harita, grafik ve liderlik tablolarıyla inceleyin.",
          "applicationCategory": "ReferenceApplication",
          "operatingSystem": "All",
          "browserRequirements": "Requires JavaScript. Requires HTML5.",
          "inLanguage": "tr-TR",
          "isAccessibleForFree": true,
          "provider": {{ "@id": "https://turkiye-vergi-atlasi.up.railway.app/#organization" }},
          "featureList": [
            "81 İl İnteraktif Harita Analizi",
            "Tahsilat ve Tahakkuk Oran Karşılaştırmaları",
            "Mali Yıl ve Ay Bazlı Filtreleme",
            "Bölgesel ve Kategori Bazlı Vergi İncelemeleri",
            "Ham Excel (.xls) Kaynak Dosyalarını ZIP Olarak İndirme"
          ]
        }},
        {{
          "@type": "Dataset",
          "@id": "https://turkiye-vergi-atlasi.up.railway.app/#dataset",
          "name": "Türkiye İl Bazında Vergi Gelirleri Tahsilat ve Tahakkuk İstatistikleri",
          "description": "Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü'nün yayımladığı genel bütçe gelirlerinin iller itibarıyla tahakkuk ve tahsilat verilerine dayalı, 81 il için ay bazında kümülatif (yılbaşından itibaren) vergi tahsilat ve tahakkuk rakamları ile tahsilat/tahakkuk oranları. 2004 yılından 2026 yılına kadar olan dönemi kapsar.",
          "url": "https://turkiye-vergi-atlasi.up.railway.app/",
          "inLanguage": "tr-TR",
          "keywords": ["vergi tahsilatı", "vergi tahakkuku", "il bazında vergi geliri", "genel bütçe gelirleri", "Türkiye"],
          "isBasedOn": "https://muhasebat.hmb.gov.tr/genel-butce-gelirlerinin-iller-itibariyle-tahakkuk-ve-tahsilati-2004-2026",
          "isAccessibleForFree": true,
          "temporalCoverage": "2004/2026",
          "spatialCoverage": {{ "@type": "Place", "name": "Türkiye" }},
          "creator": {{
            "@type": "Organization",
            "name": "T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü",
            "url": "https://muhasebat.hmb.gov.tr/"
          }},
          "publisher": {{ "@id": "https://turkiye-vergi-atlasi.up.railway.app/#organization" }},
          "variableMeasured": [
            "Tahakkuk Tutarı",
            "Tahsilat Tutarı",
            "Tahsilat / Tahakkuk Oranı (%)"
          ]
        }}
      ]
    }}
    </script>
    <link rel="stylesheet" href="/home.css" />
    <script type="module" src="/home.js"></script>
  </head>
  <body>
    <a href="#main-content" class="skip-link">Ana içeriğe geç</a>

    <header class="site-header">
      <div class="site-header-inner">
        <div class="brand">
          <svg aria-hidden="true" viewBox="0 0 36 36" class="brand-logo" fill="none">
            <rect x="0.5" y="0.5" width="35" height="35" rx="3" fill="#FAF7F0" stroke="#1E242B" />
            <rect x="7" y="19" width="5" height="10" fill="#9E2A2B" />
            <rect x="15.5" y="13" width="5" height="16" fill="#C9A25E" />
            <rect x="24" y="8" width="5" height="21" fill="#1B6B63" />
          </svg>
          <div class="brand-text">
            <h1>Türkiye Vergi Atlası</h1>
            <p class="brand-sub">İl Bazlı Tahsilat &amp; Tahakkuk · Hazine ve Maliye Bakanlığı Verileri</p>
            <p class="brand-sub" id="data-freshness">{freshness}</p>
          </div>
        </div>
        <div class="header-actions">
          <button type="button" id="open-download-btn" class="btn-primary">
            <svg class="icon-16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>
            <span>Resmi Verileri İndir (Excel)</span>
          </button>
        </div>
      </div>
    </header>

    <search aria-label="Veri Filtreleri" class="filter-bar">
      <div class="filter-mobile-bar">
        <span id="mobile-filter-summary" class="filter-mobile-summary">{latest_year} {safe_month} · {safe_category}</span>
        <button type="button" id="mobile-filter-toggle" aria-expanded="false" aria-controls="filter-controls-panel" class="filter-toggle-btn">
          <svg class="icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>
          <span id="mobile-filter-toggle-label">Filtreler</span>
          <svg class="icon-14 filter-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>
        </button>
      </div>

      <div id="filter-controls-panel" class="filter-panel">
        <div class="filter-field filter-year">
          <label for="year-select" class="filter-label">Yıl</label>
          <select id="year-select" name="year" class="archival-select filter-select tabular-nums">{year_options}</select>
        </div>

        <div class="filter-field filter-month">
          <label for="month-select" class="filter-label">Ay</label>
          <select id="month-select" name="month" class="archival-select filter-select">{month_options}</select>
        </div>

        <div class="filter-field filter-region">
          <label for="region-select" class="filter-label">Bölge</label>
          <select id="region-select" name="region" class="archival-select filter-select">
            <option value="Tüm Ülke" selected>Tüm Ülke (81 İl)</option>
            {region_options}
          </select>
        </div>

        <div class="filter-field filter-category">
          <label id="category-label" for="category-trigger" class="filter-label">Kalem</label>
          <div id="category-menu" class="category-menu">
            <button id="category-trigger" type="button" aria-haspopup="listbox" aria-expanded="false" aria-controls="category-listbox" aria-labelledby="category-label category-value" class="category-trigger">
              <span id="category-value" class="truncate">{safe_category}</span>
              <span class="cat-trigger-meta">
                <span id="category-count" class="cat-count tabular-nums">({cat_count})</span>
                <svg class="icon-16 cat-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>
              </span>
            </button>
            <div id="category-popover" class="category-popover" hidden>
              <div class="cat-search-wrap">
                <label for="category-search" class="sr-only">Vergi türü veya gelir kalemi ara</label>
                <svg class="cat-search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>
                <input id="category-search" name="categorySearch" type="search" autocorrect="off" autocapitalize="none" spellcheck="false" placeholder="Vergi türü veya gelir kalemi ara…" class="cat-search-input" />
              </div>
              <div id="category-listbox" role="listbox" aria-label="Gelir kalemleri" class="cat-listbox">{category_options}</div>
            </div>
          </div>
        </div>
      </div>
    </search>

    <main id="main-content" class="workspace">
      <div id="error-banner" role="alert" class="error-banner" hidden>
        <div class="error-banner-body">
          <svg class="icon-16 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>
          <span id="error-banner-text"></span>
        </div>
        <button type="button" id="error-banner-close" class="error-banner-close">Kapat</button>
      </div>

      <section id="stats-cards" class="stats-strip" aria-label="Türkiye Özeti">
        <button type="button" data-metric="accrual" aria-pressed="false" class="stat-btn">
          <span class="stat-main">
            <span class="stat-label">Toplam Tahakkuk</span>
            <span id="stat-accrual-val" class="stat-value tabular-nums">{total_acc_text}</span>
          </span>
          <span class="stat-sort-hint">
            <svg class="icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m3 16 4 4 4-4"/><path d="M7 20V4"/><path d="M11 4h10"/><path d="M11 8h7"/><path d="M11 12h4"/></svg>
            <span class="stat-sort-label">Sırala</span>
          </span>
        </button>

        <button type="button" data-metric="collection" aria-pressed="true" class="stat-btn is-active">
          <span class="stat-main">
            <span class="stat-label">Toplam Tahsilat</span>
            <span id="stat-collection-val" class="stat-value tabular-nums">{total_col_text}</span>
          </span>
          <span class="stat-sort-hint">
            <svg class="icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m3 16 4 4 4-4"/><path d="M7 20V4"/><path d="M11 4h10"/><path d="M11 8h7"/><path d="M11 12h4"/></svg>
            <span class="stat-sort-label">Sıralı</span>
          </span>
        </button>

        <button type="button" data-metric="ratio" aria-pressed="false" class="stat-btn">
          <span class="stat-main">
            <span class="stat-label">Tahsilat / Tahakkuk Oranı</span>
            <span id="stat-ratio-val" class="stat-value tabular-nums {overall_tone}">{overall_ratio_text}</span>
          </span>
          <span class="stat-sort-hint">
            <svg class="icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m3 16 4 4 4-4"/><path d="M7 20V4"/><path d="M11 4h10"/><path d="M11 8h7"/><path d="M11 12h4"/></svg>
            <span class="stat-sort-label">Sırala</span>
          </span>
        </button>
      </section>

      <section id="summary-card" aria-labelledby="home-summary-heading" class="summary-card">
        <h2 id="home-summary-heading" class="summary-heading">Hangi il ne kadar vergi ödüyor?</h2>
        <div class="summary-body">
          <p id="summary-desc" class="summary-desc">Devletin gelir, harcama, servet ve dış ticaretten topladığı tüm vergilerin toplamını gösterir.</p>
          <p id="summary-text" class="summary-text">{summary_sentence}</p>
          <p id="summary-note" class="summary-note"{note_hidden_attr}>{summary_note_html}</p>
          <p id="summary-meta" class="summary-meta">Kaynak: T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü · Kalem: {safe_category} · Dönem: {safe_period} (kümülatif){updated_text}</p>
        </div>
      </section>

      <div class="work-grid">
        <div class="map-col">
          <section id="map-card" class="map-card">
            <div class="map-header">
              <div class="map-title-group">
                <h2 id="map-heading" class="map-heading">81 İl Coğrafi Dağılımı</h2>
                <button type="button" id="map-selection-badge" class="selection-badge" hidden>
                  <span id="map-selection-sr" class="sr-only"></span>
                  <span id="map-selection-text"></span>
                  <svg class="icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>
                </button>
              </div>
              <div class="map-controls">
                <button type="button" id="map-compare-btn" aria-pressed="false" class="compare-btn">Karşılaştır</button>
                <div role="group" aria-label="Harita metrik seçimi" class="metric-tabs">
                  <button type="button" data-map-type="tahakkuk" aria-pressed="false" class="metric-tab">Tahakkuk</button>
                  <button type="button" data-map-type="tahsilat" aria-pressed="true" class="metric-tab is-active">Tahsilat</button>
                  <button type="button" data-map-type="ratio" aria-pressed="false" class="metric-tab">Oran (%)</button>
                </div>
              </div>
            </div>

            <p id="map-interaction-hint" class="sr-only">Bir ilin detaylarını sabitlemek için seçin.</p>

            <div id="map-canvas" class="map-canvas">
              <div id="map-province-tooltip" role="tooltip" class="map-tooltip" hidden></div>
              <svg id="map-svg" viewBox="2 11 797 338" class="map-svg forced-colors-data" preserveAspectRatio="xMidYMid meet" role="group" aria-label="Türkiye il bazında vergi haritası">
                <defs>
                  <pattern id="map-nodata-pattern" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                    <rect width="6" height="6" fill="#EFECE4" />
                    <line x1="0" y1="0" x2="0" y2="6" stroke="#DDD7C9" stroke-width="1" />
                  </pattern>
                </defs>
                <g id="map-paths">{map_paths_html}</g>
                <g id="map-overlays" pointer-events="none" aria-hidden="true"></g>
              </svg>
            </div>

            <div class="map-mobile-picker">
              <label for="map-mobile-province-select" id="map-mobile-picker-label" class="sr-only">Haritada il seç</label>
              <select id="map-mobile-province-select" class="archival-select map-mobile-select">
                <option value="" disabled selected>Küçük iller için listeden seç…</option>
                {mobile_province_options}
              </select>
            </div>

            <div class="map-legend">
              <div class="legend-top">
                <span id="map-legend-title" class="legend-title">Tahsilat Tutarı Ölçeği (log)</span>
                <div id="map-legend-scale" class="{legend_scale_cls}">
                  <span id="map-legend-min" class="{legend_min_cls}">{legend_min_text}</span>
                  <div class="legend-bar-wrap">
                    <div id="map-legend-bar" class="{legend_bar_cls}"></div>
                    <span id="map-legend-zero" class="legend-zero tabular-nums"{legend_zero_hidden}>0 ₺</span>
                  </div>
                  <span id="map-legend-max" class="legend-bound tabular-nums nowrap">{max_collection_text}</span>
                </div>
              </div>
              <div id="map-legend-swatches" class="legend-swatches"{swatches_hidden}>
                <span id="map-legend-swatch-neg" class="legend-swatch-item"{swatch_neg_hidden}><span class="legend-swatch legend-swatch-neg" aria-hidden="true"></span>Eksi (iade / mahsup)</span>
                <span id="map-legend-swatch-zero" class="legend-swatch-item"{swatch_zero_hidden}><span class="legend-swatch legend-swatch-zero" aria-hidden="true"></span>0 ₺</span>
                <span id="map-legend-swatch-nodata" class="legend-swatch-item"{swatch_nodata_hidden}><span class="legend-swatch legend-swatch-nodata" aria-hidden="true"></span>Veri yok</span>
              </div>
            </div>
          </section>
        </div>

        <div class="insp-col">
          <div class="insp-sticky">
            <section id="province-inspector" class="inspector-card">
              <div class="insp-head-empty">
                <div class="insp-title-row">
                  <svg class="icon-16 insp-pin-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0"/><circle cx="12" cy="10" r="3"/></svg>
                  <h2 class="insp-heading">İl İnceleme &amp; Kıyaslama</h2>
                </div>
                <button type="button" data-action="select-all" class="btn-outline-sm">Hepsini Seç</button>
              </div>
              <p class="insp-text">Tekil inceleme için haritadan veya aşağıdaki il kütüğünden bir il seçin.</p>
              <div class="compare-guidance">
                <p class="insp-text">
                  <span class="desktop-pointer-only">Çoklu il kıyaslaması için Karşılaştır modunu açın veya <kbd class="kbd-hint">Ctrl</kbd> + tıklama yapın.</span>
                  <span class="touch-only">Çoklu il kıyaslaması için Karşılaştır modunu açın.</span>
                </p>
                <button type="button" data-action="toggle-compare" aria-pressed="false" class="btn-outline-sm">Karşılaştır</button>
              </div>
            </section>
          </div>
        </div>
      </div>

      <section id="il-kutugu" class="ledger-card ledger-deferred">
        <div class="ledger-header">
          <div>
            <h2 class="ledger-heading">İl Bazlı Tam Dağılım Kütüğü</h2>
            <p id="ledger-subtitle" class="ledger-subtitle">{latest_year} · {ledger_period} · Tüm Ülke · {safe_category}</p>
          </div>
          <search class="ledger-search-wrap">
            <div class="ledger-search-box">
              <label for="ledger-province-search" class="sr-only">Kütükte il ara</label>
              <svg class="ledger-search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>
              <input id="ledger-province-search" name="provinceSearch" type="search" autocorrect="off" autocapitalize="none" spellcheck="false" placeholder="İl adına göre filtrele…" class="ledger-search-input" />
            </div>
            <span id="ledger-count" class="ledger-count tabular-nums">{count} il</span>
          </search>
        </div>

        <div id="ledger-live" role="status" aria-live="polite" class="sr-only"></div>

        <div tabindex="0" role="region" aria-labelledby="ledger-caption" class="ledger-scroll">
          <table class="ledger-table tabular-nums">
            <caption id="ledger-caption" class="sr-only">İl bazlı tahakkuk, tahsilat, Türkiye tahsilatındaki pay ve tahsilat oranı kütüğü</caption>
            <thead id="ledger-head">
              <tr>
                <th scope="col" class="th-rank">Sıra</th>
                <th scope="col" data-sort-th="province" class="th-sort">
                  <button type="button" data-sort="province" class="sort-btn">İl<span class="sort-icon" aria-hidden="true"></span></button>
                </th>
                <th scope="col" class="th-region">Bölge</th>
                <th scope="col" data-sort-th="accrual" class="th-sort th-accrual">
                  <button type="button" data-sort="accrual" class="sort-btn sort-btn-right">Tahakkuk<span class="sort-icon" aria-hidden="true"></span></button>
                </th>
                <th scope="col" data-sort-th="collection" aria-sort="descending" class="th-sort th-collection">
                  <button type="button" data-sort="collection" class="sort-btn sort-btn-right is-sorted">Tahsilat<span class="sort-icon" aria-hidden="true"><svg class="icon-14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg></span></button>
                </th>
                <th scope="col" class="th-share">Türkiye Payı</th>
                <th scope="col" data-sort-th="ratio" class="th-sort th-ratio">
                  <button type="button" data-sort="ratio" class="sort-btn sort-btn-right">Oran (%)<span class="sort-icon" aria-hidden="true"></span></button>
                </th>
              </tr>
            </thead>
            <tbody id="ledger-body">{ledger_rows_html}</tbody>
          </table>
        </div>
      </section>

      <nav aria-labelledby="province-pages-heading" class="panel-card">
        <h2 id="province-pages-heading" class="panel-card-heading">81 İlin Vergi Sayfası</h2>
        <div class="prov-nav-grid">{region_nav_html}</div>
      </nav>

      <section aria-labelledby="about-methodology-heading" class="panel-card">
        <div class="panel-card-head-row">
          <h2 id="about-methodology-heading" class="panel-card-title">Türkiye Vergi Atlası Hakkında ve Metodoloji</h2>
          <span class="panel-card-meta">2004–2026 · 81 İl</span>
        </div>
        <div class="method-grid">
          <div class="method-cell">
            <h3 class="method-h3">Veri Kaynağı ve Kapsam</h3>
            <p class="method-p">Türkiye Vergi Atlası, T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü tarafından yayımlanan genel bütçe gelirlerinin 81 il bazındaki yıllık ve aylık istatistiklerini interaktif harita ve karşılaştırmalı tablolarla sunar. Aylık rakamlar kümülatiftir: &quot;Kasım&quot; seçimi, yılbaşından kasım sonuna kadarki toplamı gösterir. Vergi Gelirleri ile Genel Bütçe Gelirleri farklıdır; Genel Bütçe Gelirleri vergi dışındaki gelirleri de içerdiğinden iki kalemde il sıralaması değişebilir.</p>
          </div>
          <div class="method-cell">
            <h3 class="method-h3">Tahakkuk, Tahsilat ve Oran</h3>
            <p class="method-p">Tahakkuk, ilgili dönemde kesinleşen vergi alacağını; tahsilat ise fiilen kasaya giren tutarı ifade eder. Tahsilat/tahakkuk oranı, tahsilatın tahakkuka bölünmesiyle yüzde (%) olarak hesaplanır ve il bazında vergi tahsilat performansını gösterir.</p>
          </div>
          <div class="method-cell">
            <h3 class="method-h3">Analiz ve Kullanım</h3>
            <p class="method-p">Harita üzerinden birden fazla ili sabitleyerek Türkiye ortalamasıyla kıyaslayabilir, vergi kategorilerine göre filtreleme yapabilir ve tam dağılım kütüğünde illeri sıralayabilirsiniz. Ham Excel (.xls) kaynak dosyaları uygulama üst menüsünden indirilebilir.</p>
          </div>
        </div>
        <div class="method-author">
          <h3 class="method-h3">Hazırlayan ve İletişim</h3>
          <p class="method-p">Bu siteyi Hüseyin Berat Özen hazırlamıştır. Resmî bir kurum sitesi değildir; fark olması hâlinde Muhasebat Genel Müdürlüğünün yayını esastır. Veri hatası, soru ve önerileriniz için: <a href="mailto:ohuseyinberat@gmail.com" class="inline-link">ohuseyinberat@gmail.com</a></p>
          <p class="method-p">Bu site çerez ve ziyaretçi izleme aracı kullanmaz.</p>
          <noscript><p class="method-p">İnteraktif harita, filtreler ve Excel indirme penceresi için JavaScript gerekir; güncel 81 il verileri yukarıdaki tabloda yer alır.</p></noscript>
        </div>
      </section>
    </main>

    <footer class="site-footer">
      <div class="site-footer-inner">
        <span>Kaynak: <a href="{SOURCE}" target="_blank" rel="noopener noreferrer" class="inline-link">T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü</a></span>
        <span>Türkiye Vergi Atlası © 2026</span>
      </div>
    </footer>

    <dialog id="download-dialog" class="dl-dialog" aria-labelledby="download-modal-title" closedby="any">
      <div class="dl-inner">
        <div class="dl-head">
          <div>
            <h2 id="download-modal-title" class="dl-title">Ham Veri İndir (.xls)</h2>
            <p class="dl-sub">Hazine ve Maliye Bakanlığı kaynaklı orijinal Excel çalışma kitapları (aylar sayfa olarak yer alır)</p>
          </div>
          <button type="button" id="download-close-btn" autofocus aria-label="Pencereyi Kapat" class="dl-close-btn">
            <svg class="icon-20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>
          </button>
        </div>

        <div class="dl-field">
          <label for="download-year-select" class="dl-label">Veri Yılı</label>
          <select id="download-year-select" name="downloadYear" class="archival-select dl-select">{dl_year_options}</select>
        </div>

        <search class="dl-search-row">
          <div class="dl-search-box">
            <label for="download-file-search" class="sr-only">Dosyaları il adına göre filtrele</label>
            <svg class="dl-search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>
            <input id="download-file-search" name="fileSearch" type="search" autocorrect="off" autocapitalize="none" spellcheck="false" placeholder="İl adına göre filtrele…" class="dl-search-input" />
          </div>
          <button type="button" id="download-toggle-all" disabled class="dl-toggle-all">Tümünü Seç</button>
        </search>

        <div id="download-error" role="alert" class="dl-error" hidden>
          <svg class="icon-16 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>
          <span id="download-error-text"></span>
        </div>

        <div id="download-list" class="dl-list"></div>

        <div class="dl-foot">
          <span id="download-summary" class="dl-summary tabular-nums">0 dosya seçildi · 0 B</span>
          <button type="button" id="download-submit-btn" disabled class="dl-submit-btn">
            <svg id="download-submit-icon" class="icon-16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>
            <span id="download-submit-label">Zip Olarak İndir</span>
          </button>
        </div>
      </div>
    </dialog>

    <script id="initial-data" type="application/json">{bootstrap_json}</script>
  </body>
</html>"##
    ))
}

pub async fn get_home_ssr(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    if let Some(cached) = state.cache.home_ssr.get(&()).await {
        return Ok(Html(cached));
    }

    let pool = state.db_pool.clone();
    let html = tokio::task::spawn_blocking(move || {
        let conn = pool
            .get()
            .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
        render_home_fragment(&conn)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))??;

    state.cache.home_ssr.insert((), html.clone()).await;
    Ok(Html(html))
}

#[cfg(test)]
mod tests {
    use super::{escape_html, format_currency, render_home_fragment, tr_upper};
    use crate::db::init_pool;
    use crate::handlers::province::PROVINCES;

    fn strip_html_text(html: &str) -> String {
        let mut out = String::with_capacity(html.len());
        let mut in_tag = false;
        let mut skip_tag: Option<&str> = None;
        let mut rest = html;
        while let Some(pos) = rest.find('<') {
            if skip_tag.is_none() {
                out.push_str(&rest[..pos]);
                out.push(' ');
            }
            let after = &rest[pos..];
            if after.starts_with("<style") {
                skip_tag = Some("</style>");
            } else if after.starts_with("<script") {
                skip_tag = Some("</script>");
            } else if let Some(close) = skip_tag {
                if after.starts_with(close) {
                    skip_tag = None;
                }
            }
            in_tag = true;
            if let Some(end) = after.find('>') {
                in_tag = false;
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        if !in_tag && skip_tag.is_none() {
            out.push_str(rest);
        }
        out
    }

    #[test]
    fn formats_currency_and_escapes_html() {
        assert_eq!(format_currency(6_737_000_000.0), "6,74 Trilyon ₺");
        assert_eq!(format_currency(30_000_000.0), "30,00 Milyar ₺");
        assert_eq!(format_currency(12_500.0), "12,50 Milyon ₺");
        assert_eq!(format_currency(50.0), "50,00 Bin ₺");
        assert_eq!(format_currency(0.5), "500,00 ₺");
        assert_eq!(tr_upper("İstanbul ve Iğdır"), "İSTANBUL VE IĞDIR");
        assert_eq!(escape_html(r#"<a href="x">'&</a>"#), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&lt;/a&gt;");
    }

    #[test]
    fn renders_81_provinces_with_over_1500_words() {
        let tmp = tempfile::tempdir().unwrap();
        let pool = init_pool(&tmp.path().join("home.db")).unwrap();
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO metadata_config (year, months_json, categories_json)
             VALUES (2026, '[\"Ocak\",\"Kasım\"]', '[{\"id\":\"  I-Vergi Gelirleri\",\"name\":\"Vergi Gelirleri\"}]')",
            [],
        )
        .unwrap();

        for (idx, (_region, names)) in PROVINCES
            .iter()
            .flat_map(|(r, ns)| ns.iter().map(move |n| (*r, *n)))
            .enumerate()
        {
            let raw_name = match names {
                "Afyonkarahisar" => "Afyon",
                "Kahramanmaraş" => "KMaraş",
                other => other,
            };
            let collection = ((82 - idx) as f64) * 10_000_000.0;
            let accrual = collection / 0.8;
            conn.execute(
                "INSERT INTO tax_records (year, month, category_id, category_clean, province, accrual, collection, ratio)
                 VALUES (2026, 'Kasım', '  I-Vergi Gelirleri', 'i-vergi gelirleri', ?1, ?2, ?3, 80.0)",
                rusqlite::params![raw_name, accrual, collection],
            )
            .unwrap();
        }

        let html = render_home_fragment(&conn).unwrap();
        assert!(html.starts_with("<!doctype html>"));
        assert_eq!(html.matches("<h1").count(), 1);
        assert!(html.contains("<h1>Türkiye Vergi Atlası</h1>"));
        assert!(html.contains("Hangi il ne kadar vergi ödüyor?"));
        assert!(html.contains(r#"<link rel="stylesheet" href="/home.css" />"#));
        assert!(html.contains(r#"<script type="module" src="/home.js"></script>"#));
        assert!(html.contains(r#"id="initial-data""#));
        assert!(html.contains(r#"id="map-svg""#));
        assert!(html.contains(r#"<a href="/il/afyonkarahisar" class="prov-nav-link">Afyonkarahisar</a>"#));
        assert!(html.contains(r#"<a href="/il/kahramanmaras" class="prov-nav-link">Kahramanmaraş</a>"#));
        assert!(html.contains(r#"<a href="/il/afyonkarahisar" class="ledger-link">AFYONKARAHİSAR</a>"#));
        assert!(html.contains(r#"<a href="/il/kahramanmaras" class="ledger-link">KAHRAMANMARAŞ</a>"#));
        let visible = strip_html_text(&html);
        assert!(!visible.contains("KMaraş"));
        assert!(html.contains(r#"<a href="/il/istanbul" class="prov-nav-link">İstanbul</a>"#));
        assert!(!visible.to_lowercase().contains("csv"));

        let words = visible.split_whitespace().count();
        assert!(words > 1500, "Ham HTML kelime sayısı 1500'ü geçmeli, bulunan: {words}");
    }
}
