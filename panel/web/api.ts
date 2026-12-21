import { readArchive } from './archive';
import type { AddonInstall, OtaStatus, Responses } from './types';

export const copy = <T>(obj: T): T => JSON.parse(JSON.stringify(obj));
export const changed = (a: unknown, b: unknown) => JSON.stringify(a) !== JSON.stringify(b);

// Only one request per tab should compete for the panel's small worker pool.
let pending: Promise<unknown> = Promise.resolve();
function enqueue<T>(task: () => Promise<T>): Promise<T> {
  const result = pending.then(task);
  pending = result.catch(() => {});
  return result;
}
export function request<K extends keyof Responses>(path: K, data?: unknown): Promise<Responses[K]> {
  return enqueue(() => sendRequest(path, data) as Promise<Responses[K]>);
}
async function sendRequest(path: string, data?: unknown): Promise<unknown> {
  const options =
    data === undefined
      ? {}
      : {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(data),
        };
  // A stalled connection must not block subsequent operations. The initial
  // login can spend 45 seconds waiting for confirmation on the LCD.
  const controller = new AbortController();
  const timeout = setTimeout(
    () => controller.abort(),
    path === 'login' || path === 'ota/install' ? 60000 : 15000,
  );
  try {
    const response = await fetch(`/api/${path}`, { ...options, signal: controller.signal });
    if (!response.ok) throw response.status;
    return await response.json();
  } finally {
    clearTimeout(timeout);
  }
}

// Keep the picker limits in sync with package::MAX_BYTES and backups::MAX_BYTES.
// The panel still validates the contents before any change is applied.
export function chooseUpload(event: Event, kind: 'firmware' | 'backup', invalid: () => void) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  const firmware = kind === 'firmware';
  const limit = firmware ? 32 * 1024 * 1024 + 4096 + 76 : 512 * 1024;
  if (file.size > 0 && file.size <= limit && file.name.toLowerCase().endsWith(firmware ? '.lair' : '.json')) {
    return file;
  }
  input.value = '';
  invalid();
}

// Use XHR for binary uploads because Fetch does not expose upload progress.
function sendFile<T>(
  path: 'ota/upload' | 'restore' | 'addons/install',
  file: Blob,
  progress: (sent: number, total: number) => void,
): Promise<T> {
  return enqueue(
    () =>
      new Promise<T>((resolve, reject) => {
        const xhr = new XMLHttpRequest();
        xhr.open('POST', `/api/${path}`);
        xhr.setRequestHeader('Content-Type', 'application/octet-stream');
        xhr.responseType = 'json';
        xhr.timeout = path === 'ota/upload' ? 180000 : 60000;
        xhr.upload.onprogress = (event) => progress(event.loaded, file.size);
        xhr.onload = () => {
          if (xhr.status < 200 || xhr.status >= 300) reject(xhr.status);
          else if (xhr.response === null) reject(new Error('Invalid response'));
          else resolve(xhr.response as T);
        };
        xhr.onerror = xhr.ontimeout = xhr.onabort = () => reject(new Error('File transfer interrupted'));
        progress(0, file.size);
        xhr.send(file);
      }),
  );
}

export const uploadFirmware = (file: File, progress: (sent: number, total: number) => void) =>
  sendFile<OtaStatus>('ota/upload', file, progress);
export const restoreBackup = (file: File, progress: (sent: number, total: number) => void) =>
  sendFile<{ ok: true }>('restore', file, progress);

// Keep in sync with addons::MAX_BYTES. A package is JSON and SVG text only.
export const ADDON_MAX_BYTES = 1 << 20;

/** The files of a package folder, by their path inside it. */
export async function readPackage(files: FileList): Promise<Record<string, string> | null> {
  const result: Record<string, string> = {};
  let total = 0;
  for (const file of Array.from(files)) {
    // Drop the chosen folder itself: manifest.json sits at the top.
    const path = (file.webkitRelativePath || file.name).split('/').slice(1).join('/') || file.name;
    // Neither do archives made by `lair pack` in the project belong to it.
    if (path.endsWith('.lair') || path.split('/').some((part) => part.startsWith('.'))) continue;
    total += file.size;
    if (total > ADDON_MAX_BYTES) return null;
    result[path] = await file.text();
  }
  return 'manifest.json' in result ? result : null;
}

/** The files of an add-on archive, by their path inside it. */
export const readPackageFile = (file: File) => readArchive(file, ADDON_MAX_BYTES);

export const installPackage = (files: Record<string, string>) => {
  const body = new Blob([JSON.stringify({ files })], { type: 'application/octet-stream' });
  return sendFile<AddonInstall>('addons/install', body, () => {});
};

export const downloadBackup = () => download('/api/backup', 'local-air-backup.json');
export const downloadJournal = () => download('/api/debug-log', 'local-air-debug.log');

function download(path: string, name: string) {
  return enqueue(async () => {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 60000);
    try {
      const response = await fetch(path, { signal: controller.signal });
      if (!response.ok) throw response.status;
      const url = URL.createObjectURL(await response.blob());
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = name;
      anchor.click();
      // Keep the object URL available while the browser starts saving.
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } finally {
      clearTimeout(timeout);
    }
  });
}
