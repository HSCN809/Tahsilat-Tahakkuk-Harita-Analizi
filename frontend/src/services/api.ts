import type { ConfigResponse, DataResponse, FilesResponse } from '../types';

export type ErrorContext = 'data' | 'config' | 'files' | 'download' | 'render';

export type ErrorCode =
  | 'offline'
  | 'network'
  | 'timeout'
  | 'bad_request'
  | 'unauthorized'
  | 'not_found'
  | 'rate_limit'
  | 'unavailable'
  | 'server'
  | 'invalid_response'
  | 'download_interrupted';

export class ApiError extends Error {
  readonly code: ErrorCode;
  readonly status?: number;

  constructor(code: ErrorCode, options?: { status?: number; cause?: unknown }) {
    super(code, options?.cause !== undefined ? { cause: options.cause } : undefined);
    this.name = 'ApiError';
    this.code = code;
    this.status = options?.status;
  }
}

function isOffline(): boolean {
  return typeof navigator !== 'undefined' && navigator.onLine === false;
}

function statusToErrorCode(status: number): ErrorCode {
  if (status === 400) return 'bad_request';
  if (status === 401 || status === 403) return 'unauthorized';
  if (status === 404) return 'not_found';
  if (status === 408) return 'timeout';
  if (status === 429) return 'rate_limit';
  if (status === 502 || status === 503 || status === 504) return 'unavailable';
  if (status >= 500) return 'server';
  return 'bad_request';
}

const CONTEXT_FALLBACK: Record<ErrorContext, string> = {
  data: 'Veriler yüklenirken beklenmeyen bir sorun oluştu. Sayfayı yenileyip tekrar deneyin.',
  config: 'Yıl değiştirilirken beklenmeyen bir sorun oluştu. Sayfayı yenileyip tekrar deneyin.',
  files: 'Dosya listesi yüklenirken beklenmeyen bir sorun oluştu. Lütfen tekrar deneyin.',
  download: 'Dosyalar indirilirken beklenmeyen bir sorun oluştu. Lütfen tekrar deneyin.',
  render: 'Veriler ekranda gösterilirken beklenmeyen bir sorun oluştu. Sayfayı yenileyip tekrar deneyin.',
};

