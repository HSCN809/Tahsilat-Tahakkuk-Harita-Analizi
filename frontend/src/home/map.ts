import { formatCurrency, formatPercent, getRatioTone } from '../utils/format';
import { REGIONS, formatProvinceName, normalizeProvinceName } from '../utils/provinces';
import type { MapType, ProvinceRecord } from '../types';
import { ICON_CHECK, escapeHtml } from './icons';

const DEFAULT_VIEWBOX = '2 11 797 338';
const EPS = 1e-6;
const COLOR_LOW: [number, number, number] = [158, 42, 43];
const COLOR_MID: [number, number, number] = [201, 162, 94];
const COLOR_HIGH: [number, number, number] = [27, 107, 99];
const COLOR_NEG_LIGHT: [number, number, number] = [143, 164, 190];
const COLOR_NEG_DEEP: [number, number, number] = [43, 76, 126];
const COLOR_ZERO = '#B5AEA0';
const FILL_NO_DATA = 'url(#map-nodata-pattern)';
const trCollator = new Intl.Collator('tr-TR', { sensitivity: 'base' });
const SVG_NS = 'http://www.w3.org/2000/svg';

function interpolateColor(c1: [number, number, number], c2: [number, number, number], factor: number): string {
  const f = Math.max(0, Math.min(1, factor));
  const r = Math.round(c1[0] + f * (c2[0] - c1[0]));
  const g = Math.round(c1[1] + f * (c2[1] - c1[1]));
  const b = Math.round(c1[2] + f * (c2[2] - c1[2]));
  return `rgb(${r}, ${g}, ${b})`;
}

export interface MapState {
  records: ProvinceRecord[];
  mapType: MapType;
  selectedRegion: string;
  selectedProvinces: string[];
  compareMode: boolean;
}

export interface MapCallbacks {
  onMapTypeChange: (type: MapType) => void;
  onSelectProvince: (slug: string, multi: boolean) => void;
  onToggleCompareMode: () => void;
  onClearProvinces: () => void;
}

export class MapView {
  private svg = document.getElementById('map-svg') as unknown as SVGSVGElement;
  private pathsGroup = document.getElementById('map-paths') as unknown as SVGGElement;
  private overlaysGroup = document.getElementById('map-overlays') as unknown as SVGGElement;
  private canvas = document.getElementById('map-canvas')!;
  private tooltip = document.getElementById('map-province-tooltip')!;
  private heading = document.getElementById('map-heading')!;
  private badge = document.getElementById('map-selection-badge')!;
  private badgeSr = document.getElementById('map-selection-sr')!;
  private badgeText = document.getElementById('map-selection-text')!;
  private compareBtn = document.getElementById('map-compare-btn')!;
  private hint = document.getElementById('map-interaction-hint')!;
  private mobileSelect = document.getElementById('map-mobile-province-select') as HTMLSelectElement;
  private mobileLabel = document.getElementById('map-mobile-picker-label')!;
  private legendTitle = document.getElementById('map-legend-title')!;
  private legendMin = document.getElementById('map-legend-min')!;
  private legendMax = document.getElementById('map-legend-max')!;
  private legendScale: HTMLElement | null = null;
  private legendBar: HTMLElement | null = null;
  private legendZero: HTMLElement | null = null;
  private legendSwatches: HTMLElement | null = null;
  private swatchNeg: HTMLElement | null = null;
  private swatchZero: HTMLElement | null = null;
  private swatchNoData: HTMLElement | null = null;
  private metricButtons = Array.from(document.querySelectorAll<HTMLButtonElement>('[data-map-type]'));
  private pathBySlug = new Map<string, SVGPathElement>();

  private cachedBounds: DOMRect | null = null;
  private recordsMap = new Map<string, ProvinceRecord>();
  private hoveredSlug: string | null = null;
  private focusedSlug: string | null = null;
  private state: MapState = {
    records: [],
    mapType: 'tahsilat',
    selectedRegion: 'Tüm Ülke',
    selectedProvinces: [],
    compareMode: false,
  };
  private callbacks: MapCallbacks;

