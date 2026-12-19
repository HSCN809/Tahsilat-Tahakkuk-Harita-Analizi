export interface CategorySummaryMeta {
  title: string;
  heading: string;
  description: string;
  isTotalTax: boolean;
}

const OUTLINE_PREFIX_RE = /^(?:[ivxIVX]+-\s*|[0-9]+\.\s*|[a-zA-ZçğıöşüÇĞİÖŞÜ]\)\s*)/;

const GENERIC_FALLBACK_DESCRIPTION =
  'Muhasebat Genel Müdürlüğü bütçe sınıflandırmasında yer alan bu gelir kaleminin illere göre tahakkuk ve tahsilat dağılımını gösterir.';

export function normalizeCategoryKey(rawName: string): string {
  return rawName
    .trim()
    .replace(/\u0307/g, '')
    .replace(OUTLINE_PREFIX_RE, '')
    .replace(/\s+/g, ' ')
    .replace(/İ/g, 'i')
    .replace(/I/g, 'ı')
    .toLocaleLowerCase('tr-TR')
    .replace(/\(ı([iv]*(?:-[abc])?)\)/g, '(i$1)')
    .trim();
}

const TITLE_TOKEN_REPLACEMENTS: Array<[RegExp, string]> = [
  [/\bKdv\b/g, 'KDV'],
  [/\bÖtv\b/g, 'ÖTV'],
  [/\bGsm\b/g, 'GSM'],
  [/\bKi\u0307t\b/g, 'KİT'],
  [/\bKit\b/g, 'KİT'],
  [/\bİdt\b/g, 'İDT'],
  [/\bS\.k\./gi, 'S.K.'],
  [/\(Ii\)/g, '(II)'],
  [/\(Iii-A\)/g, '(III-A)'],
  [/\(Iii-B\)/g, '(III-B)'],
  [/\(Iii-C\)/g, '(III-C)'],
  [/\(Iv\)/g, '(IV)'],
  [/\bVe\b/g, 've'],
  [/\bIle\b/g, 'ile'],
  [/\bİle\b/g, 'ile'],
  [/\bVeya\b/g, 'veya'],
];

export function cleanCategoryTitle(rawName: string): string {
  let title = rawName
    .trim()
    .replace(OUTLINE_PREFIX_RE, '')
    .replace(/\s+/g, ' ')
    .trim();

  if (title.startsWith('Iii-')) title = title.slice(4);
  else if (title.startsWith('Vi-')) title = title.slice(3);

  for (const [pattern, replacement] of TITLE_TOKEN_REPLACEMENTS) {
    title = title.replace(pattern, replacement);
  }
  return title;
}

