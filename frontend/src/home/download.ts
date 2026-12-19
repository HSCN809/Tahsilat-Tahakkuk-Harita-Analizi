import { downloadFiles, fetchFiles, toUserErrorMessage } from '../services/api';
import { formatFileSize } from '../utils/format';
import { formatProvinceName } from '../utils/provinces';
import type { RawFileInfo } from '../types';
import { ICON_DOWNLOAD, ICON_LOADER, ICON_SPREADSHEET, escapeHtml } from './icons';

const prettifyFileId = (id: string): string =>
  formatProvinceName(id.replace(/-\d{4}$/, '').replace(/^\d+-/, ''));

export class DownloadModalView {
  private dialog = document.getElementById('download-dialog') as HTMLDialogElement;
  private closeBtn = document.getElementById('download-close-btn')!;
  private yearSelect = document.getElementById('download-year-select') as HTMLSelectElement;
  private searchInput = document.getElementById('download-file-search') as HTMLInputElement;
  private toggleAllBtn = document.getElementById('download-toggle-all') as HTMLButtonElement;
  private errorBox = document.getElementById('download-error');
  private errorText = document.getElementById('download-error-text');
  private listEl = document.getElementById('download-list')!;
  private summaryEl = document.getElementById('download-summary')!;
  private submitBtn = document.getElementById('download-submit-btn') as HTMLButtonElement;
  private submitIcon = document.getElementById('download-submit-icon') as HTMLElement;
  private submitLabel = document.getElementById('download-submit-label')!;

  private files: RawFileInfo[] = [];
  private selectedIds = new Set<string>();
  private loading = false;
  private downloading = false;
  private abortController: AbortController | null = null;

  constructor() {
    this.closeBtn.addEventListener('click', () => this.dialog.close());

    if (!('closedBy' in HTMLDialogElement.prototype)) {
      const isOutside = (e: PointerEvent) => {
        const r = this.dialog.getBoundingClientRect();
        return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      };
      let pressedOutside = false;
      this.dialog.addEventListener('pointerdown', (e) => {
        pressedOutside = isOutside(e);
      });
      this.dialog.addEventListener('pointerup', (e) => {
        if (pressedOutside && isOutside(e)) this.dialog.close();
        pressedOutside = false;
      });
    }

    this.yearSelect.addEventListener('change', () => {
      const year = Number(this.yearSelect.value);
      if (year) void this.loadFiles(year);
    });

    this.searchInput.addEventListener('input', () => this.renderList());

    this.toggleAllBtn.addEventListener('click', () => {
      const visible = this.getFilteredFiles();
      const allSelected = visible.length > 0 && visible.every((f) => this.selectedIds.has(f.id));
      for (const f of visible) {
        if (allSelected) this.selectedIds.delete(f.id);
        else this.selectedIds.add(f.id);
      }
      this.renderList();
    });

    this.listEl.addEventListener('change', (e) => {
      const input = e.target as HTMLInputElement;
      if (input.type !== 'checkbox' || !input.dataset.fileId) return;
      if (input.checked) this.selectedIds.add(input.dataset.fileId);
      else this.selectedIds.delete(input.dataset.fileId);
      input.closest('label')?.classList.toggle('is-checked', input.checked);
      this.updateSummary();
    });

    this.submitBtn.addEventListener('click', () => void this.handleDownload());
  }

  open(year: number | null): void {
    if (year !== null) {
      this.yearSelect.value = String(year);
    }
    if (!this.dialog.open) {
      this.dialog.showModal();
    }
    const activeYear = Number(this.yearSelect.value);
    if (activeYear) void this.loadFiles(activeYear);
  }

  private getFilteredFiles(): RawFileInfo[] {
    const q = this.searchInput.value.toLocaleLowerCase('tr-TR');
    return this.files.filter((f) => prettifyFileId(f.id).toLocaleLowerCase('tr-TR').includes(q));
  }

  private setError(msg: string | null): void {
    if (!this.errorBox || !this.errorText) return;
    if (msg) {
      this.errorText.textContent = msg;
      this.errorBox.hidden = false;
    } else {
      this.errorText.textContent = '';
      this.errorBox.hidden = true;
    }
  }

