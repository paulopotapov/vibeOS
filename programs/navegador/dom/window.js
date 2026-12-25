
  // ---- Guardar coisas.

  class Storage {
    #which;
    constructor(which) { this.#which = which; }
    get length() { return d.stored(this.#which).length; }
    key(at) { return d.stored(this.#which)[at] ?? null; }
    getItem(key) { return d.recall(this.#which, String(key)); }
    setItem(key, value) { if (!d.store(this.#which, String(key), String(value))) throw failure("QuotaExceededError", `Setting the value of '${key}' exceeded the quota.`); }
    removeItem(key) { d.unstore(this.#which, String(key)); }
    clear() { for (const key of d.stored(this.#which)) d.unstore(this.#which, key); }
  }
  const storage = (isBrief) => {
    const inside = new Storage(isBrief);
    const get = (key) => (typeof key === "string" ? inside.getItem(key) : null);
    return new Proxy(create(Storage.prototype), {
      get: (target, key) => (key in Storage.prototype ? through(Storage, inside, key) : get(key) ?? undefined),
      set: (_, key, value) => (inside.setItem(key, value), true),
      has: (_, key) => key in Storage.prototype || get(key) !== null,
      deleteProperty: (_, key) => (inside.removeItem(key), true),
      ownKeys: () => d.stored(isBrief),
      getOwnPropertyDescriptor: (_, key) => (get(key) === null ? undefined : { value: get(key), writable: true, enumerable: true, configurable: true }),
    });
  };

  // ---- Conversas entre partes da página.

  class MessagePort extends EventTarget {
    #other;
    #isOpen = true;
    static join(a, b) { [a.#other, b.#other] = [b, a]; }
    postMessage(data) {
      const to = this.#other;
      data = structuredClone(data);
      later(() => { if (to.#isOpen) send(to, new MessageEvent("message", { data })); });
    }
    start() {}
    close() { this.#isOpen = false; }
  }
  accessors(MessagePort.prototype, ["message", "messageerror"]);
  const joinPorts = MessagePort.join;
  delete MessagePort.join;
  class MessageChannel {
    port1 = new MessagePort();
    port2 = new MessagePort();
    constructor() { joinPorts(this.port1, this.port2); }
  }
  // Só há esta janela, por isso ninguém ouve.
  class BroadcastChannel extends EventTarget {
    constructor(name) {
      super();
      this.name = String(name);
    }
    postMessage() {}
    close() {}
  }
  accessors(BroadcastChannel.prototype, ["message"]);

  // ---- O aspeto das coisas.

  const CSS = { escape, supports: () => false };
  const fits = (rule) => {
    const [name, value = ""] = rule.split(":").map((part) => part.trim());
    const [width, height] = d.view();
    const size = parseFloat(value) * (/r?em$/.test(value) ? 16 : 1);
    switch (name) {
      case "min-width": return width >= size;
      case "max-width": return width <= size;
      case "min-height": return height >= size;
      case "max-height": return height <= size;
      case "prefers-color-scheme": return value === "light";
      case "prefers-reduced-motion": return value === "reduce" || value === "";
      case "orientation": return value === (width >= height ? "landscape" : "portrait");
      case "hover": case "any-hover": return value === "hover" || value === "";
      case "pointer": case "any-pointer": return value === "fine" || value === "";
    }
    return false;
  };
  class MediaQueryList extends EventTarget {
    constructor(text) {
      super();
      this.media = String(text);
    }
    get matches() {
      return this.media.split(",").some((one) => {
        const isGood = !/\bprint\b/.test(one) && [...one.matchAll(/\(([^()]*)\)/g)].every(([, rule]) => fits(rule));
        return isGood !== /^\s*not\b/.test(one);
      });
    }
    addListener(work) { this.addEventListener("change", work); }
    removeListener(work) { this.removeEventListener("change", work); }
  }
  accessors(MediaQueryList.prototype, ["change"]);
  const INLINE = new Set("a abbr b bdi bdo br cite code data dfn em i img kbd label mark q s samp small span strong sub sup time u var".split(" "));
  const DISPLAYS = { table: "table", tr: "table-row", td: "table-cell", th: "table-cell", tbody: "table-row-group", thead: "table-header-group", li: "list-item", button: "inline-block", input: "inline-block", select: "inline-block", textarea: "inline-block" };
  const LOOKS = {
    visibility: "visible", opacity: "1", position: "static", float: "none", color: "rgb(35, 38, 47)", "background-color": "rgba(0, 0, 0, 0)", "background-image": "none", "font-size": "16px",
    "font-weight": "400", "font-style": "normal", "font-family": "monospace", "line-height": "normal", "text-align": "start", direction: "ltr", overflow: "visible", "overflow-x": "visible",
    "overflow-y": "visible", "box-sizing": "content-box", "z-index": "auto", transform: "none", "white-space": "normal", "transition-duration": "0s", "transition-delay": "0s",
    "transition-property": "all", "animation-name": "none", "animation-duration": "0s", "animation-delay": "0s", content: "normal", cursor: "auto", "pointer-events": "auto",
  };
  const getComputedStyle = (node) => {
    const read = (name) => {
      const written = styleOf(node).getPropertyValue(name);
      if (name === "display") return isHidden(node) || HIDDEN.has(d.name(node)) && !["option", "textarea"].includes(d.name(node)) ? "none" : written || DISPLAYS[d.name(node)] || (INLINE.has(d.name(node)) ? "inline" : "block");
      if (written && !/%|em$|auto/.test(written)) return written;
      if (name === "width" || name === "height") return `${node.getBoundingClientRect()[name]}px`;
      if (/^(margin|padding|top|left|right|bottom)|-width$/.test(name)) return "0px";
      return LOOKS[name] ?? (name.endsWith("-style") ? "none" : "");
    };
    return new Proxy(create(CSSStyleDeclaration.prototype), {
      get: (target, name) => {
        if (name === "getPropertyValue") return read;
        if (name === "length") return 0;
        return typeof name === "string" ? read(dashed(name)) : target[name];
      },
      set: () => true,
      has: (_, name) => typeof name === "string",
    });
  };

  // ---- A consola.

  const show = (value) => (typeof value === "string" ? value : inspect(value, 0));
  const MOST = 100;
  // Um valor escrito como quem programa o escreveria, até certa fundura.
  const inspect = (value, depth) => {
    if (typeof value === "string") return JSON.stringify(value);
    if (typeof value === "function") return `[${/^class\b/.test(Function.prototype.toString.call(value)) ? "class" : "Function"} ${value.name || "(anonymous)"}]`;
    if (typeof value !== "object" || value === null) return Object.is(value, -0) ? "-0" : typeof value === "bigint" ? `${value}n` : String(value);
    if (value instanceof Error) return value.stack || String(value);
    if (value instanceof Date) return isNaN(value) ? "Invalid Date" : value.toISOString();
    if (value instanceof RegExp) return String(value);
    if (d.isNode(value)) return d.html(d.copy(value, false), true) || value.nodeName;
    const isList = Array.isArray(value) || ArrayBuffer.isView(value);
    const name = value.constructor?.name ?? "";
    if (depth > 2) return isList ? "[Array]" : `[${name || "Object"}]`;
    const down = (inner) => inspect(inner, depth + 1);
    const wrap = (parts, [open, close]) => {
      if (parts.length > MOST) parts = [...parts.slice(0, MOST), `... ${parts.length - MOST} more`];
      const line = parts.join(", ");
      if (!parts.length) return open + close;
      if (line.length < 72 && !line.includes("\n")) return `${open} ${line} ${close}`;
      return `${open}\n  ${parts.join(",\n").replace(/\n/g, "\n  ")}\n${close}`;
    };
    const head = name && name !== "Object" && name !== "Array" ? name + " " : "";
    if (isList) return head + wrap(Array.from(value.length > 1000 ? value.slice(0, 1000) : value, down), "[]");
    if (value instanceof Map) return `Map(${value.size}) ` + wrap([...value].map(([key, inner]) => `${down(key)} => ${down(inner)}`), "{}");
    if (value instanceof Set) return `Set(${value.size}) ` + wrap([...value].map(down), "{}");
    const parts = Object.keys(value).map((key) => {
      const { get, value: inner } = getOwnPropertyDescriptor(value, key) ?? {};
      return `${/^[A-Za-z_$][\w$]*$/.test(key) ? key : JSON.stringify(key)}: ${get ? "[Getter]" : down(inner)}`;
    });
    return head + wrap(parts, "{}");
  };
  // `%s` e companhia, como toda a gente usa.
  const line = ([first, ...rest]) => {
    if (typeof first !== "string") return [first, ...rest].map(show).join(" ");
    const text = first.replace(/%([sdifoOc%])/g, (whole, kind) => {
      if (kind === "%") return "%";
      if (!rest.length) return whole;
      const value = rest.shift();
      return kind === "c" ? "" : kind === "d" || kind === "i" ? String(Math.trunc(value)) : show(value);
    });
    return [text, ...rest.map(show)].join(" ");
  };
  let indent = "";
  const counts = new Map();
  const clocks = new Map();
  const log = (...values) => d.log((indent + (values.length ? line(values) : "")).replace(/\n/g, "\n" + indent));
  const console = {
    log,
    dir: (value) => log(value),
    trace: (...values) => log("Trace:", ...values),
    assert: (test, ...values) => { if (!test) log("Assertion failed:", ...values); },
    group(...values) {
      if (values.length) log(...values);
      indent += "  ";
    },
    groupEnd: () => { indent = indent.slice(2); },
    count(name = "default") {
      counts.set(name, (counts.get(name) ?? 0) + 1);
      log(`${name}: ${counts.get(name)}`);
    },
    countReset: (name = "default") => void counts.delete(name),
    time: (name = "default") => void clocks.set(name, now()),
    timeLog: (name = "default", ...values) => log(`${name}: ${now() - (clocks.get(name) ?? now())} ms`, ...values),
    timeEnd(name = "default") {
      console.timeLog(name);
      clocks.delete(name);
    },
  };
  console.groupCollapsed = console.group;
  for (const name of ["info", "debug", "warn", "error", "table", "dirxml"]) console[name] = log;
  for (const name of ["clear", "profile", "profileEnd", "timeStamp"]) console[name] = nothing;

  // ---- O que não é de nenhum nó.

  const performance = {
    timeOrigin: started,
    now: () => now() - started,
    mark: (name) => ({ name, entryType: "mark", startTime: now() - started, duration: 0 }),
    measure: (name) => ({ name, entryType: "measure", startTime: 0, duration: 0 }),
    getEntries: () => [],
    getEntriesByName: () => [],
    getEntriesByType: () => [],
    clearMarks: nothing,
    clearMeasures: nothing,
    timing: { navigationStart: started, fetchStart: started, responseStart: started, responseEnd: started, domLoading: started, domInteractive: started, loadEventEnd: started },
    navigation: { type: 0, redirectCount: 0 },
  };
  const refuse = async () => { throw failure("NotAllowedError", "Permission denied."); };
  const navigator = {
    userAgent: "Mozilla/5.0 (vibeOS)", appName: "Netscape", appVersion: "5.0 (vibeOS)", appCodeName: "Mozilla", product: "Gecko", productSub: "20030107", platform: "vibeOS", vendor: "",
    language: "pt-PT", languages: ["pt-PT", "pt", "en"], onLine: true, cookieEnabled: true, hardwareConcurrency: 1, maxTouchPoints: 0, doNotTrack: null, webdriver: false, plugins: [], mimeTypes: [],
    javaEnabled: () => false,
    vibrate: () => false,
    sendBeacon(link, body) {
      fetch(link, { method: "POST", body }).catch(nothing);
      return true;
    },
    clipboard: { writeText: refuse, readText: refuse },
    permissions: { query: async () => ({ state: "denied", addEventListener: nothing }) },
  };
  const screen = {
    get width() { return d.view()[0]; },
    get height() { return d.view()[1]; },
    get availWidth() { return d.view()[0]; },
    get availHeight() { return d.view()[1]; },
    colorDepth: 24,
    pixelDepth: 24,
    orientation: { type: "landscape-primary", angle: 0, addEventListener: nothing },
  };

  class Window extends EventTarget {}
  accessors(Window.prototype, [...NAMES, "beforeunload", "unload", "pagehide", "pageshow", "popstate", "hashchange", "message", "online", "offline", "storage", "languagechange", "unhandledrejection", "rejectionhandled", "orientationchange"]);
  // As etiquetas com `id` também se chamam só pelo nome, se não houver outra coisa que o tenha.
  const byName = (name) => (typeof name === "string" && /^[\w$-]+$/.test(name) ? byId(document, name) : null);
  setPrototypeOf(Window.prototype, new Proxy(EventTarget.prototype, {
    has: (target, name) => name in target || byName(name) !== null,
    get: (target, name) => (name in target ? target[name] : byName(name) ?? undefined),
  }));

  // ---- Pôr tudo no sítio.

  const shown = [
    EventTarget, Node, CharacterData, Text, Comment, DocumentFragment, ShadowRoot, Element, HTMLElement, HTMLMediaElement, SVGElement, Document, HTMLDocument, NodeList, HTMLCollection, HTMLFormControlsCollection, RadioNodeList, DOMTokenList,
    CSSStyleDeclaration, DOMRectReadOnly, DOMRect, Attr, Range, TreeWalker, DOMParser, XMLSerializer, XPathEvaluator, Selection, MutationObserver, MutationRecord, IntersectionObserver, ResizeObserver, CustomElementRegistry,
    URL, URLSearchParams, Location, History, Storage, Headers, Request, Response, Blob, File, FormData, FileReader, XMLHttpRequest, XMLHttpRequestEventTarget, AbortSignal, AbortController, ReadableStream,
    TextDecoder, TextEncoder, MessagePort, MessageChannel, BroadcastChannel, MediaQueryList, Window, ...new Set(Object.values(CLASSES)),
  ];
  for (const Class of shown) {
    hide(global, { [Class.name]: Class });
    if (!Object.hasOwn(Class.prototype, Symbol.toStringTag)) defineProperty(Class.prototype, Symbol.toStringTag, { value: Class.name, configurable: true });
  }
  for (const [tag, Class] of Object.entries(CLASSES)) d.parents(tag, Class.prototype);
  for (const tag of "svg path g circle rect line polyline polygon ellipse defs use tspan lineargradient radialgradient stop clippath mask symbol".split(" ")) d.parents(tag, SVGElement.prototype);
  d.parents("*", HTMLElement.prototype);
  d.parents("#text", Text.prototype);
  d.parents("#comment", Comment.prototype);
  d.parents("#fragment", DocumentFragment.prototype);
  d.parents("#document", HTMLDocument.prototype);
  const document = getRoot();
  // `window` é o próprio objeto de tudo.
  setPrototypeOf(global, Window.prototype);

  const built = (tag, Class, fill) => {
    const Maker = function (...given) {
      const node = d.create(tag, "");
      fill(node, ...given);
      return node;
    };
    Maker.prototype = Class.prototype;
    return Maker;
  };
  const repeat = (work) => (typeof work === "function" ? work : () => (0, eval)(String(work)));
  hide(global, {
    window: global, self: global, frames: global, parent: global, top: global, opener: null, frameElement: null, length: 0, name: "", closed: false, event: undefined,
    document, navigator, screen, performance, console, crypto, CSS, NodeFilter, fetch, btoa, atob, getComputedStyle,
    history: create(History.prototype),
    customElements: new CustomElementRegistry(),
    localStorage: storage(false),
    sessionStorage: storage(true),
    get location() { return location; },
    set location(link) { location.href = link; },
    get origin() { return location.origin; },
    get isSecureContext() { return location.protocol === "https:"; },
    get innerWidth() { return d.view()[0]; },
    get innerHeight() { return d.view()[1]; },
    get outerWidth() { return d.view()[0]; },
    get outerHeight() { return d.view()[1]; },
    get scrollY() { return d.view()[2]; },
    get pageYOffset() { return d.view()[2]; },
    scrollX: 0, pageXOffset: 0, screenX: 0, screenY: 0, screenLeft: 0, screenTop: 0, devicePixelRatio: 1,
    scrollTo(x, y) { d.scroll((typeof x === "object" ? x?.top : y) ?? d.view()[2]); },
    scroll(x, y) { global.scrollTo(x, y); },
    scrollBy(x, y) { d.scroll(d.view()[2] + ((typeof x === "object" ? x?.top : y) ?? 0)); },
    setTimeout: (work, wait, ...rest) => later(repeat(work), wait, false, rest),
    setInterval: (work, wait, ...rest) => later(repeat(work), Math.max(Number(wait) || 0, 10), true, rest),
    clearTimeout: cancel,
    clearInterval: cancel,
    requestAnimationFrame: nextFrame,
    cancelAnimationFrame(id) { if (frames.some(([other]) => other === id)) cancelled.add(id); },
    requestIdleCallback: (work) => later(() => work({ didTimeout: false, timeRemaining: () => 20 }), 1),
    cancelIdleCallback: cancel,
    matchMedia: (text) => new MediaQueryList(text),
    getSelection: () => selection,
    alert(text = "") { d.say(String(text)); },
    // Não há a quem perguntar a meio de um programa: quem pergunta ouve que não.
    confirm(text = "") { d.say(String(text)); return false; },
    prompt(text = "") { d.say(String(text)); return null; },
    print: nothing, stop: nothing, focus: nothing, blur: nothing, close: nothing,
    open(link) {
      if (link) go(link, true);
      return null;
    },
    postMessage(data) {
      data = structuredClone(data);
      later(() => send(global, new MessageEvent("message", { data, origin: location.origin, source: global })));
    },
    reportError: say,
    Image: built("img", HTMLImageElement, (node, width, height) => {
      if (width !== undefined) node.width = width;
      if (height !== undefined) node.height = height;
    }),
    Option: built("option", HTMLOptionElement, (node, text = "", value, isDefault, isChosen) => {
      if (isChosen) d.setOn(node, true);
      if (text !== "") node.textContent = text;
      if (value !== undefined) node.value = value;
      if (isDefault) node.defaultSelected = true;
    }),
    Audio: built("audio", HTMLAudioElement, (node, link) => { if (link) node.src = link; }),
  });
});