const EXACT_DESCRIPTIONS: Record<string, string> = {
  // 2026 güncel 98 kalem
  'genel bütçe gelirleri':
    'Vergiler, harçlar, para cezaları, kira ve satış gelirleri dahil merkezi bütçenin tüm gelirlerinin toplamıdır.',
  'vergi gelirleri':
    'Devletin gelir, harcama, servet ve dış ticaretten topladığı tüm vergilerin toplamını gösterir.',
  'gelir ve kazanç üzerinden alınan vergiler':
    'Bireylerin ve şirketlerin elde ettiği gelir, ücret ve kârlar üzerinden alınan tüm vergilerin toplamıdır.',
  'gelir vergisi':
    'Gerçek kişilerin maaş, ticari kazanç, kira ve serbest meslek gibi gelirleri üzerinden ödediği vergidir.',
  'beyana dayanan gelir vergisi':
    'Kişilerin yıllık beyanname vererek bildirdiği ticari, mesleki veya kira gelirleri üzerinden hesaplanan vergidir.',
  'basit usulde gelir vergisi':
    'Küçük esnaf ve sanatkârlar için uygulanan sadeleştirilmiş gelir vergisidir.',
  'gelir vergisi tevkifatı':
    'Maaş, kira ve benzeri ödemeler yapılırken kaynağında kesilerek devlete yatırılan gelir vergisidir.',
  'gelir geçici vergisi':
    'Esnaf ve serbest meslek sahiplerinin yıl sonunu beklemeden üçer aylık dönem kârları üzerinden peşin ödediği vergidir.',
  'kurumlar vergisi':
    'Şirketlerin ve diğer tüzel kişilerin bir yıllık safi kazancı üzerinden ödediği vergilerin toplamıdır.',
  'beyana dayanan kurumlar vergisi':
    'Şirketlerin yıllık kurumlar vergisi beyannamesi ile bildirdikleri kâr üzerinden hesaplanan vergidir.',
  'kurumlar vergisi tevkifatı':
    'Şirketlere yapılan bazı ödemelerden veya kâr dağıtımlarından kaynağında kesilerek yatırılan kurumlar vergisidir.',
  'kurumlar geçici vergisi':
    'Şirketlerin yıl sonunu beklemeden üçer aylık dönemlerde elde ettikleri kâr üzerinden peşin ödediği kurumlar vergisidir.',
  '7440 sayılı kanunun 10. maddesinin 27. fıkrası uyarınca tahsil edilen ek vergi':
    '7440 sayılı Kanun kapsamında şirketlerin belirli indirim ve istisnaları üzerinden bir defalık alınan ek vergidir.',
  '7440 s.k.10.md.27.fıkrası uy.tahsil edilen ek kurumlar vergisi':
    '7440 sayılı Kanun kapsamında şirketlerin belirli indirim ve istisnaları üzerinden bir defalık alınan ek kurumlar vergisidir.',
  'yerel asgari tamamlayıcı kurumlar vergisi':
    'Çok uluslu büyük şirketlerin Türkiye’deki kazançlarının asgari vergi oranına tamamlanması için alınan vergidir.',
  'küresel asgari tamamlayıcı kurumlar vergisi':
    'Çok uluslu büyük şirket gruplarının küresel ölçekte düşük vergilendirilen kazançları üzerinden alınan tamamlayıcı vergidir.',
  'mülkiyet üzerinden alınan vergiler':
    'Araç, değerli konut ve miras gibi mal varlığı unsurları üzerinden alınan vergilerin toplamıdır.',
  'veraset ve intikal vergisi':
    'Miras yoluyla veya karşılıksız (hibe, çekiliş vb.) edinilen mal ve paralar üzerinden alınan vergidir.',
  'motorlu taşıtlar vergisi':
    'Otomobil, motosiklet ve diğer motorlu taşıt sahiplerinin her yıl düzenli olarak ödediği vergidir.',
  '7456 sayılı kanun kapsamında alınan ek motorlu taşıt vergisi':
    '7456 sayılı Kanun ile motorlu taşıt sahiplerinden bir defaya mahsus alınan ek araç vergisidir.',
  'değerli konut vergisi':
    'Belirlenen değer sınırının üzerindeki mesken niteliğindeki yüksek değerli konutlardan alınan vergidir.',
  'dahilde alınan mal ve hizmet vergileri':
    'Yurt içindeki alışveriş, tüketim ve hizmetlerden alınan KDV, ÖTV, BSMV ve benzeri vergilerin toplamıdır.',
  'dahilde alınan katma değer vergisi':
    'Yurt içinde satılan mal ve hizmetlerin bedeli üzerinden alınan Katma Değer Vergisi (KDV) toplamıdır.',
  'beyana dayanan kdv':
    'İşletmelerin aylık KDV beyannameleri ile bildirdikleri satış ve indirim farkı üzerinden ödedikleri vergidir.',
  'tevkif suretiyle kesilen kdv':
    'Bazı mal ve hizmet alımlarında alıcı tarafından KDV’nin bir kısmının doğrudan vergi dairesine yatırılmasıyla alınan vergidir.',
  'özel tüketim vergisi':
    'Akaryakıt, araç, tütün, alkol ve belirli dayanıklı tüketim mallarından alınan Özel Tüketim Vergisi (ÖTV) toplamıdır.',
  'petrol ve doğalgaz ürünleri (i)':
    'Benzin, motorin, LPG ve doğalgaz gibi enerji ürünlerinden alınan Özel Tüketim Vergisi’dir (ÖTV I sayılı liste).',
  'motorlu taşıtlar (ii)':
    'Sıfır otomobil ve diğer motorlu taşıtların alımında alınan Özel Tüketim Vergisi’dir (ÖTV II sayılı liste).',
  'alkollü içkiler (iii-a)':
    'Alkollü içeceklerden alınan Özel Tüketim Vergisi’dir (ÖTV III-A sayılı liste).',
  'tütün mamülleri (iii-b)':
    'Sigara ve diğer tütün ürünlerinden alınan Özel Tüketim Vergisi’dir (ÖTV III-B sayılı liste).',
  'kolalı gazozlar (iii-c)':
    'Kolalı ve gazlı içeceklerden alınan Özel Tüketim Vergisi’dir (ÖTV III-C sayılı liste).',
  'dayanıklı tüketim ve diğer mallar (iv)':
    'Beyaz eşya, elektronik ve lüks nitelikli belirli tüketim mallarından alınan Özel Tüketim Vergisi’dir (ÖTV IV sayılı liste).',
  'banka ve sigorta muameleleri vergisi':
    'Banka, sigorta şirketi ve finans kuruluşlarının kredi faizi, komisyon ve sigorta işlemleri üzerinden ödediği vergidir.',
  'şans oyunları vergisi':
    'Şans oyunları, bahis ve piyango faaliyetlerinden elde edilen hasılat üzerinden alınan vergidir.',
  'özel iletişim vergisi':
    'Cep telefonu, sabit hat ve internet gibi haberleşme hizmetlerinden alınan vergidir.',
  'dijital hizmet vergisi':
    'Büyük dijital platformların Türkiye’de sunduğu reklam, içerik ve aracılık hizmetlerinden alınan vergidir.',
  'konaklama vergisi':
    'Otel, motel ve benzeri konaklama tesislerinde sunulan geceleme hizmetleri üzerinden alınan vergidir.',
  'dahilde alınan diğer mal ve hizmet vergileri':
    'Yurt içinde alınan ve ana başlıklar dışında kalan diğer tüketim ve hizmet vergileridir.',
  'uluslararası ticaret ve muamelelerden alınan vergiler':
    'İthalat ve gümrük işlemleri sırasında alınan tüm vergilerin toplamıdır.',
  'gümrük vergileri':
    'Yurt dışından getirilen ürünlerin gümrükten geçişi sırasında uygulanan vergidir.',
  'ithalde alınan katma değer vergisi':
    'Yurt dışından ithal edilen mal ve hizmetler üzerinden gümrükte alınan KDV’dir.',
  'diğer dış ticaret gelirleri':
    'Gümrük vergisi ve ithalde alınan KDV dışındaki diğer dış ticaret kaynaklı vergi gelirleridir.',
  'damga vergisi':
    'Sözleşme, makbuz, kira kontratı ve resmi kâğıtların düzenlenmesi sırasında alınan vergidir.',
  'harçlar':
    'Tapu, noter, yargı, pasaport ve ehliyet gibi resmi kamu hizmetleri karşılığında alınan bedellerdir.',
  'başka yerde sınıflandırılmayan diğer vergiler':
    'Ana vergi gruplarının dışında kalan küçük ve çeşitli vergi gelirlerinin toplamıdır.',
  'teşebbüs ve mülkiyet gelirleri':
    'Devletin mal ve hizmet satışları, kira gelirleri ve kamu işletmelerinden elde ettiği gelirlerin toplamıdır.',
  'mal ve hizmet satış gelirleri':
    'Kamu kurumlarının değerli kâğıt, mal ve çeşitli hizmet sunumundan elde ettiği gelirlerdir.',
  'mal satış gelirleri':
    'Devletin değerli kâğıtlar ve diğer kamu mallarının satışından elde ettiği gelirlerdir.',
  'banka çekleri değerli kağıt bedelleri':
    'Bankaların her bir çek yaprağı için tahsil edip devlete aktardığı değerli kâğıt bedelidir.',
  'diğer değerli kağıt bedelleri':
    'Pasaport, sürücü belgesi, noter kâğıdı ve benzeri resmi belgelerin satış bedelleridir.',
  'hizmet gelirleri':
    'Kamu kurumlarının sunduğu çeşitli idari ve teknik hizmetler karşılığında aldığı ücretlerdir.',
  'diğer hizmet gelirleri':
    'Ana başlıklar dışında kalan çeşitli kamu hizmetlerinden sağlanan ücret gelirleridir.',
  'hizmet sunumu karşılığı alınan gelirler':
    'Kamu idarelerinin doğrudan sunduğu hizmetler karşılığında tahsil ettiği gelirlerdir.',
  'kurumlar karları':
    'Kamu kurumları ve döner sermayeli işletmelerin kârlarından bütçeye aktarılan payların toplamıdır.',
  'döner sermayeler':
    'Üniversite, hastane ve benzeri kamu döner sermaye işletmelerinden bütçeye aktarılan paylardır.',
  'diğer kurumlar karları':
    'Döner sermayeler dışındaki kamu kurumlarının kârlarından bütçeye aktarılan tutarlardır.',
  'kira gelirleri':
    'Devlete ait bina, arazi ve diğer varlıkların kiralanmasından elde edilen gelirlerin toplamıdır.',
  'taşınmaz kiraları':
    'Hazineye ait bina, arsa, arazi ve lojman gibi taşınmazların kiralanmasından alınan bedellerdir.',
  'taşınır kiraları ve ön izin,irtifak hakkı ve kullanma izni gel.':
    'Kamu varlıklarının kiralanması, kullanma izni ve irtifak hakkı tahsisinden sağlanan gelirlerdir.',
  'diğer teşebbüs ve mülkiyet gelirleri':
    'Kira, satış ve kurum kârları dışında kalan diğer kamu mülkiyet ve teşebbüs gelirleridir.',
  'faizler, paylar ve cezalar':
    'Gecikme faizleri, kurum payları ve para cezalarından oluşan bütçe gelirlerinin toplamıdır.',
  'faiz gelirleri':
    'Vergi gecikme faizleri ile devletin borç verme ve mevduat işlemlerinden kazandığı faizlerin toplamıdır.',
  'borç verme işlemlerinden kaynaklanan faizler':
    'Devletin verdiği borçlar ve krediler karşılığında elde ettiği faiz gelirleridir.',
  'vergi, resim ve harç gecikme faizleri':
    'Süresinde ödenmeyen vergi, resim ve harçlara uygulanan gecikme faizleridir.',
  'diğer faizler':
    'Vergi gecikme faizi ve borç verme dışındaki diğer faiz gelirleridir.',
  'kişi ve kurumlardan alınan paylar':
    'Yasal düzenlemelerle çeşitli fon, kurum ve işletmelerden bütçeye aktarılan payların toplamıdır.',
  'devlet payları':
    'Kamu kaynaklı belirli gelirlerden doğrudan merkezi bütçeye ayrılan devlet paylarıdır.',
  'genel bütçeli idarelere ait paylar':
    'Çeşitli fon ve kesintilerden genel bütçeli kurumlara aktarılan payların toplamıdır.',
  'tasfiye edilen fon gelirleri':
    'Kapatılan kamu fonlarından devredilerek bütçeye aktarılan gelir ve alacaklardır.',
  'ithalatta kaynak kullanımı destekleme fonu kesintisi':
    'Vadeli ithalat işlemlerinde uygulanan KKDF kesintisinden elde edilen gelirdir.',
  'kaynak kullanımı destekleme fonu kesintisi':
    'Tüketici kredileri ve belirli finansman işlemlerinden alınan KKDF kesintisidir.',
  'diğerlerinden alınan paylar':
    'Sayılan özel fon ve kurum payları dışında kalan diğer yasal pay gelirleridir.',
  'düzenleyici ve denetleyici kurumlardan alınan paylar':
    'SPK, BDDK, EPDK gibi düzenleyici kurulların gelirlerinden bütçeye aktarılan paylardır.',
  'gsm işletmelerinden alınan hazine payları':
    'Mobil iletişim operatörlerinin brüt satışları üzerinden Hazine’ye ödediği paylardır.',
  'elektronik haberleşme sekt. ilişk. ar.gel. ve eğ. faal. payı':
    'Elektronik haberleşme sektöründen Ar-Ge ve eğitim faaliyetleri için alınan yasal paydır.',
  'para cezaları':
    'Yargı, idari işlemler ve vergi ihlalleri nedeniyle kesilen tüm para cezalarının toplamıdır.',
  'yargı para cezaları':
    'Mahkemeler tarafından hükmedilen adli para cezalarından tahsil edilen tutarlardır.',
  'idari para cezaları':
    'Trafik cezaları dahil kamu kurumlarının kestiği idari para cezalarıdır.',
  'vergi cezaları':
    'Vergi ziyaı, usulsüzlük ve özel usulsüzlük nedeniyle kesilen cezalardır.',
  'diğer para cezaları':
    'Yargı, idari ve vergi cezaları dışında kalan diğer para cezalarıdır.',
  'diğer çeşitli gelirler':
    'Faiz, pay ve para cezaları dışında kalan çeşitli bütçe gelirlerini kapsar.',
  'sermaye gelirleri':
    'Devlete ait taşınmaz, taşınır ve diğer varlıkların satışından elde edilen gelirlerin toplamıdır.',
  'taşınmaz satış gelirleri':
    'Hazineye ait arsa, arazi, bina ve lojman satışlarından elde edilen gelirlerdir.',
  'taşınır satış gelirleri':
    'Kamuya ait araç, makine ve diğer taşınır malların satışından sağlanan gelirlerdir.',
  'diğer sermaye satış gelirleri':
    'Taşınır ve taşınmaz satışları dışındaki diğer varlık satış gelirleridir.',
  'alınan bağışlar ve yardımlar ıle özel gelirler':
    'Bağış, yardım ve belirli hizmetlere tahsis edilmiş özel gelirlerin toplamıdır.',
  'alınan bağışlar ve yardımlar ile özel gelirler':
    'Bağış, yardım ve belirli hizmetlere tahsis edilmiş özel gelirlerin toplamıdır.',
  'yurt dışından alınan bağış ve yardımlar':
    'Yabancı ülke ve uluslararası kuruluşlardan sağlanan hibe ve yardımlardır.',
  'özel gelirler':
    'Yasa gereği yalnızca belirli kamu hizmetlerinde kullanılmak üzere toplanan gelirlerdir.',
  'diğer özel gelirler':
    'Ana özel gelir başlıkları dışındaki çeşitli özel amaçlı gelirlerdir.',
  'yol köprü ve tünel ücret gelirleri':
    'Otoyol, köprü ve tünellerin geçiş ücretlerinden bütçeye aktarılan gelirlerdir.',
  'çıraklık, mesleki ve teknik eğitim gelirleri':
    'Mesleki ve teknik eğitim hizmetlerini desteklemek amacıyla ayrılan gelirlerdir.',
  '6111 s.k. kapsamında tahsil olunan özel tüketim vergileri':
    '6111 sayılı yapılandırma kanunu kapsamında taksitle tahsil edilen geçmiş dönem ÖTV alacaklarıdır.',
  '6736 s.k. kapsamında tahsil olunan özel tüketim vergileri':
    '6736 sayılı yapılandırma kanunu kapsamında tahsil edilen geçmiş dönem ÖTV alacaklarıdır.',
  '7332 sayılı kanun kapsamında tahsil olunan özel tüketim vergileri':
    '7332 sayılı yapılandırma kanunu kapsamında tahsil edilen geçmiş dönem ÖTV alacaklarıdır.',
  '7740 sayılı kanun kapsamında tahsil olunan özel tüketim vergileri':
    '7740 sayılı kanun kapsamında tahsil edilen geçmiş dönem ÖTV alacaklarıdır.',
  'alacaklardan tahsilat':
    'Devletin geçmiş yıllardan kalan veya devredilen alacaklarından yaptığı tahsilatların toplamıdır.',
  'kit ve kamu bankaları gelirleri':
    'Kamu İktisadi Teşebbüsleri ve kamu bankalarından bütçeye aktarılan gelir ve kâr paylarıdır.',
  'hazine portföyü ve iştirak gelirleri':
    'Hazinenin ortak olduğu şirket ve portföy yatırımlarından elde ettiği gelirlerdir.',

  // Önemli çok yıllı geçmiş dönem (2004–2025) kalemleri
  '7143 sayılı kanun kapsamında tahsil olunan ötv':
    '7143 sayılı yapılandırma kanunu kapsamında tahsil edilen geçmiş dönem ÖTV alacaklarıdır.',
  'eğitim özel geliri (4306 s.k.)':
    '4306 sayılı Kanun kapsamında kesintisiz temel eğitim yatırımları için toplanan özel gelirdir.',
  "kit ve idt'lerden sağlanan gelirler":
    'Kamu İktisadi Teşebbüsleri ve İktisadi Devlet Teşekküllerinden bütçeye aktarılan gelirlerdir.',
  'evrensel hizmet gelirleri':
    'Elektronik haberleşme ve posta hizmetlerinin ülke geneline yayılması için alınan yasal paydır.',
  'telekom hisse satış geliri':
    'Türk Telekom hisse satışından bütçeye aktarılan özelleştirme geliridir.',
  'borçlanma senedi geçmiş gün faizleri ve pirimli satış gelirli':
    'Devlet tahvili ve hazine bonosu ihraçlarından elde edilen faiz ve primli satış geliridir.',
  'vergi dışı gelirler':
    'Vergiler dışında kalan harç, ceza, kira, faiz ve satış gibi kamu gelirlerinin toplamıdır.',
  'trafik para cezaları':
    'Trafik kurallarının ihlali nedeniyle kesilen ve tahsil edilen para cezalarıdır.',
  'ecrimisil gelirleri':
    'Hazineye ait taşınmazların izinsiz kullanımı karşılığında alınan tazminat bedelidir.',
  'yurt dışı bedelli askerlik gelirleri':
    'Yurt dışında yaşayan vatandaşların dövizle askerlik uygulamasından elde edilen gelirlerdir.',
  'para basımı gelirleri':
    'Darphane tarafından yapılan madeni para basımından doğan bütçe geliridir.',
  'lojman kira gelirleri':
    'Kamu konutlarında (lojman) oturan personelden tahsil edilen kira bedelleridir.',
  'lojman satış gelirleri':
    'Kamu lojmanlarının satışından elde edilen gelirlerdir.',
  'köprü geçiş ücretleri':
    'Devlet işletmesindeki köprülerden alınan geçiş ücretleridir.',
  'yol ve tünel geçiş ücreti':
    'Otoyol ve tünellerden tahsil edilen geçiş ücretleridir.',
  'kambiyo vergileri':
    'Döviz ve kambiyo işlemleri üzerinden alınan vergilerdir.',
  'kambiyo gelirleri':
    'Döviz ve kambiyo işlemlerinden elde edilen kamu gelirleridir.',
  'ihracat vergisi':
    'Yurt dışına ihraç edilen belirli ürünlerden alınan vergidir.',
  'ithalat vergisi':
    'Yurt dışından ithal edilen mallardan gümrükte alınan vergidir.',
  'ithalat vergileri':
    'Yurt dışından ithal edilen mallardan gümrükte alınan vergilerin toplamıdır.',
  'enerji dağıtım ve santralları devri geliri':
    'Enerji dağıtım varlıkları ve santral devirlerinden bütçeye aktarılan gelirlerdir.',
  "türk telekom aş.'den":
    'Türk Telekom A.Ş. tarafından bütçeye aktarılan pay ve gelirlerdir.',
  "türkiye elektrik dağıtım a.ş.'den":
    'TEDAŞ tarafından bütçeye aktarılan pay ve gelirlerdir.',
  "devlet hava meydanları işletmeleri genel müdürlüğü'nden":
    'DHMİ tarafından bütçeye aktarılan pay ve gelirlerdir.',
};

