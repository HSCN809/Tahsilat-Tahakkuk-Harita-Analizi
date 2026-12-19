// Türkiye coğrafi bölgeleri ve il adı normalizasyonu — TEK kaynak.
// App.tsx ve Map.tsx buradan import eder.

// Backend province.rs PROVINCES ile aynı liste.
export const PROVINCES_BY_REGION: { [key: string]: string[] } = {
  'Marmara': [
    'Balıkesir', 'Bilecik', 'Bursa', 'Çanakkale', 'Edirne', 'İstanbul',
    'Kırklareli', 'Kocaeli', 'Sakarya', 'Tekirdağ', 'Yalova',
  ],
  'Ege': [
    'Afyonkarahisar', 'Aydın', 'Denizli', 'İzmir', 'Kütahya', 'Manisa',
    'Muğla', 'Uşak',
  ],
  'Akdeniz': [
    'Adana', 'Antalya', 'Burdur', 'Hatay', 'Isparta', 'Kahramanmaraş',
    'Mersin', 'Osmaniye',
  ],
  'İç Anadolu': [
    'Aksaray', 'Ankara', 'Çankırı', 'Eskişehir', 'Karaman', 'Kayseri',
    'Kırıkkale', 'Kırşehir', 'Konya', 'Nevşehir', 'Niğde', 'Sivas',
    'Yozgat',
  ],
  'Karadeniz': [
    'Amasya', 'Artvin', 'Bartın', 'Bayburt', 'Bolu', 'Çorum',
    'Düzce', 'Giresun', 'Gümüşhane', 'Karabük', 'Kastamonu', 'Ordu',
    'Rize', 'Samsun', 'Sinop', 'Tokat', 'Trabzon', 'Zonguldak',
  ],
  'Doğu Anadolu': [
    'Ağrı', 'Ardahan', 'Bingöl', 'Bitlis', 'Elazığ', 'Erzincan',
    'Erzurum', 'Hakkari', 'Iğdır', 'Kars', 'Malatya', 'Muş',
    'Tunceli', 'Van',
  ],
  'Güneydoğu Anadolu': [
    'Adıyaman', 'Batman', 'Diyarbakır', 'Gaziantep', 'Kilis', 'Mardin',
    'Siirt', 'Şanlıurfa', 'Şırnak',
  ],
};

/**
 * İl adını normalize eder: Türkçe karakterleri ASCII'ye çevirir,
 * boşluk/noktalama kaldırır, bilinen varyasyonları standart adlara eşler.
 * GeoJSON normalized adları ile backend il adlarını eşleştirmek için kullanılır.
 */
export const normalizeProvinceName = (name: string): string => {
  if (!name) return '';
  const normalized = name
    .toLowerCase()
    .replace(/ı/g, 'i')
    .replace(/ğ/g, 'g')
    .replace(/ü/g, 'u')
    .replace(/ş/g, 's')
    .replace(/ö/g, 'o')
    .replace(/ç/g, 'c')
    .replace(/[^a-z0-9]/g, '')
    .trim();

  // Bilinen varyasyon eşlemeleri (GeoJSON ile backend arasındaki farklar)
  if (normalized === 'urfa' || normalized === 'urdfa') return 'sanliurfa';
  if (normalized === 'kmaras' || normalized === 'maras') return 'kahramanmaras';
  if (normalized === 'elazi') return 'elazig';
  if (normalized === 'aksarat') return 'aksaray';
  if (normalized === 'izmit') return 'izmir'; // 2008 plaka 35 'izmit' olarak eşlenmiş
  if (normalized === 'kirikkalae') return 'kirikkale';
  if (normalized === 'mardim') return 'mardin';
  if (normalized === 'afyon') return 'afyonkarahisar';

  return normalized;
};

/** Bölge -> normalize edilmiş il adları */
export const REGIONS: { [key: string]: string[] } = Object.fromEntries(
  Object.entries(PROVINCES_BY_REGION).map(([region, names]) => [region, names.map(normalizeProvinceName)])
);

/**
 * Verilen il adına karşılık gelen coğrafi bölgeyi döndürür.
 */
export const findRegionForProvince = (provinceName: string): string | null => {
  const normalized = normalizeProvinceName(provinceName);
  for (const [region, provinces] of Object.entries(REGIONS)) {
    if (provinces.includes(normalized)) {
      return region;
    }
  }
  return null;
};

const DISPLAY_NAMES: Record<string, string> = Object.fromEntries(
  Object.values(PROVINCES_BY_REGION)
    .flat()
    .map((name) => [normalizeProvinceName(name), name])
);

/**
 * Ham kaynak veya GeoJSON il adını standart gösterim adına çevirir
 * (örn. "Afyon" / "Afyon_Karahisar" -> "Afyonkarahisar", "KMaraş" -> "Kahramanmaraş").
 */
export const formatProvinceName = (name: string): string =>
  DISPLAY_NAMES[normalizeProvinceName(name)] ?? name;
