
  // ---- Quem vê a página mudar.

  // Quem segue a escolha, para a emendar (`editing.js`).
  let shifting = null;

  const observers = new Set();
  let isTelling = false;
  class MutationRecord {}
  const deliver = () => {
    isTelling = false;
    for (const observer of [...observers]) {
      const records = observer.records.splice(0);
      if (!records.length) continue;
      try { observer.work.call(observer.shown, records, observer.shown); } catch (thrown) { say(thrown); }
    }
  };
  const tell = (type, target, details) => {
    for (const observer of observers) {
      for (const [node, options] of observer.watching) {
        if (node !== target && !(options.subtree && d.inside(target, node))) continue;
        if (!options[type]) continue;
        if (type === "attributes" && options.attributeFilter && ![...options.attributeFilter].includes(details.attributeName)) continue;
        const usual = { type, target, addedNodes: listed([]), removedNodes: listed([]), previousSibling: null, nextSibling: null, attributeName: null, attributeNamespace: null };
        const record = assign(create(MutationRecord.prototype), usual, details);
        record.oldValue = options[type === "attributes" ? "attributeOldValue" : "characterDataOldValue"] ? details.oldValue ?? null : null;
        observer.records.push(record);
        break;
      }
    }
    if (isTelling) return;
    isTelling = true;
    queueMicrotask(deliver);
  };
  class MutationObserver {
    #inside;
    constructor(work) { this.#inside = { work, shown: this, watching: new Map(), records: [] }; }
    observe(node, options) {
      options = { ...options };
      options.attributes ??= !!(options.attributeFilter || options.attributeOldValue);
      options.characterData ??= !!options.characterDataOldValue;
      if (!options.childList && !options.attributes && !options.characterData) throw new TypeError("The options object must set at least one of 'attributes', 'characterData', or 'childList' to true.");
      this.#inside.watching.set(node, options);
      observers.add(this.#inside);
    }
    disconnect() {
      this.#inside.watching.clear();
      this.#inside.records.length = 0;
      observers.delete(this.#inside);
    }
    takeRecords() { return this.#inside.records.splice(0); }
  }

  // Estes dizem logo que tudo se vê: não há nada que só apareça quando se chega perto.
  const watcher = (name, describe) => ({
    [name]: class {
      #work;
      #seen = new Set();
      constructor(work, options) {
        this.#work = work;
        this.root = options?.root ?? null;
        this.rootMargin = options?.rootMargin ?? "0px";
        this.thresholds = [options?.threshold ?? 0].flat();
      }
      observe(target) {
        if (this.#seen.has(target)) return;
        this.#seen.add(target);
        later(() => { if (this.#seen.has(target)) this.#work.call(this, [describe(target)], this); });
      }
      unobserve(target) { this.#seen.delete(target); }
      disconnect() { this.#seen.clear(); }
      takeRecords() { return []; }
    },
  })[name];
  const IntersectionObserver = watcher("IntersectionObserver", (target) => {
    const place = target.getBoundingClientRect();
    return { target, isIntersecting: true, intersectionRatio: 1, boundingClientRect: place, intersectionRect: place, rootBounds: null, time: now() - started };
  });
  const ResizeObserver = watcher("ResizeObserver", (target) => {
    const contentRect = target.getBoundingClientRect();
    const size = [{ inlineSize: contentRect.width, blockSize: contentRect.height }];
    return { target, contentRect, borderBoxSize: size, contentBoxSize: size, devicePixelContentBoxSize: size };
  });

  // ---- Listas.

  class NodeList {
    item(at) { return this[at] ?? null; }
  }
  class HTMLCollection {
    item(at) { return this[at] ?? null; }
    namedItem(name) { return Array.prototype.find.call(this, (node) => d.get(node, "id") === name || d.get(node, "name") === name) ?? null; }
  }
  const { values, keys, entries, forEach } = Array.prototype;
  hide(NodeList.prototype, { [Symbol.iterator]: values, forEach, keys, values, entries });
  hide(HTMLCollection.prototype, { [Symbol.iterator]: values });
  const listed = (nodes, List = NodeList) => {
    const list = create(List.prototype);
    for (let at = 0; at < nodes.length; at++) list[at] = nodes[at];
    defineProperty(list, "length", { value: nodes.length, configurable: true });
    return list;
  };
  const isPlace = (name) => typeof name === "string" && name !== "" && String(name >>> 0) === name;
  // As que mudam com a página: se ela mudou desde a última vez, vão ver outra vez.
  const living = (look, List = HTMLCollection) => {
    let nodes, turn;
    const all = () => {
      const latest = d.turn();
      if (turn !== latest) [nodes, turn] = [look(), latest];
      return nodes;
    };
    return new Proxy(create(List.prototype), {
      get(target, name, list) {
        if (name === "length") return all().length;
        if (isPlace(name)) return all()[name];
        if (name in target || typeof name !== "string" || List === NodeList) return target[name];
        return list.namedItem(name) ?? undefined;
      },
      has: (target, name) => (isPlace(name) ? name < all().length : name === "length" || name in target),
      ownKeys: () => [...all().keys()].map(String),
      getOwnPropertyDescriptor: (_, name) => (isPlace(name) && name < all().length ? { value: all()[name], enumerable: true, configurable: true } : undefined),
    });
  };

  // ---- Mexer nos nós.

  const HTML = "http://www.w3.org/1999/xhtml";
  const SVG = "http://www.w3.org/2000/svg";
  const isElement = (node) => d.isNode(node) && d.kind(node) === 1;
  const isConnected = (node) => d.inside(node, document);
  const gather = (values) => {
    const nodes = values.map((value) => (d.isNode(value) ? value : d.create("", String(value))));
    if (nodes.length === 1) return nodes[0];
    const all = d.create("#fragment", "");
    for (const node of nodes) d.insert(all, node, null);
    return all;
  };
  const insert = (parent, node, before) => {
    if (!d.isNode(node)) throw new TypeError("Failed to execute 'insertBefore' on 'Node': parameter 1 is not of type 'Node'.");
    if (before && d.parent(before) !== parent) throw failure("NotFoundError", "The node before which the new node is to be inserted is not a child of this node.");
    const isGroup = d.kind(node) === 11;
    const added = isGroup ? d.children(node, false) : [node];
    const old = isGroup ? null : d.parent(node);
    if (old && observers.size) tell("childList", old, { removedNodes: listed(added), previousSibling: d.previous(node), nextSibling: d.next(node) });
    if (old) shifting.removed(node, old);
    const wasConnected = old !== null && registry.size > 0 && isConnected(node);
    if (!d.insert(parent, node, before ?? null)) throw failure("HierarchyRequestError", "The new child element contains the parent.");
    if (!added.length) return node;
    shifting.added(parent, added[0], added.length);
    if (observers.size) tell("childList", parent, { addedNodes: listed(added), previousSibling: d.previous(added[0]), nextSibling: d.next(added.at(-1)) });
    if (wasConnected) leaving(node);
    // Uma opção nova que já vem escolhida passa a ser a escolhida.
    if (d.name(parent) === "select") added.filter((one) => d.name(one) === "option" && d.on(one)).forEach((option) => { option.selected = true; });
    if (isConnected(parent)) added.forEach(arriving);
    return node;
  };
  // Quem está a escrever num campo que desaparece deixa de lá estar.
  const unfocus = (node, isWhole) => {
    const active = d.focused();
    if (active && (isWhole || active !== node) && d.inside(active, node)) d.focus(null);
  };
  const remove = (node) => {
    const parent = d.parent(node);
    if (!parent) return;
    if (observers.size) tell("childList", parent, { removedNodes: listed([node]), previousSibling: d.previous(node), nextSibling: d.next(node) });
    const wasConnected = registry.size > 0 && isConnected(node);
    unfocus(node, true);
    shifting.removed(node, parent);
    d.remove(node);
    if (wasConnected) leaving(node);
  };
  const empty = (node) => {
    const gone = observers.size || registry.size ? d.children(node, false) : [];
    if (gone.length && observers.size) tell("childList", node, { removedNodes: listed(gone) });
    const wasConnected = gone.length > 0 && registry.size > 0 && isConnected(node);
    unfocus(node, false);
    shifting.emptied(node);
    d.clear(node);
    if (wasConnected) gone.forEach(leaving);
  };
  const parse = (source) => {
    const all = d.create("#fragment", "");
    d.read(all, String(source));
    return all;
  };
  // Os programas que vêm num texto destes não correm.
  const quiet = (node) => {
    for (const script of d.select(node, "script", false)) ran.add(script);
    return node;
  };
  const fill = (node, source) => {
    empty(node);
    if (source !== "") insert(node, quiet(parse(source)), null);
  };
  const beside = (node, way) => {
    let at = d[way](node);
    while (at && d.kind(at) !== 1) at = d[way](at);
    return at;
  };
  const query = (work) => {
    try { return work(); } catch (thrown) { throw failure("SyntaxError", `${thrown.message}.`); }
  };

  // ---- O que chega e o que sai da página.

  const ran = new WeakSet();
  const every = (node, work) => {
    if (d.kind(node) !== 1) return;
    work(node);
    d.select(node, "*", false).forEach(work);
  };
  const arriving = (node) => {
    if (d.kind(node) !== 1) return;
    if (d.name(node) === "script") begin(node);
    else if (d.first(node)) d.select(node, "script", false).forEach(begin);
    if (registry.size) every(node, (one) => { upgrade(one); call(one, "connectedCallback"); });
  };
  const leaving = (node) => every(node, (one) => call(one, "disconnectedCallback"));

  const PROGRAMS = new Set(["", "module", "text/javascript", "application/javascript", "text/ecmascript", "application/ecmascript", "application/x-javascript"]);
  const kindOfScript = (script) => lower(d.get(script, "type") ?? "").split(";")[0].trim();
  const isReady = (script) => !ran.has(script) && PROGRAMS.has(kindOfScript(script)) && (d.get(script, "src") !== null || d.first(script) !== null);
  let running = null;
  // Onde entra o que se escreve com `document.write`: a seguir ao programa que corre.
  let spot = null;
  const begin = (script) => {
    if (!isReady(script) || !isConnected(script)) return;
    ran.add(script);
    if (d.get(script, "src") !== null || kindOfScript(script) === "module") return d.run(script);
    const before = [running, spot];
    running = spot = script;
    try { (0, eval)(d.inner(script)); } catch (thrown) { say(thrown); }
    [running, spot] = before;
  };

  // Etiquetas que as próprias páginas inventam.
  const registry = new Map();
  const custom = new WeakSet();
  const awaited = new Map();
  // O nó que está à espera de passar por um construtor.
  let birth = null;
  const call = (node, name, ...rest) => {
    if (!custom.has(node) || typeof node[name] !== "function") return;
    try { node[name](...rest); } catch (thrown) { say(thrown); }
  };
  const upgrade = (node) => {
    const made = registry.get(d.name(node));
    if (!made || custom.has(node)) return;
    custom.add(node);
    setPrototypeOf(node, made.Class.prototype);
    birth = node;
    try { new made.Class(); } catch (thrown) { say(thrown); }
    birth = null;
    for (const name of made.watched) {
      const value = d.get(node, name);
      if (value !== null) call(node, "attributeChangedCallback", name, null, value, null);
    }
  };
  class CustomElementRegistry {
    define(name, Class) {
      if (registry.has(name)) throw failure("NotSupportedError", `the name "${name}" has already been used with this registry`);
      if (!/^[a-z][^A-Z\s]*-/.test(name)) throw failure("SyntaxError", `"${name}" is not a valid custom element name`);
      registry.set(name, { Class, watched: [...(Class.observedAttributes ?? [])].map(lower) });
      for (const node of d.select(document, "*", false)) {
        if (d.name(node) !== name) continue;
        upgrade(node);
        call(node, "connectedCallback");
      }
      awaited.get(name)?.resolve(Class);
      awaited.delete(name);
    }
    get(name) { return registry.get(name)?.Class; }
    getName(Class) { return [...registry].find(([, made]) => made.Class === Class)?.[0] ?? null; }
    upgrade(node) { every(node, upgrade); }
    whenDefined(name) {
      if (registry.has(name)) return Promise.resolve(registry.get(name).Class);
      if (!awaited.has(name)) awaited.set(name, Promise.withResolvers());
      return awaited.get(name).promise;
    }
  }

  // ---- Os nós.

  class Node extends EventTarget {
    constructor() {
      super();
      if (birth) {
        const node = birth;
        birth = null;
        return node;
      }
      for (const [name, made] of registry) {
        if (made.Class !== new.target) continue;
        const node = d.create(name, "");
        custom.add(node);
        return setPrototypeOf(node, new.target.prototype);
      }
      throw new TypeError("Illegal constructor");
    }
    get nodeType() { return d.kind(this); }
    get nodeName() { return { 3: "#text", 8: "#comment", 9: "#document", 11: "#document-fragment" }[d.kind(this)] ?? this.tagName; }
    get nodeValue() { return null; }
    set nodeValue(_) {}
    get parentNode() {
      const parent = d.parent(this);
      // O que está num sítio guardado por uma sombra é filho de quem a tem.
      return (parent && d.name(parent) === "slot" && own(parent).host) || parent;
    }
    get parentElement() {
      const parent = this.parentNode;
      return parent && d.kind(parent) === 1 ? parent : null;
    }
    get childNodes() { return once(this, "nodes", () => living(() => d.children(this, false), NodeList)); }
    get firstChild() { return d.first(this); }
    get lastChild() { return d.last(this); }
    get nextSibling() { return d.next(this); }
    get previousSibling() { return d.previous(this); }
    get isConnected() { return isConnected(this); }
    get ownerDocument() {
      if (d.kind(this) === 9) return null;
      const root = this.getRootNode();
      return d.kind(root) === 9 ? root : document;
    }
    get baseURI() { return base(); }
    get textContent() { return d.kind(this) === 9 ? null : d.inner(this); }
    set textContent(text) {
      text = String(text ?? "");
      const first = d.first(this);
      // Mudar só as letras é muito mais barato do que trocar o nó.
      if (first && d.kind(first) === 3 && !d.next(first) && !observers.size && text !== "") return void d.setText(first, text);
      empty(this);
      if (text !== "") insert(this, d.create("", text), null);
    }
    hasChildNodes() { return d.first(this) !== null; }
    appendChild(node) { return insert(this, node, null); }
    insertBefore(node, before) { return insert(this, node, before); }
    removeChild(node) {
      if (!d.isNode(node) || d.parent(node) !== this) throw failure("NotFoundError", "The node to be removed is not a child of this node.");
      remove(node);
      return node;
    }
    replaceChild(node, old) {
      if (!d.isNode(old) || d.parent(old) !== this) throw failure("NotFoundError", "The node to be replaced is not a child of this node.");
      if (node === old) return old;
      const next = d.next(old);
      remove(old);
      insert(this, node, next === node ? d.next(node) : next);
      return old;
    }
    cloneNode(isDeep = false) {
      const copy = d.copy(this, !!isDeep);
      if (registry.size) every(copy, upgrade);
      // Um programa que já correu não volta a correr por ter sido copiado.
      if (ran.has(this)) ran.add(copy);
      if (isDeep && d.first(this)) {
        const copies = d.select(copy, "script", false);
        d.select(this, "script", false).forEach((script, at) => { if (ran.has(script)) ran.add(copies[at]); });
      }
      return copy;
    }
    contains(node) { return d.inside(node, this); }
    getRootNode() {
      let at = this;
      for (let parent; (parent = d.parent(at)); ) at = parent;
      return at;
    }
    compareDocumentPosition(node) {
      if (node === this) return 0;
      if (this.getRootNode() !== node.getRootNode()) return 35;
      if (d.inside(node, this)) return 20;
      if (d.inside(this, node)) return 10;
      return d.order(this, node) < 0 ? 4 : 2;
    }
    isSameNode(node) { return node === this; }
    isEqualNode(node) { return node === this || (d.isNode(node) && d.html(this, true) === d.html(node, true)); }
    normalize() {
      for (let child = d.first(this); child; ) {
        const next = d.next(child);
        if (d.kind(child) !== 3) child.normalize();
        else if (d.text(child) === "") remove(child);
        else if (next && d.kind(next) === 3) {
          child.data += d.text(next);
          remove(next);
          continue;
        }
        child = next;
      }
    }
    lookupNamespaceURI() { return HTML; }
  }
  const KINDS = {
    ELEMENT_NODE: 1, ATTRIBUTE_NODE: 2, TEXT_NODE: 3, CDATA_SECTION_NODE: 4, PROCESSING_INSTRUCTION_NODE: 7, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_TYPE_NODE: 10, DOCUMENT_FRAGMENT_NODE: 11,
    DOCUMENT_POSITION_DISCONNECTED: 1, DOCUMENT_POSITION_PRECEDING: 2, DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16,
  };
  hide(Node, KINDS);
  hide(Node.prototype, KINDS);

  // O que tem quem pode ser filho.
  const child = {
    get nextElementSibling() { return beside(this, "next"); },
    get previousElementSibling() { return beside(this, "previous"); },
    remove() { remove(this); },
    before(...nodes) {
      const parent = d.parent(this);
      if (parent) insert(parent, gather(nodes), this);
    },
    after(...nodes) {
      const parent = d.parent(this);
      if (!parent) return;
      const all = gather(nodes);
      insert(parent, all, d.next(this));
    },
    replaceWith(...nodes) {
      const parent = d.parent(this);
      if (!parent) return;
      const all = gather(nodes);
      if (d.parent(this) === parent) insert(parent, all, this);
      else insert(parent, all, null);
      if (all !== this && !nodes.includes(this)) remove(this);
    },
  };
  // O que tem quem pode ser pai.
  const holder = {
    get children() { return once(this, "elements", () => living(() => d.children(this, true))); },
    get firstElementChild() { return d.children(this, true)[0] ?? null; },
    get lastElementChild() { return d.children(this, true).at(-1) ?? null; },
    get childElementCount() { return d.children(this, true).length; },
    querySelector(selector) { return query(() => d.select(this, selector, true)); },
    querySelectorAll(selector) { return listed(query(() => d.select(this, selector, false))); },
    append(...nodes) { insert(this, gather(nodes), null); },
    prepend(...nodes) { insert(this, gather(nodes), d.first(this)); },
    replaceChildren(...nodes) {
      const all = gather(nodes);
      empty(this);
      insert(this, all, null);
    },
  };
  const finder = {
    getElementsByTagName(name) {
      const selector = name === "*" ? "*" : escape(lower(name));
      return living(() => d.select(this, selector, false));
    },
    getElementsByTagNameNS(_, name) { return this.getElementsByTagName(name); },
    getElementsByClassName(names) {
      const selector = String(names).split(/\s+/).filter(Boolean).map((name) => "." + escape(name)).join("");
      return living(() => (selector ? d.select(this, selector, false) : []));
    },
  };
  // Um nome qualquer, de maneira a poder ir num seletor.
  const escape = (text) => {
    let out = "";
    text = String(text);
    for (let at = 0; at < text.length; at++) {
      const letter = text[at];
      const isDigit = letter >= "0" && letter <= "9";
      if ((isDigit && (at === 0 || (at === 1 && text[0] === "-"))) || letter < " " || letter === "\x7f") out += `\\${letter.charCodeAt(0).toString(16)} `;
      else if (/[\w-]/.test(letter) || letter >= "\x80") out += letter === "-" && text.length === 1 ? "\\-" : letter;
      else out += "\\" + letter;
    }
    return out;
  };

  class CharacterData extends Node {
    get data() { return d.text(this); }
    set data(text) { this.replaceData(0, d.text(this).length, text ?? ""); }
    get nodeValue() { return d.text(this); }
    set nodeValue(text) { this.data = text; }
    get textContent() { return d.text(this); }
    set textContent(text) { this.data = text; }
    get length() { return d.text(this).length; }
    appendData(text) { this.data += text; }
    deleteData(at, count) { this.replaceData(at, count, ""); }
    insertData(at, text) { this.replaceData(at, 0, text); }
    replaceData(at, count, text) {
      const oldValue = d.text(this);
      if (at > oldValue.length) throw failure("IndexSizeError", "The offset is greater than the node's length.");
      count = Math.min(count, oldValue.length - at);
      text = String(text);
      d.setText(this, oldValue.slice(0, at) + text + oldValue.slice(at + count));
      shifting.text(this, at, count, text.length);
      if (observers.size) tell("characterData", this, { oldValue });
    }
    substringData(at, count) { return this.data.slice(at, at + count); }
  }
  hide(CharacterData.prototype, child);
  class Text extends CharacterData {
    constructor(text = "") {
      birth = d.create("", String(text));
      super();
    }
    get wholeText() { return this.data; }
    splitText(at) {
      const rest = d.create("", this.data.slice(at));
      this.data = this.data.slice(0, at);
      if (d.parent(this)) insert(d.parent(this), rest, d.next(this));
      return rest;
    }
  }
  class Comment extends CharacterData {
    constructor(text = "") {
      birth = d.create("#comment", String(text));
      super();
    }
  }
  class DocumentFragment extends Node {
    constructor() {
      birth = d.create("#fragment", "");
      super();
    }
    getElementById(id) { return byId(this, id); }
  }
  hide(DocumentFragment.prototype, holder);
  const byId = (node, id) => (String(id) === "" ? null : d.select(node, "#" + escape(id), true));