const KEYWORD_FALLBACKS: Array<[RegExp, string]> = [
  [/ötv|özel tüketim/, 'Belirli tüketim mallarından alınan Özel Tüketim Vergisi (ÖTV) kalemidir.'],
  [/satış|sabit sermaye|maddi olmayan varlık|stok/, 'Kamu varlıklarının satışından elde edilen gelir kalemidir.'],
  [/kira|menkul/, 'Devlete ait varlıkların kiralanmasından sağlanan kira geliridir.'],
  [/bağış|yardım/, 'Kamu bütçesine aktarılan bağış ve yardım geliridir.'],
  [/ceza/, 'Yasal ihlaller nedeniyle kesilen para cezalarından elde edilen gelirdir.'],
  [/faiz|ikraz|gecikme zam/, 'Gecikme veya borç verme işlemlerinden elde edilen faiz geliridir.'],
  [/fon|pay/, 'Yasal düzenlemeler kapsamında kurum veya fonlardan bütçeye aktarılan paydır.'],
  [/özel gelir/, 'Belirli kamu hizmetlerine tahsis edilen özel gelir kalemidir.'],
  [/uluslararası|dış ticaret|ithalat|ihracat/, 'Dış ticaret ve gümrük işlemlerinden alınan vergi veya gelirdir.'],
  [/alacak/, 'Geçmiş dönem kamu alacaklarından yapılan tahsilat kalemidir.'],
  [/değerli kağıt/, 'Resmi belge ve değerli kâğıtların satışından elde edilen gelirdir.'],
  [/döner sermaye/, 'Kamu döner sermaye işletmelerinden bütçeye aktarılan gelirdir.'],
  [/mülkiyet|servet|gayrimenkul|arazi/, 'Mal varlığı ve taşınmaz mülkiyeti üzerinden alınan vergi veya gelirdir.'],
  [/gelir, ?kar|sermaye kazanc/, 'Gelir, kâr ve sermaye kazançları üzerinden alınan vergi kalemidir.'],
  [/mal ve hizmet|idari harç|hizmet/, 'Mal, hizmet veya idari işlemler üzerinden alınan vergi ve ücret kalemidir.'],
  [/vergi dışı/, 'Vergiler dışındaki çeşitli kamu gelirlerini kapsayan bütçe kalemidir.'],
  [/vergi/, 'Muhasebat Genel Müdürlüğü sınıflandırmasında yer alan bir vergi kalemidir.'],
];

export function getCategorySummaryMeta(rawName: string): CategorySummaryMeta {
  const key = normalizeCategoryKey(rawName);
  const title = cleanCategoryTitle(rawName);
  const isTotalTax = key === 'vergi gelirleri';
  const heading = isTotalTax ? 'Hangi il ne kadar vergi ödüyor?' : `${title} — İllere göre dağılım`;

  let description = EXACT_DESCRIPTIONS[key];
  if (!description) {
    for (const [pattern, text] of KEYWORD_FALLBACKS) {
      if (pattern.test(key)) {
        description = text;
        break;
      }
    }
  }
  if (!description) {
    description = GENERIC_FALLBACK_DESCRIPTION;
  }

  return { title, heading, description, isTotalTax };
}
