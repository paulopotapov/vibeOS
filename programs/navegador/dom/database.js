// O `indexedDB` e o `navigator.storage` e `navigator.locks`. As bases vivem numa lista só deste
// programa, por ordem: cada transação e cada abertura é um trabalho, e os trabalhos correm um
// a um, em tarefas próprias, para que os acontecimentos cheguem depois de quem os pediu. Uma
// transação acaba quando não tem mais pedidos. Se se cancela, desfaz-se o que escreveu.
const IDB_QUOTA = 8 * 1024 * 1024;
const TX_DONE = 0;
const TX_AGAIN = 1;
const TX_WAIT = 2;
const databases = new Map();
const jobs = [];
let scheduled = false;
let usedBytes = 0;

// Quem já está pronto a correr um trabalho, por ordem; um por tarefa.
const kick = () => {
  if (!scheduled) {
    scheduled = true;
    later(runJobs, 0);
  }
};
const runJobs = () => {
  scheduled = false;
  const job = jobs[0];
  if (!job) return;
  const state = job.step();
  if (state === TX_WAIT) return;
  if (state === TX_DONE) jobs.shift();
  if (jobs.length) kick();
};
const enqueue = (job) => {
  jobs.push(job);
  kick();
};

// As chaves: números < datas < textos < bytes < listas, cada uma pela sua ordem.
const idbValid = (key) => {
  if (typeof key === "number") return !Number.isNaN(key);
  if (typeof key === "string") return true;
  if (key instanceof Date) return !Number.isNaN(key.getTime());
  if (key instanceof ArrayBuffer || ArrayBuffer.isView(key)) return true;
  if (Array.isArray(key)) return key.every(idbValid);
  return false;
};
const idbRank = (key) => {
  if (typeof key === "number") return 0;
  if (key instanceof Date) return 1;
  if (typeof key === "string") return 2;
  if (key instanceof ArrayBuffer || ArrayBuffer.isView(key)) return 3;
  return 4;
};
const idbBytesOf = (key) => (key instanceof ArrayBuffer ? new Uint8Array(key) : new Uint8Array(key.buffer, key.byteOffset, key.byteLength));
const idbCompare = (a, b) => {
  const [ra, rb] = [idbRank(a), idbRank(b)];
  if (ra !== rb) return ra < rb ? -1 : 1;
  if (ra === 0) return a < b ? -1 : a > b ? 1 : 0;
  if (ra === 1) return idbCompare(a.getTime(), b.getTime());
  if (ra === 2) return a < b ? -1 : a > b ? 1 : 0;
  if (ra === 3) {
    const [x, y] = [idbBytesOf(a), idbBytesOf(b)];
    for (let at = 0; at < Math.min(x.length, y.length); at++) {
      if (x[at] !== y[at]) return x[at] < y[at] ? -1 : 1;
    }
    return x.length < y.length ? -1 : x.length > y.length ? 1 : 0;
  }
  for (let at = 0; at < Math.min(a.length, b.length); at++) {
    const order = idbCompare(a[at], b[at]);
    if (order) return order;
  }
  return a.length < b.length ? -1 : a.length > b.length ? 1 : 0;
};
// Quanto ocupa um valor, à vista: o que o site guarda não pode passar de 8 MB.
const idbBytes = (value, depth = 0) => {
  if (depth > 64) return 0;
  if (typeof value === "string") return value.length * 2;
  if (value === null || typeof value !== "object") return 8;
  if (value instanceof Date) return 8;
  if (value instanceof ArrayBuffer) return value.byteLength;
  if (ArrayBuffer.isView(value)) return value.byteLength;
  let total = 0;
  for (const name of Object.keys(value)) total += name.length * 2 + idbBytes(value[name], depth + 1);
  return total;
};

// O valor no caminho de uma chave ("a.b"), ou `undefined` se não lá estiver.
const idbPath = (value, path) => {
  if (path === "") return value;
  let at = value;
  for (const name of path.split(".")) {
    if (at === null || typeof at !== "object") return undefined;
    at = at[name];
  }
  return at;
};
const idbKeyOf = (value, keyPath) => {
  if (!Array.isArray(keyPath)) return idbPath(value, keyPath);
  const key = [];
  for (const path of keyPath) {
    const part = idbPath(value, path);
    if (part === undefined) return undefined;
    key.push(part);
  }
  return key;
};
const idbInject = (value, path, key) => {
  const names = path.split(".");
  let at = value;
  for (const name of names.slice(0, -1)) {
    if (at === null || typeof at[name] !== "object" || at[name] === null) throw failure("DataError", "Evaluating the object store's key path did not yield a value.");
    at = at[name];
  }
  at[names.at(-1)] = key;
};
// As chaves que um valor põe num índice: uma só, ou várias se o índice for `multiEntry`.
const idbIndexKeys = (index, value) => {
  const found = idbKeyOf(value, index.keyPath);
  if (found === undefined) return [];
  if (!index.multiEntry || !Array.isArray(found)) return idbValid(found) ? [found] : [];
  const keys = [];
  for (const key of found) {
    if (idbValid(key) && !keys.some((other) => idbCompare(other, key) === 0)) keys.push(key);
  }
  return keys;
};

