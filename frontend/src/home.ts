import './home.css';
import { fetchConfig, fetchData, toUserErrorMessage } from './services/api';
import { formatCurrency, formatDate, formatPercent, getRatioTone } from './utils/format';
import { REGIONS, findRegionForProvince, formatProvinceName, normalizeProvinceName } from './utils/provinces';
import { getCategorySummaryMeta } from './utils/categories';
import type { BootstrapResponse, Category, ConfigResponse, DataResponse, MapType, ProvinceRecord, SortColumn, SortDirection } from './types';
import { ICON_CHECK, escapeHtml } from './home/icons';
import { MapView } from './home/map';
import { InspectorView } from './home/inspector';
import { LedgerView } from './home/ledger';
import { DownloadModalView } from './home/download';

const supportsAnchoredPopover =
  typeof HTMLElement !== 'undefined' &&
  Object.hasOwn(HTMLElement.prototype, 'popover') &&
  typeof CSS !== 'undefined' &&
  CSS.supports('position-area: block-end');

const defaultCategoryId = (categories: Category[]): string =>
  (categories.find((c) => c.id.trim().endsWith('Vergi Gelirleri')) ?? categories[0])?.id ?? '';

function readInitialData(): BootstrapResponse | null {
  const el = document.getElementById('initial-data');
  if (!el?.textContent) return null;
  try {
    return JSON.parse(el.textContent) as BootstrapResponse;
  } catch (err) {
    console.error('[home] initial-data parse edilemedi:', err);
    return null;
  }
}

function ensureSummaryParagraph(
  id: string,
  className: string,
  anchor: HTMLElement | null,
  position: 'before' | 'after',
  hidden = false
): HTMLElement | null {
  const existing = document.getElementById(id);
  if (existing) return existing;
  if (!anchor) return null;
  const el = document.createElement('p');
  el.id = id;
  el.className = className;
  el.hidden = hidden;
  if (position === 'before') anchor.before(el);
  else anchor.after(el);
  return el;
}

const initial = readInitialData();
if (!initial?.config || !initial?.data) {
  console.error('[home] Başlangıç verisi bulunamadı.');
} else {
  initHome(initial);
}

