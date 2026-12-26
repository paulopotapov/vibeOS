
  // ---- Peças pequenas que as aplicações esperam encontrar no `window` e no `document`.
  // Cada uma faz o básico do que a Web promete; o que o vibeOS não consegue fazer (como
  // ler a área de transferência) recusa com educação, em vez de deixar a página rebentar.

  // ---- Área de transferência: o vibeOS não deixa uma página ler nem escrever nela.
  const refuseCopy = async () => { throw failure("NotAllowedError", "Permission denied."); };
  const clipboard = { writeText: refuseCopy, readText: refuseCopy, write: refuseCopy, read: refuseCopy };
  const CLIPBOARD_TYPES = ["text/plain", "text/html", "image/png"];
  class ClipboardItem {
    #data = new Map();
    constructor(items, { presentationStyle = "unspecified" } = {}) {
      for (const [type, value] of Object.entries(items)) {
        const kind = type.toLowerCase();
        if (!ClipboardItem.supports(kind)) throw new TypeError(`Type '${type}' not supported.`);
        this.#data.set(kind, typeof value === "string" ? new Blob([value], { type: kind }) : value);
      }
      this.presentationStyle = presentationStyle;
    }
    get types() { return [...this.#data.keys()]; }
    async getType(type) {
      const kind = String(type).toLowerCase();
      if (!this.#data.has(kind)) throw failure("NotFoundError", `Type '${type}' not found.`);
      return this.#data.get(kind);
    }
    static supports(type) {
      const kind = String(type).toLowerCase();
      return CLIPBOARD_TYPES.includes(kind) || kind.startsWith("web ");
    }
  }

  // ---- Trabalhadores de serviço: o vibeOS não os deixa instalar, e diz porquê com educação.
  const serviceWorker = {
    register: async () => { throw failure("NotSupportedError", "Service workers are not supported in this browser."); },
    getRegistration: async () => undefined,
    getRegistrations: async () => [],
    startMessages: nothing,
    ready: new Promise(nothing),
    controller: null,
    oncontrollerchange: null,
    onmessage: null,
    addEventListener: nothing,
    removeEventListener: nothing,
  };

  // ---- Notificações: sem permissão, nada se mostra e quem pergunta ouve que não.
  class Notification extends EventTarget {
    constructor(title, options = {}) {
      super();
      this.title = String(title);
      this.body = options.body ?? "";
      this.tag = options.tag ?? "";
      this.icon = options.icon ?? "";
    }
    close() {}
    static requestPermission() { return Promise.resolve("denied"); }
  }
  Notification.permission = "denied";
  Notification.maxActions = 0;
  accessors(Notification.prototype, ["click", "close", "error", "show"]);

  // ---- Medição: as marcas e medidas ficam guardadas, e os observadores ouvem-nas.
  class PerformanceEntry {
    constructor(name, entryType, startTime, duration) {
      this.name = name;
      this.entryType = entryType;
      this.startTime = startTime;
      this.duration = duration;
    }
    toJSON() { return { name: this.name, entryType: this.entryType, startTime: this.startTime, duration: this.duration }; }
  }
  class PerformanceMark extends PerformanceEntry {
    constructor(name, detail, startTime) {
      super(name, "mark", startTime, 0);
      this.detail = detail ?? null;
    }
  }
  class PerformanceMeasure extends PerformanceEntry {
    constructor(name, startTime, duration, detail) {
      super(name, "measure", startTime, duration);
      this.detail = detail ?? null;
    }
  }
  const perfEntries = [];
  const perfObservers = new Set();
  const PERF_TYPES = ["mark", "measure"];
  const perfNow = () => now() - started;
  const perfTell = (entry) => {
    for (const observer of perfObservers) {
      if (!observer.wants(entry.entryType)) continue;
      observer.queued.push(entry);
      if (!observer.scheduled) {
        observer.scheduled = true;
        later(() => {
          observer.scheduled = false;
          const batch = observer.queued.splice(0);
          if (batch.length && perfObservers.has(observer)) observer.callback(perfList(batch), observer);
        }, 0);
      }
    }
  };
  const perfList = (entries) => ({
    getEntries: () => entries.slice(),
    getEntriesByName: (name, type) => entries.filter((entry) => entry.name === String(name) && (type === undefined || entry.entryType === type)),
    getEntriesByType: (type) => entries.filter((entry) => entry.entryType === String(type)),
  });
  const perfTime = (point) => {
    if (point === undefined) return 0;
    if (typeof point === "number") return point;
    const mark = perfEntries.findLast((entry) => entry.entryType === "mark" && entry.name === String(point));
    if (!mark) throw failure("SyntaxError", `The mark '${point}' does not exist.`);
    return mark.startTime;
  };
  class PerformanceObserver {
    #callback;
    constructor(callback) {
      if (typeof callback !== "function") throw new TypeError("Failed to construct 'PerformanceObserver': The callback provided as parameter 1 is not a function.");
      this.#callback = callback;
      this.types = [];
      this.queued = [];
      this.scheduled = false;
    }
    get callback() { return this.#callback; }
    wants(type) { return this.types.includes(type); }
    observe(options = {}) {
      const asked = options.entryTypes ?? (options.type ? [options.type] : []);
      this.types = asked.filter((type) => PERF_TYPES.includes(String(type)));
      perfObservers.add(this);
    }
    disconnect() {
      perfObservers.delete(this);
      this.queued.length = 0;
    }
    takeRecords() { return this.queued.splice(0); }
    static get supportedEntryTypes() { return PERF_TYPES.slice(); }
  }
  const performance = {
    timeOrigin: started,
    now: perfNow,
    mark(name, { detail, startTime } = {}) {
      const entry = new PerformanceMark(String(name), detail, startTime ?? perfNow());
      perfEntries.push(entry);
      perfTell(entry);
      return entry;
    },
    measure(name, start, end) {
      const options = typeof start === "object" && start !== null ? start : {};
      const from = options.start !== undefined ? perfTime(options.start) : perfTime(start);
      const to = options.end !== undefined ? perfTime(options.end) : end !== undefined ? perfTime(end) : perfNow();
      const entry = new PerformanceMeasure(String(name), from, options.duration ?? to - from, options.detail);
      perfEntries.push(entry);
      perfTell(entry);
      return entry;
    },
    getEntries: () => perfEntries.slice().sort((a, b) => a.startTime - b.startTime),
    getEntriesByName: (name, type) => perfEntries.filter((entry) => entry.name === String(name) && (type === undefined || entry.entryType === String(type))),
    getEntriesByType: (type) => perfEntries.filter((entry) => entry.entryType === String(type)),
    clearMarks(name) { perfClear("mark", name); },
    clearMeasures(name) { perfClear("measure", name); },
    timing: { navigationStart: started, fetchStart: started, responseStart: started, responseEnd: started, domLoading: started, domInteractive: started, loadEventEnd: started },
    navigation: { type: 0, redirectCount: 0 },
    toJSON() { return { timeOrigin: started }; },
  };
  const perfClear = (type, name) => {
    for (let at = perfEntries.length - 1; at >= 0; at--) {
      if (perfEntries[at].entryType === type && (name === undefined || perfEntries[at].name === String(name))) perfEntries.splice(at, 1);
    }
  };

  // ---- A janela ao pormenor: a parte visível da página.
  class VisualViewport extends EventTarget {
    get width() { return d.view()[0]; }
    get height() { return d.view()[1]; }
    get scale() { return 1; }
    get offsetLeft() { return 0; }
    get offsetTop() { return 0; }
    get pageLeft() { return 0; }
    get pageTop() { return d.view()[2]; }
  }
  accessors(VisualViewport.prototype, ["resize", "scroll"]);
  const visualViewport = new VisualViewport();

  // ---- Folhas de estilo feitas em JavaScript: as regras são bocados de texto.
  // Separa-se por chavetas ao mesmo nível, como o navegador faria.
  const ruleTexts = (text) => {
    const rules = [];
    let depth = 0;
    let from = 0;
    for (let at = 0; at < text.length; at++) {
      const one = text[at];
      if (one === "{") depth++;
      else if (one === "}" && depth > 0 && --depth === 0) {
        rules.push(text.slice(from, at + 1).trim());
        from = at + 1;
      } else if (one === ";" && depth === 0) {
        const piece = text.slice(from, at + 1).trim();
        if (piece) rules.push(piece);
        from = at + 1;
      }
    }
    const rest = text.slice(from).trim();
    if (rest) rules.push(rest);
    return rules;
  };
  class CSSStyleSheet {
    #rules = [];
    constructor({ media = "", disabled = false } = {}) {
      this.media = String(media);
      this.disabled = disabled;
      this.title = null;
      this.ownerNode = null;
    }
    get cssRules() { return this.#rules.map((cssText) => ({ cssText, type: 1 })); }
    get rules() { return this.cssRules; }
    replaceSync(text) { this.#rules = ruleTexts(String(text)); }
    replace(text) {
      this.replaceSync(text);
      return Promise.resolve(this);
    }
    insertRule(rule, index = 0) {
      if (index > this.#rules.length) throw failure("IndexSizeError", "Failed to execute 'insertRule' on 'CSSStyleSheet': The index provided is greater than the length of the rule list.");
      const text = String(rule).trim();
      if (!text) throw failure("SyntaxError", "Failed to execute 'insertRule' on 'CSSStyleSheet': Failed to parse the rule.");
      this.#rules.splice(index, 0, text);
      return index;
    }
    deleteRule(index) {
      if (index >= this.#rules.length) throw failure("IndexSizeError", "Failed to execute 'deleteRule' on 'CSSStyleSheet': The index provided is outside the range.");
      this.#rules.splice(index, 1);
    }
  }
  hide(global, { visualViewport, ClipboardItem, Notification, PerformanceEntry, PerformanceMark, PerformanceMeasure, PerformanceObserver, performance, CSSStyleSheet });

  // As folhas adotadas aplicam-se como uma etiqueta `<style>` escondida no fim da cabeça.
  let adoptedMirror = null;
  const showAdopted = (root) => {
    const text = (own(root).sheets ?? []).map((sheet) => sheet.cssRules.map((rule) => rule.cssText).join("\n")).join("\n");
    if (!adoptedMirror) {
      adoptedMirror = document.createElement("style");
      adoptedMirror.setAttribute("data-adopted", "");
      adoptedMirror.textContent = text;
      (document.head ?? document.documentElement).append(adoptedMirror);
      return;
    }
    adoptedMirror.textContent = text;
  };

  // ---- Elementos personalizados podem pedir os `ElementInternals`.
  class ElementInternals {
    #host;
    #value = null;
    #message = "";
    constructor(host) {
      this.#host = host;
      this.states = new Set();
    }
    get shadowRoot() { return this.#host.shadowRoot ?? null; }
    get form() { return null; }
    get willValidate() { return false; }
    get validationMessage() { return this.#message; }
    get validity() { return { valid: true, valueMissing: false, typeMismatch: false, patternMismatch: false, tooLong: false, tooShort: false, rangeUnderflow: false, rangeOverflow: false, stepMismatch: false, badInput: false, customError: false }; }
    setFormValue(value) { this.#value = value ?? null; }
    get formValue() { return this.#value; }
    setValidity(flags = {}, message = "") { this.#message = Object.keys(flags).length ? String(message) : ""; }
    checkValidity() { return true; }
    reportValidity() { return true; }
  }
  const internalsOf = new WeakMap();
  hide(HTMLElement.prototype, {
    attachInternals() {
      if (!this.localName.includes("-")) throw failure("NotSupportedError", "Unable to attach ElementInternals to non-custom elements.");
      if (internalsOf.has(this)) throw failure("NotSupportedError", "ElementInternals for the specified element was already created.");
      const made = new ElementInternals(this);
      internalsOf.set(this, made);
      return made;
    },
  });
  hide(global, { ElementInternals });

  // ---- Canais entre partes de uma mesma origem: quem tem o mesmo nome ouve.
  const channelsNamed = new Map();
  class BroadcastChannel extends EventTarget {
    #name;
    #open = true;
    constructor(name) {
      super();
      this.#name = String(name);
      if (!channelsNamed.has(this.#name)) channelsNamed.set(this.#name, new Set());
      channelsNamed.get(this.#name).add(this);
    }
    get name() { return this.#name; }
    postMessage(message) {
      if (!this.#open) throw failure("InvalidStateError", "Failed to execute 'postMessage' on 'BroadcastChannel': Channel is closed.");
      const data = structuredClone(message);
      for (const other of channelsNamed.get(this.#name)) {
        if (other !== this) later(() => { if (other.#open) send(other, new MessageEvent("message", { data: structuredClone(data) })); });
      }
    }
    close() {
      this.#open = false;
      channelsNamed.get(this.#name)?.delete(this);
    }
  }
  accessors(BroadcastChannel.prototype, ["message", "messageerror"]);

  // ---- Agendar trabalho por prioridade (uma só fila, por ordem de chegada).
  const scheduler = {
    postTask(work, { delay = 0, signal } = {}) {
      return new Promise((resolve, reject) => {
        if (signal?.aborted) return reject(signal.reason);
        later(() => {
          try { resolve(work()); } catch (thrown) { reject(thrown); }
        }, delay);
      });
    },
    yield: () => new Promise((resolve) => later(resolve, 0)),
  };
  hide(global, { scheduler, BroadcastChannel });

  // ---- Comprimir e descomprimir (gzip, deflate e deflate-raw). A compressão põe os dados em
  // blocos "guardados", sem os encolher, que o gzip também aceita; a descompressão é um inflate
  // pequeno, que aceita os blocos de qualquer tipo.
  const CRC_TABLE = (() => {
    const table = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      table[n] = c >>> 0;
    }
    return table;
  })();
  const crc32Of = (bytes) => {
    let c = 0xffffffff;
    for (const byte of bytes) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const adlerOf = (bytes) => {
    let a = 1;
    let b = 0;
    for (const byte of bytes) {
      a = (a + byte) % 65521;
      b = (b + a) % 65521;
    }
    return (b * 65536 + a) >>> 0;
  };
  const joined = (parts) => {
    const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
    let at = 0;
    for (const part of parts) {
      out.set(part, at);
      at += part.length;
    }
    return out;
  };
  const bytesOfPiece = (piece) => {
    if (typeof piece === "string") return new TextEncoder().encode(piece);
    if (piece instanceof ArrayBuffer) return new Uint8Array(piece);
    return new Uint8Array(piece.buffer, piece.byteOffset, piece.byteLength);
  };
  const storedBlocks = (bytes) => {
    const parts = [];
    let at = 0;
    do {
      const size = Math.min(65535, bytes.length - at);
      const last = at + size >= bytes.length ? 1 : 0;
      parts.push(Uint8Array.of(last, size & 255, size >> 8, ~size & 255, (~size >> 8) & 255), bytes.subarray(at, at + size));
      at += size;
    } while (at < bytes.length);
    return parts;
  };
  const le32 = (number) => Uint8Array.of(number & 255, (number >>> 8) & 255, (number >>> 16) & 255, (number >>> 24) & 255);
  const be32 = (number) => Uint8Array.of((number >>> 24) & 255, (number >>> 16) & 255, (number >>> 8) & 255, number & 255);
  const compressed = (bytes, format) => {
    if (format === "gzip") return joined([Uint8Array.of(0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3), ...storedBlocks(bytes), le32(crc32Of(bytes)), le32(bytes.length)]);
    if (format === "deflate") return joined([Uint8Array.of(0x78, 0x01), ...storedBlocks(bytes), be32(adlerOf(bytes))]);
    return joined(storedBlocks(bytes));
  };

  const LENGTH_BASE = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
  const LENGTH_EXTRA = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
  const DIST_BASE = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
  const DIST_EXTRA = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
  const CODE_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
  const corrupt = () => { throw failure("TypeError", "The input data is corrupted."); };
  // Códigos de Huffman por contagens, como o inflate clássico: símbolos por ordem de comprimento.
  const huffman = (lengths) => {
    const count = new Uint16Array(16);
    const symbol = new Uint16Array(lengths.length);
    for (const length of lengths) count[length]++;
    count[0] = 0;
    const offset = [0, 0];
    for (let length = 1; length < 15; length++) offset[length + 1] = offset[length] + count[length];
    lengths.forEach((length, sym) => {
      if (length) symbol[offset[length]++] = sym;
    });
    return { count, symbol };
  };
  const inflateRaw = (input) => {
    let pos = 0;
    let bit = 0;
    const bits = (need) => {
      let value = 0;
      for (let i = 0; i < need; i++) {
        if (pos >= input.length) corrupt();
        value |= ((input[pos] >> bit) & 1) << i;
        if (++bit === 8) {
          bit = 0;
          pos++;
        }
      }
      return value;
    };
    const decode = (table) => {
      let code = 0;
      let first = 0;
      let index = 0;
      for (let length = 1; length < 16; length++) {
        code |= bits(1);
        const count = table.count[length];
        if (code - count < first) return table.symbol[index + (code - first)];
        index += count;
        first = (first + count) << 1;
        code <<= 1;
      }
      return corrupt();
    };
    const codes = (lit, dist, out) => {
      for (;;) {
        const sym = decode(lit);
        if (sym < 256) out.push(sym);
        else if (sym === 256) return;
        else {
          const kind = sym - 257;
          if (kind >= 29) corrupt();
          const length = LENGTH_BASE[kind] + bits(LENGTH_EXTRA[kind]);
          const far = decode(dist);
          if (far >= 30) corrupt();
          const back = DIST_BASE[far] + bits(DIST_EXTRA[far]);
          if (back > out.length) corrupt();
          for (let k = 0; k < length; k++) out.push(out[out.length - back]);
        }
      }
    };
    const out = [];
    let last;
    do {
      last = bits(1);
      const kind = bits(2);
      if (kind === 0) {
        if (bit) {
          bit = 0;
          pos++;
        }
        if (pos + 4 > input.length) corrupt();
        const size = input[pos] | (input[pos + 1] << 8);
        pos += 4;
        if (pos + size > input.length) corrupt();
        for (let k = 0; k < size; k++) out.push(input[pos++]);
      } else if (kind === 1) {
        const fixedLengths = [...new Array(144).fill(8), ...new Array(112).fill(9), ...new Array(24).fill(7), ...new Array(8).fill(8)];
        codes(huffman(fixedLengths), huffman(new Array(30).fill(5)), out);
      } else if (kind === 2) {
        const nlen = bits(5) + 257;
        const ndist = bits(5) + 1;
        const ncode = bits(4) + 4;
        const order = new Array(19).fill(0);
        for (let i = 0; i < ncode; i++) order[CODE_ORDER[i]] = bits(3);
        const lencode = huffman(order);
        const lengths = [];
        while (lengths.length < nlen + ndist) {
          const sym = decode(lencode);
          if (sym < 16) lengths.push(sym);
          else {
            const repeat = sym === 16 ? 3 + bits(2) : sym === 17 ? 3 + bits(3) : 11 + bits(7);
            const value = sym === 16 ? (lengths[lengths.length - 1] ?? corrupt()) : 0;
            for (let k = 0; k < repeat; k++) lengths.push(value);
          }
        }
        if (lengths.length > nlen + ndist) corrupt();
        codes(huffman(lengths.slice(0, nlen)), huffman(lengths.slice(nlen)), out);
      } else corrupt();
    } while (!last);
    return Uint8Array.from(out);
  };
  const unwrapped = (bytes, format) => {
    if (format === "gzip") {
      if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) corrupt();
      let at = 10;
      const flags = bytes[3];
      if (flags & 4) at += 2 + (bytes[at] | (bytes[at + 1] << 8));
      if (flags & 8) while (bytes[at++] !== 0) if (at > bytes.length) corrupt();
      if (flags & 16) while (bytes[at++] !== 0) if (at > bytes.length) corrupt();
      if (flags & 2) at += 2;
      return inflateRaw(bytes.subarray(at));
    }
    if (format === "deflate") return inflateRaw(bytes.subarray(2));
    return inflateRaw(bytes);
  };
  const FORMATS = ["gzip", "deflate", "deflate-raw"];
  // Um par de fluxos, como o `TransformStream`: tudo o que entra sai no fim, transformado.
  const transformed = (run) => {
    const chunks = [];
    let control = null;
    const readable = new ReadableStream({ start(made) { control = made; } });
    const writable = {
      getWriter() {
        return {
          desiredSize: 1,
          ready: Promise.resolve(),
          closed: Promise.resolve(),
          write: async (piece) => { chunks.push(bytesOfPiece(piece)); },
          close: async () => {
            try {
              control.enqueue(run(joined(chunks)));
              control.close();
            } catch (thrown) {
              control.error(thrown);
            }
          },
          abort: async (reason) => { control.error(reason); },
          releaseLock() {},
        };
      },
    };
    return { readable, writable };
  };
  class CompressionStream {
    constructor(format) {
      const kind = String(format);
      if (!FORMATS.includes(kind)) throw new TypeError(`Failed to construct 'CompressionStream': Unsupported compression format: '${kind}'`);
      const { readable, writable } = transformed((bytes) => compressed(bytes, kind));
      this.readable = readable;
      this.writable = writable;
    }
  }
  class DecompressionStream {
    constructor(format) {
      const kind = String(format);
      if (!FORMATS.includes(kind)) throw new TypeError(`Failed to construct 'DecompressionStream': Unsupported compression format: '${kind}'`);
      const { readable, writable } = transformed((bytes) => unwrapped(bytes, kind));
      this.readable = readable;
      this.writable = writable;
    }
  }
  hide(global, { CompressionStream, DecompressionStream });

  // ---- Padrões de URL (URLPattern): cada parte vira uma expressão regular, com `:nome` e `*`.
  const URL_PARTS = ["protocol", "username", "password", "hostname", "port", "pathname", "search", "hash"];
  const partSource = (text) => {
    const names = [];
    let source = "";
    let wildcards = 0;
    for (let at = 0; at < text.length; ) {
      const named = /^:([A-Za-z_]\w*)/.exec(text.slice(at));
      if (named) {
        names.push(named[1]);
        source += "([^/]+?)";
        at += named[0].length;
      } else if (text[at] === "*") {
        names.push(String(wildcards++));
        source += "(.*)";
        at++;
      } else {
        source += text[at].replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
        at++;
      }
    }
    return { regex: new RegExp(`^${source}$`), names };
  };
  const patternOfString = (text) => {
    const found = /^(?:([^:/?#]+):)?(?:\/\/([^/?#:]*)(?::([^/?#]*))?)?([^?#]*)(?:\?([^#]*))?(?:#(.*))?$/.exec(text) ?? [];
    const [, protocol, hostname, port, pathname, search, hash] = found;
    return { protocol, hostname, port, pathname, search, hash };
  };
  class URLPattern {
    #parts = {};
    constructor(input = {}, base) {
      const given = typeof input === "string" ? patternOfString(input) : { ...input };
      if (base !== undefined && typeof input === "string") {
        const origin = new URL(String(base));
        given.protocol ??= origin.protocol.slice(0, -1);
        given.hostname ??= origin.hostname;
      }
      for (const part of URL_PARTS) {
        const value = given[part];
        this.#parts[part] = partSource(value === undefined ? "*" : String(value));
      }
    }
    exec(input = {}, base) {
      const parts = typeof input === "string" || input instanceof URL ? this.#fromURL(input, base) : { ...input };
      const result = { inputs: [input] };
      for (const part of URL_PARTS) {
        const value = String(parts[part] ?? "");
        const matched = this.#parts[part].regex.exec(value);
        if (!matched) return null;
        const groups = {};
        this.#parts[part].names.forEach((name, at) => { groups[name] = matched[at + 1]; });
        result[part] = { input: value, groups };
      }
      return result;
    }
    test(input = {}, base) { return this.exec(input, base) !== null; }
    #fromURL(input, base) {
      const url = new URL(String(input), base);
      return {
        protocol: url.protocol.slice(0, -1),
        username: url.username,
        password: url.password,
        hostname: url.hostname,
        port: url.port,
        pathname: url.pathname,
        search: url.search.slice(1),
        hash: url.hash.slice(1),
      };
    }
  }
  hide(global, { URLPattern });

  // ---- As transformações de um `DOMMatrix` que vem em texto, como `translate(10px, 20px)`.
  const multiplied = (first, second) => {
    const [a1, b1, c1, d1, e1, f1] = first;
    const [a2, b2, c2, d2, e2, f2] = second;
    return [a1 * a2 + c1 * b2, b1 * a2 + d1 * b2, a1 * c2 + c1 * d2, b1 * c2 + d1 * d2, a1 * e2 + c1 * f2 + e1, b1 * e2 + d1 * f2 + f1];
  };
  const angleOf = (text) => {
    const value = parseFloat(text);
    if (/grad$/.test(text)) return (value * Math.PI) / 200;
    if (/turn$/.test(text)) return value * 2 * Math.PI;
    if (/rad$/.test(text)) return value;
    return (value * Math.PI) / 180;
  };
  const transformValues = (text) => {
    let matrix = [1, 0, 0, 1, 0, 0];
    const calls = [...text.matchAll(/(\w+)\(([^)]*)\)/g)];
    for (const [, name, argText] of calls) {
      const args = argText.split(",").map((piece) => piece.trim());
      const num = (at, fallback = 0) => (args[at] === undefined ? fallback : parseFloat(args[at]));
      let step = null;
      if (name === "matrix") step = args.map(Number);
      else if (name === "translate") step = [1, 0, 0, 1, num(0), num(1)];
      else if (name === "translateX") step = [1, 0, 0, 1, num(0), 0];
      else if (name === "translateY") step = [1, 0, 0, 1, 0, num(0)];
      else if (name === "scale") step = [num(0), 0, 0, num(1, num(0)), 0, 0];
      else if (name === "scaleX") step = [num(0), 0, 0, 1, 0, 0];
      else if (name === "scaleY") step = [1, 0, 0, num(0), 0, 0];
      else if (name === "rotate") {
        const angle = angleOf(args[0] ?? "0");
        step = [Math.cos(angle), Math.sin(angle), -Math.sin(angle), Math.cos(angle), 0, 0];
      } else if (name === "skewX") step = [1, 0, Math.tan(angleOf(args[0] ?? "0")), 1, 0, 0];
      else if (name === "skewY") step = [1, Math.tan(angleOf(args[0] ?? "0")), 0, 1, 0, 0];
      else if (name === "skew") step = [1, Math.tan(angleOf(args[1] ?? "0")), Math.tan(angleOf(args[0] ?? "0")), 1, 0, 0];
      if (step) matrix = multiplied(matrix, step);
    }
    return matrix;
  };

  // ---- Elementos: `moveBefore` muda de sítio sem perder o estado, e a captura de ponteiros
  // só se pede a um ponteiro que esteja mesmo a carregar.
  hide(Element.prototype, {
    moveBefore(node, before) {
      this.insertBefore(node, before);
    },
  });
  const activePointers = new Set();
  const pointerOwners = new Map();
  // Ouvem-se na janela, antes de tudo, para saber quais ponteiros estão em uso.
  const listenFirst = (type, work) => EventTarget.prototype.addEventListener.call(global, type, work, true);
  listenFirst("pointerdown", (event) => activePointers.add(event.pointerId));
  for (const type of ["pointerup", "pointercancel"]) {
    listenFirst(type, (event) => {
      activePointers.delete(event.pointerId);
      pointerOwners.delete(event.pointerId);
    });
  }
  hide(Element.prototype, {
    setPointerCapture(id) {
      if (!activePointers.has(id)) throw failure("NotFoundError", "Failed to execute 'setPointerCapture' on 'Element': No active pointer with the given id is found.");
      pointerOwners.set(id, this);
    },
    releasePointerCapture(id) {
      if (pointerOwners.get(id) === this) pointerOwners.delete(id);
    },
    hasPointerCapture(id) {
      return pointerOwners.get(id) === this;
    },
  });
