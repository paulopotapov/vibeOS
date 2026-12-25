
  // ---- As etiquetas.

  const change = (node, name, value) => {
    const isWatched = custom.has(node) && registry.get(d.name(node))?.watched.includes(name);
    const oldValue = isWatched || observers.size ? d.get(node, name) : null;
    if (value === null) d.drop(node, name);
    else d.put(node, name, String(value));
    if (name.startsWith("on")) handlers.get(node)?.delete(name.slice(2));
    if (observers.size) tell("attributes", node, { attributeName: name, oldValue });
    if (isWatched) call(node, "attributeChangedCallback", name, oldValue, value === null ? null : String(value), null);
    if (name !== "src" || value === null) return;
    // Uma imagem que ainda não está na página também se vai buscar.
    if (d.name(node) === "img") { own(node).isBroken = false; if (!isConnected(node)) d.picture(node); }
    if (d.name(node) === "script") begin(node);
  };

  class DOMTokenList {
    #node;
    #name;
    constructor(node, name) { [this.#node, this.#name] = [node, name]; }
    #all() { return [...new Set(this.value.split(/\s+/).filter(Boolean))]; }
    #put(names) { change(this.#node, this.#name, [...new Set(names)].join(" ")); }
    #check(names) {
      return names.map((name) => {
        name = String(name);
        if (name === "") throw failure("SyntaxError", "The token provided must not be empty.");
        if (/\s/.test(name)) throw failure("InvalidCharacterError", `The token provided ('${name}') contains HTML space characters, which are not valid in tokens.`);
        return name;
      });
    }
    get length() { return this.#all().length; }
    get value() { return d.get(this.#node, this.#name) ?? ""; }
    set value(text) { change(this.#node, this.#name, text); }
    item(at) { return this.#all()[at] ?? null; }
    contains(name) { return this.#all().includes(String(name)); }
    add(...names) { this.#put([...this.#all(), ...this.#check(names)]); }
    remove(...names) {
      names = this.#check(names);
      if (d.get(this.#node, this.#name) !== null) this.#put(this.#all().filter((name) => !names.includes(name)));
    }
    toggle(name, force) {
      const has = this.contains(name);
      const shouldHave = force === undefined ? !has : !!force;
      if (shouldHave && !has) this.add(name);
      if (!shouldHave && has) this.remove(name);
      return shouldHave;
    }
    replace(old, name) {
      const all = this.#all();
      if (!all.includes(old)) return false;
      this.#put(all.map((one) => (one === old ? name : one)));
      return true;
    }
    supports() { return true; }
    forEach(work, self) { this.#all().forEach((name, at) => work.call(self, name, at, this)); }
    keys() { return this.#all().keys(); }
    values() { return this.#all().values(); }
    entries() { return this.#all().entries(); }
    toString() { return this.value; }
    [Symbol.iterator]() { return this.values(); }
  }

  // `style`: por trás está sempre o atributo.
  const dashed = (name) => {
    if (name === "cssFloat") return "float";
    return name.startsWith("--") ? name : name.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase()).replace(/^(webkit|moz|ms)-/, "-$1-");
  };
  const ruleName = (name) => (String(name).startsWith("--") ? String(name) : lower(name));
  const readStyle = (text) => {
    const rules = new Map();
    // Um `;` dentro de aspas ou de parênteses não acaba a regra.
    let start = 0, depth = 0, quote = "";
    const end = (at) => {
      const rule = text.slice(start, at);
      const colon = rule.indexOf(":");
      start = at + 1;
      if (colon < 0) return;
      const name = ruleName(rule.slice(0, colon).trim());
      const value = rule.slice(colon + 1).trim();
      const isImportant = /!\s*important$/i.test(value);
      if (name && value) rules.set(name, { value: isImportant ? value.replace(/\s*!\s*important$/i, "") : value, isImportant });
    };
    for (let at = 0; at < text.length; at++) {
      const letter = text[at];
      if (quote) { if (letter === quote) quote = ""; }
      else if (letter === '"' || letter === "'") quote = letter;
      else if (letter === "(") depth++;
      else if (letter === ")") depth--;
      else if (letter === ";" && depth <= 0) end(at);
    }
    end(text.length);
    return rules;
  };
  const SIDES = ["top", "right", "bottom", "left"];
  class CSSStyleDeclaration {
    #read;
    #write;
    constructor(read, write) { [this.#read, this.#write] = [read, write]; }
    #rules() { return readStyle(this.#read()); }
    #put(rules) { this.#write([...rules].map(([name, { value, isImportant }]) => `${name}: ${value}${isImportant ? " !important" : ""};`).join(" ")); }
    get cssText() { return this.#read(); }
    set cssText(text) { this.#put(readStyle(String(text ?? ""))); }
    get length() { return this.#rules().size; }
    get parentRule() { return null; }
    item(at) { return [...this.#rules().keys()][at] ?? ""; }
    getPropertyValue(name) {
      const rules = this.#rules();
      name = ruleName(name);
      if (rules.has(name)) return rules.get(name).value;
      // `margin: 1px 2px` também diz qual é o `margin-left`.
      const [, whole, side] = /^(margin|padding)-(top|right|bottom|left)$/.exec(name) ?? [];
      const all = whole && rules.get(whole)?.value.split(/\s+/);
      const at = SIDES.indexOf(side);
      return all ? all[at] ?? all[at % 2] ?? all[0] : "";
    }
    getPropertyPriority(name) { return this.#rules().get(ruleName(name))?.isImportant ? "important" : ""; }
    setProperty(name, value, priority = "") {
      const rules = this.#rules();
      name = ruleName(name);
      value = String(value ?? "").trim();
      if (value === "") {
        if (!rules.delete(name)) return;
      } else {
        // Uma regra mal escrita fica de fora, e não leva as outras atrás.
        if (!name || (value.includes(";") && !/["'(]/.test(value))) return;
        rules.set(name, { value, isImportant: lower(priority) === "important" });
      }
      this.#put(rules);
    }
    removeProperty(name) {
      const old = this.getPropertyValue(name);
      this.setProperty(name, "");
      return old;
    }
    [Symbol.iterator]() { return this.#rules().keys(); }
  }
  // Um objeto de verdade por dentro, e por fora um em que cada regra parece uma propriedade.
  const through = (Class, inside, name) => {
    const value = Reflect.get(Class.prototype, name, inside);
    return typeof value === "function" && name !== "constructor" ? value.bind(inside) : value;
  };
  const styled = (read, write) => {
    const inside = new CSSStyleDeclaration(read, write);
    return new Proxy(create(CSSStyleDeclaration.prototype), {
      get(_, name) {
        if (name in CSSStyleDeclaration.prototype) return through(CSSStyleDeclaration, inside, name);
        if (typeof name !== "string") return undefined;
        return isPlace(name) ? inside.item(name) || undefined : inside.getPropertyValue(dashed(name));
      },
      set(_, name, value) {
        if (name === "cssText") inside.cssText = value;
        else if (typeof name === "string") inside.setProperty(dashed(name), value);
        return true;
      },
      // Quem quer saber se uma regra existe pergunta assim.
      has: (_, name) => typeof name === "string" && !isPlace(name),
      ownKeys: () => [...Array(inside.length).keys()].map(String),
      getOwnPropertyDescriptor: (_, name) => (isPlace(name) && name < inside.length ? { value: inside.item(name), enumerable: true, configurable: true } : undefined),
    });
  };
  const styleOf = (node) => once(node, "style", () => styled(() => d.get(node, "style") ?? "", (text) => {
    if (text || d.get(node, "style") !== null) change(node, "style", text);
  }));
  const datasetOf = (node) => once(node, "data", () => {
    const toName = (key) => "data-" + key.replace(/[A-Z]/g, (letter) => "-" + letter.toLowerCase());
    const toKey = (name) => name.slice(5).replace(/-([a-z])/g, (_, letter) => letter.toUpperCase());
    const get = (key) => (typeof key === "string" ? d.get(node, toName(key)) : null);
    return new Proxy({}, {
      get: (target, key) => get(key) ?? target[key],
      set: (_, key, value) => (change(node, toName(String(key)), String(value)), true),
      has: (target, key) => get(key) !== null || key in target,
      deleteProperty: (_, key) => (get(key) !== null && change(node, toName(key), null), true),
      ownKeys: () => d.names(node).filter((name) => name.startsWith("data-")).map(toKey),
      getOwnPropertyDescriptor: (_, key) => (get(key) === null ? undefined : { value: get(key), writable: true, enumerable: true, configurable: true }),
    });
  });

  class DOMRectReadOnly {
    constructor(x = 0, y = 0, width = 0, height = 0) { assign(this, { x, y, width, height }); }
    get left() { return this.x; }
    get top() { return this.y; }
    get right() { return this.x + this.width; }
    get bottom() { return this.y + this.height; }
    toJSON() {
      const { x, y, width, height, left, top, right, bottom } = this;
      return { x, y, width, height, left, top, right, bottom };
    }
  }
  class DOMRect extends DOMRectReadOnly {}
  class Attr {
    constructor(node, name) { assign(this, { ownerElement: node, name, nodeName: name, localName: name, specified: true, namespaceURI: null, prefix: null, nodeType: 2 }); }
    get value() { return d.get(this.ownerElement, this.name) ?? ""; }
    set value(text) { change(this.ownerElement, this.name, text); }
    get nodeValue() { return this.value; }
    get textContent() { return this.value; }
  }

  // O que está na sombra de uma etiqueta vê-se dentro dela, e o que lá estava antes vai
  // para os sítios que a sombra lhe guardar.
  const shade = (host, mode) => {
    const light = d.children(host, false);
    const settle = () => {
      const slots = d.select(host, "slot", false);
      for (const node of light) {
        if (d.parent(node)) continue;
        const name = d.kind(node) === 1 ? d.get(node, "slot") ?? "" : "";
        const slot = slots.find((one) => (d.get(one, "name") ?? "") === name);
        if (!slot) continue;
        if (!own(slot).isFilled) empty(slot);
        own(slot).isFilled = true;
        insert(slot, node, null);
      }
    };
    light.forEach(remove);
    const extra = { host, mode, getRootNode: () => host.getRootNode(), adoptedStyleSheets: [], activeElement: null, nodeType: 11, nodeName: "#document-fragment" };
    return new Proxy(create(ShadowRoot.prototype), {
      get(_, name) {
        if (name in extra) return extra[name];
        const value = host[name];
        if (typeof value !== "function") return value;
        return (...rest) => {
          const answer = value.apply(host, rest);
          settle();
          return answer;
        };
      },
      set(_, name, value) {
        if (name in extra) extra[name] = value;
        else host[name] = value;
        settle();
        return true;
      },
      has: (_, name) => name in extra || name in host,
    });
  };
  class ShadowRoot extends DocumentFragment {}

  const spaces = new WeakMap();
  class Element extends Node {
    get tagName() { return this.namespaceURI === HTML ? d.name(this).toUpperCase() : d.name(this); }
    get localName() { return d.name(this); }
    get prefix() { return null; }
    get namespaceURI() { return spaces.get(this) ?? (d.closest(this, "svg") ? SVG : HTML); }
    get classList() { return once(this, "classes", () => new DOMTokenList(this, "class")); }
    set classList(text) { change(this, "class", text); }
    get attributes() {
      const all = d.names(this).map((name) => new Attr(this, name));
      hide(all, {
        item: (at) => all[at] ?? null,
        getNamedItem: (name) => all.find((one) => one.name === lower(name)) ?? null,
        setNamedItem: (one) => change(this, one.name, one.value),
        removeNamedItem: (name) => change(this, lower(name), null),
      });
      return all;
    }
    getAttribute(name) { return d.get(this, lower(name)); }
    getAttributeNS(_, name) { return this.getAttribute(name); }
    getAttributeNames() { return d.names(this); }
    getAttributeNode(name) { return this.hasAttribute(name) ? new Attr(this, lower(name)) : null; }
    hasAttribute(name) { return d.get(this, lower(name)) !== null; }
    hasAttributeNS(_, name) { return this.hasAttribute(name); }
    hasAttributes() { return d.names(this).length > 0; }
    setAttribute(name, value) {
      name = lower(name);
      if (!name || /[\s"'>/=]/.test(name)) throw failure("InvalidCharacterError", `'${name}' is not a valid attribute name.`);
      change(this, name, String(value));
    }
    setAttributeNS(_, name, value) { this.setAttribute(name, value); }
    setAttributeNode(one) { change(this, one.name, one.value); }
    removeAttribute(name) {
      name = lower(name);
      if (d.get(this, name) !== null) change(this, name, null);
    }
    removeAttributeNS(_, name) { this.removeAttribute(name); }
    toggleAttribute(name, force) {
      const has = this.hasAttribute(name);
      const shouldHave = force === undefined ? !has : !!force;
      if (shouldHave && !has) this.setAttribute(name, "");
      if (!shouldHave) this.removeAttribute(name);
      return shouldHave;
    }
    get innerHTML() { return d.html(d.content(this) ?? this, false); }
    set innerHTML(source) { fill(d.content(this) ?? this, String(source ?? "")); }
    getHTML() { return this.innerHTML; }
    setHTMLUnsafe(source) { this.innerHTML = source; }
    get outerHTML() { return d.html(this, true); }
    set outerHTML(source) { this.replaceWith(quiet(parse(source))); }
    insertAdjacentHTML(where, source) { this.#adjacent(where, quiet(parse(source))); }
    insertAdjacentText(where, text) { this.#adjacent(where, d.create("", String(text))); }
    insertAdjacentElement(where, node) {
      this.#adjacent(where, node);
      return node;
    }
    #adjacent(where, node) {
      const parent = d.parent(this);
      switch (lower(where)) {
        case "beforebegin": return parent && insert(parent, node, this);
        case "afterbegin": return insert(this, node, d.first(this));
        case "beforeend": return insert(this, node, null);
        case "afterend": return parent && insert(parent, node, d.next(this));
      }
      throw failure("SyntaxError", `The value provided ('${where}') is not one of 'beforebegin', 'afterbegin', 'beforeend', or 'afterend'.`);
    }
    matches(selector) { return query(() => d.is(this, selector)); }
    webkitMatchesSelector(selector) { return this.matches(selector); }
    closest(selector) { return query(() => d.closest(this, selector)); }
    getBoundingClientRect() { return new DOMRect(...(d.box(this) ?? [])); }
    getClientRects() { return d.box(this) ? [this.getBoundingClientRect()] : []; }
    get clientWidth() { return isSheet(this) ? d.view()[0] : this.getBoundingClientRect().width; }
    get clientHeight() { return isSheet(this) ? d.view()[1] : this.getBoundingClientRect().height; }
    get clientLeft() { return 0; }
    get clientTop() { return 0; }
    get scrollWidth() { return this.clientWidth; }
    get scrollHeight() { return isSheet(this) ? d.view()[3] : this.clientHeight; }
    get scrollTop() { return isSheet(this) ? d.view()[2] : 0; }
    set scrollTop(y) { if (isSheet(this)) d.scroll(y); }
    get scrollLeft() { return 0; }
    set scrollLeft(_) {}
    scrollIntoView() {
      const place = d.box(this);
      if (place) d.scroll(d.view()[2] + place[1] - 8);
    }
    scrollTo(x, y) { if (isSheet(this)) global.scrollTo(x, y); }
    scrollBy(x, y) { if (isSheet(this)) global.scrollBy(x, y); }
    scroll(x, y) { this.scrollTo(x, y); }
    checkVisibility() { return d.box(this) !== null; }
    attachShadow({ mode = "open" } = {}) {
      if (own(this).shadow) throw failure("NotSupportedError", "Shadow root cannot be created on a host which already hosts a shadow tree.");
      const shadow = shade(this, mode);
      own(this).shadow = shadow;
      return shadow;
    }
    get shadowRoot() {
      const { shadow } = own(this);
      return shadow?.mode === "open" ? shadow : null;
    }
    setPointerCapture() {}
    releasePointerCapture() {}
    hasPointerCapture() { return false; }
    requestFullscreen() { return Promise.reject(new TypeError("Fullscreen is not supported")); }
    // As coisas não se mexem: vão logo para onde iam.
    animate() {
      const animation = assign(new EventTarget(), { finished: Promise.resolve(), playState: "finished", currentTime: 0, cancel: nothing, play: nothing, pause: nothing, finish: nothing });
      later(() => { animation.onfinish?.(); send(animation, new Event("finish")); });
      return animation;
    }
    getAnimations() { return []; }
  }
  const isSheet = (node) => node === document.documentElement || node === document.body;
  for (const part of [child, holder, finder]) hide(Element.prototype, part);
  accessors(Element.prototype, NAMES);

  // Propriedades que só mostram um atributo: textos, sim ou não, números e endereços. Quando
  // os nomes não são iguais, vão os dois, `propriedade:atributo`.
  const reflect = (Class, { texts = "", flags = "", numbers = "", links = "" }) => {
    const add = (words, get, set) => {
      for (const word of words.split(" ").filter(Boolean)) {
        const [name, attribute = lower(name)] = word.split(":");
        defineProperty(Class.prototype, name, { get() { return get(d.get(this, attribute)); }, set(value) { set(this, attribute, value); }, configurable: true, enumerable: true });
      }
    };
    add(texts, (text) => text ?? "", (node, name, value) => change(node, name, String(value)));
    add(flags, (text) => text !== null, (node, name, value) => { if (!value !== (d.get(node, name) === null)) change(node, name, value ? "" : null); });
    add(numbers, (text) => parseFloat(text) || 0, (node, name, value) => change(node, name, String(Number(value) || 0)));
    add(links, (text) => (text === null ? "" : absolute(text) ?? text), (node, name, value) => change(node, name, String(value)));
  };
  const ARIA = ["Label", "Hidden", "Expanded", "Checked", "Selected", "Disabled", "Live", "Current", "Pressed"];
  reflect(Element, { texts: `id className:class slot role ${ARIA.map((name) => `aria${name}:aria-${lower(name)}`).join(" ")}` });

  const BLOCKS = new Set("address article aside blockquote center dd details dialog div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main menu nav ol p pre section summary table tbody tfoot thead tr ul".split(" "));
  const HIDDEN = new Set(["script", "style", "template", "head", "noscript", "title", "meta", "link", "option", "textarea"]);
  const isHidden = (node) => d.get(node, "hidden") !== null || /display:\s*none/i.test(d.get(node, "style") ?? "");
  // O texto como se vê, com uma linha para cada bloco.
  const wordsOf = (node) => {
    let out = "";
    const newLine = () => { if (out && !out.endsWith("\n")) out = out.replace(/ $/, "") + "\n"; };
    const walk = (node) => {
      if (d.kind(node) === 3) {
        const text = d.text(node).replace(/[ \t\r\n]+/g, " ");
        out += out === "" || /\s$/.test(out) ? text.replace(/^ /, "") : text;
      }
      if (d.kind(node) !== 1) return;
      const name = d.name(node);
      if (HIDDEN.has(name) || isHidden(node)) return;
      if (name === "br") out = out.replace(/ $/, "") + "\n";
      if (BLOCKS.has(name)) newLine();
      if ((name === "td" || name === "th") && beside(node, "previous")) out += "\t";
      d.children(node, false).forEach(walk);
      if (BLOCKS.has(name)) newLine();
    };
    d.children(node, false).forEach(walk);
    return out.trim();
  };

  class HTMLElement extends Element {
    get style() { return styleOf(this); }
    set style(text) { this.style.cssText = text; }
    get dataset() { return datasetOf(this); }
    get innerText() { return wordsOf(this); }
    set innerText(text) {
      empty(this);
      String(text ?? "").split("\n").forEach((line, at) => {
        if (at) insert(this, d.create("br", ""), null);
        if (line) insert(this, d.create("", line), null);
      });
    }
    get outerText() { return this.innerText; }
    get tabIndex() { return Number(d.get(this, "tabindex") ?? (d.is(this, "a[href], button, input, select, textarea, summary") ? 0 : -1)); }
    set tabIndex(at) { change(this, "tabindex", at); }
    get contentEditable() { return d.get(this, "contenteditable") ?? "inherit"; }
    set contentEditable(value) { change(this, "contenteditable", value); }
    get isContentEditable() { return d.closest(this, "[contenteditable='true'], [contenteditable='']") !== null; }
    get offsetWidth() { return this.getBoundingClientRect().width; }
    get offsetHeight() { return this.getBoundingClientRect().height; }
    get offsetLeft() { return this.getBoundingClientRect().left; }
    get offsetTop() { return this.getBoundingClientRect().top + d.view()[2]; }
    get offsetParent() { return d.box(this) ? document.body : null; }
    click() { if (!isOff(this)) this.dispatchEvent(new PointerEvent("click", { bubbles: true, cancelable: true, composed: true, view: global })); }
    focus() { moveFocus(this); }
    blur() { if (d.focused() === this) moveFocus(null); }
    showPopover() { this.hidden = false; }
    hidePopover() { this.hidden = true; }
    togglePopover() { this.hidden = !this.hidden; }
  }
  reflect(HTMLElement, { texts: "title lang dir accessKey popover enterKeyHint inputMode nonce", flags: "hidden autofocus inert draggable" });

  // ---- Os campos.

  const isOff = (node) => d.is(node, ":disabled");
  const BOXES = new Set(["checkbox", "radio"]);
  const PRESSED = new Set(["button", "submit", "reset", "image", "file", "hidden", ...BOXES]);
  const typeOf = (node) => lower(d.get(node, "type") ?? "text");
  const isTyped = (node) => d.name(node) === "textarea" || (d.name(node) === "input" && !PRESSED.has(typeOf(node)));
  const setValue = (node, text) => {
    d.setValue(node, String(text ?? ""));
    // O que um programa escreve não conta para o `change` de quando se sai do campo.
    if (own(node).before !== undefined) own(node).before = d.value(node);
  };
  class HTMLInputElement extends HTMLElement {
    get type() { return typeOf(this); }
    set type(value) { change(this, "type", value); }
    get value() { return d.value(this); }
    set value(text) { setValue(this, text); }
    get checked() { return d.on(this); }
    set checked(on) { d.setOn(this, !!on); }
    get valueAsNumber() { return this.value.trim() === "" ? NaN : Number(this.value); }
    set valueAsNumber(number) { this.value = number; }
    get valueAsDate() { return this.value ? new Date(this.value) : null; }
    get files() { return this.type === "file" ? listed([]) : null; }
    get indeterminate() { return !!own(this).isUnsure; }
    set indeterminate(value) { own(this).isUnsure = !!value; }
    get list() { return byId(document, d.get(this, "list") ?? ""); }
    stepUp(count = 1) { this.value = (Number(this.value) || 0) + count * (Number(this.step) || 1); }
    stepDown(count = 1) { this.stepUp(-count); }
  }
  class HTMLTextAreaElement extends HTMLElement {
    get type() { return "textarea"; }
    get value() { return d.value(this); }
    set value(text) { setValue(this, text); }
    get defaultValue() { return d.inner(this); }
    set defaultValue(text) { this.textContent = text; }
    get textLength() { return this.value.length; }
  }
  const optionsOf = (list) => d.select(list, "option", false);
  class HTMLSelectElement extends HTMLElement {
    get type() { return this.multiple ? "select-multiple" : "select-one"; }
    get options() { return once(this, "options", () => living(() => optionsOf(this))); }
    get length() { return optionsOf(this).length; }
    get value() { return optionsOf(this)[this.selectedIndex]?.value ?? ""; }
    set value(text) { this.selectedIndex = d.options(this).indexOf(String(text)); }
    get selectedIndex() { return own(this).isEmpty ? -1 : d.options(this).indexOf(d.value(this)); }
    set selectedIndex(at) {
      own(this).isEmpty = !(at >= 0 && at < this.length);
      if (!own(this).isEmpty) d.setValue(this, d.options(this)[at]);
    }
    get selectedOptions() { return listed(optionsOf(this).filter((option) => option.selected), HTMLCollection); }
    item(at) { return this.options[at] ?? null; }
    namedItem(name) { return this.options.namedItem(name); }
    add(option, before = null) { insert(this, option, typeof before === "number" ? this.options[before] ?? null : before); }
    remove(at) {
      if (at === undefined) remove(this);
      else if (this.options[at]) remove(this.options[at]);
    }
  }
  class HTMLOptionElement extends HTMLElement {
    get value() { return d.get(this, "value") ?? this.text; }
    set value(text) { change(this, "value", text); }
    get text() { return d.inner(this).trim().replace(/\s+/g, " "); }
    set text(text) { this.textContent = text; }
    get label() { return d.get(this, "label") ?? this.text; }
    set label(text) { change(this, "label", text); }
    get index() {
      const list = d.closest(this, "select");
      return list ? optionsOf(list).indexOf(this) : 0;
    }
    get selected() {
      const list = d.closest(this, "select");
      return list ? list.selectedIndex === this.index : d.get(this, "selected") !== null;
    }
    set selected(isOn) {
      const list = d.closest(this, "select");
      if (!list) this.defaultSelected = isOn;
      else if (isOn) list.selectedIndex = this.index;
      else if (this.selected) list.selectedIndex = 0;
    }
    get form() { return d.form(this); }
  }
  class HTMLButtonElement extends HTMLElement {
    get type() { return ["button", "reset"].includes(typeOf(this)) ? typeOf(this) : "submit"; }
    set type(value) { change(this, "type", value); }
  }
  class HTMLFormElement extends HTMLElement {
    get elements() {
      const all = "input:not([type=image]), select, textarea, button, fieldset, output";
      return once(this, "fields", () => living(() => d.select(isConnected(this) ? document : this, all, false).filter((field) => d.form(field) === this)));
    }
    get length() { return this.elements.length; }
    get method() { return lower(d.get(this, "method") ?? "get"); }
    set method(value) { change(this, "method", value); }
    submit() { d.submit(this, null); }
    requestSubmit(button = null) { submitForm(this, button); }
    reset() {
      if (!send(this, new Event("reset", { bubbles: true, cancelable: true }))) return;
      for (const field of this.elements) {
        d.forget(field);
        own(field).isEmpty = false;
      }
    }
    checkValidity() { return [...this.elements].filter((field) => field.checkValidity?.() === false).length === 0; }
    reportValidity() {
      const bad = [...this.elements].find((field) => field.checkValidity?.() === false);
      if (bad) complain(bad);
      return !bad;
    }
    [Symbol.iterator]() { return [...this.elements].values(); }
  }

  // O que falta a um campo para estar como a página o quer, e como se diz isso a alguém.
  const check = (field) => {
    const limit = (name) => (d.get(field, name) ? Number(d.get(field, name)) : NaN);
    const { type, value } = field;
    const isBlank = type === "checkbox" ? !field.checked
      : type === "radio" ? !d.select(document, "input[type=radio]", false).some((one) => one.checked && one.name === field.name && d.form(one) === d.form(field))
      : value === "";
    const isNumber = type === "number" || type === "range";
    const pattern = d.get(field, "pattern");
    let fits = true;
    if (pattern !== null) try { fits = new RegExp(`^(?:${pattern})$`, "u").test(value); } catch {}
    const own_ = own(field).complaint ?? "";
    const wrong = [
      ["customError", own_ !== "", own_],
      ["valueMissing", d.get(field, "required") !== null && isBlank, "Falta preencher este campo."],
    ];
    if (value !== "" && !BOXES.has(type)) {
      wrong.push(
        ["typeMismatch", type === "email" && !/^[^\s@]+@[^\s@]+$/.test(value), "Isto não é um endereço de email."],
        ["typeMismatch", type === "url" && !/^[a-z][a-z0-9+.-]*:./i.test(value), "Isto não é um endereço."],
        ["badInput", isNumber && isNaN(value), "Isto não é um número."],
        ["tooShort", value.length < limit("minlength"), `Tem de ter pelo menos ${limit("minlength")} letras.`],
        ["rangeUnderflow", isNumber && Number(value) < limit("min"), `Tem de ser ${limit("min")} ou mais.`],
        ["rangeOverflow", isNumber && Number(value) > limit("max"), `Tem de ser ${limit("max")} ou menos.`],
        ["patternMismatch", !fits, d.get(field, "title") || "Isto não está como a página pede."],
      );
    }
    const state = { tooLong: false, stepMismatch: false };
    for (const name of ["customError", "valueMissing", "typeMismatch", "badInput", "tooShort", "rangeUnderflow", "rangeOverflow", "patternMismatch"]) state[name] = wrong.some(([other, isWrong]) => other === name && isWrong);
    const [, , message = ""] = wrong.find(([, isWrong]) => isWrong) ?? [];
    return { state: { ...state, valid: !Object.values(state).includes(true) }, message };
  };
  const complain = (field) => {
    d.say(check(field).message);
    moveFocus(field);
  };
  const isChecked = (field) => !isOff(field) && !["hidden", "button", "reset", "submit"].includes(field.type);
  const FIELDS = [HTMLInputElement, HTMLTextAreaElement, HTMLSelectElement, HTMLButtonElement];
  for (const Class of FIELDS) {
    hide(Class.prototype, {
      get form() { return d.form(this); },
      get labels() { return listed(d.select(document, "label", false).filter((label) => label.control === this)); },
      get validity() { return check(this).state; },
      get validationMessage() { return isChecked(this) ? check(this).message : ""; },
      get willValidate() { return isChecked(this); },
      checkValidity() {
        const isGood = !isChecked(this) || check(this).state.valid;
        if (!isGood) send(this, new Event("invalid", { cancelable: true }));
        return isGood;
      },
      reportValidity() {
        const isGood = this.checkValidity();
        if (!isGood) complain(this);
        return isGood;
      },
      setCustomValidity(text) { own(this).complaint = String(text); },
    });
    reflect(Class, { texts: "name placeholder autocomplete min max step pattern", flags: "disabled required multiple readOnly", numbers: "size rows cols" });
    if (Class === HTMLSelectElement || Class === HTMLButtonElement) continue;
    for (const [name, attribute] of [["maxLength", "maxlength"], ["minLength", "minlength"]]) {
      defineProperty(Class.prototype, name, { get() { return Number(d.get(this, attribute) ?? -1); }, set(value) { change(this, attribute, value); }, configurable: true });
    }
    // Aqui o cursor está sempre no fim.
    hide(Class.prototype, {
      get selectionStart() { return this.value.length; },
      set selectionStart(_) {},
      get selectionEnd() { return this.value.length; },
      set selectionEnd(_) {},
      get selectionDirection() { return "none"; },
      select() { this.focus(); },
      setSelectionRange() {},
      setRangeText(text) { this.value += text; },
    });
  }
  reflect(HTMLButtonElement, { texts: "value", links: "formAction" });
  reflect(HTMLInputElement, { texts: "accept alt defaultValue:value", flags: "defaultChecked:checked", links: "src formAction" });
  reflect(HTMLOptionElement, { flags: "disabled defaultSelected:selected" });
  reflect(HTMLFormElement, { texts: "name target enctype autocomplete acceptCharset:accept-charset", flags: "noValidate", links: "action" });
  class HTMLLabelElement extends HTMLElement {
    get control() {
      const name = d.get(this, "for");
      return name === null ? d.select(this, "input:not([type=hidden]), select, textarea, button", true) : byId(document, name);
    }
    get form() { return this.control && d.form(this.control); }
  }
  reflect(HTMLLabelElement, { texts: "htmlFor:for" });

  // ---- As outras.

  // Os bocados do endereço, para as ligações e para o `location`.
  const parts = {};
  for (const name of ["protocol", "host", "hostname", "port", "pathname", "search", "hash", "username", "password"]) {
    defineProperty(parts, name, {
      get() { return URL.parse(this.href)?.[name] ?? (name === "protocol" ? ":" : ""); },
      set(value) {
        const link = URL.parse(this.href);
        if (!link) return;
        link[name] = value;
        this.href = link.href;
      },
      configurable: true,
    });
  }
  defineProperty(parts, "origin", { get() { return URL.parse(this.href)?.origin ?? ""; }, configurable: true });
  const relList = { get relList() { return once(this, "rels", () => new DOMTokenList(this, "rel")); } };

  class HTMLAnchorElement extends HTMLElement {
    get text() { return d.inner(this); }
    set text(text) { this.textContent = text; }
    toString() { return this.href; }
  }
  reflect(HTMLAnchorElement, { texts: "target rel download type hreflang name", links: "href" });
  hide(HTMLAnchorElement.prototype, parts);
  hide(HTMLAnchorElement.prototype, relList);
  class HTMLImageElement extends HTMLElement {
    get naturalWidth() { return d.natural(this)[0]; }
    get naturalHeight() { return d.natural(this)[1]; }
    get width() { return parseInt(d.get(this, "width")) || this.offsetWidth || this.naturalWidth; }
    set width(value) { change(this, "width", value); }
    get height() { return parseInt(d.get(this, "height")) || this.offsetHeight || this.naturalHeight; }
    set height(value) { change(this, "height", value); }
    get complete() { return d.get(this, "src") === null || this.naturalWidth > 0 || !!own(this).isBroken; }
    get currentSrc() { return this.src; }
    decode() { return Promise.resolve(); }
  }
  reflect(HTMLImageElement, { texts: "alt srcset sizes loading decoding crossOrigin", links: "src" });
  class HTMLScriptElement extends HTMLElement {
    static supports(type) { return type === "classic" || type === "module"; }
    get text() { return d.inner(this); }
    set text(text) { this.textContent = text; }
  }
  reflect(HTMLScriptElement, { texts: "type charset crossOrigin integrity", flags: "async defer noModule", links: "src" });
  class HTMLTemplateElement extends HTMLElement {
    get content() { return d.content(this); }
  }
  class HTMLStyleElement extends HTMLElement {
    get sheet() {
      return once(this, "sheet", () => {
        const cssRules = [];
        const insertRule = (rule, at = 0) => {
          cssRules.splice(at, 0, { cssText: rule });
          insert(this, d.create("", rule + "\n"), null);
          return at;
        };
        return { cssRules, rules: cssRules, insertRule, deleteRule: (at) => void cssRules.splice(at, 1), ownerNode: this, disabled: false };
      });
    }
  }
  reflect(HTMLStyleElement, { texts: "media type" });
  class HTMLLinkElement extends HTMLElement {
    get sheet() { return null; }
  }
  reflect(HTMLLinkElement, { texts: "rel type media as crossOrigin", links: "href", flags: "disabled" });
  hide(HTMLLinkElement.prototype, relList);

  const cellsOf = (row) => d.children(row, true).filter((cell) => ["td", "th"].includes(d.name(cell)));
  const pick = (all, at) => all.at(at < 0 ? -1 : at);
  class HTMLTableElement extends HTMLElement {
    get rows() { return living(() => d.select(this, "tr", false)); }
    get tBodies() { return living(() => d.select(this, "tbody", false)); }
    get tHead() { return d.select(this, "thead", true); }
    get tFoot() { return d.select(this, "tfoot", true); }
    get caption() { return d.select(this, "caption", true); }
    createTHead() { return this.tHead ?? insert(this, d.create("thead", ""), d.first(this)); }
    createTBody() { return insert(this, d.create("tbody", ""), null); }
    createTFoot() { return this.tFoot ?? insert(this, d.create("tfoot", ""), null); }
    insertRow(at = -1) {
      const next = at < 0 ? null : this.rows[at] ?? null;
      return insert(next ? d.parent(next) : d.select(this, "tbody", false).at(-1) ?? this, d.create("tr", ""), next);
    }
    deleteRow(at) { remove(pick([...this.rows], at)); }
  }
  class HTMLTableSectionElement extends HTMLElement {
    get rows() { return living(() => d.children(this, true)); }
    insertRow(at = -1) { return insert(this, d.create("tr", ""), at < 0 ? null : this.rows[at] ?? null); }
    deleteRow(at) { remove(pick([...this.rows], at)); }
  }
  class HTMLTableRowElement extends HTMLElement {
    get cells() { return living(() => cellsOf(this)); }
    get rowIndex() {
      const table = d.closest(this, "table");
      return table ? d.select(table, "tr", false).indexOf(this) : -1;
    }
    insertCell(at = -1) { return insert(this, d.create("td", ""), at < 0 ? null : this.cells[at] ?? null); }
    deleteCell(at) { remove(pick(cellsOf(this), at)); }
  }
  class HTMLTableCellElement extends HTMLElement {
    get cellIndex() { return d.parent(this) ? cellsOf(d.parent(this)).indexOf(this) : -1; }
  }
  reflect(HTMLTableCellElement, { numbers: "colSpan rowSpan" });

  class HTMLDetailsElement extends HTMLElement {}
  reflect(HTMLDetailsElement, { flags: "open" });
  class HTMLDialogElement extends HTMLElement {
    get returnValue() { return own(this).answer ?? ""; }
    set returnValue(value) { own(this).answer = String(value); }
    show() { this.open = true; }
    showModal() { this.open = true; }
    close(value) {
      if (value !== undefined) this.returnValue = value;
      if (!this.open) return;
      this.open = false;
      later(() => send(this, new Event("close")));
    }
  }
  reflect(HTMLDialogElement, { flags: "open" });
  class HTMLMediaElement extends HTMLElement {
    canPlayType() { return ""; }
    play() { return Promise.reject(failure("NotSupportedError", "The element has no supported sources.")); }
    pause() {}
    load() {}
  }
  hide(HTMLMediaElement.prototype, { paused: true, ended: false, currentTime: 0, duration: NaN, volume: 1, muted: false, readyState: 0, playbackRate: 1 });
  reflect(HTMLMediaElement, { flags: "autoplay loop controls", texts: "preload", links: "src" });
  class HTMLVideoElement extends HTMLMediaElement {}
  class HTMLAudioElement extends HTMLMediaElement {}
  class HTMLCanvasElement extends HTMLElement {
    getContext() { return null; }
    toDataURL() { return "data:,"; }
    toBlob(work) { later(() => work(null)); }
  }
  reflect(HTMLCanvasElement, { numbers: "width height" });
  class HTMLIFrameElement extends HTMLElement {
    get contentWindow() { return null; }
    get contentDocument() { return null; }
  }
  reflect(HTMLIFrameElement, { texts: "name width height allow", links: "src" });
  class HTMLSlotElement extends HTMLElement {
    assignedNodes() { return d.children(this, false); }
    assignedElements() { return d.children(this, true); }
  }
  reflect(HTMLSlotElement, { texts: "name" });
  class HTMLTitleElement extends HTMLElement {
    get text() { return d.inner(this); }
    set text(text) { this.textContent = text; }
  }
  class SVGElement extends Element {
    get style() { return styleOf(this); }
    set style(text) { this.style.cssText = text; }
    get dataset() { return datasetOf(this); }
    get ownerSVGElement() { return d.parent(this) && d.closest(d.parent(this), "svg"); }
    getBBox() { return this.getBoundingClientRect(); }
    focus() {}
    blur() {}
  }

  const CLASSES = {
    input: HTMLInputElement, textarea: HTMLTextAreaElement, select: HTMLSelectElement, option: HTMLOptionElement, button: HTMLButtonElement, form: HTMLFormElement,
    label: HTMLLabelElement, a: HTMLAnchorElement, area: HTMLAnchorElement, img: HTMLImageElement, script: HTMLScriptElement, template: HTMLTemplateElement,
    style: HTMLStyleElement, link: HTMLLinkElement, table: HTMLTableElement, tbody: HTMLTableSectionElement, thead: HTMLTableSectionElement, tfoot: HTMLTableSectionElement,
    tr: HTMLTableRowElement, td: HTMLTableCellElement, th: HTMLTableCellElement, details: HTMLDetailsElement, dialog: HTMLDialogElement, video: HTMLVideoElement,
    audio: HTMLAudioElement, canvas: HTMLCanvasElement, iframe: HTMLIFrameElement, slot: HTMLSlotElement, title: HTMLTitleElement,
  };
  // As que não têm nada de seu, mas que as páginas procuram pelo nome.
  const PLAIN = {
    HTMLDivElement: "div", HTMLSpanElement: "span", HTMLParagraphElement: "p", HTMLHeadingElement: "h1 h2 h3 h4 h5 h6", HTMLUListElement: "ul", HTMLOListElement: "ol",
    HTMLLIElement: "li", HTMLBodyElement: "body", HTMLHeadElement: "head", HTMLHtmlElement: "html", HTMLBRElement: "br", HTMLHRElement: "hr", HTMLPreElement: "pre",
    HTMLQuoteElement: "blockquote q", HTMLFieldSetElement: "fieldset", HTMLLegendElement: "legend", HTMLDataListElement: "datalist", HTMLOptGroupElement: "optgroup",
    HTMLOutputElement: "output", HTMLProgressElement: "progress", HTMLMeterElement: "meter", HTMLMetaElement: "meta", HTMLBaseElement: "base", HTMLSourceElement: "source",
    HTMLTimeElement: "time", HTMLUnknownElement: "blink",
  };
  for (const [name, tags] of Object.entries(PLAIN)) {
    const Class = { [name]: class extends HTMLElement {} }[name];
    for (const tag of tags.split(" ")) CLASSES[tag] = Class;
  }
  reflect(CLASSES.ol, { numbers: "start", flags: "reversed" });
  reflect(CLASSES.li, { numbers: "value" });
  reflect(CLASSES.progress, { numbers: "value max" });
  reflect(CLASSES.meter, { numbers: "value min max" });
  reflect(CLASSES.meta, { texts: "name content httpEquiv:http-equiv" });
  reflect(CLASSES.base, { texts: "target", links: "href" });
  reflect(CLASSES.optgroup, { texts: "label", flags: "disabled" });
  reflect(CLASSES.fieldset, { texts: "name", flags: "disabled" });