  private async loadFiles(year: number): Promise<void> {
    this.abortController?.abort();
    const controller = new AbortController();
    this.abortController = controller;

    this.loading = true;
    this.files = [];
    this.selectedIds.clear();
    this.setError(null);
    this.listEl.setAttribute('aria-busy', 'true');
    this.listEl.innerHTML = Array.from({ length: 6 }, () => `<div class="dl-skeleton"></div>`).join('');
    this.updateSummary();

    try {
      const data = await fetchFiles(year, controller.signal);
      if (controller.signal.aborted) return;
      this.files = data.files;
      this.selectedIds = new Set(data.files.map((f) => f.id));
    } catch (err) {
      if (controller.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) return;
      console.error('[DownloadModal] Dosyalar alınırken hata:', err);
      this.setError(toUserErrorMessage(err, 'files'));
    } finally {
      if (!controller.signal.aborted) {
        this.loading = false;
        this.listEl.removeAttribute('aria-busy');
        this.renderList();
      }
    }
  }

  private renderList(): void {
    const visible = this.getFilteredFiles();
    this.toggleAllBtn.disabled = visible.length === 0;
    const allSelected = visible.length > 0 && visible.every((f) => this.selectedIds.has(f.id));
    this.toggleAllBtn.textContent = allSelected ? 'Seçimi Bırak' : 'Tümünü Seç';

    if (visible.length === 0) {
      this.listEl.innerHTML = `<div class="dl-empty">${
        this.files.length === 0 ? 'Bu yıl için ham dosya bulunamadı.' : 'Aramaya uygun dosya bulunamadı.'
      }</div>`;
      this.updateSummary();
      return;
    }

    const items = visible
      .map((file) => {
        const checked = this.selectedIds.has(file.id);
        const safeId = escapeHtml(file.id);
        const safeLabel = escapeHtml(prettifyFileId(file.id));
        return (
          `<li><label class="dl-file-label${checked ? ' is-checked' : ''}">` +
          `<input type="checkbox" data-file-id="${safeId}"${checked ? ' checked' : ''} />` +
          `${ICON_SPREADSHEET()}` +
          `<span class="dl-file-name">${safeLabel}</span>` +
          `<span class="dl-file-size tabular-nums">${formatFileSize(file.size)}</span>` +
          `</label></li>`
        );
      })
      .join('');

    this.listEl.innerHTML = `<fieldset style="border:0;padding:0;margin:0"><legend class="sr-only">İndirilecek il dosyaları</legend><ul class="dl-file-ul">${items}</ul></fieldset>`;
    this.updateSummary();
  }

  private updateSummary(): void {
    let totalSize = 0;
    for (const f of this.files) {
      if (this.selectedIds.has(f.id)) totalSize += f.size;
    }
    this.summaryEl.textContent = `${this.selectedIds.size} dosya seçildi · ${formatFileSize(totalSize)}`;
    this.submitBtn.disabled = this.selectedIds.size === 0 || this.loading;
  }

  private async handleDownload(): Promise<void> {
    const year = Number(this.yearSelect.value);
    if (this.downloading || !year || this.selectedIds.size === 0 || this.loading) return;
    this.downloading = true;
    this.submitBtn.setAttribute('aria-disabled', 'true');
    this.submitIcon.outerHTML = ICON_LOADER('icon-16 spin');
    this.submitIcon = this.submitBtn.querySelector('svg') as unknown as HTMLElement;
    this.submitLabel.textContent = 'İndiriliyor…';
    this.setError(null);

    try {
      await downloadFiles(year, Array.from(this.selectedIds));
    } catch (err) {
      console.error('[DownloadModal] İndirme hatası:', err);
      this.setError(toUserErrorMessage(err, 'download'));
    } finally {
      this.downloading = false;
      this.submitBtn.removeAttribute('aria-disabled');
      this.submitIcon.outerHTML = ICON_DOWNLOAD('icon-16');
      this.submitIcon = this.submitBtn.querySelector('svg') as unknown as HTMLElement;
      this.submitLabel.textContent = 'Zip Olarak İndir';
    }
  }
}
