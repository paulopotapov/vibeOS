  // ---- Páginas dentro de páginas (`<iframe>`). Cada uma é outra máquina: daqui só se vê dela
  // uma janela que não deixa mais do que mandar recados. `to` é o que o navegador entende: -1 é
  // quem nos tem cá dentro, e -(nó + 2) é o que está num dos nossos `<iframe>`.

  const windows = new Map();
  const windowFor = (to) => {
    let other = windows.get(to);
    if (other) return other;
    const node = -to - 2;
    other = {
      postMessage(data, options, transfer) {
        let target = "/";
        let list = transfer;
        if (typeof options === "string") target = options;
        else if (options) [target, list] = [options.targetOrigin ?? "/", options.transfer];
        if (target !== "*" && target !== "/" && URL.parse(target) === null) throw failure("SyntaxError", `Invalid target origin '${target}'.`);
        sendAway(to, "m", "", data, Array.from(list ?? []), target);
      },
      closed: false,
      close: nothing,
      focus: nothing,
      blur: nothing,
      length: 0,
      get window() { return other; },
      get self() { return other; },
      get frames() { return other; },
      get parent() { return to === -1 ? other : global; },
      get top() { return to === -1 ? other : (global.top ?? global); },
      get location() {
        const href = () => {
          const known = to === -1 ? null : framesKnown.get(node)?.href;
          if (!known) throw failure("SecurityError", "Blocked a frame from accessing a cross-origin frame.");
          return known;
        };
        const move = (link) => { if (to !== -1) d.visit(node, String(absolute(link))); };
        return {
          get href() { return href(); },
          set href(link) { move(link); },
          get origin() { return URL.parse(href()).origin; },
          get pathname() { return URL.parse(href()).pathname; },
          get search() { return URL.parse(href()).search; },
          get hash() { return URL.parse(href()).hash; },
          assign: move,
          replace: move,
          toString: href,
        };
      },
      set location(link) { if (to !== -1) d.visit(node, String(absolute(link))); },
    };
    windows.set(to, other);
    return other;
  };

  // Um recado de outra janela. A origem vem do navegador, e não de quem o mandou.
  const heardWindow = (from, data, ports, origin) => send(global, new MessageEvent("message", { data, ports, origin, source: windowFor(from) }));

  // O que o navegador disse de cada `<iframe>` que já chegou, pelo número do nó.
  const framesKnown = new Map();
  const isBlank = (node) => !node.hasAttribute("srcdoc") && /^(about:blank)?$/.test((node.getAttribute("src") ?? "").trim());
  const isShut = (node) => node.hasAttribute("sandbox") && !/(^|\s)allow-same-origin(\s|$)/.test(node.getAttribute("sandbox"));
  const frameWindow = (node) => (node.isConnected ? windowFor(-(d.nodeId(node) + 2)) : null);
  const frameDocument = (node) => {
    if (!node.isConnected || isShut(node)) return null;
    // Numa página em branco quem escreve é quem está de fora: o documento é daqui, e o que
    // lá se puser passa para dentro.
    if (isBlank(node)) return once(node, "blank", () => blankDocument(node));
    return framesKnown.get(d.nodeId(node))?.doc ?? null;
  };
  const blankDocument = (node) => {
    const made = document.implementation.createHTMLDocument();
    let written = "";
    const push = () => d.frameWrite(node, "<!doctype html>" + made.documentElement.outerHTML);
    hide(made, {
      open() { written = ""; },
      write(...texts) {
        written += texts.join("");
        d.frameWrite(node, written);
      },
      writeln(...texts) { made.write(...texts, "\n"); },
      close: nothing,
    });
    new MutationObserver(push).observe(made, { subtree: true, childList: true, attributes: true, characterData: true });
    return made;
  };
  // Chegou o que está num `<iframe>`. Do de outro site não vem o endereço nem o que tem.
  d.loaded = (node, href, html) => {
    const id = d.nodeId(node);
    framesKnown.set(id, { href, doc: html === null ? null : new DOMParser().parseFromString(html, "text/html") });
    send(node, new Event("load"));
  };
  // Esta página está dentro de outra.
  d.asFrame = (isOpaque) => {
    // Numa caixa de areia sem origem, a origem é "null" para toda a gente.
    if (isOpaque) {
      defineProperty(location, "origin", { value: "null" });
      defineProperty(global, "origin", { value: "null", configurable: true });
    }
    const up = windowFor(-1);
    for (const key of ["parent", "top"]) defineProperty(global, key, { value: up, writable: true, enumerable: false, configurable: true });
  };

  // Outra janela do navegador. Dela não se sabe mais nada depois de abrir.
  const openWindow = (link, target) => {
    if (target === "_self" || target === "_top" || target === "_parent") {
      if (link) go(link, true);
      return global;
    }
    const address = link ? absolute(String(link)) : "about:blank";
    if (address === null) throw failure("SyntaxError", `'${link}' is not a valid URL.`);
    if (!d.popup(address)) return null;
    const made = { closed: false, close() { made.closed = true; }, focus: nothing, blur: nothing, postMessage: nothing, location: { href: address, assign: nothing, replace: nothing } };
    return made;
  };

