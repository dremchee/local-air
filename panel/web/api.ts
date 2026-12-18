import type { Responses } from './types';

export const copy = <T>(obj: T): T => JSON.parse(JSON.stringify(obj));
export const changed = (a: unknown, b: unknown) => JSON.stringify(a) !== JSON.stringify(b);

// Only one request per tab should compete for the panel's small worker pool.
let pending: Promise<unknown> = Promise.resolve();
export function request<K extends keyof Responses>(path: K, data?: unknown): Promise<Responses[K]> {
  const result = pending.then(() => sendRequest(path, data) as Promise<Responses[K]>);
  pending = result.catch(() => {});
  return result;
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
  const timeout = setTimeout(() => controller.abort(), path === 'login' ? 60000 : 15000);
  try {
    const response = await fetch(`/api/${path}`, { ...options, signal: controller.signal });
    if (!response.ok) throw response.status;
    return await response.json();
  } finally {
    clearTimeout(timeout);
  }
}
