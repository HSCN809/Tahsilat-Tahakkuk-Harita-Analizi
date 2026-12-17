// İl sayfalarının (/il/...) grafiği ve il seçicisi. Sayfanın HTML'ini backend province.rs üretir.
import './il.css';

const secici = document.querySelector<HTMLSelectElement>('#il-sec')!;
// Windows'ta ok tuşu kapalı listede seçimi anında değiştirir ve sayfadan çıkarır; önce liste açılsın.
secici.addEventListener('keydown', (e) => {
  if ((e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key.length === 1) && 'showPicker' in secici) {
    e.preventDefault();
    secici.showPicker();
  }
});
secici.addEventListener('change', () => location.assign(`/il/${secici.value}`));

type Yil = [yil: number, pay: number, oran: number, tahsilat: number, turkiyeOrani: number];
type Gorunum = 'share' | 'ratio' | 'col';

const kutu = document.querySelector<HTMLElement>('#grafik')!;
const not = document.querySelector<HTMLElement>('#grafik-not')!;
const dugmeler = document.querySelectorAll<HTMLButtonElement>('[data-g]');
const { il, birim, not: ekNot } = kutu.dataset;
const veri = JSON.parse(kutu.dataset.veri!) as Yil[];
const son = veri.length - 1;
const tr = (x: number, d: number) => x.toLocaleString('tr-TR', { minimumFractionDigits: d, maximumFractionDigits: d });
const payBasamak = veri[son][1] < 0.1 ? 3 : 2;

const GORUNUMLER = {
  share: { sutun: 1, not: 'İlin Türkiye vergi tahsilatındaki payı. Enflasyondan etkilenmez, yıllar karşılaştırılabilir.', yaz: (v: number) => `%${tr(v, payBasamak)}` },
  ratio: { sutun: 2, not: `Tahakkuk eden verginin ne kadarı tahsil edildi? Kırmızı çizgi ${il}, gri çizgi Türkiye.`, yaz: (v: number) => `%${tr(v, 1)}` },
  col: { sutun: 3, not: `${birim === 'milyar' ? 'Milyar' : 'Milyon'} ₺, o yılın parasıyla. Artışın büyük bölümü enflasyondan gelir.`, yaz: (v: number) => tr(v, v < 10 ? 1 : 0) },
} as const;

const YUKSEKLIK = 270;
const UST = 26;
const TABAN = YUKSEKLIK - 28;
let gorunum: Gorunum = 'share';

const ciz = () => {
  const genislik = kutu.clientWidth;
  if (!genislik) return;
  const { sutun, not: aciklama, yaz } = GORUNUMLER[gorunum];
  const adim = genislik / veri.length;
  const x = (j: number) => j * adim + adim / 2;
  // Kenardaki yazılar kutudan taşmasın diye içeri hizalanır.
  const yazi = (j: number, y: number, metin: string, sinif = '') => {
    const [hiza, yer] = j === 0 ? ['start', 0] : j === son ? ['end', genislik] : ['middle', x(j)];
    return `<text class="${sinif}" text-anchor="${hiza}" x="${yer}" y="${y}">${metin}</text>`;
  };
  let svg = '';

  if (gorunum === 'ratio') {
    const degerler = veri.flatMap((d) => [d[2], d[4]]);
    const alt = Math.floor((Math.min(...degerler) - 1) / 10) * 10;
    const ust = Math.ceil(Math.max(...degerler) / 10) * 10;
    const y = (v: number) => UST + ((ust - v) / (ust - alt)) * (TABAN - UST);
    const cizgi = (i: 2 | 4, renk: string, kalinlik: number) =>
      `<polyline points="${veri.map((d, j) => `${x(j)},${y(d[i])}`).join(' ')}" fill="none" stroke="${renk}" stroke-width="${kalinlik}"/>`;
    const aralik = ust - alt > 50 ? 20 : 10;
    for (let v = alt; v <= ust; v += aralik) {
      svg += `<line x2="${genislik}" y1="${y(v)}" y2="${y(v)}" stroke="#eae5da"/><text y="${y(v) - 4}">%${v}</text>`;
    }
    svg += cizgi(4, '#9aa0a6', 2) + cizgi(2, '#9e2a2b', 3);
    const altta = (j: number) => veri[j][2] < veri[j][4];
    const adYeri = Math.round(son / 4);
    svg += yazi(adYeri, y(veri[adYeri][4]) + (altta(adYeri) ? -9 : 20), 'Türkiye');
    svg += yazi(adYeri, y(veri[adYeri][2]) + (altta(adYeri) ? 20 : -9), il!, 'v ben');
    svg += `<circle cx="${x(son)}" cy="${y(veri[son][2])}" r="5" fill="#9e2a2b"/>`;
    const sonY = y(veri[son][2]);
    svg += yazi(son, sonY + (altta(son) && sonY + 22 < TABAN ? 22 : -12), yaz(veri[son][2]), 'v');
  } else {
    const enBuyuk = Math.max(...veri.map((d) => d[sutun]));
    const boy = (j: number) => Math.max((veri[j][sutun] / enBuyuk) * (TABAN - UST), 1);
    svg += veri
      .map((d, j) => `<rect x="${j * adim + adim * 0.12}" y="${TABAN - boy(j)}" width="${adim * 0.76}" height="${boy(j)}" fill="${j === son ? '#9e2a2b' : '#1b6b63'}"><title>${d[0]}: ${yaz(d[sutun])}</title></rect>`)
      .join('');
    // Değer yazısı komşu çubukların üstüne binmesin: yazının kapladığı en yüksek çubuğun üstüne konur.
    for (const j of gorunum === 'share' ? [0, son] : [son]) {
      const metin = yaz(veri[j][sutun]);
      const kapsam = Math.ceil((metin.length * 8) / adim); // 8: bir karakterin yaklaşık genişliği
      const komsular = veri.map((_, k) => k).filter((k) => Math.abs(k - j) < kapsam);
      svg += yazi(j, TABAN - Math.max(...komsular.map(boy)) - 7, metin, 'v');
    }
  }

  const sik = genislik > 700 ? 2 : 4;
  const yillar = genislik > 430 ? veri.map((_, j) => j).filter((j) => (son - j) % sik === 0) : [0, son >> 1, son];
  svg += yillar.map((j) => yazi(j, YUKSEKLIK - 8, String(veri[j][0]))).join('');
  not.textContent = [aciklama, ekNot].join(' ');
  kutu.innerHTML = `<svg role="img" aria-label="${aciklama} Rakamlar sayfanın altındaki tabloda.">${svg}</svg>`;
};

for (const dugme of dugmeler) {
  dugme.addEventListener('click', () => {
    gorunum = dugme.dataset.g as Gorunum;
    dugmeler.forEach((d) => d.setAttribute('aria-pressed', String(d === dugme)));
    ciz();
  });
}
new ResizeObserver(ciz).observe(kutu);
