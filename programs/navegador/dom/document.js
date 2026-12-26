
  // ---- O documento.

  let stage = "loading";
  class Document extends Node {
    constructor() {
      birth = d.create("#document", "");
      d.complete(birth);
      super();
    }
    get documentElement() { return d.children(this, true)[0] ?? null; }
    get head() { return d.select(this, "head", true); }
    get body() { return d.select(this, "body", true); }
    set body(node) {
      const old = this.body;
      if (old) old.replaceWith(node);
      else insert(this.documentElement, node, null);
    }
    get title() { return (d.select(this, "title", true)?.textContent ?? "").trim().replace(/\s+/g, " "); }
    set title(text) { (d.select(this, "title", true) ?? insert(this.head ?? this.documentElement, d.create("title", ""), null)).textContent = text; }
    get defaultView() { return this === document ? global : null; }
    get location() { return this === document ? location : null; }
    set location(link) { location.href = link; }
    get URL() { return this === document ? location.href : "about:blank"; }
    get documentURI() { return this.URL; }
    get domain() { return location.hostname; }
    get referrer() { return ""; }
    get cookie() { return d.cookies(); }
    set cookie(line) { d.setCookie(String(line)); }
    get readyState() { return this === document ? stage : "complete"; }
    get activeElement() { return d.focused() ?? this.body; }
    get currentScript() { return running; }
    get hidden() { return false; }
    get visibilityState() { return "visible"; }
    get compatMode() { return "CSS1Compat"; }
    get characterSet() { return "UTF-8"; }
    get charset() { return "UTF-8"; }
    get contentType() { return "text/html"; }
    get doctype() { return { name: "html", publicId: "", systemId: "", nodeType: 10 }; }
    get scrollingElement() { return this.documentElement; }
    get fullscreenElement() { return null; }
    get styleSheets() { return listed(d.select(this, "style", false).map((style) => style.sheet)); }
    get adoptedStyleSheets() { return own(this).sheets ?? []; }
    set adoptedStyleSheets(sheets) { own(this).sheets = sheets; }
    get fonts() { return once(this, "fonts", () => new FontFaceSet()); }
    get forms() { return living(() => d.select(this, "form", false)); }
    get images() { return living(() => d.select(this, "img", false)); }
    get links() { return living(() => d.select(this, "a[href]", false)); }
    get scripts() { return living(() => d.select(this, "script", false)); }
    get implementation() {
      return {
        createHTMLDocument(title) {
          const made = new Document();
          if (title !== undefined) made.title = title;
          return made;
        },
        createDocument: () => new Document(),
        createDocumentType: (name) => ({ name, nodeType: 10 }),
        hasFeature: () => true,
      };
    }
    createElement(name) {
      name = lower(name);
      if (!/^[a-z][^\s/>\0]*$/.test(name)) throw failure("InvalidCharacterError", `The tag name provided ('${name}') is not a valid name.`);
      const made = registry.get(name);
      return made ? new made.Class() : d.create(name, "");
    }
    createElementNS(space, name) {
      if (space === HTML || space === null) return this.createElement(name);
      const node = d.create(lower(name), "");
      spaces.set(node, String(space));
      if (space === SVG) setPrototypeOf(node, SVGElement.prototype);
      return node;
    }
    createTextNode(text) { return d.create("", String(text)); }
    createComment(text) { return d.create("#comment", String(text)); }
    createDocumentFragment() { return d.create("#fragment", ""); }
    createAttribute(name) { return { name: lower(name), value: "" }; }
    createEvent(name) { return new (global[{ HTMLEvents: "Event", Events: "Event", MouseEvents: "MouseEvent", UIEvents: "UIEvent" }[name] ?? name] ?? Event)(""); }
    createRange() { return new Range(); }
    createTreeWalker(root, show, filter) { return new TreeWalker(root, show, filter); }
    createNodeIterator(root, show, filter) {
      const walker = new TreeWalker(root, show, filter);
      let isFirst = true;
      const nextNode = () => {
        const mayBeRoot = isFirst;
        isFirst = false;
        return mayBeRoot && walker.accepts(root) ? root : walker.nextNode();
      };
      return { root, nextNode, previousNode: () => walker.previousNode(), detach: nothing };
    }
    importNode(node, isDeep) { return node.cloneNode(isDeep); }
    adoptNode(node) {
      remove(node);
      return node;
    }
    getElementById(id) { return byId(this, id); }
    getElementsByName(name) { return listed(d.select(this, "[name]", false).filter((node) => d.get(node, "name") === String(name))); }
    elementFromPoint(x, y) { return this.elementsFromPoint(x, y)[0] ?? null; }
    elementsFromPoint(x, y) {
      const all = [];
      for (let at = d.at(x, y); at; at = d.parent(at)) if (d.kind(at) === 1) all.push(at);
      return all.length ? all : [this.body, this.documentElement].filter(Boolean);
    }
    hasFocus() { return true; }
    getSelection() { return selection; }
    execCommand() { return false; }
    queryCommandSupported() { return false; }
    // Enquanto a página se lê, o que se escreve entra logo a seguir ao programa.
    write(...texts) {
      const all = parse(texts.join(""));
      const last = d.last(all);
      if (!last) return;
      if (spot && isConnected(spot)) insert(d.parent(spot), all, d.next(spot));
      else insert(this.body, all, null);
      if (spot && isConnected(last)) spot = last;
    }
    writeln(...texts) { this.write(...texts, "\n"); }
    open() {
      if (stage === "complete") empty(this.body);
      return this;
    }
    close() {}
  }
  hide(Document.prototype, holder);
  hide(Document.prototype, finder);
  accessors(Document.prototype, [...NAMES, "visibilitychange", "selectionchange", "readystatechange"]);
  class HTMLDocument extends Document {}

  const NodeFilter = { FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3, SHOW_ALL: 0xffffffff, SHOW_ELEMENT: 1, SHOW_TEXT: 4, SHOW_COMMENT: 128, SHOW_DOCUMENT: 256, SHOW_DOCUMENT_FRAGMENT: 1024 };
  class TreeWalker {
    constructor(root, show = NodeFilter.SHOW_ALL, filter = null) { assign(this, { root, currentNode: root, whatToShow: show >>> 0, filter }); }
    #judge(node) {
      if (!((this.whatToShow >>> (d.kind(node) - 1)) & 1)) return 3;
      return this.filter ? Number(typeof this.filter === "function" ? this.filter(node) : this.filter.acceptNode(node)) : 1;
    }
    accepts(node) { return this.#judge(node) === 1; }
    nextNode() {
      let at = this.currentNode;
      let isClosed = false;
      for (;;) {
        // Quem não quer um nó (2) também não quer o que está lá dentro.
        let next = isClosed ? null : d.first(at);
        while (!next) {
          if (!at || at === this.root) return null;
          next = d.next(at);
          at = d.parent(at);
        }
        at = next;
        const answer = this.#judge(at);
        if (answer === 1) return (this.currentNode = at);
        isClosed = answer === 2;
      }
    }
    previousNode() {
      let at = this.currentNode;
      while (at && at !== this.root) {
        const before = d.previous(at);
        at = before ?? d.parent(at);
        while (before && d.last(at)) at = d.last(at);
        if (at && this.accepts(at)) return (this.currentNode = at);
      }
      return null;
    }
    #move(from, way) {
      for (let at = from; at; at = d[way](at)) if (this.accepts(at)) return (this.currentNode = at);
      return null;
    }
    firstChild() { return this.#move(d.first(this.currentNode), "next"); }
    lastChild() { return this.#move(d.last(this.currentNode), "previous"); }
    nextSibling() { return this.currentNode === this.root ? null : this.#move(d.next(this.currentNode), "next"); }
    previousSibling() { return this.currentNode === this.root ? null : this.#move(d.previous(this.currentNode), "previous"); }
    parentNode() { return this.currentNode === this.root ? null : this.#move(d.parent(this.currentNode), "parent"); }
  }
  // Só os bocados que apanham nós inteiros.
  const placeOf = (node) => d.children(d.parent(node), false).indexOf(node);
  class Range {
    startContainer = document;
    startOffset = 0;
    endContainer = document;
    endOffset = 0;
    get collapsed() { return this.startContainer === this.endContainer && this.startOffset === this.endOffset; }
    get commonAncestorContainer() {
      let at = this.startContainer;
      while (!d.inside(this.endContainer, at)) at = d.parent(at);
      return at;
    }
    setStart(node, at) { [this.startContainer, this.startOffset] = [node, at]; }
    setEnd(node, at) { [this.endContainer, this.endOffset] = [node, at]; }
    setStartBefore(node) { this.setStart(d.parent(node), placeOf(node)); }
    setStartAfter(node) { this.setStart(d.parent(node), placeOf(node) + 1); }
    setEndBefore(node) { this.setEnd(d.parent(node), placeOf(node)); }
    setEndAfter(node) { this.setEnd(d.parent(node), placeOf(node) + 1); }
    selectNode(node) {
      this.setStartBefore(node);
      this.setEndAfter(node);
    }
    selectNodeContents(node) {
      this.setStart(node, 0);
      this.setEnd(node, d.children(node, false).length);
    }
    collapse(isAtStart) {
      if (isAtStart) this.setEnd(this.startContainer, this.startOffset);
      else this.setStart(this.endContainer, this.endOffset);
    }
    #inside() { return this.startContainer === this.endContainer ? d.children(this.startContainer, false).slice(this.startOffset, this.endOffset) : []; }
    createContextualFragment(source) { return parse(source); }
    deleteContents() {
      this.#inside().forEach(remove);
      this.collapse(true);
    }
    extractContents() {
      const all = d.create("#fragment", "");
      for (const node of this.#inside()) insert(all, node, null);
      this.collapse(true);
      return all;
    }
    cloneContents() {
      const all = d.create("#fragment", "");
      for (const node of this.#inside()) insert(all, node.cloneNode(true), null);
      return all;
    }
    insertNode(node) { insert(this.startContainer, node, d.children(this.startContainer, false)[this.startOffset] ?? null); }
    cloneRange() { return assign(new Range(), this); }
    getBoundingClientRect() { return new DOMRect(...(d.box(this.startContainer) ?? [])); }
    getClientRects() { return [this.getBoundingClientRect()]; }
    toString() { return this.#inside().map((node) => d.inner(node)).join(""); }
    detach() {}
  }
  class DOMParser {
    parseFromString(source) {
      const made = d.create("#document", "");
      d.read(made, String(source));
      d.complete(made);
      return quiet(made);
    }
  }
  // Só a pergunta que se costuma fazer assim: que etiquetas lá dentro têm atributos que
  // começam por certas letras?
  class XPathEvaluator {
    createExpression(text) {
      const starts = [...String(text).matchAll(/starts-with\(name\(\), ?["']([^"']+)["']\)/g)].map(([, start]) => start);
      const evaluate = (node) => {
        const found = starts.length ? d.select(node, "*", false).filter((one) => d.names(one).some((name) => starts.some((start) => name.startsWith(start)))) : [];
        return { iterateNext: () => found.shift() ?? null };
      };
      return { evaluate };
    }
  }
  class XMLSerializer {
    serializeToString(node) { return d.html(node, true); }
  }
  class Selection {
    getRangeAt() { throw failure("IndexSizeError", "0 is not a valid index."); }
    containsNode() { return false; }
    toString() { return ""; }
  }
  hide(Selection.prototype, { anchorNode: null, focusNode: null, anchorOffset: 0, focusOffset: 0, rangeCount: 0, isCollapsed: true, type: "None" });
  for (const name of ["removeAllRanges", "addRange", "empty", "collapse", "collapseToEnd", "collapseToStart", "extend", "selectAllChildren", "setBaseAndExtent", "modify"]) hide(Selection.prototype, { [name]() {} });
  const selection = new Selection();

  // ---- O que acontece por si.

  const canFocus = (node) => d.is(node, "a[href], button, input, select, textarea, summary, [tabindex], [contenteditable]") && !isOff(node);
  const moveFocus = (node) => {
    const old = d.focused();
    if (node === old || (node && !canFocus(node))) return;
    d.focus(node);
    if (old && isConnected(old)) {
      settle(old);
      send(old, trusted(FocusEvent, "blur", { cancelable: false, bubbles: false, relatedTarget: node }));
      send(old, trusted(FocusEvent, "focusout", { cancelable: false, relatedTarget: node }));
    }
    // Quem ouviu isto pode já ter mudado de ideias.
    if (!node || d.focused() !== node) return;
    own(node).before = isTyped(node) ? d.value(node) : undefined;
    send(node, trusted(FocusEvent, "focus", { cancelable: false, bubbles: false, relatedTarget: old }));
    send(node, trusted(FocusEvent, "focusin", { cancelable: false, relatedTarget: old }));
  };
  // O `change` de um campo onde se escreve só vem quando se acaba de escrever.
  const settle = (node) => {
    const { before } = own(node);
    if (before === undefined || before === d.value(node)) return;
    own(node).before = d.value(node);
    send(node, trusted(Event, "change", { cancelable: false }));
  };
  // As janelas da página que estão por cima do resto, pela ordem em que se abriram.
  const tops = [];
  let turn = 0;
  const raise = (node, mark, close) => {
    d.put(node, mark, String(++turn));
    own(node).back = d.focused();
    tops.push({ node, mark, close });
    const all = d.select(node, "[autofocus]", false).concat(d.select(node, "a[href], button, input, select, textarea, [tabindex]", false));
    const first = all.find((one) => canFocus(one) && d.box(one));
    if (first && (mark === MODAL || d.get(first, "autofocus") !== null)) moveFocus(first);
    else if (mark === MODAL) moveFocus(null);
  };
  const lower_ = (node) => {
    const at = tops.findIndex((top) => top.node === node);
    if (at < 0) return;
    const [{ mark }] = tops.splice(at, 1);
    d.drop(node, mark);
    const { back } = own(node);
    if (back && isConnected(back) && (!d.focused() || d.inside(d.focused(), node))) moveFocus(back);
  };
  const isTop = (node, mark) => tops.some((top) => top.node === node && top.mark === mark);
  const switched = (node, kind, isOpen, isBefore, was = !isOpen) => {
    const event = trusted(Event, kind, { bubbles: false, cancelable: isBefore && isOpen });
    assign(event, { oldState: was ? "open" : "closed", newState: isOpen ? "open" : "closed" });
    return send(node, event);
  };
  // Se abrir e fechar logo a seguir, a página só ouve uma vez.
  const toggled = (node, isOpen) => {
    const known = own(node);
    if (!known.toggle) {
      const change = (known.toggle = { was: !isOpen });
      later(() => {
        known.toggle = null;
        switched(node, "toggle", change.isOpen, false, change.was);
      });
    }
    known.toggle.isOpen = isOpen;
  };
  hide(HTMLDialogElement.prototype, {
    show() {
      if (this.open || !switched(this, "beforetoggle", true, true)) return;
      this.open = true;
      toggled(this, true);
    },
    showModal() {
      if (isTop(this, MODAL)) return;
      if (this.open) throw failure("InvalidStateError", "The dialog is already open as non-modal.");
      if (!isConnected(this)) throw failure("InvalidStateError", "The element is not in a Document.");
      if (!switched(this, "beforetoggle", true, true)) return;
      this.open = true;
      raise(this, MODAL, () => {
        if (send(this, trusted(Event, "cancel", { bubbles: false }))) this.close();
      });
      toggled(this, true);
    },
    close(value) {
      if (value !== undefined) this.returnValue = value;
      if (!this.open) return;
      switched(this, "beforetoggle", false, true);
      this.open = false;
      lower_(this);
      toggled(this, false);
      later(() => send(this, trusted(Event, "close", { bubbles: false, cancelable: false })));
    },
    requestClose(value) {
      if (this.open && send(this, trusted(Event, "cancel", { bubbles: false }))) this.close(value);
    },
  });
  const popoverOf = (node) => {
    const kind = d.get(node, "popover");
    return kind === null ? null : lower(kind) === "manual" ? "manual" : "auto";
  };
  hide(HTMLElement.prototype, {
    showPopover() {
      const kind = popoverOf(this);
      if (kind === null) throw failure("NotSupportedError", "Not supported on elements that do not have a valid value for the 'popover' attribute.");
      if (isTop(this, POPPED) || !isConnected(this) || !switched(this, "beforetoggle", true, true)) return;
      // Um balão fecha os outros, menos aquele onde está.
      if (kind === "auto") closePopovers(this);
      raise(this, POPPED, () => this.hidePopover());
      toggled(this, true);
    },
    hidePopover() {
      if (popoverOf(this) === null && !isTop(this, POPPED)) throw failure("NotSupportedError", "Not supported on elements that do not have a valid value for the 'popover' attribute.");
      if (!isTop(this, POPPED)) return;
      switched(this, "beforetoggle", false, true);
      lower_(this);
      toggled(this, false);
    },
    togglePopover(force) {
      const wanted = typeof force === "object" ? force?.force : force;
      if (isTop(this, POPPED) ? wanted !== true : wanted !== false) isTop(this, POPPED) ? this.hidePopover() : this.showPopover();
      return isTop(this, POPPED);
    },
  });
  // Os balões que se fecham sozinhos quando se carrega noutro sítio. Fica o que tem isto lá dentro.
  const closePopovers = (inner) => {
    for (const { node, mark } of [...tops].reverse()) {
      if (mark !== POPPED || popoverOf(node) !== "auto") continue;
      if (inner && d.inside(inner, node)) return;
      node.hidePopover();
    }
  };
  const targetOf = (button, name) => {
    const id = d.get(button, name);
    return id === null ? null : byId(document, id);
  };
  // Os botões que abrem e fecham coisas sem programa nenhum.
  const command = (button) => {
    const popover = targetOf(button, "popovertarget");
    if (popover && popoverOf(popover) !== null) {
      const wanted = lower(d.get(button, "popovertargetaction") ?? "toggle");
      popover.togglePopover(wanted === "show" ? true : wanted === "hide" ? false : undefined);
      return true;
    }
    const target = targetOf(button, "commandfor");
    const wanted = lower(d.get(button, "command") ?? "");
    if (!target || !wanted) return false;
    const event = trusted(Event, "command", { bubbles: false });
    assign(event, { command: wanted, source: button });
    if (!send(target, event)) return true;
    const does = { "show-modal": () => target.open || target.showModal?.(), close: () => target.close?.(d.get(button, "value") ?? undefined), "request-close": () => target.requestClose?.(d.get(button, "value") ?? undefined), "toggle-popover": () => target.togglePopover(), "show-popover": () => target.togglePopover(true), "hide-popover": () => target.togglePopover(false) };
    does[wanted]?.();
    return true;
  };
  // Escape fecha o que está por cima de tudo. Diz se havia alguma coisa.
  d.escape = () => {
    for (let at = tops.length - 1; at >= 0; at--) if (!isConnected(tops[at].node)) tops.splice(at, 1);
    const top = tops.filter(({ node, mark }) => mark === MODAL || popoverOf(node) === "auto").pop();
    top?.close();
    return !!top;
  };
  const submitForm = (form, button) => {
    const isFree = d.get(form, "novalidate") !== null || (button && d.get(button, "formnovalidate") !== null);
    if (!isFree && !form.reportValidity()) return;
    if (!send(form, trusted(SubmitEvent, "submit", { submitter: button }))) return;
    const method = lower((button && d.get(button, "formmethod")) ?? d.get(form, "method") ?? "");
    const window_ = method === "dialog" ? d.closest(form, "dialog") : null;
    if (window_) window_.close(button ? d.get(button, "value") ?? undefined : undefined);
    else if (method !== "dialog") d.submit(form, button);
  };
  // O que um clique faz, se ninguém disse que não.
  const act = (target) => {
    const node = d.closest(target, "a[href], button, input, select, textarea, summary, label");
    if (!node || isOff(node)) return;
    switch (d.name(node)) {
      case "a": return go(d.get(node, "href"), true);
      case "select": case "textarea": return;
      case "label": {
        const field = node.control;
        if (!field || isOff(field)) return;
        moveFocus(field);
        return field.click();
      }
      case "summary": {
        const details = d.parent(node);
        if (d.name(details) !== "details") return;
        details.open = !details.open;
        return void later(() => send(details, new Event("toggle")));
      }
    }
    const { type } = node;
    const form = d.form(node);
    if (d.name(node) === "button" && command(node)) return;
    if (type === "submit" || type === "image") { if (form) submitForm(form, node); }
    else if (type === "reset") form?.reset();
    else if (BOXES.has(type)) {
      send(node, trusted(InputEvent, "input", { cancelable: false }));
      send(node, trusted(Event, "change", { cancelable: false }));
    }
  };
  // Uma caixa muda antes de se ouvir o clique, e volta atrás se alguém disser que não.
  const click = (target, event) => {
    const type = d.name(target) === "input" ? typeOf(target) : "";
    if (!BOXES.has(type) || isOff(target)) {
      const isAllowed = send(target, event);
      if (isAllowed) act(target);
      return isAllowed;
    }
    const wasOn = d.on(target);
    const old = type === "radio" ? d.select(document, "input[type=radio]", false).find((one) => d.on(one) && one.name === target.name && d.form(one) === d.form(target)) : null;
    d.setOn(target, type === "radio" || !wasOn);
    const isAllowed = send(target, event);
    if (!isAllowed) {
      d.setOn(target, wasOn);
      if (old) d.setOn(old, true);
    } else if (d.on(target) !== wasOn) act(target);
    return isAllowed;
  };

  // ---- O que a pessoa faz. É o navegador que chama.

  const trusted = (Kind, type, options) => {
    const event = new Kind(type, { bubbles: true, cancelable: true, composed: true, view: global, ...options });
    event.isTrusted = true;
    return event;
  };
  let last = [0, 0];
  const elementOf = (node) => (d.kind(node) === 1 ? node : d.parent(node) && elementOf(d.parent(node)));
  let [over, buttons] = [null, 0];
  const hover = (node, clientX, clientY) => {
    // Com o botão em baixo, a página continua a saber do rato mesmo que ele saia dela.
    const target = node ? elementOf(node) : buttons ? document.documentElement : null;
    const at = { clientX, clientY, screenX: clientX, screenY: clientY, buttons, movementX: clientX - last[0], movementY: clientY - last[1] };
    last = [clientX, clientY];
    const both = (on, type, more) => {
      send(on, trusted(PointerEvent, "pointer" + type, { ...at, ...more }));
      send(on, trusted(MouseEvent, "mouse" + type, { ...at, ...more }));
    };
    if (target !== over) {
      const old = over && isConnected(over) ? over : null;
      over = target;
      if (old) both(old, "out", { relatedTarget: target });
      for (let one = old; one && d.kind(one) === 1 && !d.inside(target, one); one = d.parent(one)) both(one, "leave", { bubbles: false, relatedTarget: target });
      if (target) both(target, "over", { relatedTarget: old });
      for (let one = target; one && d.kind(one) === 1 && !d.inside(old, one); one = d.parent(one)) both(one, "enter", { bubbles: false, relatedTarget: old });
    }
    if (target && isConnected(target)) both(target, "move", {});
  };
  // Algo que se mexia acabou, ou começou.
  d.moved = (node, type, name, elapsedTime, pseudoElement) => {
    if (!isConnected(node)) return;
    const [Kind, key] = type.startsWith("animation") ? [AnimationEvent, "animationName"] : [TransitionEvent, "propertyName"];
    send(node, trusted(Kind, type, { [key]: name, elapsedTime, pseudoElement, cancelable: false }));
  };
  d.point = (node, clientX, clientY) => hover(node, clientX, clientY);
  // O botão do rato desce. Diz se o navegador pode fazer o que costuma, como escolher texto.
  let pressed = null;
  d.down = (node, clientX, clientY) => {
    const target = elementOf(node);
    pressed = null;
    if (!target || isOff(target)) return false;
    pressed = target;
    // O botão que abre um balão também o fecha: não se fecha antes por ele.
    const opener = d.closest(target, "[popovertarget], [commandfor]");
    closePopovers((opener && (targetOf(opener, "popovertarget") ?? targetOf(opener, "commandfor"))) ?? target);
    const at = { clientX, clientY, screenX: clientX, screenY: clientY, detail: 1 };
    hover(target, clientX, clientY);
    buttons = 1;
    send(target, trusted(PointerEvent, "pointerdown", { ...at, buttons }));
    const isAllowed = send(target, trusted(MouseEvent, "mousedown", { ...at, buttons }));
    if (isAllowed && isConnected(target)) {
      let field = target;
      while (field && d.kind(field) === 1 && !canFocus(field)) field = d.parent(field);
      moveFocus(field && d.kind(field) === 1 ? field : null);
    }
    return isAllowed;
  };
  // E sobe: se foi no mesmo sítio, é um clique. Diz se o campo ficou pronto para se escrever nele.
  let lastClick = [null, 0];
  d.up = (node, clientX, clientY) => {
    const target = (node && elementOf(node)) ?? document.documentElement;
    const at = { clientX, clientY, screenX: clientX, screenY: clientY, detail: 1 };
    if (last[0] !== clientX || last[1] !== clientY) hover(node, clientX, clientY);
    buttons = 0;
    send(target, trusted(PointerEvent, "pointerup", at));
    send(target, trusted(MouseEvent, "mouseup", at));
    // De uma ponta à outra de uma caixa, o clique é da caixa.
    let clicked = pressed;
    pressed = null;
    while (clicked && !d.inside(target, clicked)) clicked = d.parent(clicked);
    if (!clicked || d.kind(clicked) !== 1 || !isConnected(clicked) || isOff(clicked)) return false;
    const isAgain = lastClick[0] === clicked && now() - lastClick[1] < 400;
    lastClick = isAgain ? [null, 0] : [clicked, now()];
    const isAllowed = click(clicked, trusted(PointerEvent, "click", { ...at, detail: isAgain ? 2 : 1 }));
    if (isAgain && isConnected(clicked)) send(clicked, trusted(MouseEvent, "dblclick", { ...at, detail: 2 }));
    return isAllowed;
  };
  const CODES = { Enter: 13, Tab: 9, Backspace: 8, Delete: 46, Escape: 27, ArrowUp: 38, ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35, PageUp: 33, PageDown: 34, " ": 32 };
  const codeOf = (key) => (key === " " ? "Space" : /^[a-z]$/i.test(key) ? "Key" + key.toUpperCase() : /^\d$/.test(key) ? "Digit" + key : key);
  const here = () => d.focused() ?? document.body ?? document.documentElement;
  // As teclas que estão em baixo, e o que se disse de cada uma.
  const down = new Map();
  // Uma tecla desce, ou continua em baixo. Diz se o navegador pode fazer com ela o que costuma.
  d.key = (key, ctrlKey, shiftKey) => {
    const target = here();
    const isLetter = key.length === 1;
    const keyCode = CODES[key] ?? key.toUpperCase().charCodeAt(0);
    const options = { key, code: codeOf(key), keyCode, which: keyCode, ctrlKey, shiftKey, repeat: down.has(key) };
    down.set(key, { ...options, repeat: false });
    let isAllowed = send(target, trusted(KeyboardEvent, "keydown", options));
    if (isAllowed && !ctrlKey && (isLetter || key === "Enter")) {
      const charCode = isLetter ? key.charCodeAt(0) : 13;
      isAllowed = send(here(), trusted(KeyboardEvent, "keypress", { ...options, charCode, keyCode: charCode, which: charCode }));
    }
    // Com o cursor num botão, estas teclas carregam nele.
    if (isAllowed && target === d.focused() && !isTyped(target) && (key === "Enter" || (key === " " && d.name(target) !== "a")) && d.name(target) !== "select") {
      click(target, trusted(PointerEvent, "click"));
      isAllowed = false;
    }
    return isAllowed;
  };
  d.lift = (key) => {
    const options = down.get(key);
    if (down.delete(key)) send(here(), trusted(KeyboardEvent, "keyup", options));
  };
  // A pessoa escreveu num campo ou escolheu uma opção: `data` é a letra, se foi uma.
  // `at` é quantas letras ficam antes do cursor.
  d.caret = (node, at) => { own(node).cursor = { text: d.value(node), from: at, to: at }; };
  d.typed = (node, text, data, at) => {
    const isWriting = WRITTEN.has(node.type);
    const more = { data, inputType: !isWriting ? "" : data === null ? "deleteContentBackward" : "insertText" };
    if (isWriting && !send(node, trusted(InputEvent, "beforeinput", more))) return;
    d.setValue(node, text);
    own(node).isEmpty = false;
    if (at !== null) d.caret(node, at);
    send(node, trusted(InputEvent, "input", { ...more, cancelable: false }));
    if (d.name(node) === "select") send(node, trusted(Event, "change", { cancelable: false }));
  };
  // Acabou de se mexer num campo sem sair dele, como numa barra que se largou.
  d.concluded = settle;
  // Numa lista onde se podem escolher várias, uma delas mudou.
  d.marked = (list, option, isOn) => {
    d.setOn(option, isOn);
    send(list, trusted(Event, "input", { cancelable: false }));
    send(list, trusted(Event, "change", { cancelable: false }));
  };
  // Enter num campo: conta como carregar no primeiro botão do formulário.
  d.confirm = (node) => {
    settle(node);
    const form = d.form(node);
    if (!form) return;
    const button = [...form.elements].find((field) => field.type === "submit");
    if (!button) submitForm(form, null);
    else if (!isOff(button)) button.click();
  };
  d.enter = (node) => moveFocus(node);
  d.scrolled = () => void send(document, trusted(Event, "scroll", { cancelable: false }));
  // Deslizou uma caixa: ao contrário do da página, este aviso não sobe.
  d.scrolledBox = (node) => {
    send(node, trusted(Event, "scroll", { bubbles: false, cancelable: false }));
    send(node, trusted(Event, "scrollend", { bubbles: false, cancelable: false }));
  };
  d.resized = () => void send(global, trusted(UIEvent, "resize", { bubbles: false, cancelable: false }));

  // ---- A vida da página.

  // Os programas que ela traz, pela ordem em que correm: os normais, um `null`, e os que
  // esperam que ela esteja toda lida.
  d.scripts = () => {
    const all = d.select(document, "script", false).filter((script) => isReady(script) && d.get(script, "nomodule") === null);
    const waits = (script) => kindOfScript(script) === "module" || (d.get(script, "src") !== null && (d.get(script, "defer") !== null || d.get(script, "async") !== null));
    for (const script of all) ran.add(script);
    return [...all.filter((script) => !waits(script)), null, ...all.filter(waits)];
  };
  // Qual está a correr agora, ou `null` quando acaba.
  d.running = (script) => { running = spot = script; };
  d.ended = (script, isGood) => void send(script, trusted(Event, isGood ? "load" : "error", { bubbles: false, cancelable: false }));
  d.pictured = (node, isGood) => {
    own(node).isBroken = !isGood;
    d.ended(node, isGood);
  };
  d.stage = (next) => {
    if (next === "ready") return void send(document, trusted(Event, "DOMContentLoaded"));
    stage = next;
    send(document, trusted(Event, "readystatechange", { bubbles: false }));
    if (next !== "complete") return;
    send(global, trusted(Event, "load", { bubbles: false }), document);
    send(global, trusted(Event, "pageshow", { bubbles: false }), document);
  };
  d.broken = say;
  // Uma promessa que falhou sem ninguém à espera.
  d.refused = (promise, reason) => {
    if (send(global, new PromiseRejectionEvent("unhandledrejection", { cancelable: true, promise, reason }))) d.log("Uncaught (in promise) " + (reason instanceof Error ? reason.stack || String(reason) : show(reason)));
  };
