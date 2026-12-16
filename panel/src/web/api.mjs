export const copy = (obj) => JSON.parse(JSON.stringify(obj));
export const changed = (a, b) => JSON.stringify(a) !== JSON.stringify(b);

// Only one request per tab should compete for the panel's small worker pool.
let pending = Promise.resolve();
export function request(path, data) {
  const result = pending.then(() => sendRequest(path, data));
  pending = result.catch(() => {});
  return result;
}
async function sendRequest(path, data) {
  const options =
    data === undefined
      ? {}
      : {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(data),
        };
  const response = await fetch(`/api/${path}`, options);
  if (!response.ok) throw response.status;
  return response.json();
}
