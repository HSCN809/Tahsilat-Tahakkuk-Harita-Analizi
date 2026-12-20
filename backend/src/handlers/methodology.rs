use axum::extract::State;
use axum::response::Html;
use rusqlite::Connection;

use crate::db;
use crate::handlers::home::escape_html;
use crate::handlers::province::{long_date, SITE, SOURCE};
use crate::security::AppError;
use crate::state::AppState;

const DEFAULT_FIRST_YEAR: i64 = 2004;
const DEFAULT_LATEST_YEAR: i64 = 2026;

pub(crate) fn render(conn: &Connection) -> Result<String, AppError> {
    let years = db::get_years(conn).unwrap_or_default();
    let first_year = years.first().copied().unwrap_or(DEFAULT_FIRST_YEAR);
    let latest_year = years.last().copied().unwrap_or(DEFAULT_LATEST_YEAR);

    let (latest_month, updated_on) = if years.last().is_some() {
        match db::get_config(conn, latest_year).ok() {
            Some(config) => (
                config.months.last().cloned(),
                config.updated_on.as_deref().and_then(long_date),
            ),
            None => (None, None),
        }
    } else {
        (None, None)
    };

    let updated_suffix = updated_on
        .as_deref()
        .map(|d| format!(" · Güncelleme: {d}"))
        .unwrap_or_default();
    let freshness = match latest_month.as_deref() {
        Some(month) => format!("Son veri: {} {latest_year}{updated_suffix}", escape_html(month)),
        None => format!("{first_year}–{latest_year} · 81 İl"),
    };
    let latest_period_sentence = match latest_month.as_deref() {
        Some(month) => format!(
            "Şu anki son veri dönemi <strong>{} {latest_year}</strong>{} olarak sunulmaktadır.",
            escape_html(month),
            updated_on
                .as_deref()
                .map(|d| format!(" (son güncelleme: {d})"))
                .unwrap_or_default()
        ),
        None => format!("Kapsam <strong>{first_year}–{latest_year}</strong> yılları arasındaki 81 ili içerir."),
    };

    let title = "Metodoloji, Veri Kaynağı ve Hakkında | Türkiye Vergi Atlası";
    let description = "Türkiye Vergi Atlası veri kaynağı (Muhasebat Genel Müdürlüğü), kümülatif dönem yapısı, tahakkuk-tahsilat oranı hesaplaması, il kayıt mantığı ve iletişim bilgileri.";

    Ok(format!(
        r##"<!doctype html>
<html lang="tr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{description}">
<link rel="canonical" href="{SITE}/metodoloji">
<meta name="theme-color" content="#F7F5F0">
<link rel="icon" type="image/svg+xml" href="/favicon.svg?v=2">
<link rel="apple-touch-icon" sizes="180x180" href="/apple-touch-icon.png?v=2">
<meta property="og:type" content="website">
<meta property="og:url" content="{SITE}/metodoloji">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:image" content="{SITE}/og-image.jpg">
<meta property="og:locale" content="tr_TR">
<meta property="og:site_name" content="Türkiye Vergi Atlası">
<meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">
{{
  "@context": "https://schema.org",
  "@graph": [
    {{
      "@type": "WebPage",
      "@id": "{SITE}/metodoloji#webpage",
      "url": "{SITE}/metodoloji",
      "name": "{title}",
      "description": "{description}",
      "inLanguage": "tr-TR",
      "isPartOf": {{ "@id": "{SITE}/#website" }}
    }},
    {{
      "@type": "BreadcrumbList",
      "itemListElement": [
        {{
          "@type": "ListItem",
          "position": 1,
          "name": "Türkiye haritası",
          "item": "{SITE}/"
        }},
        {{
          "@type": "ListItem",
          "position": 2,
          "name": "Metodoloji ve Hakkında",
          "item": "{SITE}/metodoloji"
        }}
      ]
    }}
  ]
}}
</script>
<link rel="stylesheet" href="/il.css">
</head>
<body>
<a class="atla" href="#icerik">Ana içeriğe geç</a>
<header><div>
<a href="/"><svg aria-hidden="true" viewBox="0 0 36 36" width="36" height="36"><rect x=".5" y=".5" width="35" height="35" rx="3" fill="#FAF7F0" stroke="#1E242B"/><path fill="#9E2A2B" d="M7 19h5v10H7z"/><path fill="#C9A25E" d="M15.5 13h5v16h-5z"/><path fill="#1B6B63" d="M24 8h5v21h-5z"/></svg><strong>Türkiye Vergi Atlası</strong></a>
<p>{freshness}</p>
</div></header>
<main id="icerik" class="meto">
<nav aria-label="Konum">
<p><a href="/">Türkiye haritası</a> <span>›</span> <b>Metodoloji ve Hakkında</b></p>
<a class="git" href="/">Türkiye haritasına dön</a>
</nav>
<section class="pan">
<h1>Metodoloji ve Veri Notları</h1>
<p class="ozet">Türkiye Vergi Atlası, T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğünün {first_year}–{latest_year} dönemine ait 81 il genel bütçe gelir verilerini interaktif harita, karşılaştırma araçları ve il bazlı özet sayfalarla sunan bağımsız bir analiz aracıdır.</p>
</section>
<section class="pan">
<h2>Veri kaynağı ve güncellik</h2>
<p>Tüm rakamlar doğrudan <a href="{SOURCE}" target="_blank" rel="noopener noreferrer">T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü</a> tarafından yayımlanan il bazlı ham Excel (<code>.xls</code>) çalışma kitaplarından alınır. {latest_period_sentence}</p>
<ul class="madde">
<li>Orijinal Excel çalışma kitapları (her ay ayrı bir sayfa olarak yer alır) ana sayfadaki <strong>Ham Veri İndir</strong> penceresinden ZIP paketi hâlinde indirilebilir.</li>
<li>Kaynak dosyalardaki tutarlara elle müdahale edilmez veya tahmin yürütülmez.</li>
<li>Yalnızca eski ya da kısaltılmış yazılmış il adları (örneğin <code>AFYON</code>, <code>KMARAŞ</code>, <code>Urfa</code>) arama ve harita eşleştirmesi için güncel standart il adlarına (<code>Afyonkarahisar</code>, <code>Kahramanmaraş</code>, <code>Şanlıurfa</code>) bağlanır.</li>
</ul>
</section>
<section class="pan">
<h2>Kümülatif dönem ve cari (nominal) tutarlar</h2>
<p>Muhasebat Genel Müdürlüğünün aylık tabloları <strong>kümülatiftir</strong>: seçilen ay tek başına o ayın tutarını değil, yılbaşından o ayın sonuna kadarki toplamı gösterir. Örneğin <em>Temmuz</em> verisi Ocak–Temmuz toplamıdır; <em>Aralık</em> verisi ise tam yıl toplamıdır.</p>
<p>İl sayfalarındaki yıllık değişim oranları bir önceki yılın aynı kümülatif dönemiyle karşılaştırılır. Tutarların tamamı enflasyondan arındırılmamış cari TL değerleridir; bu nedenle uzun dönemli değişimleri incelerken enflasyon etkisini dışarıda bırakan <strong>Türkiye payı (%)</strong> serisine bakmak daha sağlıklıdır.</p>
</section>
<section class="pan">
<h2>Temel kavramlar ve hesaplamalar</h2>
<dl>
<div>
<dt>Tahakkuk</dt>
<dd>İlgili dönemde vergi daireleri veya saymanlıklarca kesinleştirilip ödenmesi gereken alacak olarak kayda alınan toplam tutardır.</dd>
</div>
<div>
<dt>Tahsilat</dt>
<dd>İlgili dönemde fiilen bütçeye (kasaya) giren net tutardır.</dd>
</div>
<div>
<dt>Tahsilat / Tahakkuk Oranı (%)</dt>
<dd><code>(Tahsilat ÷ Tahakkuk) × 100</code> formülüyle hesaplanır. Önceki yıllardan devreden alacakların tahsil edilmesi gibi durumlarda oran <strong>%100&apos;ün üzerine</strong> çıkabilir.</dd>
</div>
<div>
<dt>Türkiye Payı (%)</dt>
<dd>Bir ilin tahsilat tutarının, seçilen dönem ve gelir kalemindeki 81 il toplam tahsilatına oranıdır. Payların toplamı yaklaşık %100 eder.</dd>
</div>
<div>
<dt>Eksi (Negatif) Değerler</dt>
<dd>Vergi iadesi, mahsup veya önceki dönem tahakkuk düzeltmeleri (terkin) dönem içi yeni tutarı aştığında net tahsilat ya da tahakkuk eksiye düşebilir.</dd>
</div>
</dl>
</section>
<section class="pan">
<h2>Vergi Gelirleri ve Genel Bütçe Gelirleri farkı</h2>
<p>Ana sayfa ve il sayfaları açılışta <strong>I-Vergi Gelirleri</strong> kalemini gösterir; çünkü bu kalem doğrudan vergi tahakkuk ve tahsilatını ölçer. <strong>Genel Bütçe Gelirleri</strong> ise vergi dışı gelirleri (teşebbüs ve mülkiyet gelirleri, bağışlar, faiz ve cezalar gibi) de içerir. Bu nedenle iki kalemde illerin sıralaması ve tahsilat/tahakkuk oranı değişebilir.</p>
</section>
<section class="pan">
<h2>İl bazlı dağılım nasıl okunmalı? (Büyük şehir etkisi)</h2>
<p>Resmî istatistiklerde vergiler mal ve hizmetin tüketildiği ya da üretildiği ile göre değil, mükellefin bağlı olduğu <strong>vergi dairesi veya tahsilatı yapan saymanlığın</strong> bulunduğu ile göre kayda geçer. Çok sayıda büyük şirket merkezi, banka ve büyük gümrük idaresi bu illerde yer aldığından İstanbul, Kocaeli, Ankara ve İzmir gibi illerin toplam içindeki payı nüfus paylarının üzerinde görünür.</p>
</section>
<section class="pan">
<h2>Harita renklendirme ölçeği</h2>
<p>Tutar haritalarında (Tahakkuk ve Tahsilat) iller arasındaki büyüklük farkı çok yüksek olduğu için doğrusal ölçek yerine <strong>logaritmik (<code>ln(1 + x)</code>) ölçek</strong> kullanılır. Böylece İstanbul gibi çok büyük hacimli iller diğer 80 ili tek renge sıkıştırmaz. Eksi değerdeki iller mavi tonlarda, <code>0 ₺</code> olan iller nötr gri, verisi olmayan iller ise taramalı desenle gösterilir.</p>
</section>
<section class="pan" id="hakkinda">
<h2>Hakkında, iletişim ve gizlilik</h2>
<p>Bu siteyi <strong>Hüseyin Berat Özen</strong> hazırlamıştır. Türkiye Vergi Atlası resmî bir kurum sitesi değildir; verilerde farklılık olması hâlinde T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğünün resmî yayını esastır.</p>
<p>Veri hatası bildirimi, soru ve önerileriniz için: <a href="mailto:ohuseyinberat@gmail.com">ohuseyinberat@gmail.com</a></p>
<p><strong>Gizlilik:</strong> Bu site çerez ve ziyaretçi izleme aracı kullanmaz.</p>
</section>
</main>
<footer><div><span>Kaynak: <a href="{SOURCE}" target="_blank" rel="noopener noreferrer">T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü</a></span><span>Türkiye Vergi Atlası resmî bir kurum sitesi değildir.</span></div></footer>
</body>
</html>
"##
    ))
}

