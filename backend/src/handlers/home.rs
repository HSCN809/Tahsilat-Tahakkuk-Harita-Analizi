use axum::extract::State;
use axum::response::Html;
use rusqlite::Connection;

use crate::db;
use crate::handlers::data::default_category;
use crate::handlers::province::{find, long_date, percent, slug, tr, PROVINCES, SOURCE};
use crate::security::AppError;
use crate::state::AppState;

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
    ratio: f64,
    share: f64,
}

pub(crate) fn render_home_fragment(conn: &Connection) -> Result<String, AppError> {
    let no_data = || AppError::ServiceUnavailable("Henüz veri yüklenmedi.".to_string());
    let years = db::get_years(conn)?;
    let (Some(&first_year), Some(&latest_year)) = (years.first(), years.last()) else {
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
        .into_iter()
        .map(|r| {
            let s = slug(&r.province);
            let matched = find(&s);
            let (region, name, known_province) = match matched {
                Some((reg, canonical)) => (reg, canonical.to_string(), true),
                None => ("—", r.province, false),
            };
            let accrual = r.accrual.unwrap_or(0.0);
            let collection = r.collection.unwrap_or(0.0);
            let ratio = r.ratio.unwrap_or_else(|| percent(collection, accrual));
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
        .filter(|r| r.accrual > 0.0)
        .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
    {
        summary_sentence.push_str(&format!(
            " Tahsilat/tahakkuk oranı en yüksek il %{} ile {} oldu.",
            tr(best.ratio, 2),
            escape_html(&best.name)
        ));
    }

    let mut province_rows_html = String::with_capacity(rows.len() * 140);
    for (idx, r) in rows.iter().enumerate() {
        let safe_name = escape_html(&r.name);
        let name_cell = if r.known_province {
            format!(r#"<a href="/il/{}">{safe_name}</a>"#, escape_html(&r.slug))
        } else {
            safe_name
        };
        province_rows_html.push_str(&format!(
            r#"<tr><td>{}</td><td>{name_cell}</td><td>{}</td><td class="num">{}</td><td class="num">{}</td><td class="num">%{}</td><td class="num">%{}</td></tr>"#,
            idx + 1,
            escape_html(r.region),
            format_currency(r.accrual),
            format_currency(r.collection),
            tr(r.share, 2),
            tr(r.ratio, 2),
        ));
    }

    let mut region_rows_html = String::new();
    let mut region_nav_html = String::new();
    for (region, names) in PROVINCES {
        let mut r_count = 0usize;
        let mut r_acc = 0.0f64;
        let mut r_col = 0.0f64;
        for row in rows.iter().filter(|r| r.region == region) {
            r_count += 1;
            r_acc += row.accrual;
            r_col += row.collection;
        }
        let safe_region = escape_html(region);
        region_rows_html.push_str(&format!(
            r#"<tr><td>{safe_region}</td><td class="num">{r_count}</td><td class="num">{}</td><td class="num">{}</td><td class="num">%{}</td><td class="num">%{}</td></tr>"#,
            format_currency(r_acc),
            format_currency(r_col),
            tr(percent(r_col, total_collection), 2),
            tr(percent(r_col, r_acc), 2),
        ));

        let links: Vec<String> = names
            .iter()
            .map(|n| format!(r#"<a href="/il/{}">{}</a>"#, slug(n), escape_html(n)))
            .collect();
        region_nav_html.push_str(&format!(
            "<p><strong>{safe_region}:</strong> {}</p>",
            links.join(", ")
        ));
    }

    let safe_category = escape_html(category_name);
    let safe_period = escape_html(&short_period);

    Ok(format!(
        r##"<div id="ssr-home">
<style>
#ssr-home{{font-family:system-ui,-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;background:#F7F5F0;color:#1E242B;min-height:100vh;line-height:1.5}}
#ssr-home header,#ssr-home footer{{background:#fff;border-bottom:2px solid #1E242B}}
#ssr-home footer{{border-top:1px solid #D9D4C9;border-bottom:0;background:#EFECE4}}
#ssr-home .wrap{{max-width:72rem;margin:0 auto;padding:1rem 1.25rem}}
#ssr-home h1{{font-size:1.5rem;font-weight:700;margin:0}}
#ssr-home h2{{font-size:1.125rem;font-weight:700;margin:0 0 .5rem;border-bottom:1px solid #D9D4C9;padding-bottom:.35rem}}
#ssr-home h3{{font-size:.95rem;font-weight:700;margin:1rem 0 .25rem}}
#ssr-home .muted{{color:#525A63;font-size:.875rem;margin:.25rem 0 0}}
#ssr-home .card{{background:#fff;border:1px solid #D9D4C9;border-radius:4px;padding:1rem 1.25rem;margin:1rem 0}}
#ssr-home .kpis{{display:grid;grid-template-columns:repeat(auto-fit,minmax(12rem,1fr));gap:.75rem}}
#ssr-home .kpi strong{{display:block;font-size:1.25rem;font-variant-numeric:tabular-nums}}
#ssr-home .kpi span{{font-size:.75rem;font-weight:700;text-transform:uppercase;color:#525A63;letter-spacing:.04em}}
#ssr-home .tw{{overflow-x:auto}}
#ssr-home table{{width:100%;border-collapse:collapse;font-size:.875rem;font-variant-numeric:tabular-nums}}
#ssr-home th,#ssr-home td{{padding:.45rem .5rem;border-bottom:1px solid #EAE5DA;text-align:left;white-space:nowrap}}
#ssr-home th.num,#ssr-home td.num{{text-align:right}}
#ssr-home th{{background:#FAF9F6;color:#525A63;font-size:.75rem;text-transform:uppercase;letter-spacing:.04em;border-bottom:1px solid #1E242B}}
#ssr-home a{{color:#1E242B;text-decoration:underline;text-decoration-color:#C8C1B4;text-underline-offset:2px}}
#ssr-home a:hover{{color:#9E2A2B}}
</style>
<header><div class="wrap">
<h1>Türkiye Vergi Atlası</h1>
<p class="muted">İl Bazlı Tahsilat &amp; Tahakkuk · Hazine ve Maliye Bakanlığı Verileri</p>
<p class="muted">{freshness}</p>
</div></header>
<main id="main-content" class="wrap">
<section class="card" aria-labelledby="ozet-baslik">
<h2 id="ozet-baslik">Hangi il ne kadar vergi ödüyor?</h2>
<p>{summary_sentence}</p>
<p class="muted">Kaynak: T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü · Kalem: {safe_category} · Dönem: {safe_period} (kümülatif){updated_text}</p>
</section>
<section class="card kpis" aria-label="Türkiye Özeti">
<div class="kpi"><span>Toplam Tahakkuk</span><strong>{total_acc_text}</strong></div>
<div class="kpi"><span>Toplam Tahsilat</span><strong>{total_col_text}</strong></div>
<div class="kpi"><span>Tahsilat / Tahakkuk Oranı</span><strong>{overall_ratio_text}</strong></div>
</section>
<section class="card" aria-labelledby="il-tablosu-baslik">
<h2 id="il-tablosu-baslik">{latest_year} {safe_period} İl Bazlı Tam Dağılım Tablosu ({safe_category})</h2>
<p class="muted">Tutarlar yılbaşından itibaren kümülatiftir. İl adına tıklayarak o ilin {first_year}–{latest_year} detaylı vergi sayfasını açabilirsiniz.</p>
<div class="tw"><table>
<thead><tr><th scope="col">Sıra</th><th scope="col">İl</th><th scope="col">Bölge</th><th scope="col" class="num">Tahakkuk</th><th scope="col" class="num">Tahsilat</th><th scope="col" class="num">Türkiye Payı</th><th scope="col" class="num">Oran (%)</th></tr></thead>
<tbody>{province_rows_html}</tbody>
</table></div>
</section>
<section class="card" aria-labelledby="bolge-ozeti-baslik">
<h2 id="bolge-ozeti-baslik">Bölgelere Göre Vergi Tahsilatı ve Tahakkuku ({safe_period})</h2>
<p class="muted">7 coğrafi bölgenin {safe_category} kalemi toplamları, Türkiye tahsilatındaki payları ve tahsilat/tahakkuk oranları.</p>
<div class="tw"><table>
<thead><tr><th scope="col">Bölge</th><th scope="col" class="num">İl Sayısı</th><th scope="col" class="num">Tahakkuk</th><th scope="col" class="num">Tahsilat</th><th scope="col" class="num">Türkiye Payı</th><th scope="col" class="num">Oran (%)</th></tr></thead>
<tbody>{region_rows_html}</tbody>
</table></div>
</section>
<nav class="card" aria-labelledby="il-sayfalari-baslik">
<h2 id="il-sayfalari-baslik">81 İlin Vergi Sayfası</h2>
{region_nav_html}
</nav>
<section class="card" aria-labelledby="metodoloji-baslik">
<h2 id="metodoloji-baslik">Türkiye Vergi Atlası Hakkında ve Metodoloji</h2>
<h3>Veri Kaynağı ve Kapsam</h3>
<p>Türkiye Vergi Atlası, T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü tarafından yayımlanan genel bütçe gelirlerinin 81 il bazındaki yıllık ve aylık istatistiklerini interaktif harita ve karşılaştırmalı tablolarla sunar ({first_year}–{latest_year}). Aylık rakamlar kümülatiftir: seçilen ay, yılbaşından o ayın sonuna kadarki toplamı gösterir. Vergi Gelirleri ile Genel Bütçe Gelirleri farklıdır; Genel Bütçe Gelirleri vergi dışındaki gelirleri de içerdiğinden iki kalemde il sıralaması değişebilir.</p>
<h3>Tahakkuk, Tahsilat ve Oran</h3>
<p>Tahakkuk, ilgili dönemde kesinleşen vergi alacağını; tahsilat ise fiilen kasaya giren tutarı ifade eder. Tahsilat/tahakkuk oranı, tahsilatın tahakkuka bölünmesiyle yüzde (%) olarak hesaplanır ve il bazında vergi tahsilat performansını gösterir.</p>
<h3>Analiz ve Kullanım</h3>
<p>İnteraktif harita üzerinden birden fazla ili sabitleyerek Türkiye ve bölge ortalamalarıyla kıyaslayabilir, vergi kategorilerine göre filtreleme yapabilir ve tam dağılım kütüğünde illeri tahakkuk, tahsilat, oran veya ada göre sıralayabilirsiniz. Ham Excel (.xls) kaynak dosyaları uygulama üst menüsünden indirilebilir.</p>
<h3>Hazırlayan ve İletişim</h3>
<p>Bu siteyi Hüseyin Berat Özen hazırlamıştır. Resmî bir kurum sitesi değildir; fark olması hâlinde Muhasebat Genel Müdürlüğünün yayını esastır. Veri hatası, soru ve önerileriniz için: <a href="mailto:ohuseyinberat@gmail.com">ohuseyinberat@gmail.com</a></p>
<p>Bu site çerez ve ziyaretçi izleme aracı kullanmaz.</p>
<noscript><p>İnteraktif harita ve filtreler için tarayıcınızda JavaScript'i etkinleştirebilirsiniz; güncel tablo verileri yukarıda yer alır.</p></noscript>
</section>
</main>
<footer><div class="wrap">
<p class="muted">Kaynak: <a href="{SOURCE}" target="_blank" rel="noopener noreferrer">T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü</a> · Türkiye Vergi Atlası © 2026</p>
</div></footer>
</div>"##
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
    use super::{escape_html, format_currency, render_home_fragment};
    use crate::db::init_pool;
    use crate::handlers::province::PROVINCES;

    fn strip_html_text(html: &str) -> String {
        let mut out = String::with_capacity(html.len());
        let mut in_tag = false;
        let mut in_style = false;
        let mut rest = html;
        while let Some(pos) = rest.find('<') {
            if !in_style {
                out.push_str(&rest[..pos]);
                out.push(' ');
            }
            let after = &rest[pos..];
            if after.starts_with("<style") {
                in_style = true;
            } else if after.starts_with("</style>") {
                in_style = false;
            }
            in_tag = true;
            if let Some(end) = after.find('>') {
                in_tag = false;
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        if !in_tag && !in_style {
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
        assert_eq!(html.matches("<h1").count(), 1);
        assert!(html.contains("<h1>Türkiye Vergi Atlası</h1>"));
        assert!(html.contains("Hangi il ne kadar vergi ödüyor?"));
        assert!(html.contains(r#"<a href="/il/afyonkarahisar">Afyonkarahisar</a>"#));
        assert!(html.contains(r#"<a href="/il/kahramanmaras">Kahramanmaraş</a>"#));
        assert!(!html.contains("KMaraş"));
        assert!(html.contains(r#"<a href="/il/istanbul">İstanbul</a>"#));
        assert!(!html.to_lowercase().contains("csv"));

        let words = strip_html_text(&html).split_whitespace().count();
        assert!(words > 1500, "Ham HTML kelime sayısı 1500'ü geçmeli, bulunan: {words}");
    }
}