// Onde fica uma entrada numa lista ordenada. Com `past`, quem é igual fica para trás.
const idbFind = (list, key, primary, past = false) => {
  let low = 0;
  let high = list.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    let order = idbCompare(list[middle].key, key);
    if (order === 0 && primary !== undefined) order = idbCompare(list[middle].pk, primary);
    if (order < 0 || (past && order === 0)) low = middle + 1;
    else high = middle;
  }
  return low;
};
// As entradas que cabem num intervalo, como [início, fim).
const idbSpan = (list, range) => {
  if (!range) return [0, list.length];
  const start = range.lower === undefined ? 0 : idbFind(list, range.lower, undefined, range.lowerOpen);
  const end = range.upper === undefined ? list.length : idbFind(list, range.upper, undefined, !range.upperOpen);
  return [start, Math.max(start, end)];
};
const idbRange = (query) => {
  if (query === undefined || query === null) return undefined;
  if (query instanceof IDBKeyRange) return own(query);
  if (!idbValid(query)) throw failure("DataError", "The parameter is not a valid key.");
  return { lower: query, upper: query, lowerOpen: false, upperOpen: false };
};
const idbCopy = (value) => structuredClone(value);
// Uma lista com `contains` e `item`, como o `DOMStringList` das páginas.
const nameList = (names) => {
  const list = [...names].sort();
  hide(list, { contains: (name) => list.includes(name), item: (at) => list[at] ?? null });
  return list;
};

// ---- Pedidos, acontecimentos, transações.

class IDBRequest extends EventTarget {
  constructor(source, tx) {
    super();
    Object.assign(own(this), { result: undefined, error: null, source, transaction: tx, readyState: "pending" });
  }
  get result() { return own(this).result; }
  get error() { return own(this).error; }
  get source() { return own(this).source ?? null; }
  get transaction() { return own(this).transaction ?? null; }
  get readyState() { return own(this).readyState; }
}
class IDBOpenDBRequest extends IDBRequest {}
accessors(IDBRequest.prototype, ["success", "error"]);
accessors(IDBOpenDBRequest.prototype, ["blocked", "upgradeneeded"]);
const IDBVersionChangeEvent = kindOfEvent("IDBVersionChangeEvent", { oldVersion: 0, newVersion: null });

const idbSettle = (request, result, error = null) => {
  Object.assign(own(request), { result, error, readyState: "done" });
};
// Dispara um acontecimento. Devolve `false` se alguém o impediu.
const fire = (target, type, options) => {
  const event = type instanceof Event ? type : new Event(type, options);
  return send(target, event) && !event.defaultPrevented;
};

class IDBTransaction extends EventTarget {
  constructor(db, scope, mode) {
    super();
    const job = { step: () => stepTransaction(this) };
    Object.assign(own(this), { db, scope, mode, queue: [], journal: new Map(), wrappers: new Map(), done: false, committing: false, error: null, job });
  }
  get mode() { return own(this).mode; }
  get db() { return own(this).db; }
  get error() { return own(this).error; }
  get durability() { return "default"; }
  get objectStoreNames() { return nameList(own(this).scope); }
  objectStore(name) {
    const t = own(this);
    name = String(name);
    if (!t.scope.includes(name)) throw failure("NotFoundError", `No objectStore named '${name}' in this transaction.`);
    if (t.done) throw failure("InvalidStateError", "The transaction has finished.");
    return storeOf(this, own(t.db).record.stores.get(name));
  }
  abort() {
    if (own(this).done) throw failure("InvalidStateError", "The transaction has finished.");
    abortTransaction(this, null);
  }
  commit() {
    if (own(this).done) throw failure("InvalidStateError", "The transaction has finished.");
    own(this).committing = true;
  }
}
accessors(IDBTransaction.prototype, ["complete", "abort", "error"]);

// Um pedido corre quando chega a sua vez na transação. Se a transação já acabou, não entra.
const queueRequest = (tx, source, run, request = new IDBRequest(source, tx)) => {
  const t = own(tx);
  if (t.done || t.committing) throw failure("TransactionInactiveError", "The transaction is not active.");
  t.queue.push({ request, run });
  return request;
};
const readable = (tx) => {
  if (own(tx).done) throw failure("TransactionInactiveError", "The transaction is not active.");
};
const writable = (tx) => {
  readable(tx);
  if (own(tx).mode === "readonly") throw failure("ReadOnlyError", "The transaction is read-only.");
};
// Guarda o estado antes da primeira mudança, para o `abort` poder desfazer.
const journal = (tx, store) => {
  const log = own(tx).journal;
  if (log.has(store)) return;
  log.set(store, {
    records: store.records.slice(),
    bytes: store.bytes,
    counter: store.counter,
    indexMap: new Map(store.indexes),
    indexes: [...store.indexes.values()].map((index) => [index, index.entries.slice()]),
  });
};
const stepTransaction = (tx) => {
  const t = own(tx);
  if (t.done) return TX_DONE;
  const next = t.queue.shift();
  if (!next) {
    complete(tx);
    return TX_DONE;
  }
  let value;
  try {
    value = next.run();
  } catch (thrown) {
    const error = thrown instanceof DOMException ? thrown : failure("UnknownError", String(thrown));
    idbSettle(next.request, undefined, error);
    const event = new Event("error", { bubbles: true, cancelable: true });
    if (send(next.request, event) && fire(tx, event)) abortTransaction(tx, error);
    return t.done ? TX_DONE : TX_AGAIN;
  }
  idbSettle(next.request, value);
  send(next.request, new Event("success"));
  return TX_AGAIN;
};
const complete = (tx) => {
  const t = own(tx);
  t.done = true;
  if (t.mode !== "readonly") persistAll();
  fire(tx, "complete");
  if (t.upgrade) {
    own(t.conn).upgrading = false;
    fire(t.upgrade, "success");
  }
};
// Desfaz o que a transação escreveu, já. Os acontecimentos chegam numa tarefa a seguir.
const abortTransaction = (tx, error) => {
  const t = own(tx);
  if (t.done) return;
  t.done = true;
  for (const [store, saved] of t.journal) {
    Object.assign(store, { records: saved.records, bytes: saved.bytes, counter: saved.counter, indexes: saved.indexMap });
    for (const [index, entries] of saved.indexes) index.entries = entries;
  }
  if (t.upgrade) {
    const record = own(t.db).record;
    record.version = t.oldVersion;
    if (t.created) databases.delete(record.name);
    else record.stores = t.schema;
    own(t.conn).version = t.oldVersion;
    own(t.conn).closed = true;
    record.open.delete(t.conn);
  }
  const pending = t.queue;
  t.queue = [];
  t.error = error;
  later(() => {
    for (const next of pending) {
      idbSettle(next.request, undefined, failure("AbortError", "The transaction was aborted, so the request cannot be fulfilled."));
      send(next.request, new Event("error", { bubbles: true, cancelable: true }));
    }
    fire(tx, "abort", { bubbles: true });
    if (t.upgrade) {
      idbSettle(t.upgrade, undefined, failure("AbortError", "The version change was aborted."));
      fire(t.upgrade, "error", { bubbles: true, cancelable: true });
    }
  }, 0);
};
const storeOf = (tx, record) => {
  const wrappers = own(tx).wrappers;
  if (!wrappers.has(record)) wrappers.set(record, new IDBObjectStore(tx, record));
  return wrappers.get(record);
};

