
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


  // ---- O aspeto das coisas.

  const CSS = { escape, supports: (name, value) => d.supports(value === undefined ? String(name) : `${name}: ${value}`) };
  class MediaQueryList extends EventTarget {
    constructor(text) {
      super();
      this.media = String(text);
    }
    get matches() { return d.media(this.media); }
    addListener(work) { this.addEventListener("change", work); }
    removeListener(work) { this.removeEventListener("change", work); }
  }
  accessors(MediaQueryList.prototype, ["change"]);
  // O que o arrumador da página não segue, e por isso é sempre o normal.
  const LOOKS = {
    "background-image": "none", "font-family": "monospace", direction: "ltr", transform: "none", "transition-duration": "0s", "transition-delay": "0s", "transition-property": "all",
    "animation-name": "none", "animation-duration": "0s", "animation-delay": "0s", cursor: "auto", "pointer-events": "auto",
  };
  const getComputedStyle = (node) => {
    const points = (name) => parseFloat(d.look(node, name)) || 0;
    const read = (name) => {
      const known = d.look(node, name);
      if (name === "width" || name === "height") {
        const box = d.look(node, "display") !== "none" && d.look(node, "display") !== "inline" && d.box(node);
        if (!box) return known ?? "auto";
        const sides = name === "width" ? ["left", "right"] : ["top", "bottom"];
        const edges = d.look(node, "box-sizing") === "border-box" ? 0 : sides.reduce((sum, side) => sum + points(`padding-${side}`) + points(`border-${side}-width`), 0);
        return `${Math.max(box[name === "width" ? 2 : 3] - edges, 0)}px`;
      }
      return known ?? (name.startsWith("--") ? "" : styleOf(node).getPropertyValue(name) || LOOKS[name] || (name.endsWith("-style") ? "none" : ""));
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

  const navigator = {
    userAgent: "Mozilla/5.0 (vibeOS)", appName: "Netscape", appVersion: "5.0 (vibeOS)", appCodeName: "Mozilla", product: "Gecko", productSub: "20030107", platform: "vibeOS", vendor: "",
    language: "pt-PT", languages: ["pt-PT", "pt", "en"], onLine: true, cookieEnabled: true, hardwareConcurrency: 1, maxTouchPoints: 0, doNotTrack: null, webdriver: false, plugins: [], mimeTypes: [],
    storage: storageManager,
    locks: lockManager,
    javaEnabled: () => false,
    vibrate: () => false,
    sendBeacon(link, body) {
      fetch(link, { method: "POST", body }).catch(nothing);
      return true;
    },
    clipboard,
    permissions: { query: async () => ({ state: "denied", addEventListener: nothing }) },
    serviceWorker,
  };

  // Não há chaves de acesso: diz-se que não, em vez de a página achar que o navegador nem sabe o que são.
  const noPasskey = () => Promise.reject(new DOMException("Não há autenticadores neste computador.", "NotAllowedError"));
  if (location.protocol === "https:" || location.protocol === "file:") {
    class PublicKeyCredential {
      constructor() { throw new TypeError("Illegal constructor"); }
      static isUserVerifyingPlatformAuthenticatorAvailable() { return Promise.resolve(false); }
      static isConditionalMediationAvailable() { return Promise.resolve(false); }
    }
    hide(global, { PublicKeyCredential });
    navigator.credentials = { get: noPasskey, create: noPasskey, store: noPasskey, preventSilentAccess: () => Promise.resolve() };
  }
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
    EventTarget, Node, CharacterData, Text, Comment, DocumentFragment, ShadowRoot, Element, NamedNodeMap, HTMLElement, HTMLMediaElement, SVGElement, Document, HTMLDocument, NodeList, HTMLCollection, HTMLFormControlsCollection, RadioNodeList, DOMTokenList,
    CSSStyleDeclaration, DOMRectReadOnly, DOMRect, Attr, Range, TreeWalker, DOMParser, XMLSerializer, XPathEvaluator, Selection, MutationObserver, MutationRecord, IntersectionObserver, ResizeObserver, CustomElementRegistry, StaticRange, DataTransfer,
    URL, URLSearchParams, Location, History, Storage, Headers, Request, Response, Blob, File, FormData, FileReader, XMLHttpRequest, XMLHttpRequestEventTarget, AbortSignal, AbortController, ReadableStream, ReadableStreamDefaultReader, WritableStream, WritableStreamDefaultWriter, TransformStream, TextDecoderStream, TextEncoderStream, EventSource, WebSocket, CloseEvent,
    TextDecoder, TextEncoder, MessagePort, MessageChannel, BroadcastChannel, MediaQueryList, AnimationTimeline, DocumentTimeline, AnimationEffect, KeyframeEffect, Animation, CSSAnimation, CSSTransition, Window,
    CSSRule, CSSStyleRule, CSSGroupingRule, CSSConditionRule, CSSMediaRule, CSSSupportsRule, CSSLayerBlockRule, CSSKeyframesRule, CSSFontFaceRule, ...new Set(Object.values(CLASSES)),
  ];
  for (const Class of shown) {
    hide(global, { [Class.name]: Class });
    if (!Object.hasOwn(Class.prototype, Symbol.toStringTag)) defineProperty(Class.prototype, Symbol.toStringTag, { value: Class.name, configurable: true });
  }
  for (const [tag, Class] of Object.entries(CLASSES)) d.parents(tag, Class.prototype);
  for (const tag of ("svg path g circle rect line polyline polygon ellipse defs use tspan lineargradient radialgradient stop clippath mask symbol " +
    "text textpath image foreignobject filter pattern marker switch view desc metadata animate animatemotion animatetransform set mpath feblend fecolormatrix fecomponenttransfer fecomposite " +
    "feconvolvematrix fediffuselighting fedisplacementmap fedistantlight fedropshadow feflood fefunca fefuncb fefuncg fefuncr fegaussianblur feimage femerge femergenode femorphology feoffset fepointlight fespecularlighting fespotlight fetile feturbulence").split(" ")) d.parents(tag, SVGElement.prototype);
  d.parents("*", HTMLElement.prototype);
  d.parents("#text", Text.prototype);
  d.parents("#comment", Comment.prototype);
  d.parents("#fragment", DocumentFragment.prototype);
  d.parents("#document", HTMLDocument.prototype);
  const document = getRoot();
  // `window` é o próprio objeto de tudo.
  setPrototypeOf(global, Window.prototype);
  d.watchFocus();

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
    document, navigator, screen, performance, console, crypto, CryptoKey, SubtleCrypto, CSS, NodeFilter, fetch, btoa, atob, getComputedStyle,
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
    print() { d.print(); },
    stop: nothing, focus: nothing, blur: nothing, close: nothing,
    open: openWindow,
    postMessage(data, options, transfer) {
      const target = typeof options === "string" ? options : (options?.targetOrigin ?? "/");
      const [copy, ports] = cloneLocal(data, Array.from((typeof options === "string" ? transfer : options?.transfer) ?? []));
      if (target !== "*" && target !== "/" && URL.parse(target)?.origin !== location.origin) return;
      later(() => send(global, new MessageEvent("message", { data: copy, ports, origin: location.origin, source: global })));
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
    Audio: built("audio", HTMLAudioElement, (node, link) => {
      node.preload = "auto";
      if (link !== undefined) node.src = link;
    }),
  });
});