  constructor(callbacks: MapCallbacks) {
    this.callbacks = callbacks;
    this.pathsGroup.querySelectorAll<SVGPathElement>('path[data-slug]').forEach((el) => {
      const s = el.dataset.slug;
      if (s) this.pathBySlug.set(s, el);
    });
    this.ensureNoDataPattern();
    this.ensureLegendDom();
    this.bindEvents();
  }

  private ensureNoDataPattern(): void {
    if (this.svg.querySelector('#map-nodata-pattern')) return;
    const defs = document.createElementNS(SVG_NS, 'defs');
    const pattern = document.createElementNS(SVG_NS, 'pattern');
    pattern.setAttribute('id', 'map-nodata-pattern');
    pattern.setAttribute('width', '6');
    pattern.setAttribute('height', '6');
    pattern.setAttribute('patternUnits', 'userSpaceOnUse');
    pattern.setAttribute('patternTransform', 'rotate(45)');

    const rect = document.createElementNS(SVG_NS, 'rect');
    rect.setAttribute('width', '6');
    rect.setAttribute('height', '6');
    rect.setAttribute('fill', '#EFECE4');

    const line = document.createElementNS(SVG_NS, 'line');
    line.setAttribute('x1', '0');
    line.setAttribute('y1', '0');
    line.setAttribute('x2', '0');
    line.setAttribute('y2', '6');
    line.setAttribute('stroke', '#DDD7C9');
    line.setAttribute('stroke-width', '1');

    pattern.append(rect, line);
    defs.appendChild(pattern);
    this.svg.prepend(defs);
  }

  private ensureLegendDom(): void {
    const legendEl = this.legendTitle.closest<HTMLElement>('.map-legend');
    this.legendScale =
      document.getElementById('map-legend-scale') ??
      legendEl?.querySelector<HTMLElement>('.legend-scale') ??
      null;

    if (legendEl && !legendEl.querySelector('.legend-top') && this.legendScale) {
      const top = document.createElement('div');
      top.className = 'legend-top';
      legendEl.prepend(top);
      top.append(this.legendTitle, this.legendScale);
    }

    this.legendBar =
      document.getElementById('map-legend-bar') ??
      this.legendScale?.querySelector<HTMLElement>('.legend-bar') ??
      null;

    if (this.legendBar) {
      let wrap = this.legendBar.parentElement;
      if (!wrap?.classList.contains('legend-bar-wrap')) {
        wrap = document.createElement('div');
        wrap.className = 'legend-bar-wrap';
        this.legendBar.before(wrap);
        wrap.appendChild(this.legendBar);
      }
      this.legendZero = document.getElementById('map-legend-zero');
      if (!this.legendZero) {
        this.legendZero = document.createElement('span');
        this.legendZero.id = 'map-legend-zero';
        this.legendZero.className = 'legend-zero tabular-nums';
        this.legendZero.hidden = true;
        this.legendZero.textContent = '0 ₺';
        wrap.appendChild(this.legendZero);
      }
    }

    this.legendSwatches = document.getElementById('map-legend-swatches');
    if (!this.legendSwatches && legendEl) {
      const swatches = document.createElement('div');
      swatches.id = 'map-legend-swatches';
      swatches.className = 'legend-swatches';
      swatches.hidden = true;
      swatches.innerHTML =
        `<span id="map-legend-swatch-neg" class="legend-swatch-item" hidden><span class="legend-swatch legend-swatch-neg" aria-hidden="true"></span>Eksi (iade / mahsup)</span>` +
        `<span id="map-legend-swatch-zero" class="legend-swatch-item" hidden><span class="legend-swatch legend-swatch-zero" aria-hidden="true"></span>0 ₺</span>` +
        `<span id="map-legend-swatch-nodata" class="legend-swatch-item" hidden><span class="legend-swatch legend-swatch-nodata" aria-hidden="true"></span>Veri yok</span>`;
      legendEl.appendChild(swatches);
      this.legendSwatches = swatches;
    }

    this.swatchNeg = document.getElementById('map-legend-swatch-neg');
    this.swatchZero = document.getElementById('map-legend-swatch-zero');
    this.swatchNoData = document.getElementById('map-legend-swatch-nodata');
  }

  private getBounds(): DOMRect {
    if (!this.cachedBounds) {
      this.cachedBounds = this.canvas.getBoundingClientRect();
    }
    return this.cachedBounds;
  }