// ---- Os armazéns e os índices.

// Um pedido de escrita: as chaves que tem de ter já, e a conta do que ocupa.
const writeNow = (tx, store, value, key, add) => {
  let primary = key;
  const generated = primary === undefined;
  if (generated) primary = store.counter;
  if (generated && store.keyPath !== null) idbInject(value, store.keyPath, primary);
  journal(tx, store);
  const at = idbFind(store.records, primary);
  const old = store.records[at];
  const exists = old !== undefined && idbCompare(old.key, primary) === 0;
  if (exists && add) throw failure("ConstraintError", "Key already exists in the object store.");
  const indexed = [...store.indexes.values()].map((index) => ({ index, keys: idbIndexKeys(index, value) }));
  for (const { index, keys } of indexed) {
    if (!index.unique) continue;
    for (const key of keys) {
      const clash = index.entries.some((entry) => idbCompare(entry.key, key) === 0 && !(exists && idbCompare(entry.pk, primary) === 0));
      if (clash) throw failure("ConstraintError", "Unique index constraint violated.");
    }
  }
  const size = idbBytes(value) + idbBytes(primary);
  const before = exists ? old.size : 0;
  if (storeBytes() + size - before > IDB_QUOTA) throw failure("QuotaExceededError", "The database is full.");
  if (generated) store.counter++;
  else if (typeof primary === "number" && primary >= store.counter) store.counter = Math.floor(primary) + 1;
  for (const { index, keys } of indexed) {
    if (exists) index.entries = index.entries.filter((entry) => idbCompare(entry.pk, primary) !== 0);
    for (const key of keys) index.entries.splice(idbFind(index.entries, key, primary), 0, { key, pk: primary });
  }
  store.bytes += size - before;
  const record = { key: primary, value, size };
  if (exists) store.records[at] = record;
  else store.records.splice(at, 0, record);
  return idbCopy(primary);
};
// Quanto ocupam, juntos, todos os armazéns deste programa.
const storeBytes = () => {
  loadAll();
  let total = 0;
  for (const record of databases.values()) {
    for (const store of record.stores.values()) total += store.bytes;
  }
  return total;
};
// Tira as entradas de um intervalo, e as que lhes correspondem nos índices.
const removeRange = (tx, store, range) => {
  journal(tx, store);
  const [start, end] = idbSpan(store.records, range);
  const removed = store.records.splice(start, end - start);
  for (const record of removed) store.bytes -= record.size;
  for (const index of store.indexes.values()) {
    index.entries = index.entries.filter((entry) => !removed.some((record) => idbCompare(record.key, entry.pk) === 0));
  }
};
// O registo de uma chave primária, se existir.
const recordAt = (store, primary) => {
  const record = store.records[idbFind(store.records, primary)];
  return record && idbCompare(record.key, primary) === 0 ? record : undefined;
};
// As entradas de um armazém ou de um índice que caem no intervalo.
const rowsOf = (source, range) => {
  const list = source.index ? source.index.entries : source.store.records;
  const [start, end] = idbSpan(list, range);
  return list.slice(start, end);
};
// A chave primária de uma linha, e o valor que lhe corresponde (se há).
const valueOf = (source, row) => {
  if (!source.index) return row.value;
  return recordAt(source.store, row.pk)?.value;
};

