// O `document`, o `window` e o resto do que as páginas esperam encontrar. `d` são as peças
// que o navegador dá (em `dom.rs`), e é também onde ele vem buscar o que precisa de chamar.
// Os ficheiros desta pasta são bocados da mesma função, juntos por ordem.
(function (d, getRoot) {
  "use strict";
  const global = globalThis;
  const { defineProperty, getOwnPropertyDescriptor, setPrototypeOf, create, assign } = Object;
  const { now } = Date;
  const hide = (object, all) => {
    for (const name of Reflect.ownKeys(all)) {
      const property = getOwnPropertyDescriptor(all, name);
      property.enumerable = false;
      defineProperty(object, name, property);
    }
  };
  const nothing = () => {};
  const lower = (text) => String(text).toLowerCase();

  // O que se guarda de cada nó sem a página ver.
  const secrets = new WeakMap();
  const own = (node) => {
    let mine = secrets.get(node);
    if (!mine) secrets.set(node, (mine = {}));
    return mine;
  };
  const once = (node, name, make) => (own(node)[name] ??= make());

  class DOMException extends Error {
    constructor(message = "", name = "Error") {
      super(message);
      defineProperty(this, "name", { value: name, configurable: true });
      this.code = { HierarchyRequestError: 3, InvalidCharacterError: 5, NotFoundError: 8, NotSupportedError: 9, InvalidStateError: 11, SyntaxError: 12, SecurityError: 18, AbortError: 20, QuotaExceededError: 22, TimeoutError: 23 }[name] ?? 0;
    }
  }
  const failure = (name, text) => new DOMException(text, name);

  // ---- Acontecimentos.

  const started = now();
  class Event {
    #type;
    #stops = 0;
    #isPrevented = false;
    constructor(type, options) {
      this.#type = String(type);
      this.bubbles = !!options?.bubbles;
      this.cancelable = !!options?.cancelable;
      this.composed = !!options?.composed;
      this.target = this.currentTarget = null;
      this.eventPhase = 0;
      this.isTrusted = false;
      this.timeStamp = now() - started;
    }
    get type() { return this.#type; }
    get srcElement() { return this.target; }
    get defaultPrevented() { return this.#isPrevented; }
    get returnValue() { return !this.#isPrevented; }
    set returnValue(value) { if (value === false) this.preventDefault(); }
    get cancelBubble() { return this.#stops > 0; }
    set cancelBubble(value) { if (value) this.stopPropagation(); }
    preventDefault() { if (this.cancelable) this.#isPrevented = true; }
    stopPropagation() { this.#stops ||= 1; }
    stopImmediatePropagation() { this.#stops = 2; }
    composedPath() { return this.currentTarget ? pathOf(this.target) : []; }
    initEvent(type, bubbles, cancelable) {
      this.#type = String(type);
      this.bubbles = !!bubbles;
      this.cancelable = !!cancelable;
    }
    static stops(event) { return event.#stops; }
    static rest(event) { event.#stops = 0; }
  }
  const { stops: stopsOf, rest } = Event;
  delete Event.stops;
  delete Event.rest;
  const PHASES = { NONE: 0, CAPTURING_PHASE: 1, AT_TARGET: 2, BUBBLING_PHASE: 3 };
  hide(Event, PHASES);
  hide(Event.prototype, PHASES);
  hide(global, { DOMException, Event });
  defineProperty(Event.prototype, Symbol.toStringTag, { value: "Event", configurable: true });

  // As outras espécies só acrescentam coisas, que quem as faz pode dizer.
  const kindOfEvent = (name, fields = {}, Base = Event) => {
    const Kind = {
      [name]: class extends Base {
        constructor(type, options) {
          super(type, options);
          for (const field in fields) this[field] = options?.[field] ?? fields[field];
        }
      },
    }[name];
    hide(global, { [name]: Kind });
    defineProperty(Kind.prototype, Symbol.toStringTag, { value: name, configurable: true });
    return Kind;
  };
  const CustomEvent = kindOfEvent("CustomEvent", { detail: null });
  hide(CustomEvent.prototype, {
    initCustomEvent(type, bubbles, cancelable, detail) {
      this.initEvent(type, bubbles, cancelable);
      this.detail = detail;
    },
  });
  const UIEvent = kindOfEvent("UIEvent", { detail: 0, view: null });
  const modifiers = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  const getModifierState = function (name) { return !!this[{ Control: "ctrlKey", Shift: "shiftKey", Alt: "altKey", Meta: "metaKey" }[name]]; };
  const MouseEvent = kindOfEvent("MouseEvent", { clientX: 0, clientY: 0, screenX: 0, screenY: 0, button: 0, buttons: 0, relatedTarget: null, ...modifiers }, UIEvent);
  hide(MouseEvent.prototype, {
    getModifierState,
    get x() { return this.clientX; },
    get y() { return this.clientY; },
    get pageX() { return this.clientX; },
    get pageY() { return this.clientY + d.view()[2]; },
    get offsetX() { return this.clientX - (this.target?.getBoundingClientRect?.().left ?? 0); },
    get offsetY() { return this.clientY - (this.target?.getBoundingClientRect?.().top ?? 0); },
  });
  const PointerEvent = kindOfEvent("PointerEvent", { pointerId: 1, pointerType: "mouse", isPrimary: true, width: 1, height: 1, pressure: 0 }, MouseEvent);
  kindOfEvent("WheelEvent", { deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0 }, MouseEvent);
  const KeyboardEvent = kindOfEvent("KeyboardEvent", { key: "", code: "", keyCode: 0, which: 0, charCode: 0, location: 0, repeat: false, isComposing: false, ...modifiers }, UIEvent);
  hide(KeyboardEvent.prototype, { getModifierState });
  const InputEvent = kindOfEvent("InputEvent", { data: null, inputType: "", isComposing: false }, UIEvent);
  const FocusEvent = kindOfEvent("FocusEvent", { relatedTarget: null }, UIEvent);
  const SubmitEvent = kindOfEvent("SubmitEvent", { submitter: null });
  const PopStateEvent = kindOfEvent("PopStateEvent", { state: null });
  const HashChangeEvent = kindOfEvent("HashChangeEvent", { oldURL: "", newURL: "" });
  const ErrorEvent = kindOfEvent("ErrorEvent", { message: "", filename: "", lineno: 0, colno: 0, error: null });
  const ProgressEvent = kindOfEvent("ProgressEvent", { lengthComputable: false, loaded: 0, total: 0 });
  const MessageEvent = kindOfEvent("MessageEvent", { data: null, origin: "", lastEventId: "", source: null, ports: [] });
  const PromiseRejectionEvent = kindOfEvent("PromiseRejectionEvent", { promise: null, reason: undefined });
  kindOfEvent("MediaQueryListEvent", { media: "", matches: false });
  for (const name of ["CompositionEvent", "TouchEvent"]) kindOfEvent(name, {}, UIEvent);
  const AnimationEvent = kindOfEvent("AnimationEvent", { animationName: "", elapsedTime: 0, pseudoElement: "" });
  const TransitionEvent = kindOfEvent("TransitionEvent", { propertyName: "", elapsedTime: 0, pseudoElement: "" });
  for (const name of ["ClipboardEvent", "StorageEvent", "BeforeUnloadEvent", "PageTransitionEvent"]) kindOfEvent(name);
  kindOfEvent("DragEvent", { dataTransfer: null }, MouseEvent);

  // Quem ouve o quê, e o que se pôs em `onclick` e companhia.
  const listeners = new WeakMap();
  const handlers = new WeakMap();
  const isHandler = (value) => typeof value === "function" || (typeof value === "object" && value !== null);
  const setHandler = (target, type, handler) => {
    if (!handlers.has(target)) handlers.set(target, new Map());
    handlers.get(target).set(type, isHandler(handler) ? handler : null);
  };
  // Quem se põe em `onclick` tem a sua vez pela ordem em que lá apareceu.
  const HANDLER = { work: null, capture: false, once: false, isGone: false };
  const typesOf = (target, type) => {
    if (!listeners.has(target)) listeners.set(target, new Map());
    const types = listeners.get(target);
    if (!types.has(type)) types.set(type, []);
    return types.get(type);
  };
  // Estes, quando estão escritos no `<body>`, são da janela.
  const OF_WINDOW = new Set(["load", "resize", "scroll", "hashchange", "popstate", "beforeunload", "unload", "message", "error", "pageshow", "storage"]);
  const handlerOf = (target, type) => {
    const known = handlers.get(target)?.get(type);
    if (known !== undefined) return known;
    const node = target !== global ? target : OF_WINDOW.has(type) ? document.body : null;
    if (!node || !d.isNode(node) || d.kind(node) !== 1) return undefined;
    const code = d.get(node, "on" + type);
    if (code === null) return undefined;
    let work = null;
    try {
      work = new Function("$document", "$form", "$node", `with ($document) with ($form) with ($node) return function (event) {${code}\n}`)(document, d.form(node) ?? {}, node);
    } catch (thrown) {
      say(thrown);
    }
    setHandler(target, type, work);
    return work;
  };
  const runHandler = (target, event) => {
    const handler = handlerOf(target, event.type);
    if (typeof handler !== "function") return handler?.handleEvent?.(event);
    const isError = event.type === "error" && target === global;
    const answer = isError ? handler.call(target, event.message, event.filename, event.lineno, event.colno, event.error) : handler.call(target, event);
    if (answer === isError) event.preventDefault();
  };
  const forget = (target, type, listener) => {
    listener.isGone = true;
    const all = listeners.get(target).get(type);
    const at = all.indexOf(listener);
    if (at >= 0) all.splice(at, 1);
  };
  // Destes elementos, os que fazem alguma coisa quando se carrega neles. O React guarda isso
  // no próprio elemento e ouve tudo num sítio só.
  d.clickable = (nodes) =>
    nodes.filter((node) => {
      if (listeners.get(node)?.get("click")?.length || handlers.get(node)?.get("click")) return true;
      const props = Object.keys(node).find((name) => name.startsWith("__reactProps$"));
      return Boolean(props && node[props].onClick);
    });
  // Os que ouvem num nó, à descida ou à subida.
  const hear = (target, event, isCapture) => {
    const all = listeners.get(target)?.get(event.type);
    const mine = all ? all.filter((listener) => listener.capture === isCapture) : [];
    // O que vem escrito na etiqueta já lá estava antes de todos.
    if (!isCapture && !mine.includes(HANDLER) && handlerOf(target, event.type)) mine.unshift(HANDLER);
    if (!mine.length) return;
    event.currentTarget = target;
    const before = global.event;
    global.event = event;
    for (const listener of mine) {
      if (listener.isGone) continue;
      if (stopsOf(event) === 2) break;
      if (listener.once) forget(target, event.type, listener);
      try {
        if (listener === HANDLER) runHandler(target, event);
        else if (typeof listener.work === "function") listener.work.call(target, event);
        else listener.work.handleEvent(event);
      } catch (thrown) {
        say(thrown);
      }
    }
    global.event = before;
  };
  const pathOf = (target) => {
    const path = [target];
    if (target !== global && d.isNode(target)) {
      for (let at = d.parent(target); at; at = d.parent(at)) path.push(at);
      if (path.at(-1) === document) path.push(global);
    }
    return path;
  };
  // Da janela até ao alvo, e outra vez para cima. Diz se ninguém o impediu.
  const send = (target, event, shown = target) => {
    event.target = shown;
    // O `load` das coisas da página não chega à janela, que tem o seu.
    const path = event.type === "load" ? pathOf(target).filter((at) => at === target || at !== global) : pathOf(target);
    for (let at = path.length - 1; at > 0 && !stopsOf(event); at--) {
      event.eventPhase = 1;
      hear(path[at], event, true);
    }
    event.eventPhase = 2;
    if (!stopsOf(event)) hear(target, event, true);
    if (!stopsOf(event)) hear(target, event, false);
    for (let at = 1; at < path.length && event.bubbles && !stopsOf(event); at++) {
      event.eventPhase = 3;
      hear(path[at], event, false);
    }
    event.eventPhase = 0;
    event.currentTarget = null;
    rest(event);
    return !event.defaultPrevented;
  };
  // Um erro que ninguém apanhou: primeiro sabe a página, e só depois quem a vê.
  let isSaying = false;
  const say = (thrown) => {
    let isTaken = false;
    if (!isSaying) {
      isSaying = true;
      const message = "Uncaught " + (thrown instanceof Error ? String(thrown) : show(thrown));
      try { isTaken = !send(global, new ErrorEvent("error", { cancelable: true, message, error: thrown })); } finally { isSaying = false; }
    }
    if (isTaken) return;
    // Num programa ao lado, quem diz o erro é quem o criou, se não o tratar.
    if (d.failed) d.failed(thrown instanceof Error ? String(thrown) : show(thrown));
    else d.log("Uncaught " + (thrown instanceof Error ? thrown.stack || String(thrown) : show(thrown)));
  };

  class EventTarget {
    addEventListener(type, work, options) {
      if (work === null || work === undefined) return;
      const target = this ?? global;
      const settings = typeof options === "object" && options ? options : { capture: !!options };
      if (settings.signal?.aborted) return;
      type = String(type);
      const all = typesOf(target, type);
      const capture = !!settings.capture;
      if (all.some((other) => other.work === work && other.capture === capture)) return;
      const listener = { work, capture, once: !!settings.once, isGone: false };
      all.push(listener);
      settings.signal?.addEventListener("abort", () => forget(target, type, listener));
    }
    removeEventListener(type, work, options) {
      const target = this ?? global;
      const capture = !!(typeof options === "object" && options ? options.capture : options);
      const found = listeners.get(target)?.get(String(type))?.find((other) => other.work === work && other.capture === capture);
      if (found) forget(target, String(type), found);
    }
    dispatchEvent(event) {
      const target = this ?? global;
      // Um clique feito por um programa conta como os outros.
      if (event.type === "click" && event instanceof MouseEvent && d.isNode(target) && d.kind(target) === 1) return click(target, event);
      return send(target, event);
    }
  }
  const NAMES = ("click dblclick mousedown mouseup mousemove mouseover mouseout mouseenter mouseleave contextmenu wheel auxclick keydown keyup keypress input change " +
    "submit reset focus blur focusin focusout load error abort scroll scrollend resize select toggle close cancel pointerdown " +
    "pointerup pointermove pointerover pointerout pointerenter pointerleave pointercancel drag dragstart dragend dragover dragenter dragleave drop copy cut " +
    "paste animationstart animationend animationiteration transitionend beforeinput invalid play playing pause ended loadstart loadend progress canplay " +
    "loadeddata loadedmetadata timeupdate volumechange").split(" ");
  const accessors = (object, names) => {
    for (const type of names) {
      defineProperty(object, "on" + type, {
        get() { return handlerOf(this ?? global, type) ?? null; },
        set(handler) {
          const target = this ?? global;
          const isWritten = d.isNode(target) && d.kind(target) === 1 && d.get(target, "on" + type) !== null;
          const all = typesOf(target, type);
          if (!all.includes(HANDLER)) isWritten ? all.unshift(HANDLER) : all.push(HANDLER);
          setHandler(target, type, handler);
        },
        configurable: true,
        enumerable: true,
      });
    }
  };

  // ---- O tempo.

  const timers = [];
  let lastTimer = 0;
  // Por ordem: primeiro os mais cedo e, à mesma hora, os mais antigos.
  const queue = (timer) => {
    let place = timers.length;
    while (place > 0 && timers[place - 1].at > timer.at) place--;
    timers.splice(place, 0, timer);
  };
  const later = (work, wait = 0, repeats = false, rest = []) => {
    wait = Math.min(Math.max(Number(wait) || 0, 0), 2147483647);
    const timer = { id: ++lastTimer, at: now() + wait, wait, repeats, work, rest };
    queue(timer);
    return timer.id;
  };
  const cancel = (id) => {
    const at = timers.findIndex((timer) => timer.id === id);
    if (at >= 0) timers.splice(at, 1);
    else if (current && current.id === id) current.repeats = false;
  };
  let current = null;
  // Quantos milésimos faltam para o próximo, ou -1 se não houver.
  d.left = () => (timers.length ? Math.max(0, timers[0].at - now()) : -1);
  // Corre um só, se já for a hora dele, para o navegador poder ver entre eles se há mais
  // que fazer.
  d.tick = () => {
    if (!timers.length || timers[0].at > now()) return;
    const timer = (current = timers.shift());
    try { timer.work.apply(global, timer.rest); } catch (thrown) { say(thrown); }
    current = null;
    if (!timer.repeats) return;
    timer.at = now() + timer.wait;
    queue(timer);
  };
  const FRAME = 16;
  const cancelled = new Set();
  let frames = [];
  let lastFrame = 0;
  let lastFrameId = 0;
  const drawFrames = () => {
    const all = frames;
    frames = [];
    lastFrame = now();
    for (const [id, work] of all) {
      if (cancelled.delete(id)) continue;
      try { work.call(global, lastFrame - started); } catch (thrown) { say(thrown); }
    }
  };
  const nextFrame = (work) => {
    if (!frames.length) later(drawFrames, lastFrame + FRAME - now());
    frames.push([++lastFrameId, work]);
    return lastFrameId;
  };
