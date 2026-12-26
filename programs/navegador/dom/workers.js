  // ---- Mensagens: entre portas, e com os programas que correm ao lado (`Worker`).

  // As portas que têm a outra ponta noutra máquina, pelo nome que lhes demos.
  const awayPorts = new Map();
  class MessagePort extends EventTarget {
    #other = null;
    // Onde está a outra ponta, se não for aqui: a quem se manda e que porta é lá.
    #away = null;
    #isOpen = true;
    static join(a, b) { [a.#other, b.#other] = [b, a]; }
    // Manda esta porta para outra máquina: quem cá fica passa a falar para lá.
    static give(port, to) {
      const key = crypto.randomUUID();
      const stays = port.#other;
      if (!stays) throw failure("DataCloneError", "This port cannot be transferred.");
      stays.#away = { to, key: "p" + key };
      stays.#other = null;
      port.#other = null;
      port.#isOpen = false;
      awayPorts.set("q" + key, stays);
      return key;
    }
    static take(key, from) {
      const port = new MessagePort();
      port.#away = { to: from, key: "q" + key };
      awayPorts.set("p" + key, port);
      return port;
    }
    static hear(port, data, ports) { if (port.#isOpen) send(port, new MessageEvent("message", { data, ports })); }
    postMessage(data, options) {
      const transfer = transferred(options);
      if (this.#away) return sendAway(this.#away.to, "p", this.#away.key, data, transfer);
      const to = this.#other;
      if (!to) return;
      const [copy, ports] = cloneLocal(data, transfer);
      later(() => hearPort(to, copy, ports));
    }
    start() {}
    close() { this.#isOpen = false; }
  }
  accessors(MessagePort.prototype, ["message", "messageerror"]);
  const { join: joinPorts, give: givePort, take: takePort, hear: hearPort } = MessagePort;
  for (const name of ["join", "give", "take", "hear"]) delete MessagePort[name];
  class MessageChannel {
    port1 = new MessagePort();
    port2 = new MessagePort();
    constructor() { joinPorts(this.port1, this.port2); }
  }

  const transferred = (options) => Array.from((Array.isArray(options) ? options : options?.transfer) ?? []);

  // Um valor feito em dados que passam para outra máquina: uma tabela com os objetos (que se
  // apontam uns aos outros pelo lugar) e, à parte, os bytes. `give` diz como vai cada porta.
  const flatten = (value, transfer, give) => {
    const table = [];
    const seen = new Map();
    const buffers = [];
    const moved = transfer.filter((one) => one instanceof MessagePort);
    const refuse = () => { throw failure("DataCloneError", "The value could not be cloned."); };
    const one = (value) => {
      if (value === null || typeof value === "string" || typeof value === "boolean") return value;
      if (typeof value === "number") return Number.isFinite(value) && !Object.is(value, -0) ? value : ["n", Object.is(value, -0) ? "-0" : String(value)];
      if (value === undefined) return ["u"];
      if (typeof value === "bigint") return ["i", String(value)];
      if (typeof value !== "object" || d.isNode(value)) refuse();
      if (value instanceof MessagePort) return moved.includes(value) ? ["P", moved.indexOf(value)] : refuse();
      if (!seen.has(value)) {
        const at = table.push(null) - 1;
        seen.set(value, at);
        table[at] = entry(value);
      }
      return ["r", seen.get(value)];
    };
    const raw = (buffer, from = 0, size) => buffers.push(new Uint8Array(buffer, from, size)) - 1;
    const pairs = (value) => Object.keys(value).map((key) => [key, one(value[key])]);
    const entry = (value) => {
      if (value instanceof Date) return ["d", one(value.getTime())];
      if (value instanceof RegExp) return ["x", value.source, value.flags];
      if (value instanceof ArrayBuffer) return ["B", raw(value)];
      if (ArrayBuffer.isView(value)) return ["V", value.constructor.name, one(value.buffer), value.byteOffset, value instanceof DataView ? value.byteLength : value.length];
      if (value instanceof Blob) return ["L", value.type, buffers.push(bytesOf(value)) - 1, value instanceof File ? value.name : null];
      if (value instanceof Map) return ["m", [...value].map(([key, inner]) => [one(key), one(inner)])];
      if (value instanceof Set) return ["s", [...value].map(one)];
      if (value instanceof Error) return ["e", String(value.name), String(value.message), one(value.stack), "cause" in value ? [one(value.cause)] : null];
      if (value instanceof Number || value instanceof String || value instanceof Boolean) return ["w", one(value.valueOf())];
      if (value instanceof Promise || value instanceof WeakMap || value instanceof WeakSet) refuse();
      return Array.isArray(value) ? ["a", value.length, pairs(value)] : ["o", pairs(value)];
    };
    const root = one(value);
    return [[root, table, moved.map(give)], buffers];
  };
  const ERRORS = { Error, EvalError, RangeError, ReferenceError, SyntaxError, TypeError, URIError };
  const rebuild = ([root, table, tokens], buffers, take) => {
    const ports = tokens.map(take);
    const made = [];
    const one = (value) => {
      if (value === null || typeof value !== "object") return value;
      const [kind, inner] = value;
      if (kind === "n") return Number(inner);
      if (kind === "u") return undefined;
      if (kind === "i") return BigInt(inner);
      if (kind === "P") return ports[inner];
      return made[inner] ?? build(inner);
    };
    const build = (at) => {
      const [kind, a, b, c, more] = table[at];
      const keep = (object) => (made[at] = object);
      const fill = (object, pairs) => { for (const [key, inner] of pairs) defineProperty(object, key, { value: one(inner), writable: true, enumerable: true, configurable: true }); return object; };
      switch (kind) {
        case "o": return fill(keep({}), a);
        case "a": return fill(keep(new Array(a)), b);
        case "m": { const map = keep(new Map()); for (const [key, inner] of a) map.set(one(key), one(inner)); return map; }
        case "s": { const set = keep(new Set()); for (const inner of a) set.add(one(inner)); return set; }
        case "d": return keep(new Date(one(a)));
        case "x": return keep(new RegExp(a, b));
        case "w": return keep(Object(one(a)));
        case "B": return keep(buffers[a].slice().buffer);
        case "V": return keep(new global[a](one(b), c, more));
        case "L": return keep(c === null ? new Blob([buffers[b]], { type: a }) : new File([buffers[b]], c, { type: a }));
        default: {
          const error = keep(new (Object.hasOwn(ERRORS, a) ? ERRORS[a] : Error)(b));
          if (error.name !== a) defineProperty(error, "name", { value: a, writable: true, configurable: true });
          if (c !== undefined) error.stack = one(c);
          if (more) error.cause = one(more[0]);
          return error;
        }
      }
    };
    return [one(root), ports];
  };
  // Uma cópia que fica nesta máquina: as portas que se dão vão elas mesmas.
  const cloneLocal = (data, transfer) => {
    if (!transfer.some((one) => one instanceof MessagePort)) return [structuredClone(data), []];
    const [packed, buffers] = flatten(data, transfer, (port) => port);
    return rebuild(packed, buffers, (port) => port);
  };
  // Para outra máquina: `kind` é "m" para ela, "p" para uma porta dela, "e" para um erro.
  const sendAway = (to, kind, key, data, transfer, target = "") => {
    const [packed, buffers] = flatten(data, transfer, (port) => givePort(port, to));
    d.post(to, JSON.stringify([kind, key, packed]), buffers, target);
  };
  d.heard = (from, text, buffers, origin) => {
    const [kind, key, packed] = JSON.parse(text);
    const [data, ports] = rebuild(packed, buffers, (token) => takePort(token, from));
    if (kind === "p") {
      const port = awayPorts.get(key);
      if (port) hearPort(port, data, ports);
      return;
    }
    if (from < 0) return void heardWindow(from, data, ports, origin);
    // Quem está ao lado só ouve de quem o criou.
    const target = isBeside ? global : workers.get(from);
    if (!target) return;
    if (kind === "m") return void send(target, new MessageEvent("message", { data, ports }));
    const event = new ErrorEvent("error", { cancelable: true, message: data });
    if (send(target, event)) d.log(data);
  };

  // ---- Os programas ao lado, vistos por quem os cria.

  const workers = new Map();
  let lastWorker = 0;
  let isBeside = false;
  // O texto de um programa que já cá está, ou `null` se for preciso ir buscá-lo.
  const textHere = (address) => {
    if (address.startsWith("blob:")) {
      const blob = blobs.get(address);
      return blob ? d.decode(bytesOf(blob), "utf-8") : null;
    }
    const [, isPacked, text] = /^data:[^,]*?(;base64)?,(.*)$/s.exec(address) ?? [];
    if (text === undefined) return null;
    const plain = unplus(text.replace(/\+/g, "%2B"));
    return isPacked ? d.decode(Uint8Array.from(atob(plain), (letter) => letter.charCodeAt(0)), "utf-8") : plain;
  };
  class Worker extends EventTarget {
    #id;
    constructor(link, options) {
      super();
      const address = absolute(String(link));
      if (address === null) throw failure("SyntaxError", `'${link}' is not a valid URL.`);
      const isHere = /^(blob|data):/.test(address);
      if (!isHere && URL.parse(address).origin !== location.origin) throw failure("SecurityError", `Script at '${address}' cannot be accessed from origin '${location.origin}'.`);
      this.#id = ++lastWorker;
      workers.set(this.#id, this);
      d.worker(this.#id, address, options?.type === "module", String(options?.name ?? ""), isHere ? textHere(address) : null);
    }
    postMessage(data, options) {
      if (workers.has(this.#id)) sendAway(this.#id, "m", "", data, transferred(options));
    }
    terminate() {
      if (workers.delete(this.#id)) d.terminate(this.#id);
    }
  }
  accessors(Worker.prototype, ["message", "messageerror", "error"]);
  hide(global, { Worker });

  // ---- O mesmo mundo, visto de lá: sem página.

  class WorkerGlobalScope extends EventTarget {}
  class DedicatedWorkerGlobalScope extends WorkerGlobalScope {}
  accessors(DedicatedWorkerGlobalScope.prototype, ["message", "messageerror", "error", "unhandledrejection", "rejectionhandled", "online", "offline", "languagechange"]);
  const PAGE_ONLY = ("window document parent top frames frameElement opener length closed localStorage sessionStorage history customElements alert confirm prompt print open focus blur stop " +
    "scrollTo scroll scrollBy scrollX scrollY pageXOffset pageYOffset screen screenX screenY screenLeft screenTop innerWidth innerHeight outerWidth outerHeight devicePixelRatio getComputedStyle " +
    "matchMedia getSelection Image Option Audio Window Node Element HTMLElement SVGElement Document HTMLDocument DocumentFragment ShadowRoot CharacterData Text Comment MutationObserver " +
    "IntersectionObserver ResizeObserver CustomElementRegistry Range Selection DOMParser Storage History Location Worker CSS").split(" ");
  d.asWorker = (name) => {
    isBeside = true;
    for (const key of PAGE_ONLY) delete global[key];
    for (const key of Object.getOwnPropertyNames(global)) if (/^HTML\w*Element$/.test(key)) delete global[key];
    setPrototypeOf(global, DedicatedWorkerGlobalScope.prototype);
    d.failed = (message) => sendAway(0, "e", "", "Uncaught " + message, []);
    hide(global, {
      WorkerGlobalScope, DedicatedWorkerGlobalScope, name,
      postMessage: (data, options) => sendAway(0, "m", "", data, transferred(options)),
      close: () => d.terminate(0),
      importScripts(...links) {
        for (const link of links) {
          const address = absolute(String(link));
          const text = address === null ? null : textHere(address) ?? d.imported(address);
          if (text === null) throw failure("NetworkError", `Failed to execute 'importScripts': The script at '${link}' failed to load.`);
          (0, eval)(text);
        }
      },
    });
  };