class IDBObjectStore {
  constructor(tx, store) {
    Object.assign(own(this), { tx, store });
  }
  get name() { return own(this).store.name; }
  get keyPath() { const path = own(this).store.keyPath; return Array.isArray(path) ? [...path] : path; }
  get indexNames() { return nameList(own(this).store.indexes.keys()); }
  get transaction() { return own(this).tx; }
  get autoIncrement() { return own(this).store.autoIncrement; }
  put(value, key) { return write(this, value, key, false); }
  add(value, key) { return write(this, value, key, true); }
  get(query) {
    const { tx, store } = own(this);
    const range = idbRange(query);
    return queueRequest(tx, this, () => {
      readable(tx);
      const [row] = rowsOf({ store }, range);
      return row ? idbCopy(row.value) : undefined;
    });
  }
  getKey(query) {
    const { tx, store } = own(this);
    const range = idbRange(query);
    return queueRequest(tx, this, () => {
      readable(tx);
      const [row] = rowsOf({ store }, range);
      return row ? idbCopy(row.key) : undefined;
    });
  }
  getAll(query, count) {
    const { tx, store } = own(this);
    const range = idbRange(query);
    return queueRequest(tx, this, () => {
      readable(tx);
      return rowsOf({ store }, range).slice(0, count || undefined).map((row) => idbCopy(row.value));
    });
  }
  getAllKeys(query, count) {
    const { tx, store } = own(this);
    const range = idbRange(query);
    return queueRequest(tx, this, () => {
      readable(tx);
      return rowsOf({ store }, range).slice(0, count || undefined).map((row) => idbCopy(row.key));
    });
  }
  count(query) {
    const { tx, store } = own(this);
    const range = idbRange(query);
    return queueRequest(tx, this, () => {
      readable(tx);
      return rowsOf({ store }, range).length;
    });
  }
  delete(query) {
    const { tx, store } = own(this);
    const range = idbRange(query);
    writable(tx);
    return queueRequest(tx, this, () => {
      writable(tx);
      removeRange(tx, store, range);
      return undefined;
    });
  }
  clear() {
    const { tx, store } = own(this);
    writable(tx);
    return queueRequest(tx, this, () => {
      writable(tx);
      removeRange(tx, store, undefined);
      return undefined;
    });
  }
  openCursor(query, direction = "next") { return openCursor(this, query, direction, true); }
  openKeyCursor(query, direction = "next") { return openCursor(this, query, direction, false); }
  createIndex(name, keyPath, options = {}) {
    const { tx, store } = own(this);
    schemaCheck(tx);
    name = String(name);
    if (store.indexes.has(name)) throw failure("ConstraintError", `Index '${name}' already exists.`);
    const index = { name, keyPath: Array.isArray(keyPath) ? keyPath.map(String) : String(keyPath), unique: !!options?.unique, multiEntry: !!options?.multiEntry, entries: [] };
    journal(tx, store);
    for (const record of store.records) {
      for (const key of idbIndexKeys(index, record.value)) {
        const at = idbFind(index.entries, key, record.key);
        if (index.unique && index.entries.some((entry) => idbCompare(entry.key, key) === 0)) throw failure("ConstraintError", "Unique index constraint violated.");
        index.entries.splice(at, 0, { key, pk: record.key });
      }
    }
    store.indexes.set(name, index);
    return new IDBIndex(tx, store, index);
  }
  deleteIndex(name) {
    const { tx, store } = own(this);
    schemaCheck(tx);
    name = String(name);
    if (!store.indexes.has(name)) throw failure("NotFoundError", `Index '${name}' does not exist.`);
    journal(tx, store);
    store.indexes.delete(name);
  }
  index(name) {
    const { tx, store } = own(this);
    name = String(name);
    if (!store.indexes.has(name)) throw failure("NotFoundError", `Index '${name}' does not exist.`);
    readable(tx);
    return new IDBIndex(tx, store, store.indexes.get(name));
  }
}

// As escritas de um armazém: as chaves são validadas já, como pede a especificação.
const write = (self, value, key, add) => {
  const { tx, store } = own(self);
  writable(tx);
  if (key !== undefined && !idbValid(key)) throw failure("DataError", "The parameter is not a valid key.");
  if (store.keyPath !== null) {
    if (key !== undefined) throw failure("DataError", "The object store uses in-line keys and the key parameter was provided.");
    const found = idbKeyOf(value, store.keyPath);
    if (found !== undefined && !idbValid(found)) throw failure("DataError", "The key path yields an invalid key.");
    if (found === undefined && !store.autoIncrement) throw failure("DataError", "Evaluating the object store's key path did not yield a value.");
  } else if (key === undefined && !store.autoIncrement) {
    throw failure("DataError", "No key or key generator.");
  }
  const copy = idbCopy(value);
  const primary = key === undefined ? undefined : idbCopy(key);
  return queueRequest(tx, self, () => {
    writable(tx);
    const found = store.keyPath === null ? primary : idbKeyOf(copy, store.keyPath);
    return writeNow(tx, store, copy, found, add);
  });
};

// Um índice: as mesmas leituras, mas por chave do índice.
class IDBIndex {
  constructor(tx, store, index) {
    Object.assign(own(this), { tx, store, index });
  }
  get name() { return own(this).index.name; }
  get keyPath() { const path = own(this).index.keyPath; return Array.isArray(path) ? [...path] : path; }
  get unique() { return own(this).index.unique; }
  get multiEntry() { return own(this).index.multiEntry; }
  get objectStore() { return storeOf(own(this).tx, own(this).store); }
  get(query) { return read(this, query, (row, source) => valueOf(source, row), true); }
  getKey(query) { return read(this, query, (row) => idbCopy(row.pk), true); }
  getAll(query, count) { return read(this, query, (row, source) => valueOf(source, row), false, count); }
  getAllKeys(query, count) { return read(this, query, (row) => idbCopy(row.pk), false, count); }
  count(query) { return read(this, query, () => 1, false, undefined, true); }
  openCursor(query, direction = "next") { return openCursor(this, query, direction, true); }
  openKeyCursor(query, direction = "next") { return openCursor(this, query, direction, false); }
}
// Uma leitura de índice ou de armazém: `first` diz se só se quer a primeira.
const read = (self, query, pick, first, count, isCount) => {
  const state = own(self);
  const { tx } = state;
  const range = idbRange(query);
  const source = self instanceof IDBIndex ? { index: state.index, store: state.store } : { store: state.store };
  return queueRequest(tx, self, () => {
    readable(tx);
    const rows = rowsOf(source, range);
    if (isCount) return rows.length;
    if (first) return rows[0] ? idbCopy(pick(rows[0], source)) : undefined;
    return rows.slice(0, count || undefined).map((row) => idbCopy(pick(row, source)));
  });
};
const schemaCheck = (tx) => {
  const t = own(tx);
  if (t.mode !== "versionchange" || t.done) throw failure("InvalidStateError", "The database is not being upgraded.");
};