export function toUserErrorMessage(err: unknown, context: ErrorContext): string {
  if (context === 'render') {
    return CONTEXT_FALLBACK.render;
  }

  let code: ErrorCode | null = null;
  if (err instanceof ApiError) {
    code = err.code;
  } else if (err instanceof DOMException && err.name === 'TimeoutError') {
    code = 'timeout';
  } else if (isOffline()) {
    code = 'offline';
  }

  switch (code) {
    case 'offline':
      return 'İnternet bağlantınız kesilmiş görünüyor. Bağlantınızı kontrol edip tekrar deneyin.';
    case 'network':
      return context === 'download'
        ? 'İndirme bağlantısı kurulamadı. İnternet bağlantınızı kontrol edip tekrar deneyin.'
        : 'Sunucuya şu an ulaşılamıyor. İnternet bağlantınızı kontrol edip biraz sonra tekrar deneyin.';
    case 'timeout':
      if (context === 'download') return 'Dosyalar hazırlanırken süre doldu. Daha az il seçip tekrar deneyin.';
      if (context === 'data') return 'Seçili veriler beklenenden uzun sürdü. Lütfen tekrar deneyin.';
      if (context === 'config') return 'Seçili yılın bilgileri zamanında yüklenemedi. Lütfen tekrar deneyin.';
      return 'Dosya listesi zamanında yüklenemedi. Lütfen tekrar deneyin.';
    case 'bad_request':
      if (context === 'download') {
        return 'İndirme seçiminiz geçersiz veya tek seferdeki dosya sınırını aşıyor. Seçiminizi kontrol edip tekrar deneyin.';
      }
      if (context === 'data') return 'Seçili yıl, ay veya kalem bilgisi geçersiz. Filtreleri değiştirip tekrar deneyin.';
      if (context === 'config') return 'Seçili yıl geçersiz. Başka bir yıl seçip tekrar deneyin.';
      return 'Seçili yıl için dosya isteği oluşturulamadı. Başka bir yıl seçip tekrar deneyin.';
    case 'unauthorized':
      return 'Bu işlem için erişim şu an kısıtlı. Sayfayı yenileyip tekrar deneyin.';
    case 'not_found':
      if (context === 'data') {
        return 'Seçtiğiniz yıl, ay ve kalem için kayıt bulunamadı. Farklı bir dönem veya kalem seçebilirsiniz.';
      }
      if (context === 'config') return 'Seçtiğiniz yıl için veri bulunamadı. Başka bir yıl seçebilirsiniz.';
      if (context === 'files') return 'Seçtiğiniz yıl için indirilebilir ham Excel dosyası henüz eklenmemiş.';
      return 'Seçtiğiniz dosyalar bulunamadı. Pencereyi kapatıp listeyi yenileyerek tekrar deneyin.';
    case 'rate_limit':
      return context === 'download'
        ? 'Kısa sürede çok fazla indirme isteği yaptınız. Bir süre bekleyip tekrar deneyin.'
        : 'Kısa sürede çok fazla işlem yapıldı. Birkaç saniye bekleyip tekrar deneyin.';
    case 'unavailable':
      return 'Hizmet şu an geçici olarak yoğun veya bakımda. Biraz bekleyip tekrar deneyin.';
    case 'server':
      if (context === 'download') return 'Dosyalar hazırlanırken geçici bir sorun oluştu. Biraz sonra tekrar deneyin.';
      if (context === 'data') return 'Veriler getirilirken geçici bir sorun oluştu. Biraz sonra tekrar deneyin.';
      if (context === 'config') return 'Seçili yılın seçenekleri yüklenirken geçici bir sorun oluştu. Biraz sonra tekrar deneyin.';
      return 'Dosya listesi alınırken geçici bir sorun oluştu. Biraz sonra tekrar deneyin.';
    case 'invalid_response':
      if (context === 'data') return 'Alınan vergi verileri okunamadı. Sayfayı yenileyip tekrar deneyin.';
      if (context === 'config') return 'Seçili yılın bilgileri okunamadı. Sayfayı yenileyip tekrar deneyin.';
      if (context === 'files') return 'Dosya listesi okunamadı. Pencereyi kapatıp tekrar deneyin.';
      return 'İndirilen arşiv dosyası hazırlanamadı. Lütfen tekrar deneyin.';
    case 'download_interrupted':
      return 'İndirme tamamlanmadan bağlantı kesildi. İnternet bağlantınızı kontrol edip tekrar deneyin.';
    default:
      return CONTEXT_FALLBACK[context];
  }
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
      throw new ApiError('timeout', { cause: err });
    }
    console.error(`[api] Ağ hatası: ${url}`, err);
    throw new ApiError(isOffline() ? 'offline' : 'network', { cause: err });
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
    throw new ApiError(statusToErrorCode(response.status), { status: response.status });
  }

  let json: unknown;
  try {
    json = await response.json();
  } catch (err) {
    console.error(`[api] JSON okunamadı: ${url}`, err);
    throw new ApiError('invalid_response', { cause: err });
  }
  if (!json || typeof json !== 'object') {
    console.error(`[api] Geçersiz yanıt biçimi: ${url}`);
    throw new ApiError('invalid_response');
  }
  return json as T;
}

export async function fetchConfig(year: number, signal?: AbortSignal): Promise<ConfigResponse> {
  const data = await fetchJson<ConfigResponse>(`/api/config?year=${year}`, signal);
  if (typeof data.year !== 'number' || !Array.isArray(data.months) || !Array.isArray(data.categories)) {
    console.error(`[api] Beklenmeyen yapılandırma biçimi: year=${year}`);
    throw new ApiError('invalid_response');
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
    console.error(`[api] Beklenmeyen vergi verisi biçimi: year=${year}`);
    throw new ApiError('invalid_response');
  }
  return data;
}

export async function fetchFiles(year: number, signal?: AbortSignal): Promise<FilesResponse> {
  const data = await fetchJson<FilesResponse>(`/api/files?year=${year}`, signal);
  if (typeof data.year !== 'number' || !Array.isArray(data.files)) {
    console.error(`[api] Beklenmeyen dosya listesi biçimi: year=${year}`);
    throw new ApiError('invalid_response');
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
      throw new ApiError('timeout', { cause: err });
    }
    console.error(`[api] Ağ hatası: ${url}`, err);
    throw new ApiError(isOffline() ? 'offline' : 'network', { cause: err });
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
    throw new ApiError(statusToErrorCode(response.status), { status: response.status });
  }

  let blob: Blob;
  try {
    blob = await response.blob();
  } catch (err) {
    if (err instanceof DOMException && err.name === 'TimeoutError') {
      console.error(`[api] İndirme akışı zaman aşımı: ${url}`, err);
      throw new ApiError('timeout', { cause: err });
    }
    console.error(`[api] İndirme yarıda kesildi: ${url}`, err);
    throw new ApiError(isOffline() ? 'offline' : 'download_interrupted', { cause: err });
  }

  if (blob.size === 0) {
    console.error(`[api] Boş arşiv dosyası alındı: ${url}`);
    throw new ApiError('invalid_response');
  }

  const objectUrl = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = objectUrl;
  link.download = `tahsilat-tahakkuk-${year}-ham-veri.zip`;
  document.body.appendChild(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(objectUrl);
}
