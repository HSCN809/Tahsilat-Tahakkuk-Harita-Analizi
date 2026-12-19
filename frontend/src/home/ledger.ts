import { formatCurrency, formatPercent, getRatioTone } from '../utils/format';
import { findRegionForProvince, formatProvinceName, normalizeProvinceName } from '../utils/provinces';
import type { ProvinceRecord, SortColumn, SortDirection } from '../types';
import { ICON_CHECK, ICON_CHEVRON_DOWN, ICON_CHEVRON_UP, escapeHtml } from './icons';

const trCollator = new Intl.Collator('tr-TR', { numeric: true, sensitivity: 'base' });

const SORT_LABELS: Record<SortColumn, string> = {
  province: 'İl',
  accrual: 'Tahakkuk',
  collection: 'Tahsilat',
  ratio: 'Oran (%)',
};

export interface LedgerState {
  records: ProvinceRecord[];
  nationalCollection: number | null;
  selectedYear: number | null;
  selectedMonth: string;
  categoryName: string;
  selectedRegion: string;
  selectedProvinces: string[];
  sortColumn: SortColumn;
  sortDirection: SortDirection;
}

export interface LedgerCallbacks {
  onSortChange: (col: SortColumn, dir: SortDirection) => void;
  onSelectProvince: (slug: string, multi: boolean) => void;
}

export class LedgerView {
  private subtitle = document.getElementById('ledger-subtitle')!;
  private searchInput = document.getElementById('ledger-province-search') as HTMLInputElement;
  private countEl = document.getElementById('ledger-count')!;
  private liveEl = document.getElementById('ledger-live')!;
  private head = document.getElementById('ledger-head')!;
  private tbody = document.getElementById('ledger-body')!;
  private searchQuery = '';
  private lastState: LedgerState | null = null;
  private callbacks: LedgerCallbacks;

  constructor(callbacks: LedgerCallbacks) {
    this.callbacks = callbacks;

    this.searchInput.addEventListener('input', () => {
      this.searchQuery = this.searchInput.value;
      if (this.lastState) this.update(this.lastState);
    });

    this.head.addEventListener('click', (e) => {
      const btn = (e.target as Element).closest<HTMLButtonElement>('[data-sort]');
      const col = btn?.dataset.sort as SortColumn | undefined;
      if (!col || !this.lastState) return;
      const nextDir: SortDirection =
        this.lastState.sortColumn === col
          ? this.lastState.sortDirection === 'asc' ? 'desc' : 'asc'
          : col === 'province' ? 'asc' : 'desc';
      this.liveEl.textContent = `${SORT_LABELS[col]} sütununa göre ${nextDir === 'asc' ? 'artan' : 'azalan'} sıralandı.`;
      this.callbacks.onSortChange(col, nextDir);
    });

    this.tbody.addEventListener('click', (e) => {
      const target = e.target as Element;
      if (target.closest('a.ledger-link')) return;
      const pinBtn = target.closest<HTMLButtonElement>('[data-pin-slug]');
      if (pinBtn?.dataset.pinSlug) {
        e.stopPropagation();
        this.callbacks.onSelectProvince(pinBtn.dataset.pinSlug, e.ctrlKey || e.metaKey);
        return;
      }
      const row = target.closest<HTMLTableRowElement>('tr[data-slug]');
      if (row?.dataset.slug) {
        this.callbacks.onSelectProvince(row.dataset.slug, e.ctrlKey || e.metaKey);
      }
    });
  }