// ---- Cursores.

class IDBCursor {
  constructor(source, tx, request, options) {
    Object.assign(own(this), { source, tx, request, busy: false, position: null, key: undefined, primaryKey: undefined, value: undefined }, options);
  }
  get source() { return own(this).source; }
  get direction() { return own(this).direction; }
  get key() { return own(this).key; }
  get primaryKey() { return own(this).primaryKey; }
  get request() { return own(this).request; }
  continue(key) {
    if (key !== undefined && !idbValid(key)) throw failure("DataError", "The parameter is not a valid key.");
    return advanceCursor(this, key, 1);
  }
  continuePrimaryKey(key, primary) {
    if (!own(this).index) throw failure("InvalidAccessError", "The cursor is not an index cursor.");
    if (!idbValid(key) || !idbValid(primary)) throw failure("DataError", "The parameter is not a valid key.");
    return advanceCursor(this, key, 1, primary);
  }
  advance(count) {
    if (!(count > 0)) throw new TypeError("A count of 0 or less is not allowed.");
    return advanceCursor(this, undefined, count);
  }
  update(value) {
    const c = own(this);
    if (!c.values) throw failure("InvalidStateError", "The cursor is a key cursor.");
    writable(c.tx);
    const copy = idbCopy(value);
    return queueRequest(c.tx, this, () => {
      writable(c.tx);
      return writeNow(c.tx, c.store, copy, idbCopy(c.primaryKey), false);
    });
  }
  delete() {
    const c = own(this);
    if (!c.values) throw failure("InvalidStateError", "The cursor is a key cursor.");
    writable(c.tx);
    return queueRequest(c.tx, this, () => {
      writable(c.tx);
      removeRange(c.tx, c.store, { lower: c.primaryKey, upper: c.primaryKey, lowerOpen: false, upperOpen: false });
      return undefined;
    });
  }
}
class IDBCursorWithValue extends IDBCursor {
  get value() { return own(this).value; }
}

// O próximo sítio a partir de onde o cursor está (ou do início), com `target` como chave
// mínima (ou máxima, ao contrário). Se não houver, `null`.
const seek = (c, target, primary) => {
  const list = c.index ? c.index.entries : c.store.records;
  const [start, end] = idbSpan(list, c.range);
  const forward = c.direction === "next" || c.direction === "nextunique";
  const unique = c.direction.endsWith("unique");
  const at = c.position;
  let from = forward ? start : end - 1;
  if (at) {
    const spot = idbFind(list, at.key, c.index ? at.pk : undefined);
    from = forward ? Math.max(start, spot) : Math.min(end - 1, spot - 1);
  }
  if (target !== undefined) {
    const spot = forward ? idbFind(list, target, primary) : idbFind(list, target, primary, true) - 1;
    from = forward ? Math.max(from, spot) : Math.min(from, spot);
  }
  for (let n = from; forward ? n < end : n >= start; n += forward ? 1 : -1) {
    const row = list[n];
    const pk = c.index ? row.pk : row.key;
    if (at) {
      let order = idbCompare(row.key, at.key);
      if (!unique && order === 0 && c.index) order = idbCompare(pk, at.pk);
      if (forward ? order <= 0 : order >= 0) continue;
    }
    return { key: row.key, pk };
  }
  return null;
};
// Anda o cursor `count` vezes, e põe o resultado no mesmo pedido.
const advanceCursor = (cursor, target, count, primary) => {
  const c = own(cursor);
  if (c.busy || c.done) throw failure("InvalidStateError", "The cursor is being iterated or has iterated past its end.");
  c.busy = true;
  own(c.request).readyState = "pending";
  return queueRequest(c.tx, cursor, () => {
    c.busy = false;
    let found = null;
    for (let times = 0; times < count; times++) {
      found = seek(c, times === 0 ? target : undefined, times === 0 ? primary : undefined);
      if (!found) break;
      c.position = found;
    }
    if (!found) {
      c.done = true;
      c.key = undefined;
      c.primaryKey = undefined;
      c.value = undefined;
      return null;
    }
    c.key = idbCopy(found.key);
    c.primaryKey = idbCopy(found.pk);
    if (c.values) {
      const record = recordAt(c.store, c.index ? found.pk : found.key);
      c.value = record ? idbCopy(record.value) : undefined;
    }
    return cursor;
  }, c.request);
};
const openCursor = (self, query, direction, values) => {
  const state = own(self);
  const { tx, store } = state;
  const index = self instanceof IDBIndex ? state.index : null;
  if (!["next", "nextunique", "prev", "prevunique"].includes(direction)) throw new TypeError("Invalid cursor direction.");
  const range = idbRange(query);
  const request = new IDBRequest(self, tx);
  const options = { store, index, range, direction, values, position: null, done: false };
  const cursor = values ? new IDBCursorWithValue(self, tx, request, options) : new IDBCursor(self, tx, request, options);
  return queueRequest(tx, self, () => {
    readable(tx);
    const c = own(cursor);
    const found = seek(c, undefined, undefined);
    if (!found) {
      c.done = true;
      return null;
    }
    c.position = found;
    c.key = idbCopy(found.key);
    c.primaryKey = idbCopy(found.pk);
    if (values) {
      const record = recordAt(store, index ? found.pk : found.key);
      c.value = record ? idbCopy(record.value) : undefined;
    }
    return cursor;
  }, request);
};

