// The packager injects all four binary/text payloads into the local HTML.
async function bytes(key) {
    const raw = Uint8Array.from(atob(payload[key]), c => c.charCodeAt(0));
    const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream('gzip'));
    return new Uint8Array(await new Response(stream).arrayBuffer());
}
async function load(key) {
    const url = URL.createObjectURL(new Blob([new TextDecoder().decode(await bytes(key)).replaceAll('import.meta.url', 'location.href')], {type: 'text/javascript'}));
    try { return await import(url); } finally { URL.revokeObjectURL(url); }
}
const cad = await load('glue');
const rust = await cad.default({module_or_path: await bytes('rust')});
const mj = await (await load('engine')).default({wasmBinary: await bytes('physics')});
if (mj.mj_versionString() !== '4.1.0') throw Error('MuJoCo version mismatch');

function simulate(xml) {
    mj.FS.writeFile('/p4.xml', xml);
    const model = mj.MjModel.from_xml_path('/p4.xml');
    const data = new mj.MjData(model);
    const samples = [];
    try {
        for (let i = 0; i < 4; ++i) {
            for (let j = 0; j < 50; ++j) mj.mj_step(model, data);
            samples.push([1000 * data.qpos[0], 1000 * data.qvel[0]]);
        }
        return samples;
    } finally {
        data.delete();
        model.delete();
        mj.FS.unlink('/p4.xml');
    }
}

window.bench = input => {
    const times = [];
    let last;
    for (let i = 0; i < 6; ++i) {
        const t = performance.now();
        const result = JSON.parse(cad.measure(input));
        const u = performance.now();
        if (result.xml) result.motion = simulate(result.xml);
        times.push([u - t, performance.now() - u]);
        const current = JSON.stringify(result);
        if (i && current !== last) throw Error('Nondeterministic WASM result');
        last = current;
    }
    return {...JSON.parse(last), times, rust_memory_bytes: rust.memory.buffer.byteLength};
};

// Test-only offline store. IndexedDB add() rejects duplicate keys atomically.
function open() {
    return new Promise((resolve, reject) => {
        const r = indexedDB.open('cad175', 1);
        r.onupgradeneeded = () => r.result.createObjectStore('plate');
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(r.error);
    });
}
async function transaction(key, value) {
    const db = await open();
    try {
        return await new Promise((resolve, reject) => {
            const tx = db.transaction('plate', value ? 'readwrite' : 'readonly');
            const store = tx.objectStore('plate');
            const r = value ? store.add(value, key) : store.get(key);
            tx.oncomplete = () => resolve(r.result);
            tx.onabort = () => reject(tx.error);
        });
    } finally { db.close(); }
}
async function digest(text) {
    const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
    return Array.from(new Uint8Array(hash), v => v.toString(16).padStart(2, '0')).join('');
}
async function publish(version, spec, parent) {
    const result = JSON.parse(cad.measure(JSON.stringify({spec, k: 1})));
    if (result.error) throw Error(result.error);
    const {step, stl, tree} = result;
    const record = JSON.stringify({id:'plate', version, parent, source:'P4', spec, step, stl, tree});
    await transaction(version, record);
    return digest(record);
}
window.publish = async specs => {
    const start = performance.now();
    const first = await publish(0, specs[0], null);
    const second = await publish(1, specs[1], first);
    try { await publish(0, specs[1], null); throw Error('Overwrite accepted'); }
    catch (e) { if (e.name !== 'ConstraintError') throw e; }
    try { await publish(2, specs[2], second); throw Error('Invalid edit accepted'); }
    catch (e) { if (!String(e).includes('axis_labels')) throw e; }
    return {pins:[first,second], write_ms: performance.now() - start};
};
window.reopen = async pins => {
    const start = performance.now();
    if (await transaction(2) !== undefined) throw Error('Unexpected third version');
    let previous;
    for (const i of [0, 1]) {
        const raw = await transaction(i);
        if (await digest(raw) !== pins[i]) throw Error('Changed pin');
        const item = JSON.parse(raw);
        const result = JSON.parse(cad.measure(JSON.stringify({spec:item.spec,k:1})));
        const nodes = JSON.parse(item.tree).nodes;
        if (item.id !== 'plate' || item.version !== i || item.parent !== (i ? pins[0] : null)
            || !nodes.every(n => n.material === 'aluminum') || item.source !== 'P4'
            || item.step !== result.step || item.tree !== result.tree || item.step === previous
            || JSON.stringify(item.stl) !== JSON.stringify(result.stl)) throw Error('Reopen mismatch');
        previous = item.step;
    }
    return performance.now() - start;
};