pub async fn get_methodology_page(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let pool = state.db_pool.clone();
    tokio::task::spawn_blocking(move || {
        let conn = pool
            .get()
            .map_err(|e| AppError::Internal(format!("Veritabanı bağlantısı alınamadı: {}", e)))?;
        render(&conn).map(Html)
    })
    .await
    .map_err(|e| AppError::Internal(format!("Tokio spawn_blocking hatası: {}", e)))?
}

#[cfg(test)]
mod tests {
    use super::render;
    use crate::db::init_pool;

    #[test]
    fn renders_methodology_with_and_without_data() {
        let tmp = tempfile::tempdir().unwrap();
        let pool = init_pool(&tmp.path().join("meto.db")).unwrap();
        let conn = pool.get().unwrap();

        // Boş veritabanında da 200 dönmeli
        let empty_html = render(&conn).unwrap();
        assert!(empty_html.starts_with("<!doctype html>"));
        assert_eq!(empty_html.matches("<h1").count(), 1);
        assert!(empty_html.contains("<h1>Metodoloji ve Veri Notları</h1>"));
        assert!(empty_html.contains(r#"<link rel="canonical" href="https://turkiye-vergi-atlasi.up.railway.app/metodoloji">"#));
        assert!(empty_html.contains(r#"<link rel="stylesheet" href="/il.css">"#));
        assert!(!empty_html.contains("/il.js"));
        assert!(!empty_html.to_lowercase().contains("csv"));
        assert!(empty_html.contains("Hüseyin Berat Özen"));
        assert!(empty_html.contains("ohuseyinberat@gmail.com"));
        assert!(empty_html.contains("çerez ve ziyaretçi izleme aracı kullanmaz"));
        let nav_end = empty_html.find("</nav>").unwrap();
        let nav_html = &empty_html[empty_html.find(r#"<nav aria-label="Konum">"#).unwrap()..nav_end];
        assert!(nav_html.contains(r#"<a class="git" href="/">Türkiye haritasına dön</a>"#));
        assert!(!empty_html.contains(r#"<p class="don">"#));

        // Veri varken dinamik dönem görünmeli
        conn.execute_batch(
            "INSERT INTO metadata_config (year, months_json, categories_json)
             VALUES (2026, '[\"Ocak\",\"Kasım\"]', '[]');
             INSERT INTO year_updates (year, updated_on)
             VALUES (2026, '2026-12-16');",
        )
        .unwrap();
        let filled_html = render(&conn).unwrap();
        assert!(filled_html.contains("Son veri: Kasım 2026 · Güncelleme: 16 Aralık 2026"));
        assert!(filled_html.contains("Kasım 2026"));
    }
}