// ---- A base de dados e a ligação a ela.

class IDBDatabase extends EventTarget {
  constructor(record) {
    super();
    Object.assign(own(this), { record, closed: false, upgrading: false, version: record.version });
  }
  get name() { return own(this).record.name; }
  get version() { return own(this).version; }
  get objectStoreNames() { return nameList(own(this).record.stores.keys()); }
  close() {
    const c = own(this);
    if (c.closed) return;
    c.closed = true;
    // Fechar-se dentro de `versionchange` vale já; fora disso, chega ao disco só umas tarefas
    // depois, e quem pede abrir antes disso ainda vê a ligação aberta.
    if (versionDispatch) c.record.open.delete(this);
    else later(() => later(() => { c.record.open.delete(this); kick(); }, 0), 0);
  }
  createObjectStore(name, options = {}) {
    const c = own(this);
    const tx = c.upgradeTx;
    if (!tx || own(tx).done) throw failure("InvalidStateError", "The database is not being upgraded.");
    name = String(name);
    let keyPath = options?.keyPath ?? null;
    const autoIncrement = !!options?.autoIncrement;
    if (keyPath !== null) {
      if (Array.isArray(keyPath)) keyPath = keyPath.map(String);
      else keyPath = String(keyPath);
      if (Array.isArray(keyPath) && autoIncrement) throw failure("InvalidAccessError", "The autoIncrement option is not allowed with an array key path.");
    }
    if (c.record.stores.has(name)) throw failure("ConstraintError", `Object store '${name}' already exists.`);
    const store = { name, keyPath, autoIncrement, records: [], bytes: 0, counter: 1, indexes: new Map() };
    c.record.stores.set(name, store);
    own(tx).scope.push(name);
    return storeOf(tx, store);
  }
  deleteObjectStore(name) {
    const c = own(this);
    const tx = c.upgradeTx;
    if (!tx || own(tx).done) throw failure("InvalidStateError", "The database is not being upgraded.");
    name = String(name);
    if (!c.record.stores.has(name)) throw failure("NotFoundError", `Object store '${name}' does not exist.`);
    c.record.stores.delete(name);
  }
  transaction(names, mode = "readonly") {
    const c = own(this);
    if (c.closed) throw failure("InvalidStateError", "The database connection is closed.");
    if (c.upgradeTx && !own(c.upgradeTx).done) throw failure("InvalidStateError", "The database is being upgraded.");
    const list = typeof names === "string" ? [names] : [...names].map(String);
    if (list.length === 0) throw failure("InvalidAccessError", "No object store names were given.");
    for (const name of list) {
      if (!c.record.stores.has(name)) throw failure("NotFoundError", `No objectStore named '${name}'.`);
    }
    if (mode !== "readonly" && mode !== "readwrite") throw new TypeError("Invalid transaction mode.");
    const tx = new IDBTransaction(this, list, mode);
    enqueue(own(tx).job);
    return tx;
  }
}
accessors(IDBDatabase.prototype, ["versionchange", "close", "abort", "error"]);

// Um pedido de abrir ou de apagar: avisa as ligações antigas, e espera se alguma ficar aberta.
let versionDispatch = false;
const blockedBy = (request, record, newVersion, state) => {
  versionDispatch = true;
  try {
    for (const connection of [...record.open]) {
      if (!own(connection).closed) fire(connection, new IDBVersionChangeEvent("versionchange", { oldVersion: record.version, newVersion }));
    }
  } finally {
    versionDispatch = false;
  }
  if (!record.open.size) return false;
  if (!state.blocked) {
    state.blocked = true;
    fire(request, new IDBVersionChangeEvent("blocked", { oldVersion: record.version, newVersion }));
  }
  return true;
};

