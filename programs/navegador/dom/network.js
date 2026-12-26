
  // ---- Endereços.

  const USUAL = { "http:": "80", "https:": "443", "ftp:": "21", "ws:": "80", "wss:": "443", "file:": "" };
  const encode = (letter) => {
    try { return encodeURIComponent(letter).replace(/^['~!()*]$/, (one) => "%" + one.charCodeAt(0).toString(16)); } catch { return "%EF%BF%BD"; }
  };
  const PATH = /[^\x21\x24-\x3b\x3d\x40-\x5f\x61-\x7a\x7c\x7e%]/gu;
  const QUERY = /[^\x21\x24-\x26\x28-\x3b\x3d\x3f-\x7e%]/gu;
  const HASH = /[^\x21\x23-\x3b\x3d\x3f-\x5f\x61-\x7e%]/gu;
  class URL {
    #protocol = "";
    #user = "";
    #password = "";
    #host = "";
    #port = "";
    #path = "";
    #query = "";
    #hash = "";
    #params;
    constructor(link, from) {
      link = String(link).trim().replace(/[\t\n\r]/g, "");
      if (this.#read(link)) return;
      const outer = from === undefined ? null : new URL(from);
      if (!outer || !this.#read(outer.#join(link))) throw new TypeError("Invalid URL");
    }
    static canParse(link, from) { return URL.parse(link, from) !== null; }
    static parse(link, from) { try { return new URL(link, from); } catch { return null; } }
    static createObjectURL(blob) {
      const link = `blob:${location.origin}/${crypto.randomUUID()}`;
      blobs.set(link, blob);
      // Uma imagem destas vai buscá-la o navegador, que não chega às coisas daqui.
      if (blob.type.startsWith("image/") || blob.type.startsWith("text/html")) d.lend(link, `data:${blob.type};base64,${base64(bytesOf(blob))}`);
      return link;
    }
    static revokeObjectURL(link) {
      blobs.delete(link);
      d.lend(link, "");
    }
    // Um endereço que só diz o que muda em relação a este.
    #join(link) {
      if (!(this.#protocol in USUAL)) return link.startsWith("#") ? this.href.split("#")[0] + link : "";
      const place = this.#place();
      if (/^[/\\]{2}/.test(link)) return this.#protocol + link;
      if (/^[/\\]/.test(link)) return place + link;
      if (link === "") return place + this.#path + this.#query;
      if (link[0] === "?") return place + this.#path + link;
      if (link[0] === "#") return place + this.#path + this.#query + link;
      return place + this.#path.replace(/[^/]*$/, "") + link;
    }
    #place() { return `${this.#protocol}//${this.#user}${this.#password && ":" + this.#password}${this.#user || this.#password ? "@" : ""}${this.host}`; }
    #read(text) {
      const [, scheme, rest] = /^([a-z][a-z0-9+.-]*:)(.*)$/i.exec(text) ?? [];
      if (!scheme) return false;
      const protocol = scheme.toLowerCase();
      const [, before, query = "", hash = ""] = /^([^?#]*)(\?[^#]*)?(#.*)?$/.exec(rest);
      this.#protocol = protocol;
      if (!(protocol in USUAL)) {
        [this.#path, this.#query, this.#hash] = [before, query, hash];
        return true;
      }
      const clean = before.replace(/\\/g, "/");
      const [, place, path] = (protocol === "file:" ? /^(?:\/\/([^/]*))?(.*)$/ : /^\/*([^/]*)(.*)$/).exec(clean);
      const [, user = "", password = "", host, port = ""] = /^(?:([^:]*)(?::(.*))?@)?(\[[^\]]*\]|[^:]*)(?::(\d*))?$/.exec(place ?? "") ?? [];
      if (host === undefined || (host === "" && protocol !== "file:") || Number(port) > 65535 || /[\s<>^|%#]/.test(host)) return false;
      const plain = host === "" || host[0] === "[" ? lower(host) : d.place(host);
      if (plain === null) return false;
      [this.#user, this.#password, this.#host] = [user, password, plain];
      this.port = port;
      this.pathname = path;
      this.search = query;
      this.hash = hash;
      // Um `#` sozinho não é nada, mas continua a querer dizer "nesta página".
      if (hash === "#") this.#hash = hash;
      return true;
    }
    get href() { return (this.#protocol in USUAL ? this.#place() : this.#protocol) + this.#path + this.#query + this.#hash; }
    set href(link) {
      const { href } = new URL(link);
      this.#read(href);
    }
    get origin() {
      if (this.#protocol === "blob:") return URL.parse(this.#path)?.origin ?? "null";
      return this.#protocol in USUAL && this.#protocol !== "file:" ? `${this.#protocol}//${this.host}` : "null";
    }
    get protocol() { return this.#protocol; }
    set protocol(value) {
      value = lower(value).replace(/:.*$/, "") + ":";
      if (value in USUAL && this.#protocol in USUAL) this.#protocol = value;
      this.port = this.#port;
    }
    get username() { return this.#user; }
    set username(value) { this.#user = encodeURIComponent(value); }
    get password() { return this.#password; }
    set password(value) { this.#password = encodeURIComponent(value); }
    get host() { return this.#host + (this.#port && ":" + this.#port); }
    set host(value) {
      const [host, port] = String(value).split(":");
      this.hostname = host;
      if (port !== undefined) this.port = port;
    }
    get hostname() { return this.#host; }
    set hostname(value) { if (value) this.#host = d.place(String(value)) ?? this.#host; }
    get port() { return this.#port; }
    set port(value) {
      value = String(value).replace(/\D.*$/, "").replace(/^0+(?=\d)/, "");
      this.#port = value === USUAL[this.#protocol] ? "" : value;
    }
    get pathname() { return this.#path; }
    set pathname(value) {
      const out = [];
      const steps = String(value).replace(/\\/g, "/").replace(/^\//, "").split("/");
      steps.forEach((step, at) => {
        const plain = step.replace(/%2e/gi, ".");
        if (plain === "..") out.pop();
        else if (plain !== ".") return void out.push(step);
        if (at === steps.length - 1) out.push("");
      });
      this.#path = "/" + out.join("/").replace(PATH, encode);
    }
    get search() { return this.#query; }
    set search(value) {
      value = String(value).replace(/^\?/, "");
      this.#query = value && "?" + value.replace(QUERY, encode);
      if (this.#params) this.#params.refill(this.#query);
    }
    get hash() { return this.#hash === "#" ? "" : this.#hash; }
    set hash(value) {
      value = String(value).replace(/^#/, "");
      this.#hash = value && "#" + value.replace(HASH, encode);
    }
    get searchParams() { return (this.#params ??= new URLSearchParams(this.#query, (text) => { this.#query = text && "?" + text; })); }
    toString() { return this.href; }
    toJSON() { return this.href; }
  }
  const unplus = (text) => text.replace(/\+/g, " ").replace(/(%[0-9a-f]{2})+/gi, (part) => {
    try { return decodeURIComponent(part); } catch { return d.decode(Uint8Array.from(part.slice(1).split("%"), (byte) => parseInt(byte, 16)), "utf-8"); }
  });
  const plus = (text) => encodeURIComponent(text).replace(/[!'()~]/g, (letter) => "%" + letter.charCodeAt(0).toString(16).toUpperCase()).replace(/%20/g, "+");
  // O que têm em comum as listas de nomes e valores.
  const paired = (Class, pairsOf) => hide(Class.prototype, {
    forEach(work, self) { for (const [name, value] of pairsOf(this)) work.call(self, value, name, this); },
    keys() { return pairsOf(this).map(([name]) => name).values(); },
    values() { return pairsOf(this).map(([, value]) => value).values(); },
    entries() { return pairsOf(this).map((pair) => [...pair]).values(); },
    [Symbol.iterator]() { return this.entries(); },
  });
  class URLSearchParams {
    #pairs = [];
    #changed;
    constructor(from = "", changed) {
      this.#changed = typeof changed === "function" ? changed : nothing;
      if (typeof from !== "object" || from === null) this.refill(String(from));
      else this.#pairs = (from[Symbol.iterator] ? [...from] : Object.entries(from)).map(([name, value]) => [String(name), String(value)]);
    }
    static pairs(params) { return params.#pairs; }
    refill(text) {
      this.#pairs = text.replace(/^\?/, "").split("&").filter(Boolean).map((pair) => {
        const at = pair.indexOf("=");
        return at < 0 ? [unplus(pair), ""] : [unplus(pair.slice(0, at)), unplus(pair.slice(at + 1))];
      });
    }
    #put(pairs) {
      this.#pairs = pairs;
      this.#changed(this.toString());
    }
    get size() { return this.#pairs.length; }
    append(name, value) { this.#put([...this.#pairs, [String(name), String(value)]]); }
    delete(name, value) { this.#put(this.#pairs.filter((pair) => pair[0] !== String(name) || (value !== undefined && pair[1] !== String(value)))); }
    get(name) { return this.#pairs.find((pair) => pair[0] === String(name))?.[1] ?? null; }
    getAll(name) { return this.#pairs.filter((pair) => pair[0] === String(name)).map((pair) => pair[1]); }
    has(name, value) { return this.#pairs.some((pair) => pair[0] === String(name) && (value === undefined || pair[1] === String(value))); }
    set(name, value) { this.#put(replaced(this.#pairs, String(name), String(value))); }
    sort() { this.#put([...this.#pairs].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))); }
    toString() { return this.#pairs.map(([name, value]) => plus(name) + "=" + plus(value)).join("&"); }
  }
  paired(URLSearchParams, URLSearchParams.pairs);
  delete URLSearchParams.pairs;
  // Fica no sítio do primeiro com o mesmo nome, e os outros saem.
  const replaced = (pairs, name, value) => {
    const at = pairs.findIndex((pair) => pair[0] === name);
    if (at < 0) return [...pairs, [name, value]];
    return pairs.map((pair, other) => (other === at ? [name, value] : pair)).filter((pair, other) => other <= at || pair[0] !== name);
  };
  const base = () => {
    const node = d.select(document, "base[href]", true);
    return (node && URL.parse(d.get(node, "href"), d.address())?.href) ?? d.address();
  };
  const absolute = (link) => URL.parse(link, base())?.href ?? null;
  d.absolute = absolute;
  // Onde está um módulo com este nome, pedido a partir de `from`. Os nomes soltos são os que
  // a página diz num `importmap`.
  d.resolve = (name, from) => {
    if (/^\.{0,2}\//.test(name)) return URL.parse(name, from)?.href ?? null;
    const maps = d.select(document, "script", false).filter((script) => kindOfScript(script) === "importmap");
    for (const map of maps) {
      let imports = {};
      try { ({ imports = {} } = JSON.parse(d.inner(map))); } catch (thrown) { say(thrown); }
      if (Object.hasOwn(imports, name)) return absolute(imports[name]);
      const folder = Object.keys(imports).filter((key) => key.endsWith("/") && name.startsWith(key)).sort((a, b) => b.length - a.length)[0];
      if (folder) return absolute(imports[folder] + name.slice(folder.length));
    }
    return URL.parse(name)?.href ?? null;
  };

  class Location {
    get href() { return d.address(); }
    set href(link) { go(link, true); }
    get ancestorOrigins() { return []; }
    assign(link) { go(link, true); }
    replace(link) { go(link, false); }
    reload() { d.open(d.address(), false); }
    toString() { return d.address(); }
  }
  hide(Location.prototype, parts);
  defineProperty(Location.prototype, "hash", {
    get() { return URL.parse(d.address())?.hash ?? ""; },
    set(value) {
      const [here, now = ""] = d.address().split("#");
      value = String(value).replace(/^#/, "");
      if (value !== now) go(`${here}#${value}`, true);
    },
    configurable: true,
  });
  const location = create(Location.prototype);
  const go = (link, isNew) => {
    const to = absolute(link);
    if (to === null) throw failure("SyntaxError", `'${link}' is not a valid URL.`);
    if (to.startsWith("javascript:")) return void (0, eval)(decodeURIComponent(to.slice("javascript:".length)));
    // Mudar só o que vem depois do `#` não pede página nenhuma.
    const isHere = to.includes("#") && to.split("#")[0] === d.address().split("#")[0];
    if (isHere) d.jump(to, isNew);
    else d.open(to, isNew);
  };
  // Os estados que a página guardou para cada passo dela. O navegador só sabe os endereços.
  const states = [null];
  let step = 0;
  const visit = (address, isNew, state) => {
    if (isNew) states.length = ++step;
    states[step] = state;
    d.push(address, isNew);
  };
  const showPart = () => {
    const name = d.address().split("#")[1] ?? "";
    const target = byId(document, name) ?? byId(document, unplus(name)) ?? d.select(document, `a[name="${escape(name)}"]`, true);
    if (target) target.scrollIntoView();
    else if (name === "" || name === "top") d.scroll(0);
  };
  const tellPart = (oldURL) => void send(global, new HashChangeEvent("hashchange", { oldURL, newURL: d.address() }));
  d.jump = (to, isNew) => {
    const from = d.address();
    visit(to, isNew && to !== from, null);
    showPart();
    if (to !== from) later(() => tellPart(from));
  };
  // A pessoa andou para trás ou para a frente, mas dentro da mesma página.
  d.travelled = (steps, from) => {
    step = Math.min(Math.max(step + steps, 0), states.length - 1);
    send(global, new PopStateEvent("popstate", { state: states[step] ?? null }));
    if (from.split("#")[0] !== d.address().split("#")[0]) return;
    showPart();
    tellPart(from);
  };
  class History {
    get state() { return states[step]; }
    get length() { return states.length; }
    get scrollRestoration() { return "auto"; }
    set scrollRestoration(_) {}
    pushState(state, _, link) { this.#move(state, link, true); }
    replaceState(state, _, link) { this.#move(state, link, false); }
    #move(state, link, isNew) {
      const to = link === undefined || link === null ? d.address() : absolute(link);
      if (to === null || new URL(to).origin !== location.origin) throw failure("SecurityError", `A history state object with URL '${link}' cannot be created in a document with origin '${location.origin}'.`);
      visit(to, isNew, structuredClone(state ?? null));
    }
    back() { d.travel(-1); }
    forward() { d.travel(1); }
    go(steps = 0) {
      if (steps) d.travel(steps);
      else location.reload();
    }
  }

  // ---- Bytes.

  class Blob {
    #bytes;
    constructor(parts = [], { type = "" } = {}) {
      const pieces = [...parts].map((part) => (part instanceof Blob ? part.#bytes : d.bytes(part) ?? d.encode(String(part))));
      this.#bytes = new Uint8Array(pieces.reduce((size, piece) => size + piece.length, 0));
      let at = 0;
      for (const piece of pieces) {
        this.#bytes.set(piece, at);
        at += piece.length;
      }
      this.type = lower(type);
    }
    static bytes(blob) { return blob.#bytes; }
    get size() { return this.#bytes.length; }
    slice(from = 0, to = this.size, type = "") { return new Blob([this.#bytes.slice(from, to)], { type }); }
    async text() { return d.decode(this.#bytes, "utf-8"); }
    async bytes() { return this.#bytes.slice(); }
    async arrayBuffer() { return this.#bytes.slice().buffer; }
    stream() { return streamOf(() => this.bytes()); }
  }
  const bytesOf = Blob.bytes;
  delete Blob.bytes;
  class File extends Blob {
    constructor(parts, name, options) {
      super(parts, options);
      this.name = String(name);
      this.lastModified = options?.lastModified ?? now();
    }
  }
  const blobs = new Map();
  class FileReader extends EventTarget {
    readyState = 0;
    result = null;
    error = null;
    #read(blob, work) {
      this.readyState = 1;
      later(() => {
        this.result = work(bytesOf(blob));
        this.readyState = 2;
        send(this, new ProgressEvent("load"));
        send(this, new ProgressEvent("loadend"));
      });
    }
    readAsText(blob) { this.#read(blob, (bytes) => d.decode(bytes, "utf-8")); }
    readAsArrayBuffer(blob) { this.#read(blob, (bytes) => bytes.slice().buffer); }
    readAsDataURL(blob) { this.#read(blob, (bytes) => `data:${blob.type || "application/octet-stream"};base64,${btoa(d.decode(bytes, "latin1"))}`); }
    abort() {}
  }
  accessors(FileReader.prototype, ["load", "loadend", "loadstart", "error", "progress"]);

  class TextEncoder {
    get encoding() { return "utf-8"; }
    encode(text = "") { return d.encode(String(text)); }
    encodeInto(text, into) {
      const bytes = d.encode(String(text)).slice(0, into.length);
      into.set(bytes);
      return { read: text.length, written: bytes.length };
    }
  }
  class TextDecoder {
    #left = [];
    constructor(label = "utf-8") { this.encoding = lower(label); }
    decode(bytes, options) {
      let all = Uint8Array.from([...this.#left, ...(bytes === undefined ? [] : d.bytes(bytes))]);
      this.#left = [];
      if (options?.stream) {
        // Uma letra partida ao meio espera pelo resto.
        let start = all.length - 1;
        while (start > all.length - 4 && start > 0 && (all[start] & 0xc0) === 0x80) start--;
        const first = all[start] ?? 0;
        const size = first >= 0xf0 ? 4 : first >= 0xe0 ? 3 : first >= 0xc0 ? 2 : 1;
        if (start + size > all.length && all.length) [this.#left, all] = [[...all.slice(start)], all.slice(0, start)];
      }
      return d.decode(all, this.encoding).replace(/^\ufeff/, "");
    }
  }
  const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const btoa = (text) => {
    text = String(text);
    let out = "";
    for (let at = 0; at < text.length; at += 3) {
      const [a, b, c] = [text.charCodeAt(at), text.charCodeAt(at + 1), text.charCodeAt(at + 2)];
      if (a > 255 || b > 255 || c > 255) throw failure("InvalidCharacterError", "The string to be encoded contains characters outside of the Latin1 range.");
      const bits = (a << 16) | (b << 8) | c;
      out += LETTERS[bits >> 18] + LETTERS[(bits >> 12) & 63] + (isNaN(b) ? "=" : LETTERS[(bits >> 6) & 63]) + (isNaN(c) ? "=" : LETTERS[bits & 63]);
    }
    return out;
  };
  const atob = (text) => {
    text = String(text).replace(/\s/g, "");
    if (text.length % 4 === 0) text = text.replace(/={1,2}$/, "");
    if (/[^A-Za-z0-9+/]/.test(text) || text.length % 4 === 1) throw failure("InvalidCharacterError", "The string to be decoded is not correctly encoded.");
    let [out, bits, count] = ["", 0, 0];
    for (const letter of text) {
      bits = ((bits << 6) | LETTERS.indexOf(letter)) & 0xffff;
      count += 6;
      if (count < 8) continue;
      count -= 8;
      out += String.fromCharCode((bits >> count) & 255);
    }
    return out;
  };
  const crypto = {
    getRandomValues(list) {
      const bytes = new Uint8Array(list.buffer, list.byteOffset, list.byteLength);
      if (bytes.length > 65536) throw new RangeError("getRandomValues quota exceeded");
      const fresh = new Uint8Array(bytes.length);
      for (let at = 0; at < bytes.length; at += 4) {
        const word = d.random();
        if (word === undefined) throw new Error("Secure random source unavailable");
        for (let i = 0; i < 4 && at + i < bytes.length; i++) fresh[at + i] = (word >>> (8 * i)) & 255;
      }
      bytes.set(fresh);
      return list;
    },
    randomUUID() {
      const bytes = crypto.getRandomValues(new Uint8Array(16));
      bytes[6] = (bytes[6] & 15) | 64;
      bytes[8] = (bytes[8] & 63) | 128;
      return [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("").replace(/^(.{8})(.{4})(.{4})(.{4})/, "$1-$2-$3-$4-");
    },
  };

  // ---- Pedir coisas.

  class AbortSignal extends EventTarget {
    aborted = false;
    reason = undefined;
    throwIfAborted() { if (this.aborted) throw this.reason; }
    static abort(reason) {
      const made = new AbortController();
      made.abort(reason);
      return made.signal;
    }
    static timeout(wait) {
      const made = new AbortController();
      later(() => made.abort(failure("TimeoutError", "signal timed out")), wait);
      return made.signal;
    }
    static any(signals) {
      const made = new AbortController();
      for (const signal of signals) {
        if (signal.aborted) made.abort(signal.reason);
        else signal.addEventListener("abort", () => made.abort(signal.reason));
      }
      return made.signal;
    }
  }
  accessors(AbortSignal.prototype, ["abort"]);
  class AbortController {
    signal = new AbortSignal();
    abort(reason = failure("AbortError", "signal is aborted without reason")) {
      if (this.signal.aborted) return;
      assign(this.signal, { aborted: true, reason });
      send(this.signal, new Event("abort"));
    }
  }
  class Headers {
    #all = new Map();
    constructor(from) {
      if (!from) return;
      for (const [name, value] of from[Symbol.iterator] ? from : Object.entries(from)) this.append(name, value);
    }
    static pairs(headers) { return [...headers.#all].sort(([a], [b]) => (a < b ? -1 : 1)); }
    append(name, value) {
      const old = this.get(name);
      this.set(name, old === null ? value : `${old}, ${String(value).trim()}`);
    }
    set(name, value) {
      if (!/^[!#$%&'*+.^`|~\w-]+$/.test(name) || /[\r\n\0]/.test(value)) throw new TypeError(`Invalid header: ${name}`);
      this.#all.set(lower(name), String(value).trim());
    }
    get(name) { return this.#all.get(lower(name)) ?? null; }
    getSetCookie() { return []; }
    has(name) { return this.#all.has(lower(name)); }
    delete(name) { this.#all.delete(lower(name)); }
  }
  paired(Headers, Headers.pairs);
  delete Headers.pairs;
  class FormData {
    #pairs = [];
    constructor(form, button) {
      for (const field of form?.elements ?? []) {
        const { type, name } = field;
        if (!name || isOff(field)) continue;
        if (d.name(field) === "select") {
          for (const option of field.selectedOptions) if (!isOff(option)) this.append(name, option.value);
          continue;
        }
        if (BOXES.has(type) ? !field.checked : (["button", "submit", "reset", "file"].includes(type) || type === undefined) && field !== button) continue;
        this.append(name, d.name(field) === "input" || d.name(field) === "textarea" ? d.value(field) : field.value);
      }
    }
    static pairs(form) { return form.#pairs; }
    #wrap(value, name) {
      if (!(value instanceof Blob)) return String(value);
      return value instanceof File && name === undefined ? value : new File([value], name ?? "blob", { type: value.type });
    }
    append(name, value, file) { this.#pairs.push([String(name), this.#wrap(value, file)]); }
    set(name, value, file) { this.#pairs = replaced(this.#pairs, String(name), this.#wrap(value, file)); }
    get(name) { return this.#pairs.find((pair) => pair[0] === name)?.[1] ?? null; }
    getAll(name) { return this.#pairs.filter((pair) => pair[0] === name).map((pair) => pair[1]); }
    has(name) { return this.#pairs.some((pair) => pair[0] === name); }
    delete(name) { this.#pairs = this.#pairs.filter((pair) => pair[0] !== name); }
  }
  paired(FormData, FormData.pairs);
  delete FormData.pairs;
  // O corpo de um pedido, e de que espécie é.
  const pack = (body) => {
    if (body === undefined || body === null) return [null, null];
    if (body instanceof URLSearchParams) return [body.toString(), "application/x-www-form-urlencoded;charset=UTF-8"];
    if (body instanceof Blob) return [bytesOf(body), body.type || null];
    if (body instanceof FormData) {
      const wall = "----vibeOS" + crypto.randomUUID().replace(/-/g, "");
      const safe = (text) => text.replace(/\r?\n|\r/g, "%0D%0A").replace(/"/g, "%22");
      const pieces = [];
      for (const [name, value] of body) {
        const file = value instanceof Blob ? `; filename="${safe(value.name)}"\r\nContent-Type: ${value.type || "application/octet-stream"}` : "";
        pieces.push(`--${wall}\r\nContent-Disposition: form-data; name="${safe(name)}"${file}\r\n\r\n`, value, "\r\n");
      }
      return [bytesOf(new Blob([...pieces, `--${wall}--\r\n`])), `multipart/form-data; boundary=${wall}`];
    }
    const bytes = d.bytes(body);
    return bytes ? [bytes, null] : [String(body), "text/plain;charset=UTF-8"];
  };

  const asked = new Map();
  let lastAsk = 0;
  // O navegador conta por aqui o que vai chegando: o cabeçalho, os bocados e o fim.
  d.answered = (id, status, headers, address, kind) => asked.get(id)?.head({ status, headers, address, kind });
  d.arrived = (id, bytes) => asked.get(id)?.data(bytes);
  d.ended_answer = (id, reason) => {
    const one = asked.get(id);
    asked.delete(id);
    one?.end(reason);
  };
  const give = (id) => {
    if (asked.delete(id)) d.transmit(id, null);
  };
  // Põe um pedido a caminho. Responde quando chega o cabeçalho; o corpo vem na corrente.
  const exchange = (method, address, headers, content, mode, { credentials = "same-origin", redirect = "follow", signal } = {}) => new Promise((resolve, reject) => {
    const id = ++lastAsk;
    let control;
    const stream = new ReadableStream({ start(made) { control = made; }, cancel() { give(id); } });
    const stop = () => {
      give(id);
      reject(signal.reason);
      control.error(signal.reason);
    };
    asked.set(id, {
      head: (answer) => resolve({ ...answer, stream, id }),
      data: (bytes) => control.enqueue(bytes),
      end(reason) {
        signal?.removeEventListener("abort", stop);
        if (reason === null) return control.close();
        const error = new TypeError(`Failed to fetch (${reason})`);
        reject(error);
        control.error(error);
      },
    });
    signal?.addEventListener("abort", stop, { once: true });
    d.ask(id, method, address, [...headers], content, mode, credentials, redirect);
  });
  // O mesmo, a contar com os que já cá estão e com o que vai no corpo.
  const request = async (method, address, headers, body, mode, options) => {
    const here = (bytes, kind) => ({ status: 200, headers: [["content-type", kind], ["content-length", String(bytes.length)]], address, kind: "basic", stream: streamOf(() => bytes.slice()) });
    if (address.startsWith("data:")) {
      const [, kind, isPacked, text] = /^data:([^,]*?)(;base64)?,(.*)$/s.exec(address) ?? [];
      if (text === undefined) throw new TypeError("Failed to fetch");
      const plain = unplus(text.replace(/\+/g, "%2B"));
      return here(isPacked ? Uint8Array.from(atob(plain), (letter) => letter.charCodeAt(0)) : d.encode(plain), kind || "text/plain;charset=US-ASCII");
    }
    if (address.startsWith("blob:")) {
      const blob = blobs.get(address);
      if (!blob) throw new TypeError("Failed to fetch");
      return here(bytesOf(blob), blob.type);
    }
    const [content, kind] = pack(body);
    if (kind && !headers.has("content-type")) headers.set("content-type", kind);
    return exchange(method, address, headers, content, mode, options);
  };
  const drain = async (stream) => {
    const pieces = [];
    for await (const piece of stream) pieces.push(piece);
    return pieces.length === 1 ? d.bytes(pieces[0]) : bytesOf(new Blob(pieces));
  };
  // Para quem quer a resposta toda de uma vez (o som).
  const download = async (method, address, headers, body, mode) => {
    const answer = await request(method, address, headers, body, mode);
    return { ...answer, body: await drain(answer.stream), isOpen: answer.kind === "basic" || answer.kind === "cors" };
  };

  // Um `multipart/form-data` de volta às suas partes.
  const unpart = (bytes, wall) => {
    const all = new FormData();
    const text = d.decode(bytes, "latin1");
    const proper = (part) => d.decode(Uint8Array.from(part, (letter) => letter.charCodeAt(0)), "utf-8");
    for (const part of text.split(`--${wall}`).slice(1, -1)) {
      const at = part.indexOf("\r\n\r\n");
      if (at < 0) continue;
      const head = proper(part.slice(0, at));
      const content = part.slice(at + 4, -2);
      const [, name = ""] = /\bname="([^"]*)"/i.exec(head) ?? [];
      const [, file] = /\bfilename="([^"]*)"/i.exec(head) ?? [];
      const [, type = ""] = /^content-type:\s*(.*)$/im.exec(head) ?? [];
      if (file === undefined) all.append(name, proper(content));
      else all.append(name, new File([Uint8Array.from(content, (letter) => letter.charCodeAt(0))], file, { type }));
    }
    return all;
  };

  // O que têm em comum um pedido e uma resposta.
  const bodied = (Class) => hide(Class.prototype, {
    async bytes() {
      const mine = own(this);
      if (this.bodyUsed || mine.body instanceof ReadableStream && mine.body.locked) throw new TypeError("body stream already read");
      mine.isUsed = mine.body !== null;
      if (mine.body instanceof ReadableStream) return drain(mine.body);
      if (mine.stream) return drain(mine.stream);
      const [body] = pack(mine.body);
      return body === null ? new Uint8Array(0) : d.bytes(body) ?? d.encode(body);
    },
    get bodyUsed() {
      const mine = own(this);
      const stream = mine.body instanceof ReadableStream ? mine.body : mine.stream;
      return !!mine.isUsed || !!stream && isRead(stream);
    },
    get body() {
      const mine = own(this);
      if (mine.body === null || mine.body instanceof ReadableStream) return mine.body;
      return (mine.stream ??= streamOf(async () => {
        const [body] = pack(mine.body);
        return d.bytes(body) ?? d.encode(body);
      }));
    },
    async arrayBuffer() { return (await this.bytes()).slice().buffer; },
    async text() { return d.decode(await this.bytes(), "utf-8").replace(/^\ufeff/, ""); },
    async json() { return JSON.parse(await this.text()); },
    async blob() { return new Blob([await this.bytes()], { type: this.headers.get("content-type") ?? "" }); },
    async formData() {
      const kind = this.headers.get("content-type") ?? "";
      const [, wall] = /^multipart\/form-data;.*\bboundary="?([^";]+)"?/i.exec(kind) ?? [];
      if (wall) return unpart(await this.bytes(), wall);
      if (!/^application\/x-www-form-urlencoded/i.test(kind)) throw new TypeError("Could not parse content as FormData.");
      const all = new FormData();
      for (const [name, value] of new URLSearchParams(await this.text())) all.append(name, value);
      return all;
    },
  });
  // Um corpo para mais um: uma corrente parte-se em duas iguais.
  const share = (thing) => {
    if (thing.bodyUsed) throw new TypeError("Body is already used");
    const mine = own(thing);
    if (!(mine.body instanceof ReadableStream)) return mine.body;
    const [kept, other] = mine.body.tee();
    mine.body = kept;
    return other;
  };
  class Request {
    constructor(from, options = {}) {
      const old = from instanceof Request ? from : {};
      this.url = old.url ?? absolute(from);
      if (this.url === null) throw new TypeError(`Failed to parse URL from ${from}`);
      this.method = String(options.method ?? old.method ?? "GET");
      if (/^(delete|get|head|options|post|put)$/i.test(this.method)) this.method = this.method.toUpperCase();
      this.headers = new Headers(options.headers ?? old.headers);
      this.signal = options.signal ?? old.signal ?? new AbortSignal();
      const usual = { mode: "cors", credentials: "same-origin", cache: "default", redirect: "follow", referrer: "about:client", integrity: "", keepalive: false };
      for (const name in usual) this[name] = options[name] ?? old[name] ?? usual[name];
      own(this).body = options.body ?? (from instanceof Request ? own(from).body : null);
      if (own(this).body !== null && ["GET", "HEAD"].includes(this.method)) throw new TypeError("Request with GET/HEAD method cannot have body.");
      const [content, kind] = own(this).body instanceof ReadableStream ? [] : pack(own(this).body);
      // O corpo fica já embrulhado, para a fronteira das partes ser a que o cabeçalho diz.
      if (own(this).body instanceof FormData) own(this).body = content;
      if (kind && !this.headers.has("content-type")) this.headers.set("content-type", kind);
    }
    clone() { return new Request(this.url, { ...this, headers: this.headers, body: share(this) }); }
  }
  bodied(Request);
  const PHRASES = {
    101: "Switching Protocols", 200: "OK", 201: "Created", 202: "Accepted", 204: "No Content", 206: "Partial Content", 304: "Not Modified", 400: "Bad Request", 401: "Unauthorized", 403: "Forbidden", 404: "Not Found",
    405: "Method Not Allowed", 409: "Conflict", 410: "Gone", 422: "Unprocessable Entity", 429: "Too Many Requests", 500: "Internal Server Error", 502: "Bad Gateway", 503: "Service Unavailable",
  };
  class Response {
    constructor(body = null, { status = 200, statusText = "", headers } = {}) {
      assign(this, { status, statusText, headers: new Headers(headers), url: "", type: "default", redirected: false });
      const [content, kind] = body instanceof ReadableStream ? [] : pack(body);
      if (body instanceof FormData) body = content;
      if (kind && !this.headers.has("content-type")) this.headers.set("content-type", kind);
      own(this).body = body;
    }
    static json(value, options) {
      const made = new Response(JSON.stringify(value), options);
      if (!new Headers(options?.headers).has("content-type")) made.headers.set("content-type", "application/json");
      return made;
    }
    static error() { return assign(new Response(), { status: 0, type: "error" }); }
    static redirect(link, status = 302) { return new Response(null, { status, headers: { location: absolute(link) } }); }
    get ok() { return this.status >= 200 && this.status < 300; }
    clone() {
      const { url, type, redirected } = this;
      return assign(new Response(share(this), this), { url, type, redirected });
    }
  }
  bodied(Response);
  const fetch = async (from, options) => {
    const wanted = new Request(from, options);
    const { signal, url, method, mode, credentials, redirect } = wanted;
    signal.throwIfAborted();
    const body = own(wanted).body instanceof ReadableStream ? await wanted.bytes() : own(wanted).body;
    const answer = await request(method, url, wanted.headers, body, mode, { credentials, redirect, signal });
    const { status, headers, address, kind, stream } = answer;
    const isEmpty = !status || method === "HEAD" || [204, 205, 304].includes(status);
    // Sem corpo para ler, o resto do pedido não interessa a ninguém.
    const made = new Response(isEmpty ? null : stream, { status, statusText: PHRASES[status] ?? "", headers });
    const isPlace = address !== url.split("#")[0];
    return assign(made, { url: address, type: kind, redirected: isPlace });
  };

  class XMLHttpRequestEventTarget extends EventTarget {}
  accessors(XMLHttpRequestEventTarget.prototype, ["loadstart", "progress", "load", "error", "abort", "timeout", "loadend"]);
  class XMLHttpRequest extends XMLHttpRequestEventTarget {
    #method;
    #address;
    #headers;
    #answer = null;
    #kind;
    #turn = 0;
    #stopper = null;
    upload = new XMLHttpRequestEventTarget();
    readyState = 0;
    status = 0;
    statusText = "";
    responseURL = "";
    responseType = "";
    timeout = 0;
    withCredentials = false;
    #move(stage) {
      this.readyState = stage;
      send(this, new Event("readystatechange"));
    }
    #check() { if (this.readyState !== 1) throw failure("InvalidStateError", "The object's state must be OPENED."); }
    open(method, address) {
      this.#turn++;
      this.#stopper?.abort();
      this.#method = String(method).toUpperCase();
      this.#address = absolute(address);
      if (this.#address === null) throw failure("SyntaxError", "Invalid URL");
      this.#headers = new Headers();
      this.#answer = null;
      this.status = 0;
      this.#move(1);
    }
    setRequestHeader(name, value) {
      this.#check();
      this.#headers.append(name, value);
    }
    overrideMimeType(kind) { this.#kind = kind; }
    async send(body = null) {
      this.#check();
      const turn = this.#turn;
      const stopper = (this.#stopper = new AbortController());
      send(this, new ProgressEvent("loadstart"));
      if (this.timeout > 0) later(() => { if (turn === this.#turn && this.readyState !== 4) this.#fail("timeout"); }, this.timeout);
      const pieces = [];
      let loaded = 0;
      let size;
      try {
        const answer = await request(this.#method, this.#address, this.#headers, ["GET", "HEAD"].includes(this.#method) ? null : body, "cors",
          { credentials: this.withCredentials ? "include" : "same-origin", signal: stopper.signal });
        if (turn !== this.#turn) return;
        const headers = new Headers(answer.headers);
        this.#answer = { headers, pieces, body: null };
        assign(this, { status: answer.status, statusText: PHRASES[answer.status] ?? "", responseURL: answer.address });
        const total = headers.has("content-encoding") ? 0 : Number(headers.get("content-length") ?? 0);
        size = () => ({ loaded, total, lengthComputable: total > 0 });
        this.#move(2);
        for await (const piece of answer.stream) {
          if (turn !== this.#turn) return;
          pieces.push(piece);
          loaded += piece.length;
          this.#answer.body = null;
          this.#move(3);
          send(this, new ProgressEvent("progress", size()));
        }
      } catch {
        if (turn === this.#turn) this.#fail("error");
        return;
      }
      if (turn !== this.#turn) return;
      this.#move(4);
      send(this, new ProgressEvent("load", size()));
      send(this, new ProgressEvent("loadend", size()));
    }
    #fail(type) {
      this.#turn++;
      this.#stopper?.abort();
      this.#answer = null;
      this.status = 0;
      this.#move(4);
      send(this, new ProgressEvent(type));
      send(this, new ProgressEvent("loadend"));
    }
    abort() {
      if (this.readyState > 0 && this.readyState < 4) this.#fail("abort");
      this.readyState = 0;
    }
    getResponseHeader(name) { return this.#answer?.headers.get(name) ?? null; }
    getAllResponseHeaders() { return this.#answer ? [...this.#answer.headers].map(([name, value]) => `${name}: ${value}\r\n`).join("") : ""; }
    // Os bocados juntam-se só quando alguém os quer ver.
    #all() {
      const answer = this.#answer;
      if (!answer.body) {
        answer.body = answer.pieces.length === 1 ? answer.pieces[0] : bytesOf(new Blob(answer.pieces));
        answer.pieces.length = 0;
        answer.pieces.push(answer.body);
      }
      return answer.body;
    }
    get responseText() { return this.#answer ? d.decode(this.#all(), "utf-8").replace(/^\ufeff/, "") : ""; }
    get responseXML() { return this.#answer ? new DOMParser().parseFromString(this.responseText) : null; }
    get response() {
      if (!this.responseType || this.responseType === "text") return this.responseText;
      if (this.readyState !== 4 || !this.#answer) return null;
      switch (this.responseType) {
        case "json": try { return JSON.parse(this.responseText); } catch { return null; }
        case "arraybuffer": return this.#all().slice().buffer;
        case "blob": return new Blob([this.#all()], { type: this.#kind ?? this.getResponseHeader("content-type") ?? "" });
        default: return this.responseXML;
      }
    }
  }
  accessors(XMLHttpRequest.prototype, ["readystatechange"]);
  for (const object of [XMLHttpRequest, XMLHttpRequest.prototype]) hide(object, { UNSENT: 0, OPENED: 1, HEADERS_RECEIVED: 2, LOADING: 3, DONE: 4 });