function initHome(bootstrap: BootstrapResponse): void {
  const configCache = new Map<number, ConfigResponse>();
  const dataCache = new Map<string, DataResponse>();
  const dataKey = (y: number, c: string, m: string) => `${y}|${c}|${m}`;

  const initConfig = bootstrap.config!;
  const initData = bootstrap.data!;
  configCache.set(initConfig.year, initConfig);
  const initMonth = initConfig.months[initConfig.months.length - 1] || '';
  if (initMonth) dataCache.set(dataKey(initData.year, initData.category, initMonth), initData);

  const hashProvince = window.location.hash.slice(1);
  const initialSelected = findRegionForProvince(hashProvince) ? [normalizeProvinceName(hashProvince)] : [];

  let selectedYear = initConfig.year;
  let currentConfig = initConfig;
  let currentData = initData;
  let selectedMonth = initMonth;
  let selectedCategory = initData.category || defaultCategoryId(initConfig.categories);
  let selectedRegion = 'Tüm Ülke';
  let selectedProvinces: string[] = initialSelected;
  let mapType: MapType = 'tahsilat';
  let sortColumn: SortColumn = 'collection';
  let sortDirection: SortDirection = 'desc';
  let compareMode = false;
  let mobileFiltersOpen = false;
  let categoryMenuOpen = false;
  let requestAbort: AbortController | null = null;

  // DOM refs
  const yearSelect = document.getElementById('year-select') as HTMLSelectElement;
  const monthSelect = document.getElementById('month-select') as HTMLSelectElement;
  const regionSelect = document.getElementById('region-select') as HTMLSelectElement;
  const mobileSummary = document.getElementById('mobile-filter-summary')!;
  const mobileToggle = document.getElementById('mobile-filter-toggle') as HTMLButtonElement;
  const mobileToggleLabel = document.getElementById('mobile-filter-toggle-label')!;
  const filterPanel = document.getElementById('filter-controls-panel')!;

  const categoryMenu = document.getElementById('category-menu')!;
  const categoryTrigger = document.getElementById('category-trigger') as HTMLButtonElement;
  const categoryValue = document.getElementById('category-value')!;
  const categoryCount = document.getElementById('category-count')!;
  const categoryPopover = document.getElementById('category-popover')!;
  const categorySearch = document.getElementById('category-search') as HTMLInputElement;
  const categoryListbox = document.getElementById('category-listbox')!;

  const errorBanner = document.getElementById('error-banner');
  const errorText = document.getElementById('error-banner-text');
  const errorClose = document.getElementById('error-banner-close');

  const statsStrip = document.getElementById('stats-cards')!;
  const statAccrual = document.getElementById('stat-accrual-val')!;
  const statCollection = document.getElementById('stat-collection-val')!;
  const statRatio = document.getElementById('stat-ratio-val')!;
  const summaryHeading = document.getElementById('home-summary-heading');
  const summaryText = document.getElementById('summary-text');
  const hadSsrSummaryParts =
    document.getElementById('summary-desc') !== null &&
    document.getElementById('summary-note') !== null;
  const summaryDesc = ensureSummaryParagraph('summary-desc', 'summary-desc', summaryText, 'before');
  const summaryNote = ensureSummaryParagraph('summary-note', 'summary-note', summaryText, 'after', true);
  const summaryMeta = document.getElementById('summary-meta-text') ?? document.getElementById('summary-meta');
  const openDownloadBtn = document.getElementById('open-download-btn')!;

  const downloadModal = new DownloadModalView();

  const mapView = new MapView({
    onMapTypeChange: (type) => {
      mapType = type;
      renderAll();
    },
    onSelectProvince: (slug, multi) => toggleProvince(slug, multi),
    onToggleCompareMode: () => toggleCompareMode(),
    onClearProvinces: () => {
      selectedProvinces = [];
      renderAll();
    },
  });

  const inspectorView = new InspectorView({
    onRemoveProvince: (slug) => {
      selectedProvinces = selectedProvinces.filter((p) => p !== slug);
      renderAll();
    },
    onSelectAllProvinces: () => {
      selectedProvinces = getFilteredRecords().map((r) => normalizeProvinceName(r.province));
      renderAll();
    },
    onToggleCompareMode: () => toggleCompareMode(),
    onClearProvinces: () => {
      selectedProvinces = [];
      renderAll();
    },
  });

  const ledgerView = new LedgerView({
    onSortChange: (col, dir) => {
      sortColumn = col;
      sortDirection = dir;
      renderAll();
    },
    onSelectProvince: (slug, multi) => toggleProvince(slug, multi),
  });

  function showError(msg: string | null): void {
    if (!errorBanner || !errorText) return;
    if (msg) {
      errorText.textContent = msg;
      errorBanner.hidden = false;
    } else {
      errorText.textContent = '';
      errorBanner.hidden = true;
    }
  }

  function getActiveCategoryName(): string {
    return currentConfig.categories.find((c) => c.id === selectedCategory)?.name || 'Kalem seçin';
  }

  function getFilteredRecords(): ProvinceRecord[] {
    if (selectedRegion === 'Tüm Ülke') return currentData.data;
    const allowed = REGIONS[selectedRegion] || [];
    return currentData.data.filter((r) => allowed.includes(normalizeProvinceName(r.province)));
  }

  function toggleCompareMode(): void {
    compareMode = !compareMode;
    renderAll();
  }

  function toggleProvince(slug: string, multi: boolean): void {
    const isMulti = multi || compareMode;
    if (isMulti) {
      selectedProvinces = selectedProvinces.includes(slug)
        ? selectedProvinces.filter((p) => p !== slug)
        : [...selectedProvinces, slug];
      if (multi && selectedProvinces.length > 1) {
        compareMode = true;
      }
    } else if (selectedProvinces.length === 1 && selectedProvinces[0] === slug) {
      selectedProvinces = [];
    } else {
      selectedProvinces = [slug];
    }
    renderAll();
  }

  function closeCategoryMenu(returnFocus: boolean): void {
    if (supportsAnchoredPopover && categoryPopover.matches(':popover-open')) {
      categoryPopover.hidePopover();
    } else {
      categoryMenuOpen = false;
      categoryPopover.hidden = true;
      categoryTrigger.setAttribute('aria-expanded', 'false');
    }
    if (returnFocus) {
      requestAnimationFrame(() => categoryTrigger.focus());
    }
  }

  function renderCategoryOptions(): void {
    const q = categorySearch.value.trim().toLocaleLowerCase('tr-TR');
    const list = q
      ? currentConfig.categories.filter((c) => c.name.toLocaleLowerCase('tr-TR').includes(q))
      : currentConfig.categories;

    categoryValue.textContent = getActiveCategoryName();
    categoryCount.textContent = currentConfig.categories.length > 0 ? `(${currentConfig.categories.length})` : '';

    if (list.length === 0) {
      categoryListbox.innerHTML = `<div class="cat-empty">Aramaya uygun kalem bulunamadı.</div>`;
      return;
    }

    categoryListbox.innerHTML = list
      .map((cat) => {
        const active = cat.id === selectedCategory;
        return (
          `<button type="button" role="option" data-category-id="${escapeHtml(cat.id)}" aria-selected="${active}" class="cat-option${active ? ' is-active' : ''}">` +
          `<span class="truncate">${escapeHtml(cat.name)}</span>` +
          `${active ? ICON_CHECK('cat-check') : ''}` +
          `</button>`
        );
      })
      .join('');
  }

  function renderMonthOptions(): void {
    monthSelect.innerHTML = currentConfig.months
      .map((m) => `<option value="${escapeHtml(m)}"${m === selectedMonth ? ' selected' : ''}>${escapeHtml(m)}</option>`)
      .join('');
  }

  function renderSummaryAndStats(filtered: ProvinceRecord[]): void {
    let totalAccrual = currentData.summary.total_accrual;
    let totalCollection = currentData.summary.total_collection;
    let overallRatio = currentData.summary.overall_ratio;

    if (selectedRegion !== 'Tüm Ülke') {
      totalAccrual = 0;
      totalCollection = 0;
      for (const r of filtered) {
        totalAccrual += r.accrual ?? 0;
        totalCollection += r.collection ?? 0;
      }
      overallRatio = totalAccrual > 0 ? (totalCollection / totalAccrual) * 100 : 0;
    }

    statAccrual.textContent = formatCurrency(totalAccrual);
    statCollection.textContent = formatCurrency(totalCollection);
    statRatio.textContent = formatPercent(overallRatio);
    statRatio.className = `stat-value tabular-nums ${getRatioTone(overallRatio).textClass}`;

    statsStrip.querySelectorAll<HTMLButtonElement>('[data-metric]').forEach((btn) => {
      const active = btn.dataset.metric === sortColumn;
      btn.setAttribute('aria-pressed', String(active));
      btn.classList.toggle('is-active', active);
      const lbl = btn.querySelector('.stat-sort-label');
      if (lbl) lbl.textContent = active ? 'Sıralı' : 'Sırala';
    });

    const catName = getActiveCategoryName();
    const catMeta = getCategorySummaryMeta(catName);
    mobileSummary.textContent = `${selectedYear} ${selectedMonth} · ${
      selectedRegion === 'Tüm Ülke' ? catName : `${selectedRegion} · ${catName}`
    }`;
    if (summaryHeading) summaryHeading.textContent = catMeta.heading;
    if (summaryDesc) summaryDesc.textContent = catMeta.description;

    const shortPeriod =
      selectedMonth === 'Ocak' ? `Ocak ${selectedYear}` : `Ocak–${selectedMonth} ${selectedYear}`;
    const updatedText = currentConfig.updated_on ? ` · Güncelleme: ${formatDate(currentConfig.updated_on)}` : '';

    if (filtered.length === 0) {
      if (summaryText) summaryText.textContent = 'Bu filtrede kayıt bulunamadı.';
      if (summaryNote) {
        summaryNote.textContent = '';
        summaryNote.hidden = true;
      }
      if (summaryMeta) {
        summaryMeta.textContent = `Kaynak: T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü · Kalem: ${catMeta.title} · Dönem: ${shortPeriod} (kümülatif)${updatedText}`;
      }
      return;
    }

    const sorted = filtered.toSorted((a, b) => (b.collection ?? 0) - (a.collection ?? 0));
    const periodPrefix =
      selectedMonth === 'Ocak'
        ? `${selectedYear} yılının Ocak ayında`
        : selectedMonth === 'Aralık'
          ? `${selectedYear} yılında`
          : `${selectedYear} yılının Ocak–${selectedMonth} döneminde`;
    const scopeText =
      selectedRegion === 'Tüm Ülke'
        ? `${filtered.length} ilde`
        : `${selectedRegion} Bölgesindeki ${filtered.length} ilde`;
    const share1 = (val: number) =>
      totalCollection > 0
        ? ((val / totalCollection) * 100).toLocaleString('tr-TR', { minimumFractionDigits: 1, maximumFractionDigits: 1 })
        : '0,0';

    let text: string;
    if (totalCollection > 0) {
      text = catMeta.isTotalTax
        ? `${periodPrefix} ${scopeText} toplam ${formatCurrency(totalCollection)} vergi tahsil edildi.`
        : `${periodPrefix} ${scopeText} ${catMeta.title} kaleminde toplam ${formatCurrency(totalCollection)} tahsilat gerçekleşti.`;
      const top1 = sorted[0];
      if (top1 && (top1.collection ?? 0) > 0) {
        const top1Name = formatProvinceName(top1.province);
        const totalLabel = selectedRegion === 'Tüm Ülke' ? 'Türkiye toplamının' : 'bölge toplamının';
        const others = sorted
          .slice(1, 5)
          .filter((r) => (r.collection ?? 0) > 0)
          .map((r) => `${formatProvinceName(r.province)} (%${share1(r.collection ?? 0)})`);
        if (others.length === 0) {
          text += ` ${top1Name} ${formatCurrency(top1.collection)} tahsilatla ${totalLabel} %${share1(top1.collection ?? 0)} payını oluşturdu.`;
        } else {
          const othersText = others.length === 1 ? others[0] : `${others.slice(0, -1).join(', ')} ve ${others[others.length - 1]}`;
          text += ` ${top1Name} ${formatCurrency(top1.collection)} tahsilatla ${totalLabel} %${share1(top1.collection ?? 0)} payını oluşturdu; onu ${othersText} izledi.`;
        }
      }
    } else if (totalCollection < 0) {
      text = `${periodPrefix} ${scopeText} ${catMeta.title} kaleminde net tahsilat ${formatCurrency(totalCollection)} olarak gerçekleşti; iade ve mahsuplar dönem içi tahsilatı aştı.`;
    } else {
      text = `${periodPrefix} ${scopeText} ${catMeta.title} kaleminde tahsilat kaydı bulunmadı.`;
    }

    let best: ProvinceRecord | null = null;
    for (const r of filtered) {
      if ((r.accrual ?? 0) > 0 && r.ratio !== null) {
        if (!best || r.ratio > (best.ratio ?? -Infinity)) best = r;
      }
    }
    if (best && best.ratio !== null && best.ratio > 0) {
      text += ` Tahsilat/tahakkuk oranı en yüksek il ${formatPercent(best.ratio)} ile ${formatProvinceName(best.province)} oldu.`;
    }

    const negCol = filtered.filter((r) => (r.collection ?? 0) < -1e-6);
    const negAcc = filtered.filter((r) => (r.accrual ?? 0) < -1e-6);
    const formatNegCount = (list: ProvinceRecord[]) =>
      list.length <= 3
        ? `${list.length} ilde (${list.map((r) => formatProvinceName(r.province)).join(', ')})`
        : `${list.length} ilde`;

    let note = '';
    if (negCol.length > 0 && negAcc.length > 0) {
      note = `Eksi değer notu: Bu kalemde ${negCol.length} ilde tahsilat, ${negAcc.length} ilde tahakkuk eksi (negatif) değerdedir. Vergi iadesi, mahsup veya önceki dönem tahakkuk düzeltmeleri (terkin) dönem içi yeni tutarı aştığında net değerler eksiye düşer.`;
    } else if (negCol.length > 0) {
      note = `Eksi değer notu: Bu kalemde ${formatNegCount(negCol)} tahsilat eksi (negatif) değerdedir. Vergi iadesi, mahsup veya red-iade işlemleri dönem içi yeni tahsilatı aştığında net tahsilat eksiye düşer.`;
    } else if (negAcc.length > 0) {
      note = `Eksi değer notu: Bu kalemde ${formatNegCount(negAcc)} tahakkuk eksi (negatif) değerdedir. Önceki dönem tahakkuklarının düzeltme veya terkin yoluyla iptal edilmesi dönem içi yeni tahakkuku aştığında net tahakkuk eksiye düşer.`;
    }

    if (summaryText) summaryText.textContent = text;
    if (summaryNote) {
      summaryNote.textContent = note;
      summaryNote.hidden = note === '';
    }
    if (summaryMeta) {
      summaryMeta.textContent = `Kaynak: T.C. Hazine ve Maliye Bakanlığı Muhasebat Genel Müdürlüğü · Kalem: ${catMeta.title} · Dönem: ${shortPeriod} (kümülatif)${updatedText}`;
    }
  }

  function renderAll(): void {
    try {
      const filtered = getFilteredRecords();
      renderSummaryAndStats(filtered);
      mapView.update({
        records: filtered,
        mapType,
        selectedRegion,
        selectedProvinces,
        compareMode,
      });
      inspectorView.update({
        selectedProvinces,
        allRecords: currentData.data,
        nationalRatio: currentData.summary.overall_ratio,
        totalSelectableCount: filtered.length,
        compareMode,
      });
      ledgerView.update({
        records: filtered,
        nationalCollection: currentData.summary.total_collection,
        selectedYear,
        selectedMonth,
        categoryName: getActiveCategoryName(),
        selectedRegion,
        selectedProvinces,
        sortColumn,
        sortDirection,
      });
    } catch (err) {
      console.error('[home] ekran güncellenirken hata:', err);
      showError(toUserErrorMessage(err, 'render'));
    }
  }

  async function loadData(year: number, category: string, month: string): Promise<void> {
    const key = dataKey(year, category, month);
    const cached = dataCache.get(key);
    if (cached) {
      currentData = cached;
      showError(null);
      renderAll();
      return;
    }

    requestAbort?.abort();
    const controller = new AbortController();
    requestAbort = controller;

    let res: DataResponse;
    try {
      res = await fetchData(year, category, month, controller.signal);
    } catch (err) {
      if (controller.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) return;
      console.error('[home] veri alınamadı:', err);
      showError(toUserErrorMessage(err, 'data'));
      return;
    }

    if (controller.signal.aborted) return;
    dataCache.set(key, res);
    currentData = res;
    showError(null);
    renderAll();
  }

  async function handleYearChange(newYear: number): Promise<void> {
    requestAbort?.abort();
    const controller = new AbortController();
    requestAbort = controller;

    let cfg = configCache.get(newYear);
    if (!cfg) {
      try {
        cfg = await fetchConfig(newYear, controller.signal);
        if (controller.signal.aborted) return;
        configCache.set(newYear, cfg);
      } catch (err) {
        if (controller.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) return;
        console.error('[home] yıl seçenekleri alınamadı:', err);
        showError(toUserErrorMessage(err, 'config'));
        return;
      }
    }

    selectedYear = newYear;
    currentConfig = cfg;
    selectedMonth = cfg.months[cfg.months.length - 1] || '';
    if (!cfg.categories.some((c) => c.id === selectedCategory)) {
      selectedCategory = defaultCategoryId(cfg.categories);
    }
    renderMonthOptions();
    renderCategoryOptions();
    await loadData(selectedYear, selectedCategory, selectedMonth);
  }

  // Wire anchored popover or fallback menu
  if (supportsAnchoredPopover) {
    categoryTrigger.classList.add('category-trigger-anchor');
    categoryTrigger.setAttribute('popovertarget', 'category-popover');
    categoryPopover.hidden = false;
    categoryPopover.setAttribute('popover', 'auto');
    categoryPopover.addEventListener('toggle', (e) => {
      const isOpen = (e as ToggleEvent).newState === 'open';
      categoryMenuOpen = isOpen;
      categoryTrigger.setAttribute('aria-expanded', String(isOpen));
      if (isOpen) requestAnimationFrame(() => categorySearch.focus());
    });
  } else {
    categoryTrigger.addEventListener('click', () => {
      categoryMenuOpen = !categoryMenuOpen;
      categoryPopover.hidden = !categoryMenuOpen;
      categoryTrigger.setAttribute('aria-expanded', String(categoryMenuOpen));
      if (categoryMenuOpen) requestAnimationFrame(() => categorySearch.focus());
    });
    document.addEventListener('mousedown', (e) => {
      if (categoryMenuOpen && !categoryMenu.contains(e.target as Node)) {
        closeCategoryMenu(false);
      }
    });
    window.addEventListener('keydown', (e) => {
      if (categoryMenuOpen && e.key === 'Escape') {
        e.preventDefault();
        closeCategoryMenu(true);
      }
    });
  }

  categorySearch.addEventListener('input', () => renderCategoryOptions());

  categoryPopover.addEventListener('keydown', (e) => {
    const options = Array.from(categoryListbox.querySelectorAll<HTMLButtonElement>('button[role="option"]'));
    if (options.length === 0) return;
    const activeEl = document.activeElement;
    const idx = options.indexOf(activeEl as HTMLButtonElement);
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (activeEl === categorySearch || idx === -1) options[0]?.focus();
      else options[Math.min(options.length - 1, idx + 1)]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (idx === 0) categorySearch.focus();
      else if (idx > 0) options[idx - 1]?.focus();
    } else if (e.key === 'Home' && idx >= 0) {
      e.preventDefault();
      options[0]?.focus();
    } else if (e.key === 'End' && idx >= 0) {
      e.preventDefault();
      options[options.length - 1]?.focus();
    }
  });

  categoryListbox.addEventListener('click', (e) => {
    const btn = (e.target as Element).closest<HTMLButtonElement>('[data-category-id]');
    if (!btn?.dataset.categoryId) return;
    selectedCategory = btn.dataset.categoryId;
    renderCategoryOptions();
    closeCategoryMenu(true);
    void loadData(selectedYear, selectedCategory, selectedMonth);
  });

  // Other controls
  openDownloadBtn.addEventListener('click', () => downloadModal.open(selectedYear));
  errorClose?.addEventListener('click', () => showError(null));

  mobileToggle.addEventListener('click', () => {
    if (mobileFiltersOpen) closeCategoryMenu(false);
    mobileFiltersOpen = !mobileFiltersOpen;
    mobileToggle.setAttribute('aria-expanded', String(mobileFiltersOpen));
    mobileToggleLabel.textContent = mobileFiltersOpen ? 'Kapat' : 'Filtreler';
    filterPanel.classList.toggle('is-open', mobileFiltersOpen);
  });

  yearSelect.addEventListener('change', () => {
    const y = Number(yearSelect.value);
    if (y) void handleYearChange(y);
  });

  monthSelect.addEventListener('change', () => {
    selectedMonth = monthSelect.value;
    void loadData(selectedYear, selectedCategory, selectedMonth);
  });

  regionSelect.addEventListener('change', () => {
    selectedRegion = regionSelect.value;
    if (selectedRegion !== 'Tüm Ülke') {
      const allowed = REGIONS[selectedRegion] || [];
      selectedProvinces = selectedProvinces.filter((p) => allowed.includes(p));
    }
    renderAll();
  });

  statsStrip.addEventListener('click', (e) => {
    const btn = (e.target as Element).closest<HTMLButtonElement>('[data-metric]');
    const metric = btn?.dataset.metric as SortColumn | undefined;
    if (!metric) return;
    sortColumn = metric;
    sortDirection = 'desc';
    renderAll();
    const el = document.getElementById('il-kutugu');
    const prefersReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    el?.scrollIntoView({ behavior: prefersReducedMotion ? 'auto' : 'smooth', block: 'start' });
  });

  // Hydrate initial interactive state (e.g., if URL has /#amasya)
  if (selectedProvinces.length > 0) {
    renderAll();
  } else if (!hadSsrSummaryParts) {
    renderSummaryAndStats(getFilteredRecords());
  }
}