class IDBFactory {
  open(name, version) {
    loadAll();
    name = String(name);
    if (version !== undefined) {
      version = Number(version);
      if (!Number.isInteger(version) || version < 1) throw new TypeError("The version must be an integer of at least 1.");
    }
    const request = new IDBOpenDBRequest(null, null);
    const state = { blocked: false };
    enqueue({
      step: () => {
        if (own(request).readyState === "done") return TX_DONE;
        const record = databases.get(name);
        const current = record ? record.version : 0;
        const wanted = version === undefined ? (current === 0 ? 1 : current) : version;
        if (wanted < current) {
          idbSettle(request, undefined, failure("VersionError", `The requested version (${wanted}) is less than the existing version (${current}).`));
          fire(request, "error", { bubbles: true, cancelable: true });
          return TX_DONE;
        }
        if (record && wanted === current) {
          const connection = new IDBDatabase(record);
          record.open.add(connection);
          idbSettle(request, connection);
          fire(request, "success");
          return TX_DONE;
        }
        if (record && blockedBy(request, record, wanted, state)) return TX_WAIT;
        const created = !record;
        const target = record ?? { name, version: 0, stores: new Map(), open: new Set() };
        databases.set(name, target);
        const oldVersion = target.version;
        const connection = new IDBDatabase(target);
        own(connection).version = wanted;
        target.version = wanted;
        const tx = new IDBTransaction(connection, [...target.stores.keys()], "versionchange");
        Object.assign(own(tx), { upgrade: request, conn: connection, oldVersion, created, schema: new Map(target.stores), db: connection });
        own(connection).upgradeTx = tx;
        for (const store of target.stores.values()) journal(tx, store);
        target.open.add(connection);
        Object.assign(own(request), { result: connection, transaction: tx });
        fire(request, new IDBVersionChangeEvent("upgradeneeded", { oldVersion, newVersion: wanted }));
        enqueue(own(tx).job);
        return TX_DONE;
      },
    });
    return request;
  }
  deleteDatabase(name) {
    loadAll();
    name = String(name);
    const request = new IDBOpenDBRequest(null, null);
    const state = { blocked: false };
    enqueue({
      step: () => {
        const record = databases.get(name);
        if (record && blockedBy(request, record, null, state)) return TX_WAIT;
        const oldVersion = record ? record.version : 0;
        databases.delete(name);
        persistAll();
        idbSettle(request, undefined);
        fire(request, new IDBVersionChangeEvent("success", { oldVersion, newVersion: null }));
        return TX_DONE;
      },
    });
    return request;
  }
  databases() {
    loadAll();
    return Promise.resolve([...databases.values()].map((record) => ({ name: record.name, version: record.version })));
  }
  cmp(first, second) {
    if (!idbValid(first) || !idbValid(second)) throw failure("DataError", "The parameter is not a valid key.");
    return idbCompare(first, second);
  }
}

hide(global, { IDBTransaction, IDBRequest, IDBOpenDBRequest, IDBObjectStore, IDBIndex, IDBCursor, IDBCursorWithValue, IDBDatabase, IDBFactory });

// O `IDBKeyRange`: um intervalo de chaves, ou só uma.
class IDBKeyRange {
  constructor(lower, upper, lowerOpen, upperOpen) {
    Object.assign(own(this), { lower, upper, lowerOpen, upperOpen });
  }
  static only(value) {
    if (!idbValid(value)) throw failure("DataError", "The parameter is not a valid key.");
    return new IDBKeyRange(value, value, false, false);
  }
  static lowerBound(value, open = false) {
    if (!idbValid(value)) throw failure("DataError", "The parameter is not a valid key.");
    return new IDBKeyRange(value, undefined, !!open, false);
  }
  static upperBound(value, open = false) {
    if (!idbValid(value)) throw failure("DataError", "The parameter is not a valid key.");
    return new IDBKeyRange(undefined, value, false, !!open);
  }
  static bound(lower, upper, lowerOpen = false, upperOpen = false) {
    if (!idbValid(lower) || !idbValid(upper)) throw failure("DataError", "The parameter is not a valid key.");
    if (idbCompare(lower, upper) > 0) throw failure("DataError", "The lower key is greater than the upper key.");
    return new IDBKeyRange(lower, upper, !!lowerOpen, !!upperOpen);
  }
  get lower() { return own(this).lower; }
  get upper() { return own(this).upper; }
  get lowerOpen() { return own(this).lowerOpen; }
  get upperOpen() { return own(this).upperOpen; }
  includes(key) {
    const range = own(this);
    if (!idbValid(key)) throw failure("DataError", "The parameter is not a valid key.");
    if (range.lower !== undefined) {
      const order = idbCompare(key, range.lower);
      if (order < 0 || (order === 0 && range.lowerOpen)) return false;
    }
    if (range.upper !== undefined) {
      const order = idbCompare(key, range.upper);
      if (order > 0 || (order === 0 && range.upperOpen)) return false;
    }
    return true;
  }
}
hide(global, { IDBKeyRange, indexedDB: new IDBFactory() });