  update(state: LedgerState): void {
    this.lastState = state;
    const periodLabel =
      state.selectedMonth && state.selectedMonth !== 'Ocak'
        ? `Ocak–${state.selectedMonth} (kümülatif)`
        : state.selectedMonth || '—';
    this.subtitle.textContent = `${state.selectedYear ?? '—'} · ${periodLabel} · ${state.selectedRegion} · ${state.categoryName || 'Tüm Kalemler'}`;

    // Header sort state
    this.head.querySelectorAll<HTMLTableCellElement>('[data-sort-th]').forEach((th) => {
      const col = th.dataset.sortTh as SortColumn;
      const btn = th.querySelector<HTMLButtonElement>('button[data-sort]');
      const icon = th.querySelector<HTMLElement>('.sort-icon');
      const active = col === state.sortColumn;
      if (active) {
        th.setAttribute('aria-sort', state.sortDirection === 'asc' ? 'ascending' : 'descending');
        btn?.classList.add('is-sorted');
        if (icon) icon.innerHTML = state.sortDirection === 'asc' ? ICON_CHEVRON_UP() : ICON_CHEVRON_DOWN();
      } else {
        th.removeAttribute('aria-sort');
        btn?.classList.remove('is-sorted');
        if (icon) icon.innerHTML = '';
      }
    });

    const q = this.searchQuery.trim().toLocaleLowerCase('tr-TR');
    const filtered = q
      ? state.records.filter((r) => formatProvinceName(r.province).toLocaleLowerCase('tr-TR').includes(q))
      : state.records;

    const sorted = filtered.toSorted((a, b) => {
      if (state.sortColumn === 'province') {
        const na = formatProvinceName(a.province);
        const nb = formatProvinceName(b.province);
        return state.sortDirection === 'asc' ? trCollator.compare(na, nb) : trCollator.compare(nb, na);
      }
      const va = a[state.sortColumn] ?? 0;
      const vb = b[state.sortColumn] ?? 0;
      return state.sortDirection === 'desc' ? vb - va : va - vb;
    });

    this.countEl.textContent = `${sorted.length} il`;

    if (sorted.length === 0) {
      this.tbody.innerHTML =
        `<tr><td colspan="7" class="ledger-empty">Arama kriterine uygun il bulunamadı. Arama metnini temizleyerek tüm illeri görebilirsiniz.</td></tr>`;
      return;
    }

    const selectedSet = new Set(state.selectedProvinces);
    const html = sorted
      .map((r, i) => {
        const norm = normalizeProvinceName(r.province);
        const displayName = formatProvinceName(r.province);
        const safeName = escapeHtml(displayName);
        const upper = escapeHtml(displayName.toLocaleUpperCase('tr-TR'));
        const isSelected = selectedSet.has(norm);
        const region = findRegionForProvince(r.province) ?? '—';
        const accText = formatCurrency(r.accrual);
        const colText = formatCurrency(r.collection);
        const share =
          state.nationalCollection && r.collection !== null
            ? formatPercent((r.collection / state.nationalCollection) * 100)
            : '—';
        const ratioTone = getRatioTone(r.ratio).textClass;
        const ratioText = r.ratio !== null ? formatPercent(r.ratio) : '—';
        const nameCell =
          region !== '—'
            ? `<a href="/il/${escapeHtml(norm)}" class="ledger-link">${upper}</a>`
            : `<span>${upper}</span>`;

        return (
          `<tr data-slug="${escapeHtml(norm)}" class="ledger-row${isSelected ? ' is-selected' : ''}">` +
          `<td class="col-rank">${i + 1}</td>` +
          `<td class="col-province"><div class="prov-cell">` +
          `<button type="button" data-pin-slug="${escapeHtml(norm)}" aria-pressed="${isSelected}" aria-label="${safeName} ilini haritada ${isSelected ? 'kaldır' : 'seç'}" class="pin-btn">${ICON_CHECK('pin-icon')}</button>` +
          `${nameCell}</div>` +
          `<span class="mobile-sub">Tahakkuk: <span class="nowrap">${accText}</span></span></td>` +
          `<td class="col-region">${escapeHtml(region)}</td>` +
          `<td class="col-accrual">${accText}</td>` +
          `<td class="col-collection">${colText}<span class="mobile-pay">Pay: ${share}</span></td>` +
          `<td class="col-share">${share}</td>` +
          `<td class="col-ratio ${ratioTone}">${ratioText}</td>` +
          `</tr>`
        );
      })
      .join('');

    this.tbody.innerHTML = html;
  }
}
