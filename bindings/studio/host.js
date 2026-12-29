// Filesystem-backed Studio host. The standalone build substitutes browser.js.
const api = async (path, options) => {
  const r = await fetch(path, options);
  if (!r.ok) throw Error((await r.text()).slice(0, 400) || r.statusText);
  return r;
};
const json = async (path, options) => (await api(path, options)).json();

export const host = {
  clearanceExample: () => json('/clearance-example.json'),
  list: () => json('/jobs'),
  get: (id) => json('/jobs/' + id),
  start: (brief, motion) =>
    json('/jobs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ brief, motion: motion || null }),
    }),
  resume: (id) => json('/jobs/' + id + '/resume', { method: 'POST' }),
  href: (id, name) => '/jobs/' + id + '/' + name,
  bytes: async (id, name) =>
    new Uint8Array(await (await api('/jobs/' + id + '/' + name)).arrayBuffer()),
};