  private invalidateBounds = (): void => {
    this.cachedBounds = null;
  };

  private bindEvents(): void {
    window.addEventListener('resize', this.invalidateBounds);
    window.addEventListener('scroll', this.invalidateBounds, true);
    this.canvas.addEventListener('mouseenter', this.invalidateBounds);
    this.canvas.addEventListener('scroll', this.invalidateBounds);

    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && !this.tooltip.hidden) {
        this.hideTooltip();
      }
    });

    this.badge.addEventListener('click', () => this.callbacks.onClearProvinces());
    this.compareBtn.addEventListener('click', () => this.callbacks.onToggleCompareMode());

    for (const btn of this.metricButtons) {
      btn.addEventListener('click', () => {
        const type = btn.dataset.mapType as MapType;
        if (type) this.callbacks.onMapTypeChange(type);
      });
    }

    this.mobileSelect.addEventListener('change', () => {
      const val = this.mobileSelect.value;
      if (val) {
        this.callbacks.onSelectProvince(val, this.state.compareMode);
        this.mobileSelect.value = '';
      }
    });

    this.pathsGroup.addEventListener('click', (e) => {
      const path = (e.target as Element).closest<SVGPathElement>('path[data-slug]');
      if (!path?.dataset.slug) return;
      this.callbacks.onSelectProvince(path.dataset.slug, e.ctrlKey || e.metaKey);
    });

    this.pathsGroup.addEventListener('keydown', (e) => {
      const path = (e.target as Element).closest<SVGPathElement>('path[data-slug]');
      if (!path?.dataset.slug) return;
      if (e.key === 'Enter') {
        e.preventDefault();
        this.callbacks.onSelectProvince(path.dataset.slug, e.ctrlKey || e.metaKey);
      } else if (e.key === ' ') {
        e.preventDefault();
      } else if (e.key === 'Escape') {
        this.hideTooltip();
      }
    });

    this.pathsGroup.addEventListener('keyup', (e) => {
      const path = (e.target as Element).closest<SVGPathElement>('path[data-slug]');
      if (!path?.dataset.slug) return;
      if (e.key === ' ') {
        this.callbacks.onSelectProvince(path.dataset.slug, e.ctrlKey || e.metaKey);
      }
    });

    this.pathsGroup.addEventListener('focusin', (e) => {
      const path = (e.target as Element).closest<SVGPathElement>('path[data-slug]');
      if (!path?.dataset.slug || !path.matches(':focus-visible')) return;
      this.focusedSlug = path.dataset.slug;
      const bounds = this.getBounds();
      const rect = path.getBoundingClientRect();
      const cx = rect.left + rect.width / 2 - bounds.left;
      const cy = rect.top + rect.height / 2 - bounds.top;
      const alignLeft = cx > bounds.width / 2;
      const alignTop = cy > bounds.height / 2;
      const x = alignLeft ? rect.left - bounds.left : rect.right - bounds.left;
      const y = alignTop ? rect.top - bounds.top : rect.bottom - bounds.top;
      this.showTooltip(path.dataset.slug, path.dataset.name || path.dataset.slug, x, y, alignLeft, alignTop);
      this.renderOverlays();
    });

    this.pathsGroup.addEventListener('focusout', () => {
      this.focusedSlug = null;
      this.hideTooltip();
      this.renderOverlays();
    });

    this.pathsGroup.addEventListener('pointermove', (e) => {
      if (e.pointerType !== 'mouse') return;
      const path = (e.target as Element).closest<SVGPathElement>('path[data-slug]');
      if (!path?.dataset.slug) return;
      const bounds = this.getBounds();
      const x = e.clientX - bounds.left;
      const y = e.clientY - bounds.top;
      const alignLeft = x > bounds.width / 2;
      const alignTop = y > bounds.height / 2;
      const prevHover = this.hoveredSlug;
      this.hoveredSlug = path.dataset.slug;
      this.showTooltip(path.dataset.slug, path.dataset.name || path.dataset.slug, x, y, alignLeft, alignTop);
      if (prevHover !== this.hoveredSlug) this.renderOverlays();
    });

    this.pathsGroup.addEventListener('pointerleave', () => {
      this.invalidateBounds();
      this.hoveredSlug = null;
      this.hideTooltip();
      this.renderOverlays();
    });
  }

  private showTooltip(slug: string, name: string, x: number, y: number, alignLeft: boolean, alignTop: boolean): void {
    const record = this.recordsMap.get(slug);
    const title = escapeHtml(formatProvinceName(name).toLocaleUpperCase('tr-TR'));
    let body = `<span class="tt-label">Bu dönem için veri yok</span>`;
    if (record) {
      const accNeg = record.accrual !== null && record.accrual < -EPS ? ' tone-neg' : '';
      const colNeg = record.collection !== null && record.collection < -EPS ? ' tone-neg' : '';
      const ratioTone =
        record.ratio !== null && record.ratio < -EPS ? 'tone-neg' : getRatioTone(record.ratio).textClass;
      const ratioText = record.ratio !== null ? formatPercent(record.ratio) : '—';
      body =
        `<div class="tt-row"><span class="tt-label">Tahakkuk:</span><span class="tt-val tabular-nums${accNeg}">${formatCurrency(record.accrual)}</span></div>` +
        `<div class="tt-row"><span class="tt-label">Tahsilat:</span><span class="tt-val tabular-nums${colNeg}">${formatCurrency(record.collection)}</span></div>` +
        `<div class="tt-ratio ${ratioTone}"><span>Oran:</span><span class="tabular-nums">${ratioText}</span></div>`;
    }
    this.tooltip.innerHTML = `<span class="tt-title">${title}</span>${body}`;
    const tx = alignLeft ? x - 14 : x + 14;
    const ty = alignTop ? y - 12 : Math.max(8, y + 12);
    this.tooltip.style.transform = `translate3d(${tx}px, ${ty}px, 0) translate(${alignLeft ? '-100%' : '0'}, ${alignTop ? '-100%' : '0'})`;
    this.tooltip.hidden = false;
  }

  private hideTooltip(): void {
    this.tooltip.hidden = true;
  }

  private renderOverlays(): void {
    const selectedSet = new Set(this.state.selectedProvinces);
    const frag = document.createDocumentFragment();
    const appendOutline = (slug: string, attrs: Record<string, string>) => {
      const src = this.pathBySlug.get(slug);
      if (!src || src.style.display === 'none') return;
      const d = src.getAttribute('d');
      if (!d) return;
      const el = document.createElementNS(SVG_NS, 'path');
      el.setAttribute('d', d);
      el.setAttribute('fill', 'none');
      for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
      frag.appendChild(el);
    };

    if (this.hoveredSlug && !selectedSet.has(this.hoveredSlug)) {
      appendOutline(this.hoveredSlug, { stroke: '#1E242B', 'stroke-width': '1.4', 'stroke-linejoin': 'round' });
    }
    for (const s of selectedSet) {
      appendOutline(s, { stroke: '#1E242B', 'stroke-width': '2', 'stroke-linejoin': 'round' });
    }
    if (this.focusedSlug) {
      appendOutline(this.focusedSlug, { class: 'map-focus-halo' });
      appendOutline(this.focusedSlug, { class: 'map-focus-ring' });
    }

    this.overlaysGroup.replaceChildren(frag);
  }

  update(state: MapState): void {
    this.state = state;
    this.recordsMap.clear();
    for (const r of state.records) {
      this.recordsMap.set(normalizeProvinceName(r.province), r);
    }

    let minNegVal = 0;
    let maxPosVal = state.mapType === 'ratio' ? 100 : 0;
    for (const r of state.records) {
      const v =
        state.mapType === 'ratio'
          ? r.ratio
          : state.mapType === 'tahsilat'
            ? r.collection
            : r.accrual;
      if (v === null || Number.isNaN(v)) continue;
      if (v < -EPS) minNegVal = Math.min(minNegVal, v);
      if (state.mapType !== 'ratio' && v > EPS) maxPosVal = Math.max(maxPosVal, v);
    }
    const hasNeg = minNegVal < -EPS;
    const hasPos = state.mapType === 'ratio' ? true : maxPosVal > EPS;
    const maxNegAbs = hasNeg ? Math.abs(minNegVal) : 0;

    const selectedSet = new Set(state.selectedProvinces);
    const allowedRegion = state.selectedRegion === 'Tüm Ülke' ? null : REGIONS[state.selectedRegion] ?? [];

    // Heading & selection badge
    this.heading.textContent =
      state.selectedRegion === 'Tüm Ülke'
        ? '81 İl Coğrafi Dağılımı'
        : `${state.selectedRegion} Bölgesi Dağılımı`;

    if (state.selectedProvinces.length === 0) {
      this.badge.hidden = true;
    } else {
      this.badge.hidden = false;
      if (state.selectedProvinces.length === 1) {
        const first = state.selectedProvinces[0];
        const match = this.recordsMap.get(first);
        this.badgeSr.textContent = 'Seçili ili kaldır: ';
        this.badgeText.textContent = `Seçili: ${formatProvinceName(match?.province ?? first).toLocaleUpperCase('tr-TR')}`;
      } else {
        this.badgeSr.textContent = 'Tüm seçimleri temizle: ';
        this.badgeText.textContent = `${state.selectedProvinces.length} il kıyaslanıyor`;
      }
    }

    // Compare button & hint
    this.compareBtn.setAttribute('aria-pressed', String(state.compareMode));
    this.compareBtn.innerHTML = state.compareMode ? `${ICON_CHECK('icon-14')}<span>Karşılaştır</span>` : 'Karşılaştır';
    this.hint.textContent = state.compareMode
      ? 'Karşılaştırma modu açık. Seçtiğiniz her il kıyaslamaya eklenir veya çıkarılır.'
      : 'Bir ilin detaylarını sabitlemek için seçin.';

    // Metric tabs
    for (const btn of this.metricButtons) {
      const active = btn.dataset.mapType === state.mapType;
      btn.setAttribute('aria-pressed', String(active));
      btn.classList.toggle('is-active', active);
    }

    // Paths color, visibility, ARIA, and region zoom bbox
    let hasZero = false;
    let hasNoData = false;
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;

    for (const [s, path] of this.pathBySlug) {
      const visible = !allowedRegion || allowedRegion.includes(s);
      path.style.display = visible ? '' : 'none';
      if (!visible) continue;

      const record = this.recordsMap.get(s);
      let fill = FILL_NO_DATA;
      let metricAria = 'veri yok';

      if (!record) {
        hasNoData = true;
      } else if (state.mapType === 'ratio') {
        if (record.ratio === null || Number.isNaN(record.ratio)) {
          hasNoData = true;
        } else if (record.ratio < -EPS) {
          const negFactor = maxNegAbs > 0 ? Math.log1p(Math.abs(record.ratio)) / Math.log1p(maxNegAbs) : 1;
          fill = interpolateColor(COLOR_NEG_LIGHT, COLOR_NEG_DEEP, negFactor);
          metricAria = formatPercent(record.ratio);
        } else {
          const factor = Math.max(0, Math.min(1, record.ratio / 100));
          fill = factor < 0.5 ? interpolateColor(COLOR_LOW, COLOR_MID, factor * 2) : interpolateColor(COLOR_MID, COLOR_HIGH, (factor - 0.5) * 2);
          metricAria = formatPercent(record.ratio);
        }
      } else {
        const val = state.mapType === 'tahsilat' ? record.collection : record.accrual;
        if (val === null || Number.isNaN(val)) {
          hasNoData = true;
        } else if (Math.abs(val) <= EPS) {
          hasZero = true;
          fill = COLOR_ZERO;
          metricAria = formatCurrency(0);
        } else if (val < -EPS) {
          const negFactor = maxNegAbs > 0 ? Math.log1p(Math.abs(val)) / Math.log1p(maxNegAbs) : 1;
          fill = interpolateColor(COLOR_NEG_LIGHT, COLOR_NEG_DEEP, negFactor);
          metricAria = formatCurrency(val);
        } else {
          const posFactor = maxPosVal > 0 ? Math.log1p(val) / Math.log1p(maxPosVal) : 1;
          fill = posFactor < 0.5 ? interpolateColor(COLOR_LOW, COLOR_MID, posFactor * 2) : interpolateColor(COLOR_MID, COLOR_HIGH, (posFactor - 0.5) * 2);
          metricAria = formatCurrency(val);
        }
      }

      const isSelected = selectedSet.has(s);
      const isDimmed = selectedSet.size > 0 && !isSelected;
      const displayName = formatProvinceName(path.dataset.name || s);

      path.setAttribute('fill', fill);
      path.setAttribute('fill-opacity', isDimmed ? '0.55' : '1');
      path.setAttribute('aria-pressed', String(isSelected));
      path.setAttribute('aria-label', `${displayName}: ${metricAria}`);

      if (allowedRegion) {
        const bbox = path.getBBox();
        if (bbox.width > 0 || bbox.height > 0) {
          minX = Math.min(minX, bbox.x);
          minY = Math.min(minY, bbox.y);
          maxX = Math.max(maxX, bbox.x + bbox.width);
          maxY = Math.max(maxY, bbox.y + bbox.height);
        }
      }
    }

    // Legend (updated after path loop so zero/no-data flags reflect visible provinces)
    const isDiverging = hasNeg && hasPos;
    const isNegOnly = hasNeg && !hasPos;
    const isZeroOnly = !hasNeg && !hasPos;

    this.legendTitle.textContent =
      state.mapType === 'ratio'
        ? 'Tahsilat Oranı Ölçeği'
        : state.mapType === 'tahsilat'
          ? 'Tahsilat Tutarı Ölçeği (log)'
          : 'Tahakkuk Tutarı Ölçeği (log)';

    if (this.legendBar) {
      this.legendBar.classList.toggle('is-diverging', isDiverging);
      this.legendBar.classList.toggle('is-negative-only', isNegOnly);
      this.legendBar.classList.toggle('is-zero-only', isZeroOnly);
    }

    this.legendMin.textContent = hasNeg
      ? state.mapType === 'ratio'
        ? formatPercent(minNegVal)
        : formatCurrency(minNegVal)
      : state.mapType === 'ratio'
        ? '%0'
        : '0 ₺';
    this.legendMin.classList.toggle('is-negative', hasNeg);

    this.legendMax.textContent =
      state.mapType === 'ratio' ? '%100' : hasPos ? formatCurrency(maxPosVal) : '0 ₺';

    if (this.legendZero) {
      this.legendZero.textContent = state.mapType === 'ratio' ? '%0' : '0 ₺';
      this.legendZero.hidden = !isDiverging;
    }
    this.legendScale?.classList.toggle('has-zero-tick', isDiverging);

    const showZeroSwatch = hasZero && state.mapType !== 'ratio';
    if (this.swatchNeg) this.swatchNeg.hidden = !hasNeg;
    if (this.swatchZero) this.swatchZero.hidden = !showZeroSwatch;
    if (this.swatchNoData) this.swatchNoData.hidden = !hasNoData;
    if (this.legendSwatches) this.legendSwatches.hidden = !(hasNeg || showZeroSwatch || hasNoData);

    if (allowedRegion && Number.isFinite(minX)) {
      const w = maxX - minX;
      const h = maxY - minY;
      const pad = Math.max(w, h) * 0.08 + 8;
      this.svg.setAttribute('viewBox', `${(minX - pad).toFixed(1)} ${(minY - pad).toFixed(1)} ${(w + pad * 2).toFixed(1)} ${(h + pad * 2).toFixed(1)}`);
    } else {
      this.svg.setAttribute('viewBox', DEFAULT_VIEWBOX);
    }

    // Mobile quick picker
    const sorted = state.records
      .map((r) => {
        const norm = normalizeProvinceName(r.province);
        return { norm, name: formatProvinceName(r.province), selected: selectedSet.has(norm) };
      })
      .toSorted((a, b) => trCollator.compare(a.name, b.name));

    this.mobileLabel.textContent = state.compareMode ? 'Kıyaslamaya il ekle veya çıkar' : 'Haritada il seç';
    this.mobileSelect.disabled = sorted.length === 0;
    const placeholder = state.compareMode ? 'Kıyaslamaya il ekle / çıkar…' : 'Küçük iller için listeden seç…';
    this.mobileSelect.innerHTML =
      `<option value="" disabled selected>${placeholder}</option>` +
      sorted.map((o) => `<option value="${escapeHtml(o.norm)}">${o.selected ? `✓ ${escapeHtml(o.name)}` : escapeHtml(o.name)}</option>`).join('');

    this.renderOverlays();
  }
}
