// One serializable transaction per request, including across same-origin tabs.
// Rust owns the journal and validation. A candidate is acknowledged only on commit.
export function inventoryStore(ready, inventory, name = "forma-inventory-v1") {
  let database;
  function connect() {
    return new Promise((resolve, reject) => {
      const request = indexedDB.open(name, 1);
      request.onupgradeneeded = () => request.result.createObjectStore("journals");
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  }
  return async function transact(slot, input) {
    if (typeof slot !== "string" || !slot || typeof input !== "string")
      throw TypeError("Expected a storage key and request JSON text");
    await ready;
    const db = await (database ??= connect());
    return new Promise((resolve, reject) => {
      const tx = db.transaction("journals", "readwrite", {durability: "strict"});
      const store = tx.objectStore("journals");
      const read = store.get(slot);
      let reply;
      tx.oncomplete = () => resolve(reply);
      tx.onabort = () => reject(tx.error || Error("Inventory write aborted"));
      read.onsuccess = () => {
        try {
          if (read.result === "") throw Error("Empty inventory journal");
          reply = inventory(read.result ?? "", input);
          const {checkpoint} = JSON.parse(reply);
          if (checkpoint !== undefined) store.put(checkpoint, slot);
        } catch (error) {
          tx.abort();
          reject(error);
        }
      };
    });
  };
}
