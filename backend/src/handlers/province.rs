use axum::extract::{Path, State};
use axum::response::Html;
use rusqlite::Connection;

use crate::db;
use crate::handlers::data::default_category;
use crate::security::AppError;
use crate::state::AppState;

pub(crate) const SITE: &str = "https://turkiye-vergi-atlasi.up.railway.app";
pub(crate) const SOURCE: &str = "https://muhasebat.hmb.gov.tr/genel-butce-gelirlerinin-iller-itibariyle-tahakkuk-ve-tahsilati-2004-2026";

pub(crate) const MONTHS: [&str; 12] = [
    "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran",
    "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık",
];

/// Frontend utils/provinces.ts PROVINCES_BY_REGION ile aynı liste.
pub const PROVINCES: [(&str, &[&str]); 7] = [
    ("Marmara", &["Balıkesir", "Bilecik", "Bursa", "Çanakkale", "Edirne", "İstanbul", "Kırklareli", "Kocaeli", "Sakarya", "Tekirdağ", "Yalova"]),
    ("Ege", &["Afyonkarahisar", "Aydın", "Denizli", "İzmir", "Kütahya", "Manisa", "Muğla", "Uşak"]),
    ("Akdeniz", &["Adana", "Antalya", "Burdur", "Hatay", "Isparta", "Kahramanmaraş", "Mersin", "Osmaniye"]),
    ("İç Anadolu", &["Aksaray", "Ankara", "Çankırı", "Eskişehir", "Karaman", "Kayseri", "Kırıkkale", "Kırşehir", "Konya", "Nevşehir", "Niğde", "Sivas", "Yozgat"]),
    ("Karadeniz", &["Amasya", "Artvin", "Bartın", "Bayburt", "Bolu", "Çorum", "Düzce", "Giresun", "Gümüşhane", "Karabük", "Kastamonu", "Ordu", "Rize", "Samsun", "Sinop", "Tokat", "Trabzon", "Zonguldak"]),
    ("Doğu Anadolu", &["Ağrı", "Ardahan", "Bingöl", "Bitlis", "Elazığ", "Erzincan", "Erzurum", "Hakkari", "Iğdır", "Kars", "Malatya", "Muş", "Tunceli", "Van"]),
    ("Güneydoğu Anadolu", &["Adıyaman", "Batman", "Diyarbakır", "Gaziantep", "Kilis", "Mardin", "Siirt", "Şanlıurfa", "Şırnak"]),
];

/// (sayfadaki ad, kaynaktaki kalem adı); kalemin başındaki "a)" ya da "5." yıla göre değişebilir.
const TAX_TYPES: [(&str, &str); 9] = [
    ("Gelir vergisi", "Gelir Vergisi"),
    ("Kurumlar vergisi", "Kurumlar Vergisi"),
    ("KDV (yurt içi)", "Dahilde Alınan Katma Değer Vergisi"),
    ("ÖTV", "Özel Tüketim Vergisi"),
    ("Banka ve sigorta vergisi", "Banka ve Sigorta Muameleleri Vergisi"),
    ("Motorlu taşıtlar vergisi", "Motorlu Taşıtlar Vergisi"),
    ("Dış ticaret vergileri", "Uluslararası Ticaret ve Muamelelerden Alınan Vergiler"),
    ("Damga vergisi", "Damga Vergisi"),
    ("Harçlar", "Harçlar"),
];

/// İl adının adresteki hâli; frontend normalizeProvinceName ile aynı kural.
/// Kaynak dosyalarda ad yıla göre değişir ("Afyon", "Urdfa", 2008'de İzmir için "İzmit").
pub fn slug(name: &str) -> String {
    let ascii: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ı' => 'i',
            'ğ' => 'g',
            'ü' => 'u',
            'ş' => 's',
            'ö' => 'o',
            'ç' => 'c',
            c => c,
        })
        .filter(char::is_ascii_alphanumeric)
        .collect();
    match ascii.as_str() {
        "urfa" | "urdfa" => "sanliurfa",
        "kmaras" | "maras" => "kahramanmaras",
        "elazi" => "elazig",
        "aksarat" => "aksaray",
        "izmit" => "izmir",
        "kirikkalae" => "kirikkale",
        "mardim" => "mardin",
        "afyon" => "afyonkarahisar",
        _ => return ascii,
    }
    .to_string()
}

