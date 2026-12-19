import type { ConfigResponse, DataResponse, FilesResponse } from '../types';

const USER_FRIENDLY_ERRORS: Record<number, string> = {
  400: 'Geçersiz istek. Lütfen filtre seçimlerinizi kontrol edin.',
  404: 'İstediğiniz veri sunucuda bulunamadı. Henüz yüklenmemiş olabilir.',
  429: 'Çok fazla istek gönderildi. Lütfen biraz bekleyip tekrar deneyin.',
  500: 'Sunucuda geçici bir sorun oluştu. Lütfen daha sonra tekrar deneyin.',
  503: 'Sunucu şu anda bakımda veya aşırı yüklü. Lütfen biraz bekleyin.',
};

function getUserMessage(status: number): string {
  return USER_FRIENDLY_ERRORS[status] ?? 'Beklenmeyen bir sorun oluştu. Lütfen daha sonra tekrar deneyin.';
}

async function fetchJson<T>(url: string, signal?: AbortSignal, timeoutMs = 15_000): Promise<T> {
  const combinedSignal = signal
    ? AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)])
    : AbortSignal.timeout(timeoutMs);

  let response: Response;
  try {
    response = await fetch(url, { signal: combinedSignal });
  } catch (err) {
    if (err instanceof DOMException && err.name === 'AbortError') {
      throw err;
    }
    if (err instanceof DOMException && err.name === 'TimeoutError') {
      console.error(`[api] Zaman aşımı: ${url}`, err);
      throw new Error('Sunucu yanıt vermedi (zaman aşımı). Lütfen tekrar deneyin.', { cause: err });
    }
    console.error(`[api] Ağ hatası: ${url}`, err);
    throw new Error('Sunucuya bağlanılamadı. İnternet bağlantınızı kontrol edin.', { cause: err });
  }

  if (!response.ok) {
    let detail = '';
    try {
      const body = (await response.json()) as { detail?: string };
      detail = body?.detail ?? '';
    } catch {
      // JSON parse edilemezse boş geç
    }
    console.error(`[api] HTTP ${response.status} - ${url}${detail ? ` | detay: ${detail}` : ''}`);
    throw new Error(getUserMessage(response.status));
  }

  const json = await response.json();
  if (!json || typeof json !== 'object') {
    throw new Error('Sunucudan geçersiz yanıt alındı.');
  }
  return json as T;
}

export async function fetchConfig(year: number, signal?: AbortSignal): Promise<ConfigResponse> {
  const data = await fetchJson<ConfigResponse>(`/api/config?year=${year}`, signal);
  if (typeof data.year !== 'number' || !Array.isArray(data.months) || !Array.isArray(data.categories)) {
    throw new Error('Yapılandırma verisi beklenmeyen biçimde geldi.');
  }
  return data;
}

export async function fetchData(
  year: number,
  category: string,
  month: string,
  signal?: AbortSignal
): Promise<DataResponse> {
  const url = `/api/data?year=${year}&category=${encodeURIComponent(category)}&month=${encodeURIComponent(month)}`;
  const data = await fetchJson<DataResponse>(url, signal);
  if (typeof data.year !== 'number' || !data.summary || !Array.isArray(data.data)) {
    throw new Error('Vergi verisi beklenmeyen biçimde geldi.');
  }
  return data;
}

export async function fetchFiles(year: number, signal?: AbortSignal): Promise<FilesResponse> {
  const data = await fetchJson<FilesResponse>(`/api/files?year=${year}`, signal);
  if (typeof data.year !== 'number' || !Array.isArray(data.files)) {
    throw new Error('Dosya listesi beklenmeyen biçimde geldi.');
  }
  return data;
}

export async function downloadFiles(year: number, ids: string[], timeoutMs = 60_000): Promise<void> {
  const query = ids.map(encodeURIComponent).join(',');
  const url = `/api/files/download?year=${year}&files=${query}`;

  let response: Response;
  try {
    response = await fetch(url, { signal: AbortSignal.timeout(timeoutMs) });
  } catch (err) {
    if (err instanceof DOMException && err.name === 'TimeoutError') {
      console.error(`[api] İndirme zaman aşımı: ${url}`, err);
      throw new Error('İndirme zaman aşımına uğradı. Daha az dosya seçip tekrar deneyin.', { cause: err });
    }
    console.error(`[api] Ağ hatası: ${url}`, err);
    throw new Error('Sunucuya bağlanılamadı. İnternet bağlantınızı kontrol edin.', { cause: err });
  }

  if (!response.ok) {
    let detail = '';
    try {
      const body = (await response.json()) as { detail?: string };
      detail = body?.detail ?? '';
    } catch {
      // JSON parse edilemezse boş geç
    }
    console.error(`[api] HTTP ${response.status} - ${url}${detail ? ` | detay: ${detail}` : ''}`);
    throw new Error(getUserMessage(response.status));
  }

  const blob = await response.blob();
  const objectUrl = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = objectUrl;
  link.download = `tahsilat-tahakkuk-${year}-ham-veri.zip`;
  document.body.appendChild(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(objectUrl);
}
