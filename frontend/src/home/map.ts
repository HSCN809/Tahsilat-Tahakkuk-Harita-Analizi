import { formatCurrency, formatPercent, getRatioTone } from '../utils/format';
import { REGIONS, formatProvinceName, normalizeProvinceName } from '../utils/provinces';
import type { MapType, ProvinceRecord } from '../types';
import { ICON_CHECK, escapeHtml } from './icons';

const DEFAULT_VIEWBOX = '2 11 797 338';
const COLOR_LOW: [number, number, number] = [158, 42, 43];
const COLOR_MID: [number, number, number] = [201, 162, 94];
const COLOR_HIGH: [number, number, number] = [27, 107, 99];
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
    this.bindEvents();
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
    const body = record
      ? `<div class="tt-row"><span class="tt-label">Tahakkuk:</span><span class="tt-val tabular-nums">${formatCurrency(record.accrual)}</span></div>` +
        `<div class="tt-row"><span class="tt-label">Tahsilat:</span><span class="tt-val tabular-nums">${formatCurrency(record.collection)}</span></div>` +
        `<div class="tt-ratio ${getRatioTone(record.ratio).textClass}"><span>Oran:</span><span class="tabular-nums">${formatPercent(record.ratio ?? 0)}</span></div>`
      : `<span class="tt-label">Bu dönem için veri yok</span>`;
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

    const maxVal =
      state.mapType === 'ratio'
        ? 100
        : state.records.reduce((max, r) => {
            const v = state.mapType === 'tahsilat' ? r.collection : r.accrual;
            return v !== null && v > max ? v : max;
          }, 0) || 1;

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

    // Legend
    this.legendTitle.textContent =
      state.mapType === 'ratio'
        ? 'Tahsilat Oranı Ölçeği'
        : state.mapType === 'tahsilat'
          ? 'Tahsilat Tutarı Ölçeği (log)'
          : 'Tahakkuk Tutarı Ölçeği (log)';
    this.legendMin.textContent = state.mapType === 'ratio' ? '%0' : '0 ₺';
    this.legendMax.textContent = state.mapType === 'ratio' ? '%100' : formatCurrency(maxVal);

    // Paths color, visibility, ARIA, and region zoom bbox
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;

    for (const [s, path] of this.pathBySlug) {
      const visible = !allowedRegion || allowedRegion.includes(s);
      path.style.display = visible ? '' : 'none';
      if (!visible) continue;

      const record = this.recordsMap.get(s);
      let fill = '#E5E0D4';
      if (record) {
        if (state.mapType === 'ratio') {
          const factor = (record.ratio ?? 0) / 100;
          fill = factor < 0.5 ? interpolateColor(COLOR_LOW, COLOR_MID, factor * 2) : interpolateColor(COLOR_MID, COLOR_HIGH, (factor - 0.5) * 2);
        } else {
          const val = state.mapType === 'tahsilat' ? record.collection : record.accrual;
          if (val && val > 0) {
            const factor = Math.log1p(val) / Math.log1p(maxVal);
            fill = factor < 0.5 ? interpolateColor(COLOR_LOW, COLOR_MID, factor * 2) : interpolateColor(COLOR_MID, COLOR_HIGH, (factor - 0.5) * 2);
          }
        }
      }

      const isSelected = selectedSet.has(s);
      const isDimmed = selectedSet.size > 0 && !isSelected;
      const displayName = formatProvinceName(path.dataset.name || s);
      const metricAria =
        record && state.mapType === 'ratio'
          ? formatPercent(record.ratio ?? 0)
          : record
            ? formatCurrency(state.mapType === 'tahsilat' ? record.collection : record.accrual)
            : 'veri yok';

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