pub(crate) fn find(wanted: &str) -> Option<(&'static str, &'static str)> {
    PROVINCES
        .iter()
        .flat_map(|(region, names)| names.iter().map(move |name| (*region, *name)))
        .find(|(_, name)| slug(name) == wanted)
}

/// Türkçe sayı yazımı: 1234.5 -> "1.234,5"
pub(crate) fn tr(value: f64, decimals: usize) -> String {
    let text = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    if value < 0.0 && text.contains(|c: char| ('1'..='9').contains(&c)) {
        out.push('-');
    }
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push(',');
        out.push_str(fraction);
    }
    out
}

/// Tutarlar kaynakta bin TL.
fn billion(value: f64) -> String {
    tr(value / 1e6, 2)
}

struct Row {
    slug: String,
    accrual: f64,
    collection: f64,
}

/// Bir kalemin il toplamları, tahsilata göre büyükten küçüğe.
fn ranked(conn: &Connection, year: i64, category: &str, month: &str) -> Result<Vec<Row>, AppError> {
    let mut rows: Vec<Row> = db::get_data(conn, year, category, Some(month))?
        .data
        .into_iter()
        .filter_map(|r| {
            Some(Row {
                slug: slug(&r.province),
                accrual: r.accrual.unwrap_or(0.0),
                collection: r.collection?,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.collection.total_cmp(&a.collection));
    Ok(rows)
}

pub(crate) fn percent(part: f64, whole: f64) -> f64 {
    if whole > 0.0 { part / whole * 100.0 } else { 0.0 }
}

struct Stats {
    year: i64,
    accrual: f64,
    collection: f64,
    ratio: f64,
    country_ratio: f64,
    share: f64,
    rank: usize,
}

fn stats(year: i64, rows: &[Row], slug: &str) -> Option<Stats> {
    let index = rows.iter().position(|r| r.slug == slug)?;
    let total: f64 = rows.iter().map(|r| r.collection).sum();
    let row = &rows[index];
    Some(Stats {
        year,
        accrual: row.accrual,
        collection: row.collection,
        ratio: percent(row.collection, row.accrual),
        country_ratio: percent(total, rows.iter().map(|r| r.accrual).sum()),
        share: percent(row.collection, total),
        rank: index + 1,
    })
}

/// "2026-12-16" -> "16 Aralık 2026"
pub(crate) fn long_date(iso: &str) -> Option<String> {
    let mut parts = iso.splitn(3, '-').map(|p| p.parse::<usize>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    Some(format!("{day} {} {year}", MONTHS.get(month.checked_sub(1)?)?))
}

fn province_link(slug: &str) -> String {
    let name = find(slug).map_or("", |(_, name)| name);
    format!(r#"<a href="/il/{slug}">{name}</a>"#)
}

fn bar(value: f64, max: f64) -> String {
    format!(r#"<i><b style="width:{:.1}%"></b></i>"#, percent(value, max).clamp(0.0, 100.0))
}

fn render(conn: &Connection, wanted: &str) -> Result<String, AppError> {
    let not_found = || AppError::NotFound("Bu ile ait veri bulunamadı.".to_string());
    let (region, name) = find(wanted).ok_or_else(not_found)?;

    // Yılların son ayı o yılın toplamıdır (aylar kümülatif).
    let mut history: Vec<Stats> = Vec::new();
    let mut latest = None;
    for year in db::get_years(conn)? {
        let config = db::get_config(conn, year)?;
        let (Some(category), Some(month)) = (default_category(&config.categories), config.months.last().cloned()) else {
            continue;
        };
        let rows = ranked(conn, year, &category, &month)?;
        if let Some(s) = stats(year, &rows, wanted) {
            history.push(s);
            latest = Some((config, month, rows));
        }
    }
    let (config, month, rows) = latest.ok_or_else(not_found)?;
    let now = history.last().ok_or_else(not_found)?;
    let year = now.year;
    let month_no = MONTHS
        .iter()
        .position(|m| *m == month)
        .ok_or_else(|| AppError::Internal(format!("Bilinmeyen ay: {month}")))?
        + 1;

    let period = if month_no == 1 { format!("Ocak {year}") } else { format!("Ocak–{month} {year}") };
    let opening = match month_no {
        1 => format!("{year} yılının ocak ayında"),
        12 => format!("{year} yılında"),
        n => format!("{year} yılının ilk {n} ayında"),
    };

    // Küçük illerde "0,05 milyar" okunmuyor; sayfanın birimi ilin büyüklüğüne göre seçilir.
    let (divisor, decimals, unit) = if now.collection >= 1e7 { (1e6, 2, "milyar") } else { (1e3, 1, "milyon") };
    let money = |value: f64| tr(value / divisor, decimals);
    let share_decimals = if now.share < 0.1 { 3 } else { 2 };
    let share = |value: f64| tr(value, share_decimals);

    let last_year = match db::get_config(conn, year - 1).ok().and_then(|c| default_category(&c.categories)) {
        Some(category) => ranked(conn, year - 1, &category, &month)?
            .into_iter()
            .find(|r| r.slug == wanted && r.collection > 0.0),
        None => None,
    };
    let change = last_year.map_or(String::new(), |prev| {
        let diff = (now.collection / prev.collection - 1.0) * 100.0;
        format!(
            " Geçen yılın aynı döneminden <b>%{}</b> {} (enflasyon dahil).",
            tr(diff.abs(), 1),
            if diff < 0.0 { "az" } else { "fazla" }
        )
    });

    let mut types: Vec<(&str, f64, usize)> = Vec::new();
    for (label, source_name) in TAX_TYPES {
        let category = config.categories.iter().find(|c| {
            c.id.trim().split_once([')', '.']).is_some_and(|(_, rest)| rest.trim() == source_name)
        });
        if let Some(category) = category {
            if let Some(s) = stats(year, &ranked(conn, year, &category.id, &month)?, wanted) {
                types.push((label, s.collection, s.rank));
            }
        }
    }
    types.retain(|t| money(t.1) != money(0.0)); // "0,00" görünen kalem "Diğer"de kalır
    types.sort_by(|a, b| b.1.total_cmp(&a.1));
    let other = now.collection - types.iter().map(|t| t.1).sum::<f64>();
    let biggest = types.first().map_or(0.0, |t| t.1);
    let type_note = types.first().filter(|t| t.1 <= now.collection).map_or(String::new(), |t| {
        format!(
            "Her 100 liralık tahsilatın {} lirası: {}. ",
            tr(percent(t.1, now.collection), 0),
            t.0.to_lowercase().replace("kdv", "KDV").replace("ötv", "ÖTV")
        )
    });
    let mut type_items: String = types
        .iter()
        .map(|(label, value, rank)| {
            format!("<li><span>{label}</span>{}<strong>{}</strong><em>{rank}. sıra</em></li>", bar(*value, biggest), money(*value))
        })
        .collect();
    type_items += &format!("<li><span>Diğer</span>{}<strong>{}</strong><em></em></li>", bar(other, biggest), money(other));

    let start = now.rank.saturating_sub(4).min(rows.len().saturating_sub(8));
    let near = &rows[start..rows.len().min(start + 8)];
    let near_items: String = near
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let own = r.slug == wanted;
            format!(
                "<li{}><small>{}</small><span>{}</span>{}<strong>{}</strong></li>",
                if own { r#" class="ben""# } else { "" },
                start + i + 1,
                if own { name.to_string() } else { province_link(&r.slug) },
                bar(r.collection, near[0].collection),
                money(r.collection),
            )
        })
        .collect();

    let region_rows: Vec<&Row> = rows.iter().filter(|r| find(&r.slug).is_some_and(|(g, _)| g == region)).collect();
    let region_rank = region_rows.iter().position(|r| r.slug == wanted).map_or(0, |i| i + 1);
    let region_items: String = region_rows
        .iter()
        .map(|r| {
            let own = r.slug == wanted;
            format!(
                "<li{}>{} <small>{}</small></li>",
                if own { r#" class="ben""# } else { "" },
                if own { format!("<b>{name}</b>") } else { province_link(&r.slug) },
                billion(r.collection),
            )
        })
        .collect();

    let partial = month_no < 12;
    let table: String = history
        .iter()
        .rev()
        .map(|h| {
            format!(
                r#"<tr><th scope="row">{}{}</th><td>{}</td><td>{}</td><td>%{}</td><td>%{}</td><td>{}.</td></tr>"#,
                h.year,
                if partial && h.year == year { "*" } else { "" },
                money(h.accrual),
                money(h.collection),
                tr(h.ratio, 2),
                share(h.share),
                h.rank,
            )
        })
        .collect();
    let chart: Vec<String> = history
        .iter()
        .map(|h| format!("[{},{:.4},{:.2},{:.3},{:.2}]", h.year, h.share, h.ratio, h.collection / divisor, h.country_ratio))
        .collect();
    let chart = chart.join(",");

    let mut names: Vec<&str> = PROVINCES.iter().flat_map(|(_, n)| n.iter().copied()).collect();
    names.sort_by_key(|n| {
        // Türk alfabesi sırası; "İ" küçülünce iki karakter olduğu için önce çevrilir.
        n.replace('İ', "i").replace('I', "ı").to_lowercase().chars()
            .map(|c| "abcçdefgğhıijklmnoöprsştuüvyz".chars().position(|a| a == c))
            .collect::<Vec<_>>()
    });
    let options: String = names
        .iter()
        .map(|n| format!(r#"<option value="{}"{}>{n}</option>"#, slug(n), if *n == name { " selected" } else { "" }))
        .collect();

    let first_year = history[0].year;
    let chart_note = if partial { format!("{year} yalnızca ilk {month_no} ay.") } else { String::new() };
    let year_note = if partial { format!(" * {chart_note}") } else { String::new() };
    let updated = config.updated_on.as_deref().and_then(long_date).map_or(String::new(), |d| format!(" · Güncelleme: {d}"));
    let title = format!("{name} Vergi Tahsilatı ve Tahakkuku ({first_year}–{year}) | Türkiye Vergi Atlası");
    let collection = money(now.collection);
    let accrual = money(now.accrual);
    let ratio = tr(now.ratio, 2);
    let country_ratio = tr(now.country_ratio, 2);
    let share_text = share(now.share);
    let rank = now.rank;
    let total = rows.len();
    let region_total = region_rows.len();
    let description = format!(
        "{name} ili {period} vergi tahsilatı {collection} {unit} ₺. Tahsilat oranı %{ratio}, {total} il arasında {rank}. sırada. Vergi türleri ve {first_year}–{year} yıllık verileri."
    );

    Ok(format!(
        r##"<!doctype html>
<html lang="tr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{description}">
<link rel="canonical" href="{SITE}/il/{wanted}">
<meta name="theme-color" content="#F7F5F0">
<link rel="icon" type="image/svg+xml" href="/favicon.svg?v=2">
<link rel="apple-touch-icon" sizes="180x180" href="/apple-touch-icon.png?v=2">
<meta property="og:type" content="website">
<meta property="og:url" content="{SITE}/il/{wanted}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:image" content="{SITE}/og-image.jpg">
<meta property="og:locale" content="tr_TR">
<meta property="og:site_name" content="Türkiye Vergi Atlası">
<meta name="twitter:card" content="summary_large_image">
<link rel="stylesheet" href="/il.css">
<script type="module" src="/il.js"></script>
</head>
<body>
<a class="atla" href="#icerik">Ana içeriğe geç</a>
<header><div>
<a href="/"><svg aria-hidden="true" viewBox="0 0 36 36" width="36" height="36"><rect x=".5" y=".5" width="35" height="35" rx="3" fill="#FAF7F0" stroke="#1E242B"/><path fill="#9E2A2B" d="M7 19h5v10H7z"/><path fill="#C9A25E" d="M15.5 13h5v16h-5z"/><path fill="#1B6B63" d="M24 8h5v21h-5z"/></svg><strong>Türkiye Vergi Atlası</strong></a>
<p>Son veri: {month} {year}{updated}</p>
</div></header>
<main id="icerik">
<nav aria-label="Konum">
<p><a href="/">Türkiye haritası</a> <span>›</span> {region} <span>›</span> <b>{name}</b></p>
<label>Başka il <select id="il-sec" autocomplete="off">{options}</select></label>
</nav>
<section class="pan kahraman">
<div>
<h1>{name} vergi tahsilatı</h1>
<p>{opening} {name} ilinde tahakkuk eden {accrual} {unit} liralık verginin {collection} {unit} lirası tahsil edildi. {name}, tahsilat tutarında {total} il arasında <b>{rank}. sırada</b>.</p>
<p class="buyuk"><strong>{collection}</strong> {unit} ₺</p>
<p class="alt">{period} tahsilatı.{change}</p>
</div>
<svg class="harita" viewBox="2 11 797 338" role="img" aria-label="Türkiye haritasında {name}"><use href="/turkiye.svg#turkiye"/><use class="ben" href="/turkiye.svg#{wanted}"/></svg>
</section>
<section class="pan dort" aria-label="Özet">
<div><h2>Tahakkuk</h2><b>{accrual}</b><span>{unit} ₺</span></div>
<div><h2>Tahsilat / tahakkuk oranı</h2><b>%{ratio}</b><span>Türkiye: %{country_ratio}</span></div>
<div><h2>Türkiye payı</h2><b>%{share_text}</b><span>{total} il içinde {rank}.</span></div>
<div><h2>Bölge sırası</h2><b>{region_rank}.</b><span>{region}, {region_total} il içinde</span></div>
</section>
<section class="pan">
<div class="ust"><h2>{first_year}–{year} arasında {name}</h2><div role="group" aria-label="Grafikte gösterilen"><button type="button" data-g="share" aria-pressed="true">Türkiye payı</button><button type="button" data-g="ratio" aria-pressed="false">Oran</button><button type="button" data-g="col" aria-pressed="false">Tahsilat</button></div></div>
<p id="grafik-not"></p>
<div id="grafik" data-il="{name}" data-birim="{unit}" data-not="{chart_note}" data-veri="[{chart}]"><noscript>Grafik için JavaScript gerekir. Aynı veriler aşağıdaki tabloda.</noscript></div>
</section>
<div class="iki">
<section class="pan"><h2>{name} ilinde en çok hangi vergi toplanıyor?</h2>
<p>{type_note}Tutarlar {period}, {unit} ₺. Sıra, ilin o vergide {total} il içindeki yeri.</p>
<ul class="cubuk tur">{type_items}</ul></section>
<section class="pan"><h2>Sıralamada yakınındaki iller</h2>
<p>{period} tahsilatı, {unit} ₺.</p>
<ul class="cubuk yakin">{near_items}</ul></section>
</div>
<section class="pan"><h2>{region} illeri</h2><p>{period} tahsilatına göre, milyar ₺.</p><ul class="hap">{region_items}</ul></section>
<section class="pan"><h2>Yıllara göre {name} vergi verileri</h2>
<p>Tutarlar {unit} ₺ ve o yılın parasıyla.{year_note}</p>
<div class="kay" role="region" aria-label="Yıllara göre tablo" tabindex="0"><table><thead><tr><th scope="col">Yıl</th><th scope="col">Tahakkuk</th><th scope="col">Tahsilat</th><th scope="col">Oran</th><th scope="col">Türkiye payı</th><th scope="col">Sıra</th></tr></thead><tbody>{table}</tbody></table></div></section>
<p class="don"><a class="git" href="/#{wanted}">Haritada göster</a></p>
</main>
<footer><div><span>Kaynak: <a href="{SOURCE}" target="_blank" rel="noopener noreferrer">T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü</a></span><span><a href="/metodoloji">Metodoloji ve Hakkında</a> · Türkiye Vergi Atlası resmî bir kurum sitesi değildir.</span></div></footer>
</body>
</html>
"##
    ))
}

pub async fn get_province_page(
    State(state): State<AppState>,
    Path(province): Path<String>,
) -> Result<Html<String>, AppError> {
    let pool = state.db_pool.clone();
    tokio::task::spawn_blocking(move || {
        let conn = pool
            .get()
            .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
        render(&conn, &province).map(Html)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))?
}

#[cfg(test)]
mod tests {
    use super::{long_date, slug, tr};

    #[test]
    fn formats_turkish_numbers_dates_and_slugs() {
        assert_eq!(tr(1234567.891, 2), "1.234.567,89");
        assert_eq!(tr(106.0, 0), "106");
        assert_eq!(tr(-1234.5, 1), "-1.234,5");
        assert_eq!(tr(-0.001, 2), "0,00");
        assert_eq!(long_date("2026-12-16").as_deref(), Some("16 Aralık 2026"));
        assert_eq!(long_date("2026-13-16"), None);
        assert_eq!(long_date("bozuk"), None);
        for (name, expected) in [("İstanbul", "istanbul"), ("Iğdır", "igdir"), ("Şanlı_Urfa", "sanliurfa"), ("KMaraş", "kahramanmaras"), ("İzmit", "izmir"), ("Afyon_Karahisar", "afyonkarahisar")] {
            assert_eq!(slug(name), expected);
        }
    }
}