// ---- O disco: o que se commit escreve-se como texto (`world.databases`), e volta a ler-se
// da primeira vez que o site usa as bases. Os valores têm etiquetas, para as chaves e os
// bytes voltarem a ser o que eram.
let loaded = false;
const encodeValue = (value) => {
  if (value === undefined || typeof value === "bigint" || typeof value === "symbol" || typeof value === "function") return { t: "u" };
  if (typeof value === "number") return Number.isFinite(value) && !Object.is(value, -0) ? value : { t: "n", v: Object.is(value, -0) ? "-0" : String(value) };
  if (value === null || typeof value === "boolean" || typeof value === "string") return value;
  if (value instanceof Date) return { t: "d", v: value.getTime() };
  if (value instanceof ArrayBuffer) return { t: "b", k: "ArrayBuffer", v: hexOf(new Uint8Array(value)) };
  if (ArrayBuffer.isView(value)) return { t: "b", k: value instanceof DataView ? "DataView" : value.constructor.name, v: hexOf(new Uint8Array(value.buffer, value.byteOffset, value.byteLength)) };
  if (Array.isArray(value)) return { t: "a", v: value.map(encodeValue) };
  if (value instanceof Map) return { t: "m", v: [...value].map(([key, inner]) => [encodeValue(key), encodeValue(inner)]) };
  if (value instanceof Set) return { t: "s", v: [...value].map(encodeValue) };
  return { t: "o", v: Object.keys(value).map((name) => [name, encodeValue(value[name])]) };
};
const hexOf = (bytes) => {
  let text = "";
  for (const byte of bytes) text += (byte < 16 ? "0" : "") + byte.toString(16);
  return text;
};
const idbHexBytes = (text) => {
  const bytes = new Uint8Array(text.length / 2);
  for (let at = 0; at < bytes.length; at++) bytes[at] = parseInt(text.slice(at * 2, at * 2 + 2), 16);
  return bytes;
};
const decodeValue = (encoded) => {
  if (encoded === null || typeof encoded !== "object") return encoded;
  switch (encoded.t) {
    case "u": return undefined;
    case "n": return Number(encoded.v);
    case "d": return new Date(encoded.v);
    case "b": {
      const bytes = idbHexBytes(encoded.v);
      if (encoded.k === "ArrayBuffer") return bytes.buffer;
      if (encoded.k === "DataView") return new DataView(bytes.buffer);
      return new globalThis[encoded.k](bytes.buffer);
    }
    case "a": return encoded.v.map(decodeValue);
    case "m": return new Map(encoded.v.map(([key, inner]) => [decodeValue(key), decodeValue(inner)]));
    case "s": return new Set(encoded.v.map(decodeValue));
    default: {
      const object = {};
      for (const [name, inner] of encoded.v) object[name] = decodeValue(inner);
      return object;
    }
  }
};
// Escreve tudo o que há, depois de um commit que mudou algo.
const persistAll = () => {
  const all = [...databases.values()].map((record) => ({
    name: record.name,
    version: record.version,
    stores: [...record.stores.values()].map((store) => ({
      name: store.name,
      keyPath: store.keyPath,
      autoIncrement: store.autoIncrement,
      counter: store.counter,
      records: store.records.map((row) => [encodeValue(row.key), encodeValue(row.value)]),
      indexes: [...store.indexes.values()].map((index) => ({ name: index.name, keyPath: index.keyPath, unique: index.unique, multiEntry: index.multiEntry })),
    })),
  }));
  d.keepDatabases(JSON.stringify(all));
};
// Lê o que o site guardou da última vez, e recalcula os índices a partir dos registos.
const loadAll = () => {
  if (loaded) return;
  loaded = true;
  const text = d.databases();
  if (!text) return;
  for (const saved of JSON.parse(text)) {
    const record = { name: saved.name, version: saved.version, stores: new Map(), open: new Set() };
    for (const savedStore of saved.stores) {
      const store = { name: savedStore.name, keyPath: savedStore.keyPath, autoIncrement: savedStore.autoIncrement, records: [], bytes: 0, counter: savedStore.counter, indexes: new Map() };
      for (const savedIndex of savedStore.indexes) store.indexes.set(savedIndex.name, { ...savedIndex, entries: [] });
      for (const [encodedKey, encodedValue] of savedStore.records) {
        const key = decodeValue(encodedKey);
        const value = decodeValue(encodedValue);
        const size = idbBytes(value) + idbBytes(key);
        store.records.push({ key, value, size });
        store.bytes += size;
        for (const index of store.indexes.values()) {
          for (const indexKey of idbIndexKeys(index, value)) index.entries.splice(idbFind(index.entries, indexKey, key), 0, { key: indexKey, pk: key });
        }
      }
      record.stores.set(store.name, store);
    }
    databases.set(record.name, record);
  }
};

// ---- `navigator.storage` e `navigator.locks`.

const persistence = { granted: false };
class StorageManager {
  estimate() { return Promise.resolve({ quota: IDB_QUOTA, usage: storeBytes() }); }
  persist() {
    persistence.granted = true;
    return Promise.resolve(true);
  }
  persisted() { return Promise.resolve(persistence.granted); }
}
// Cada nome tem a sua fila: quem está à frente tem o cadeado, os outros esperam.
const lockQueues = new Map();
const lockStart = (name) => {
  const list = lockQueues.get(name);
  if (!list || !list.length) return;
  const entry = list[0];
  if (entry.started) return;
  entry.started = true;
  later(() => {
    let result;
    try {
      result = entry.callback(new Lock(name));
    } catch (thrown) {
      result = Promise.reject(thrown);
    }
    const release = () => {
      list.shift();
      if (!list.length) lockQueues.delete(name);
      else lockStart(name);
    };
    Promise.resolve(result).then((value) => { release(); entry.resolve(value); }, (reason) => { release(); entry.reject(reason); });
  }, 0);
};
class Lock {
  constructor(name) { own(this).name = name; }
  get name() { return own(this).name; }
  get mode() { return "exclusive"; }
}
class LockManager {
  request(name, options, callback) {
    if (typeof options === "function") {
      callback = options;
      options = {};
    }
    if (typeof callback !== "function") throw new TypeError("The callback must be a function.");
    name = String(name);
    return new Promise((resolve, reject) => {
      const list = lockQueues.get(name) ?? [];
      lockQueues.set(name, list);
      if (options?.ifAvailable) {
        // Vê-se numa tarefa própria se o cadeado está ocupado a essa altura.
        later(() => {
          const free = !(lockQueues.get(name)?.length);
          if (free) {
            const queue = lockQueues.get(name) ?? [];
            lockQueues.set(name, queue);
            queue.push({ callback, resolve, reject, started: false });
            lockStart(name);
          } else {
            Promise.resolve().then(() => callback(null)).then(resolve, reject);
          }
        }, 0);
        return;
      }
      list.push({ callback, resolve, reject, started: false });
      lockStart(name);
    });
  }
  query() {
    const held = [];
    const pending = [];
    for (const [name, list] of lockQueues) {
      list.forEach((entry, at) => (at === 0 ? held : pending).push({ name, mode: "exclusive", clientId: "" }));
    }
    return new Promise((resolve) => later(() => resolve({ held, pending }), 0));
  }
}
const storageManager = new StorageManager();
const lockManager = new LockManager();
