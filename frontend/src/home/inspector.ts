import { formatCurrency, formatPercent, getRatioTone } from '../utils/format';
import { REGIONS, findRegionForProvince, formatProvinceName, normalizeProvinceName } from '../utils/provinces';
import type { ProvinceRecord } from '../types';
import { ICON_CHECK, ICON_MAP_PIN, ICON_X, escapeHtml } from './icons';

export interface InspectorState {
  selectedProvinces: string[];
  allRecords: ProvinceRecord[];
  nationalRatio: number | null;
  totalSelectableCount: number;
  compareMode: boolean;
}

export interface InspectorCallbacks {
  onRemoveProvince: (slug: string) => void;
  onSelectAllProvinces: () => void;
  onToggleCompareMode: () => void;
  onClearProvinces: () => void;
}

function formatDelta(delta: number): { text: string; toneClass: string } {
  const formatted = Math.abs(delta).toLocaleString('tr-TR', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  if (delta > 0.005) return { text: `+${formatted} puan`, toneClass: 'tone-high' };
  if (delta < -0.005) return { text: `-${formatted} puan`, toneClass: 'tone-low' };
  return { text: '0,00 puan', toneClass: '' };
}

function clampRatio(r: number): number {
  return Math.max(0, Math.min(100, r)) / 100;
}

function compareGuidanceHtml(compareMode: boolean, trailingHtml = ''): string {
  const text = compareMode
    ? 'Karşılaştırma modu açık: dokunduğunuz her il kıyaslamaya eklenir veya çıkarılır.'
    : `<span class="desktop-pointer-only">Çoklu il kıyaslaması için Karşılaştır modunu açın veya <kbd class="kbd-hint">Ctrl</kbd> + tıklama yapın.</span>` +
      `<span class="touch-only">Çoklu il kıyaslaması için Karşılaştır modunu açın.</span>`;
  const btnContent = compareMode ? `${ICON_CHECK('icon-14')}<span>Karşılaştırma Açık</span>` : 'Karşılaştır';
  const btn = `<button type="button" data-action="toggle-compare" aria-pressed="${compareMode}" class="btn-outline-sm">${btnContent}</button>`;
  if (trailingHtml) {
    return `<div class="compare-guidance compare-guidance-stacked"><p class="insp-text">${text}</p><div class="compare-guidance-actions">${btn}${trailingHtml}</div></div>`;
  }
  return `<div class="compare-guidance"><p class="insp-text">${text}</p>${btn}</div>`;
}

export class InspectorView {
  private el = document.getElementById('province-inspector')!;
  private callbacks: InspectorCallbacks;

  constructor(callbacks: InspectorCallbacks) {
    this.callbacks = callbacks;
    this.el.addEventListener('click', (e) => {
      const target = e.target as Element;
      const removeBtn = target.closest<HTMLButtonElement>('[data-remove-slug]');
      if (removeBtn?.dataset.removeSlug) {
        this.callbacks.onRemoveProvince(removeBtn.dataset.removeSlug);
        return;
      }
      const actionBtn = target.closest<HTMLButtonElement>('[data-action]');
      if (!actionBtn) return;
      const action = actionBtn.dataset.action;
      if (action === 'select-all') this.callbacks.onSelectAllProvinces();
      else if (action === 'clear') this.callbacks.onClearProvinces();
      else if (action === 'toggle-compare') this.callbacks.onToggleCompareMode();
    });
  }

  update(state: InspectorState): void {
    const recMap = new Map<string, ProvinceRecord>();
    for (const r of state.allRecords) recMap.set(normalizeProvinceName(r.province), r);

    const rankedAll = state.allRecords.filter((r) => r.ratio !== null).toSorted((a, b) => (b.ratio ?? 0) - (a.ratio ?? 0));
    const natRanks = new Map<string, number>();
    rankedAll.forEach((r, i) => natRanks.set(normalizeProvinceName(r.province), i + 1));

    const regionStats = new Map<string, { avgRatio: number | null; ranks: Map<string, number>; total: number }>();
    for (const [regionName, allowed] of Object.entries(REGIONS)) {
      const regRecs = state.allRecords.filter((r) => allowed.includes(normalizeProvinceName(r.province)));
      const rankedReg = regRecs.filter((r) => r.ratio !== null).toSorted((a, b) => (b.ratio ?? 0) - (a.ratio ?? 0));
      const ranks = new Map<string, number>();
      rankedReg.forEach((r, i) => ranks.set(normalizeProvinceName(r.province), i + 1));
      let acc = 0;
      let col = 0;
      for (const r of regRecs) {
        acc += r.accrual ?? 0;
        col += r.collection ?? 0;
      }
      regionStats.set(regionName, { avgRatio: acc > 0 ? (col / acc) * 100 : null, ranks, total: rankedReg.length });
    }

    const items = state.selectedProvinces
      .map((s) => {
        const record = recMap.get(s);
        if (!record) return null;
        const regionName = findRegionForProvince(record.province);
        const rs = regionName ? regionStats.get(regionName) : undefined;
        return {
          slug: s,
          record,
          regionName,
          nationalRank: natRanks.get(s) ?? null,
          nationalTotal: rankedAll.length,
          regionalRank: rs?.ranks.get(s) ?? null,
          regionalTotal: rs?.total ?? 0,
          regionalAvgRatio: rs?.avgRatio ?? null,
        };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);

    const allSelected = state.totalSelectableCount > 0 && items.length >= state.totalSelectableCount;

    if (items.length === 0) {
      this.el.classList.remove('has-selection');
      this.el.innerHTML =
        `<div class="insp-head-empty">` +
        `<div class="insp-title-row">${ICON_MAP_PIN()}<h2 class="insp-heading">İl İnceleme &amp; Kıyaslama</h2></div>` +
        `<button type="button" data-action="select-all"${state.totalSelectableCount === 0 ? ' disabled' : ''} class="btn-outline-sm">Hepsini Seç</button>` +
        `</div>` +
        `<p class="insp-text">Tekil inceleme için haritadan veya aşağıdaki il kütüğünden bir il seçin.</p>` +
        compareGuidanceHtml(state.compareMode);
      return;
    }

    this.el.classList.add('has-selection');

    if (items.length === 1) {
      const it = items[0];
      const name = formatProvinceName(it.record.province);
      const upper = escapeHtml(name.toLocaleUpperCase('tr-TR'));
      const ratio = it.record.ratio ?? 0;
      const tone = getRatioTone(ratio);
      const natDelta = state.nationalRatio !== null ? formatDelta(ratio - state.nationalRatio) : null;
      const regDelta = it.regionalAvgRatio !== null ? formatDelta(ratio - it.regionalAvgRatio) : null;
      const subtitle =
        (it.regionName ? `${escapeHtml(it.regionName)} Bölgesi` : 'Türkiye') +
        (it.nationalRank ? ` · Oran sırası: Türkiye ${it.nationalRank}/${it.nationalTotal}` : '') +
        (it.regionalRank && it.regionalTotal > 0 ? `, bölge ${it.regionalRank}/${it.regionalTotal}` : '');

      const regBar =
        it.regionalAvgRatio !== null && it.regionName
          ? `<div><div class="bar-head"><span>${escapeHtml(it.regionName)} Ortalaması</span><span class="tabular-nums"><strong>${formatPercent(it.regionalAvgRatio)}</strong>${regDelta ? ` <span class="${regDelta.toneClass}">(${regDelta.text})</span>` : ''}</span></div><div class="bar-track bar-track-sm"><div class="comparison-bar-fill bg-mid" style="transform:scaleX(${clampRatio(it.regionalAvgRatio)})"></div></div></div>`
          : '';
      const natBar =
        state.nationalRatio !== null
          ? `<div><div class="bar-head"><span>Türkiye Ortalaması</span><span class="tabular-nums"><strong>${formatPercent(state.nationalRatio)}</strong>${natDelta ? ` <span class="${natDelta.toneClass}">(${natDelta.text})</span>` : ''}</span></div><div class="bar-track bar-track-sm"><div class="comparison-bar-fill" style="background:#1E242B;transform:scaleX(${clampRatio(state.nationalRatio)})"></div></div></div>`
          : '';
      const cta = it.regionName
        ? `<a href="/il/${escapeHtml(it.slug)}" class="insp-cta">${escapeHtml(name)} sayfasını aç</a>`
        : '';

      this.el.innerHTML =
        `<div class="insp-head-single">` +
        `<div><h2 class="insp-single-title">${upper}</h2><p class="insp-sub tabular-nums">${subtitle}</p></div>` +
        `<div class="insp-actions">` +
        `<button type="button" data-action="select-all"${allSelected ? ' disabled' : ''} class="btn-outline-sm">Hepsini Seç</button>` +
        `<button type="button" data-remove-slug="${escapeHtml(it.slug)}" aria-label="Sabitlenen ili temizle" class="icon-btn-28">${ICON_X('icon-16')}</button>` +
        `</div></div>` +
        `<div class="insp-amounts">` +
        `<div><span class="insp-amount-label">Tahakkuk</span><span class="insp-amount-val tabular-nums">${formatCurrency(it.record.accrual)}</span></div>` +
        `<div><span class="insp-amount-label">Tahsilat</span><span class="insp-amount-val tabular-nums">${formatCurrency(it.record.collection)}</span></div>` +
        `</div>` +
        `<div class="insp-bars">` +
        `<div><div class="bar-head"><strong>İl Tahsilat Oranı</strong><strong class="${tone.textClass} tabular-nums">${formatPercent(ratio)}</strong></div><div class="bar-track"><div class="comparison-bar-fill ${tone.bgClass}" style="transform:scaleX(${clampRatio(ratio)})"></div></div></div>` +
        regBar + natBar +
        `</div>` +
        `<div class="compare-guidance-wrap">${compareGuidanceHtml(state.compareMode, cta)}</div>`;
      return;
    }

    const listHtml = items
      .map((it) => {
        const name = formatProvinceName(it.record.province);
        const upper = escapeHtml(name.toLocaleUpperCase('tr-TR'));
        const ratio = it.record.ratio ?? 0;
        const tone = getRatioTone(ratio);
        const natDelta = state.nationalRatio !== null ? formatDelta(ratio - state.nationalRatio) : null;
        const regDelta = it.regionalAvgRatio !== null ? formatDelta(ratio - it.regionalAvgRatio) : null;
        const sub =
          escapeHtml(it.regionName ?? 'Türkiye') +
          (it.nationalRank ? ` · Oran sırası: Türkiye ${it.nationalRank}` : '') +
          (it.regionalRank && it.regionalTotal > 0 ? `, bölge ${it.regionalRank}` : '');
        const marker =
          state.nationalRatio !== null
            ? `<span aria-hidden="true" class="bar-nat-marker" style="left:${Math.max(0, Math.min(100, state.nationalRatio))}%"></span>`
            : '';
        const deltas =
          regDelta || natDelta
            ? `<div class="insp-item-deltas tabular-nums">` +
              (regDelta && it.regionName && it.regionalAvgRatio !== null
                ? `<div class="insp-delta-row"><span>${escapeHtml(it.regionName)} Ort. (<strong>${formatPercent(it.regionalAvgRatio)}</strong>)</span><span class="${regDelta.toneClass} shrink-0">${regDelta.text}</span></div>`
                : '') +
              (natDelta && state.nationalRatio !== null
                ? `<div class="insp-delta-row"><span>Türkiye Ort. (<strong>${formatPercent(state.nationalRatio)}</strong>)</span><span class="${natDelta.toneClass} shrink-0">${natDelta.text}</span></div>`
                : '') +
              `</div>`
            : '';

        return (
          `<li class="insp-item">` +
          `<div class="insp-item-head">` +
          `<div class="truncate"><span class="insp-item-name truncate">${upper}</span><span class="insp-sub tabular-nums">${sub}</span></div>` +
          `<div class="insp-item-right"><span class="insp-item-ratio tabular-nums ${tone.textClass}">${formatPercent(ratio)}</span>` +
          `<button type="button" data-remove-slug="${escapeHtml(it.slug)}" aria-label="${escapeHtml(name)} ilini kıyaslamadan çıkar" class="icon-btn-28">${ICON_X('icon-16')}</button></div>` +
          `</div>` +
          `<div class="bar-track"><div class="comparison-bar-fill ${tone.bgClass}" style="transform:scaleX(${clampRatio(ratio)})"></div>${marker}</div>` +
          `<div class="insp-item-amounts tabular-nums">` +
          `<div class="insp-item-amt-row"><span>Tahakkuk:</span><strong>${formatCurrency(it.record.accrual)}</strong></div>` +
          `<div class="insp-item-amt-row"><span>Tahsilat:</span><strong>${formatCurrency(it.record.collection)}</strong></div>` +
          `</div>` +
          deltas +
          `</li>`
        );
      })
      .join('');

    this.el.innerHTML =
      `<div class="insp-head-multi">` +
      `<h2 class="insp-heading tabular-nums">İl Kıyaslama (${items.length} İl)</h2>` +
      `<div class="insp-actions">` +
      `<button type="button" data-action="select-all"${allSelected ? ' disabled' : ''} class="btn-outline-sm">Hepsini Seç</button>` +
      `<button type="button" data-action="clear" class="btn-outline-sm">Temizle</button>` +
      `</div></div>` +
      `<ul class="insp-list">${listHtml}</ul>` +
      `<div class="compare-guidance-wrap">${compareGuidanceHtml(state.compareMode)}</div>`;
  }
}
