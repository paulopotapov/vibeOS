  // ---- Escolher e escrever: `Range`, `Selection` e o que se faz num `contenteditable`. Tudo
  // o que é texto passa por aqui; as contas de onde as letras ficam são do Rust (`editable.rs`).

  const { Range, StaticRange, Selection, selection, DataTransfer } = (() => {
    const isText = (node) => d.kind(node) === 3;
    const kids = (node) => d.children(node, false);
    const sizeOf = (node) => (d.kind(node) === 3 || d.kind(node) === 8 ? d.text(node).length : kids(node).length);
    const rootOf = (node) => {
      while (d.parent(node)) node = d.parent(node);
      return node;
    };
    // Antes (-1), o mesmo (0) ou depois (1).
    const compare = (a, at, b, to) => {
      if (a === b) return Math.sign(at - to);
      if (d.inside(b, a)) {
        let child = b;
        while (d.parent(child) !== a) child = d.parent(child);
        return at <= placeOf(child) ? -1 : 1;
      }
      if (d.inside(a, b)) return -compare(b, to, a, at);
      return d.order(a, b) < 0 ? -1 : 1;
    };
    const checked = (node, offset) => {
      offset >>>= 0;
      if (offset > sizeOf(node)) throw failure("IndexSizeError", "The offset is larger than the node's length.");
      return offset;
    };
    const setText = (node, at, count, text) => node.replaceData(at, count, text);

    // ---- Os bocados.

    class AbstractRange {
      get startContainer() { return this.ends[0]; }
      get startOffset() { return this.ends[1]; }
      get endContainer() { return this.ends[2]; }
      get endOffset() { return this.ends[3]; }
      get collapsed() { return this.ends[0] === this.ends[2] && this.ends[1] === this.ends[3]; }
    }
    class StaticRange extends AbstractRange {
      constructor(init) {
        super();
        hide(this, { ends: [init.startContainer, init.startOffset, init.endContainer, init.endOffset] });
      }
    }
    // O que a escolha segue, para se emendar quando a página muda.
    const watched = new WeakMap();
    class Range extends AbstractRange {
      // A da escolha faz-se antes de haver `document`: diz-se-lhe onde está quando fizer falta.
      constructor(root = document) {
        super();
        hide(this, { ends: [root, 0, root, 0] });
      }
      moved() { watched.get(this)?.(); }
      get commonAncestorContainer() {
        let at = this.startContainer;
        while (!d.inside(this.endContainer, at)) at = d.parent(at);
        return at;
      }
      setStart(node, offset) {
        offset = checked(node, offset);
        const ends = this.ends;
        [ends[0], ends[1]] = [node, offset];
        if (rootOf(node) !== rootOf(ends[2]) || compare(node, offset, ends[2], ends[3]) > 0) [ends[2], ends[3]] = [node, offset];
        this.moved();
      }
      setEnd(node, offset) {
        offset = checked(node, offset);
        const ends = this.ends;
        [ends[2], ends[3]] = [node, offset];
        if (rootOf(node) !== rootOf(ends[0]) || compare(ends[0], ends[1], node, offset) > 0) [ends[0], ends[1]] = [node, offset];
        this.moved();
      }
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
        this.setEnd(node, sizeOf(node));
      }
      collapse(isAtStart = false) {
        if (isAtStart) this.setEnd(this.startContainer, this.startOffset);
        else this.setStart(this.endContainer, this.endOffset);
      }
      cloneRange() {
        const copy = new Range();
        copy.ends.splice(0, 4, ...this.ends);
        return copy;
      }
      comparePoint(node, offset) {
        if (compare(node, offset, this.startContainer, this.startOffset) < 0) return -1;
        return compare(node, offset, this.endContainer, this.endOffset) > 0 ? 1 : 0;
      }
      isPointInRange(node, offset) { return rootOf(node) === rootOf(this.startContainer) && this.comparePoint(node, offset) === 0; }
      intersectsNode(node) {
        const parent = d.parent(node);
        if (!parent) return rootOf(this.startContainer) === node;
        const at = placeOf(node);
        return compare(parent, at, this.endContainer, this.endOffset) < 0 && compare(parent, at + 1, this.startContainer, this.startOffset) > 0;
      }
      compareBoundaryPoints(how, other) {
        const mine = how === 0 || how === 3 ? 0 : 2;
        const theirs = how === 0 || how === 1 ? 0 : 2;
        return compare(this.ends[mine], this.ends[mine + 1], other.ends[theirs], other.ends[theirs + 1]);
      }
      // Tira (`take` 1), copia (2) ou leva (3) o que está lá dentro.
      work(take) {
        const [start, from, end, to] = this.ends;
        const all = d.create("#fragment", "");
        if (this.collapsed) return all;
        if (start === end && isText(start)) {
          if (take > 1) all.append(d.create("", d.text(start).slice(from, to)));
          if (take & 1) setText(start, from, to - from, "");
          return all;
        }
        let common = start;
        while (!d.inside(end, common)) common = d.parent(common);
        const inside = kids(common);
        const holding = (node) => {
          while (d.parent(node) !== common) node = d.parent(node);
          return node;
        };
        // O primeiro e o último podem ir só em parte.
        const first = start === common ? null : holding(start);
        const last = end === common ? null : holding(end);
        const begin = first ? inside.indexOf(first) + 1 : from;
        const stop = last ? inside.indexOf(last) : to;
        const whole = inside.slice(begin, stop);
        const after = first && !d.inside(end, first) ? [common, inside.indexOf(first) + 1] : [start, from];
        const part = (node, a, i, b, j) => {
          if (isText(node)) {
            if (take > 1) all.append(d.create("", d.text(node).slice(i, j)));
            if (take & 1) setText(node, i, j - i, "");
            return;
          }
          const inner = new Range();
          inner.ends.splice(0, 4, a, i, b, j);
          const got = inner.work(take);
          if (take > 1) {
            const copy = node.cloneNode(false);
            copy.append(got);
            all.append(copy);
          }
        };
        if (first) part(first, start, from, first, sizeOf(first));
        for (const node of whole) {
          if (take === 1) remove(node);
          else insert(all, take === 2 ? node.cloneNode(true) : node, null);
        }
        if (last) part(last, last, 0, end, to);
        if (take & 1) {
          [this.ends[0], this.ends[1]] = [after[0], Math.min(after[1], sizeOf(after[0]))];
          this.collapse(true);
        }
        return all;
      }
      deleteContents() { this.work(1); }
      cloneContents() { return this.work(2); }
      extractContents() { return this.work(3); }
      insertNode(node) {
        let parent = this.startContainer;
        let before;
        if (isText(parent)) {
          before = parent.splitText(this.startOffset);
          parent = d.parent(parent);
        } else before = kids(parent)[this.startOffset] ?? null;
        const isEmpty = this.collapsed;
        const count = d.kind(node) === 11 ? kids(node).length : 1;
        insert(parent, node, before);
        if (isEmpty) this.setEnd(parent, (before ? placeOf(before) : sizeOf(parent)) || count);
      }
      surroundContents(wrapper) {
        wrapper.textContent = "";
        wrapper.append(this.extractContents());
        this.insertNode(wrapper);
        this.selectNode(wrapper);
      }
      createContextualFragment(source) { return parse(source); }
      getClientRects() { return rectsOf(this); }
      getBoundingClientRect() {
        const all = rectsOf(this);
        if (!all.length) return new DOMRect(0, 0, 0, 0);
        const x = Math.min(...all.map((one) => one.left));
        const y = Math.min(...all.map((one) => one.top));
        return new DOMRect(x, y, Math.max(...all.map((one) => one.right)) - x, Math.max(...all.map((one) => one.bottom)) - y);
      }
      toString() {
        const [start, from, end, to] = this.ends;
        if (start === end && isText(start)) return d.text(start).slice(from, to);
        let out = "";
        const walk = (node) => {
          if (isText(node)) {
            if (compare(node, 0, end, to) >= 0 || compare(node, sizeOf(node), start, from) <= 0) return;
            out += d.text(node).slice(node === start ? from : 0, node === end ? to : sizeOf(node));
          } else if (d.kind(node) !== 8 && this.intersectsNode(node)) kids(node).forEach(walk);
        };
        walk(this.commonAncestorContainer);
        return out;
      }
      detach() {}
    }
    hide(Range, { START_TO_START: 0, START_TO_END: 1, END_TO_END: 2, END_TO_START: 3 });

    const rectsOf = (range) => {
      const [start, from, end, to] = range.ends;
      if (!isConnected(start)) return [];
      if (range.collapsed) {
        const at = d.caretRect(start, from);
        return at ? [new DOMRect(at[0], at[1], 0, at[2])] : [];
      }
      const all = d.textRects(start, from, end, to).map((one) => new DOMRect(...one));
      if (all.length) return all;
      const box = d.box(isText(start) ? d.parent(start) : start);
      return box ? [new DOMRect(...box)] : [];
    };

    // ---- Onde se pode escrever.

    // A etiqueta que diz que aqui se escreve, ou `null` se não se escreve.
    const editableAt = (node) => {
      for (let at = node; at; at = d.parent(at)) {
        if (d.kind(at) !== 1) continue;
        const said = d.get(at, "contenteditable");
        if (said === null) continue;
        const wanted = lower(said);
        if (wanted === "false") return null;
        if (wanted === "" || wanted === "true" || wanted === "plaintext-only") return at;
      }
      return null;
    };
    // A de mais fora: é ela que ouve as teclas.
    const hostOf = (node) => {
      let host = node && editableAt(node);
      while (host && d.parent(host)) {
        const outer = editableAt(d.parent(host));
        if (!outer) break;
        host = outer;
      }
      return host || null;
    };
    hide(HTMLElement.prototype, {
      get isContentEditable() { return editableAt(this) !== null; },
    });

    // ---- A escolha.

    const range = new Range(null);
    let isThere = false;
    let isBackwards = false;
    let isTelling = false;
    const paint = () => {
      if (!isThere) return d.mark();
      const [start, from, end, to] = range.ends;
      const [node, at] = isBackwards ? [start, from] : [end, to];
      const host = hostOf(node);
      d.mark(start, from, end, to, node, at, host !== null && d.focused() === host && range.collapsed);
    };
    const changed = () => {
      paint();
      if (isTelling) return;
      isTelling = true;
      later(() => {
        isTelling = false;
        send(document, trusted(Event, "selectionchange", { bubbles: false, cancelable: false }));
      });
    };
    watched.set(range, changed);
    const set = (anchor, at, focus, to) => {
      at = checked(anchor, at);
      to = checked(focus, to);
      if (rootOf(anchor) !== document) return;
      isThere = true;
      isBackwards = compare(anchor, at, focus, to) > 0;
      range.ends.splice(0, 4, ...(isBackwards ? [focus, to, anchor, at] : [anchor, at, focus, to]));
      changed();
    };
    const clear = () => {
      if (!isThere) return;
      isThere = isBackwards = false;
      changed();
    };

    class Selection {
      get anchorNode() { return isThere ? range.ends[isBackwards ? 2 : 0] : null; }
      get anchorOffset() { return isThere ? range.ends[isBackwards ? 3 : 1] : 0; }
      get focusNode() { return isThere ? range.ends[isBackwards ? 0 : 2] : null; }
      get focusOffset() { return isThere ? range.ends[isBackwards ? 1 : 3] : 0; }
      get baseNode() { return this.anchorNode; }
      get extentNode() { return this.focusNode; }
      get rangeCount() { return isThere ? 1 : 0; }
      get isCollapsed() { return !isThere || range.collapsed; }
      get type() { return !isThere ? "None" : range.collapsed ? "Caret" : "Range"; }
      get direction() { return !isThere || range.collapsed ? "none" : isBackwards ? "backward" : "forward"; }
      getRangeAt(at) {
        if (!isThere || at !== 0) throw failure("IndexSizeError", `${at} is not a valid index.`);
        return range;
      }
      addRange(other) {
        if (isThere || rootOf(other.startContainer) !== document) return;
        set(other.startContainer, other.startOffset, other.endContainer, other.endOffset);
      }
      removeRange(other) { if (other === range) clear(); }
      removeAllRanges() { clear(); }
      empty() { clear(); }
      collapse(node, offset = 0) {
        if (!node) return clear();
        set(node, offset, node, offset);
      }
      setPosition(node, offset) { this.collapse(node, offset); }
      collapseToStart() {
        if (!isThere) throw failure("InvalidStateError", "There is no selection.");
        this.collapse(range.startContainer, range.startOffset);
      }
      collapseToEnd() {
        if (!isThere) throw failure("InvalidStateError", "There is no selection.");
        this.collapse(range.endContainer, range.endOffset);
      }
      extend(node, offset = 0) {
        if (!isThere) throw failure("InvalidStateError", "There is no selection.");
        set(this.anchorNode, this.anchorOffset, node, offset);
      }
      setBaseAndExtent(anchor, at, focus, to) { set(anchor, at, focus, to); }
      selectAllChildren(node) { set(node, 0, node, kids(node).length); }
      containsNode(node, isPartly = false) {
        if (!isThere) return false;
        if (isPartly) return range.intersectsNode(node);
        return compare(node, 0, range.startContainer, range.startOffset) >= 0 && compare(node, sizeOf(node), range.endContainer, range.endOffset) <= 0;
      }
      deleteFromDocument() { if (isThere) range.deleteContents(); }
      modify(alter, direction, granularity) {
        if (!isThere) return;
        const isBack = direction === "backward" || direction === "left";
        const isMove = alter === "move";
        if (isMove && !range.collapsed && granularity === "character") return this.collapse(...(isBack ? [range.startContainer, range.startOffset] : [range.endContainer, range.endOffset]));
        const root = hostOf(this.focusNode) ?? document.body;
        const text = shape(root);
        const [node, offset] = text.point(move(text, text.find(this.focusNode, this.focusOffset), isBack, granularity));
        if (isMove) this.collapse(node, offset);
        else this.extend(node, offset);
      }
      toString() {
        if (!isThere) return "";
        const host = hostOf(range.startContainer);
        if (!host || hostOf(range.endContainer) !== host) return range.toString();
        const text = shape(host);
        return text.read(text.find(range.startContainer, range.startOffset), text.find(range.endContainer, range.endOffset));
      }
    }
    const selection = new Selection();

    // Quem mexe na página leva a escolha consigo.
    const adjust = (change) => {
      if (!isThere) return;
      const ends = range.ends;
      let isMoved = false;
      for (const at of [0, 2]) {
        const next = change(ends[at], ends[at + 1]);
        if (!next) continue;
        [ends[at], ends[at + 1]] = next;
        isMoved = true;
      }
      if (isMoved) changed();
    };
    shifting = {
      removed(node, parent) {
        const at = placeOf(node);
        adjust((container, offset) => (d.inside(container, node) ? [parent, at] : container === parent && offset > at ? [parent, offset - 1] : null));
      },
      added(parent, first, count) {
        const at = placeOf(first);
        adjust((container, offset) => (container === parent && offset > at ? [parent, offset + count] : null));
      },
      emptied(node) { adjust((container, offset) => (d.inside(container, node) && (container !== node || offset > 0) ? [node, 0] : null)); },
      text(node, from, count, length) {
        adjust((container, offset) => {
          if (container !== node || offset <= from) return null;
          return [node, offset <= from + count ? from : offset + length - count];
        });
      },
    };

    // ---- O texto de um sítio onde se escreve, linha a linha.

    const BLOCKS = new Set("address article aside blockquote body center dd details dialog dir div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main menu nav ol p pre section summary table tbody td tfoot th thead tr ul".split(" "));
    const ATOMS = new Set("audio button canvas embed hr iframe img input math object select svg textarea video".split(" "));
    const isBlock = (node) => d.kind(node) === 1 && BLOCKS.has(d.name(node));
    const isAtom = (node) => ATOMS.has(d.name(node)) || lower(d.get(node, "contenteditable") ?? "") === "false";
    const keepsSpaces = (node) => /^(pre|pre-wrap|break-spaces)$/.test(d.look(isText(node) ? d.parent(node) : node, "white-space") ?? "");
    // Cada linha é de um bloco e tem as letras dele; o que não são letras conta como uma.
    const shape = (root) => {
      const lines = [];
      const walk = (block) => {
        const before = lines.length;
        let line = null;
        const open = () => line ?? (lines.push((line = { block, units: [], tail: null })), line);
        const visit = (node) => {
          if (isText(node)) {
            const text = d.text(node);
            // O espaço entre etiquetas de bloco é só da arrumação do ficheiro.
            const isFree = (other) => !other || isBlock(other);
            if (/^[ \t\n\r]*$/.test(text) && text !== "" && !line && isFree(d.next(node)) && !keepsSpaces(node)) return;
            for (let at = 0; at < text.length; ) {
              const size = text.codePointAt(at) > 0xffff ? 2 : 1;
              open().units.push({ node, from: at, to: at + size, letter: text.slice(at, at + size), isText: true });
              at += size;
            }
            if (!text) open();
            return;
          }
          if (d.kind(node) !== 1) return;
          const parent = d.parent(node);
          if (d.name(node) === "br") {
            // A última de um bloco só lá está para a linha ter altura.
            let next = node;
            while (next !== block && !d.next(next)) next = d.parent(next);
            const following = next === block ? null : d.next(next);
            open();
            if (!following || isBlock(following)) line.tail = node;
            else line.units.push({ node: parent, from: placeOf(node), to: placeOf(node) + 1, letter: "\n", isText: false });
          } else if (isAtom(node)) {
            const at = placeOf(node);
            open().units.push({ node: parent, from: at, to: at + 1, letter: "\ufffc", isText: false });
          } else if (isBlock(node)) {
            line = null;
            walk(node);
            line = null;
          } else kids(node).forEach(visit);
        };
        kids(block).forEach(visit);
        if (lines.length === before) lines.push({ block, units: [], tail: null });
      };
      walk(root);
      const starts = [];
      let total = 0;
      for (const line of lines) {
        starts.push(total);
        total += line.units.length + 1;
      }
      const lineOf = (at) => {
        let low = 0;
        while (low + 1 < starts.length && starts[low + 1] <= at) low++;
        return low;
      };
      const pointIn = (line, column) => {
        const before = line.units[column - 1];
        const after = line.units[column];
        if (before?.isText) return [before.node, before.to];
        if (after) return [after.node, after.from];
        if (before) return [before.node, before.to];
        if (line.tail) return [d.parent(line.tail), placeOf(line.tail)];
        return [line.block, 0];
      };
      const point = (at) => {
        const index = lineOf(at);
        return pointIn(lines[index], at - starts[index]);
      };
      // Um sítio dito por uma etiqueta passa para dentro do filho que lá está.
      const settle = (node, offset) => {
        while (d.kind(node) === 1) {
          const all = kids(node);
          const child = all[offset] ?? all[offset - 1];
          if (!child || d.name(child) === "br" || (d.kind(child) === 1 && isAtom(child))) break;
          offset = all[offset] ? 0 : sizeOf(child);
          node = child;
        }
        return [node, offset];
      };
      const find = (node, offset) => {
        [node, offset] = settle(node, offset);
        let best = 0;
        for (let at = 0; at < total - 0; at++) {
          const [other, to] = point(at);
          if (compare(other, to, node, offset) > 0) break;
          best = at;
        }
        return best;
      };
      const read = (from, to) => {
        let out = "";
        for (let at = from; at < to; at++) {
          const index = lineOf(at);
          const unit = lines[index].units[at - starts[index]];
          out += unit ? (unit.letter === "\ufffc" ? "" : unit.letter) : "\n";
        }
        return out;
      };
      return { lines, starts, end: total - 1, lineOf, point, find, read };
    };

    const isWordy = (letter) => /[\p{L}\p{N}_]/u.test(letter);
    // Onde se vai parar a partir de `at`.
    const move = (text, at, isBack, granularity, aim) => {
      const step = isBack ? -1 : 1;
      const clamp = (place) => Math.max(0, Math.min(text.end, place));
      if (granularity === "character") return clamp(at + step);
      if (granularity === "documentboundary") return isBack ? 0 : text.end;
      if (granularity === "word") {
        const letterAt = (place) => text.read(place, place + 1);
        const next = () => (isBack ? letterAt(at - 1) : letterAt(at));
        let isIn = false;
        while (isBack ? at > 0 : at < text.end) {
          const letter = next();
          if (isWordy(letter)) isIn = true;
          else if (isIn || letter === "\n") {
            if (!isIn) at += step;
            break;
          }
          at += step;
        }
        return at;
      }
      if (granularity === "paragraphboundary" || granularity === "paragraph") {
        const index = text.lineOf(at);
        return isBack ? text.starts[index] : text.starts[index] + text.lines[index].units.length;
      }
      // Pelas linhas que se veem.
      const rectAt = (place) => d.caretRect(...text.point(place));
      const here = rectAt(at);
      if (!here) return move(text, at, isBack, "paragraphboundary");
      const isLevel = (rect, other) => rect && Math.abs(rect[1] - other[1]) < other[2] / 2;
      if (granularity === "lineboundary" || granularity === "sentenceboundary") {
        while (clamp(at + step) !== at && isLevel(rectAt(at + step), here)) at += step;
        return at;
      }
      const x = aim ?? here[0];
      let found = null;
      let row = null;
      for (let place = at + step; place >= 0 && place <= text.end; place += step) {
        const rect = rectAt(place);
        if (!rect || isLevel(rect, here)) continue;
        if (row && !isLevel(rect, row)) break;
        row = rect;
        if (found === null || Math.abs(rect[0] - x) < found[1]) found = [place, Math.abs(rect[0] - x)];
      }
      return found ? found[0] : isBack ? 0 : text.end;
    };

    // ---- Mudar o texto.

    const put = (node, offset) => selection.collapse(node, offset);
    const emptyInline = (node) => (isText(node) ? d.text(node) === "" : d.kind(node) === 1 && !isBlock(node) && !isAtom(node) && d.name(node) !== "br" && kids(node).every(emptyInline));
    const hasNothing = (block) => kids(block).every(emptyInline);
    // Um bloco vazio precisa de um `br` para se ver e se lá poder pôr o cursor.
    const keepOpen = (block) => {
      if (!hasNothing(block)) return;
      kids(block).forEach(remove);
      block.appendChild(d.create("br", ""));
    };
    const sweep = (node, host) => {
      while (node && node !== host && emptyInline(node)) {
        const parent = d.parent(node);
        remove(node);
        node = parent;
      }
    };
    // Apaga de um sítio a outro, e junta os blocos que ficarem partidos.
    const erase = (host, from, to) => {
      if (from >= to) return;
      const text = shape(host);
      const first = text.lines[text.lineOf(from)];
      const last = text.lines[text.lineOf(to)];
      // Uma linha vazia antes de outra cheia sai ela, para a de baixo não perder o aspeto.
      if (to - from === 1 && first !== last && !first.units.length && first.block !== host && !d.inside(last.block, first.block) && last.units.length) {
        let block = first.block;
        while (d.parent(block) !== host && kids(d.parent(block)).length === 1) block = d.parent(block);
        remove(block);
        const next = shape(host);
        return put(...next.point(from));
      }
      const gone = new Range();
      const [start, at] = text.point(from);
      const [end, past] = text.point(to);
      gone.setStart(start, at);
      gone.setEnd(end, past);
      gone.deleteContents();
      put(gone.startContainer, gone.startOffset);
      if (first !== last && first.block !== last.block && isConnected(last.block) && isConnected(first.block)) {
        const into = first.block;
        const out = last.block;
        if (first.tail && d.parent(first.tail)) remove(first.tail);
        const isInside = d.inside(out, into);
        let parent = d.parent(out);
        // O que só lá estava para se ver no princípio da linha volta a ser um espaço normal.
        const head = d.first(out);
        if (head && isText(head) && d.text(head)[0] === "\u00a0" && !/[ \u00a0]$/.test(into.textContent) && into.textContent) setText(head, 0, 1, " ");
        for (const child of kids(out)) insert(isInside ? parent : into, child, isInside ? out : null);
        remove(out);
        while (parent && parent !== host && !kids(parent).some((one) => !emptyInline(one))) {
          const up = d.parent(parent);
          remove(parent);
          parent = up;
        }
      }
      for (const node of [start, end]) if (isConnected(node) && emptyInline(node)) sweep(node, first.block);
      if (isConnected(first.block)) keepOpen(first.block);
      const next = shape(host);
      const [node, offset] = next.point(Math.min(from, next.end));
      // Fica-se no texto onde se apagou.
      if (isConnected(start) && isText(start) && at <= sizeOf(start) && next.find(start, at) === from) put(start, at);
      else put(node, offset);
    };
    const eraseSelection = (host) => {
      if (selection.isCollapsed) return;
      const text = shape(host);
      erase(host, text.find(range.startContainer, range.startOffset), text.find(range.endContainer, range.endOffset));
    };
    // O sítio do cursor, já no texto quando o há.
    const caret = (host) => {
      const text = shape(host);
      const at = text.find(selection.focusNode, selection.focusOffset);
      const [node, offset] = selection.focusNode && isText(selection.focusNode) ? [selection.focusNode, selection.focusOffset] : text.point(at);
      return { text, at, line: text.lines[text.lineOf(at)], node, offset };
    };
    const insertText = (host, data) => {
      eraseSelection(host);
      let { node, offset, line } = caret(host);
      if (!isText(node)) {
        const parent = node;
        const before = kids(parent)[offset] ?? null;
        node = d.create("", "");
        insert(parent, node, before);
        offset = 0;
        // O `br` que só guardava a linha deixa de ser preciso.
        if (line.tail && (!line.units.length || (line.units.at(-1).letter === "\n" && d.next(node) === line.tail))) remove(line.tail);
      }
      let added = data;
      if (!keepsSpaces(node)) {
        const text = d.text(node);
        const after = text[offset] ?? "";
        const before = text[offset - 1] ?? "";
        added = added.replace(/ {2}/g, " \u00a0");
        if (added.startsWith(" ") && (before === "" || before === " ")) added = "\u00a0" + added.slice(1);
        if (added.endsWith(" ") && (after === "" || after === " ")) added = added.slice(0, -1) + "\u00a0";
        // O espaço que não se partia volta a ser um normal quando já há letras à frente.
        if (added[0] !== " " && added[0] !== "\u00a0" && before === "\u00a0" && offset > 1 && !/[ \u00a0]/.test(text[offset - 2])) setText(node, offset - 1, 1, " ");
      }
      setText(node, offset, 0, added);
      put(node, offset + added.length);
    };
    const insertBreak = (host) => {
      eraseSelection(host);
      const spot = caret(host);
      const isLast = spot.at === spot.text.starts[spot.text.lineOf(spot.at)] + spot.line.units.length;
      let { node: parent, offset: at } = spot;
      let before;
      if (isText(parent)) {
        const text = parent;
        parent = d.parent(text);
        before = at === 0 ? text : at === sizeOf(text) ? d.next(text) : text.splitText(at);
      } else before = kids(parent)[at] ?? null;
      const br = d.create("br", "");
      insert(parent, br, before);
      // No fim de um bloco é preciso outro para a linha nova se ver.
      if (isLast && !(spot.line.tail && !spot.line.units.length) && (!before || d.name(before) !== "br")) insert(parent, d.create("br", ""), d.next(br));
      put(parent, placeOf(br) + 1);
    };
    const insertParagraph = (host) => {
      if (lower(d.get(host, "contenteditable") ?? "") === "plaintext-only") return insertBreak(host);
      eraseSelection(host);
      const spot = caret(host);
      let block = spot.line.block;
      if (d.name(block) === "pre") return insertBreak(host);
      const rest = new Range();
      if (block === host) {
        const [end, past] = spot.text.point(spot.text.starts[spot.text.lineOf(spot.at)] + spot.line.units.length);
        rest.setStart(spot.node, spot.offset);
        rest.setEnd(end, past);
        const line = d.create("div", "");
        line.append(rest.extractContents());
        keepOpen(line);
        let after = rest.startContainer;
        let before;
        if (after === host) before = kids(host)[rest.startOffset] ?? null;
        else {
          while (d.parent(after) !== host) after = d.parent(after);
          before = d.next(after);
        }
        if (before && d.name(before) === "br" && !isBlock(before)) remove(before), (before = kids(host)[rest.startOffset] ?? null);
        if (spot.at === spot.text.starts[spot.text.lineOf(spot.at)]) insert(host, d.create("br", ""), before);
        insert(host, line, before);
        return put(line, 0);
      }
      const isEmpty = !spot.line.units.length;
      // Enter num ponto vazio de uma lista sai dela.
      if (isEmpty && d.name(block) === "li") {
        const list = d.parent(block);
        const line = d.create("p", "");
        line.appendChild(d.create("br", ""));
        insert(d.parent(list), line, d.next(list));
        remove(block);
        if (!d.first(list)) remove(list);
        return put(line, 0);
      }
      rest.setStart(spot.node, spot.offset);
      rest.setEnd(block, kids(block).length);
      const tail = rest.extractContents();
      const isHeading = /^h[1-6]$/.test(d.name(block)) && [...tail.childNodes].every(emptyInline);
      const next = isHeading ? d.create("p", "") : block.cloneNode(false);
      next.removeAttribute("id");
      next.append(tail);
      for (const node of kids(next)) if (emptyInline(node) && d.kind(node) === 3) remove(node);
      keepOpen(next);
      keepOpen(block);
      insert(d.parent(block), next, d.next(block));
      let inner = next;
      while (d.first(inner) && d.name(d.first(inner)) !== "br") inner = d.first(inner);
      // O espaço que ficou no princípio da linha nova não pode desaparecer.
      if (isText(inner) && d.text(inner)[0] === " " && !keepsSpaces(inner)) setText(inner, 0, 1, "\u00a0");
      put(inner, 0);
    };
    const insertPlain = (host, data) => {
      data.split(/\r\n?|\n/).forEach((line, at) => {
        if (at) insertParagraph(host);
        if (line) insertText(host, line);
      });
    };
    const insertHTML = (host, source) => {
      eraseSelection(host);
      let all = parse(source);
      quiet(all);
      const only = all.childNodes.length === 1 && d.name(all.firstChild) === "p" ? all.firstChild : null;
      if (only) all.replaceChildren(...only.childNodes);
      const last = d.last(all);
      if (!last) return;
      const spot = caret(host);
      if (spot.line.tail && !spot.line.units.length) remove(spot.line.tail);
      const where = new Range();
      where.setStart(spot.node, Math.min(spot.offset, sizeOf(spot.node)));
      where.collapse(true);
      where.insertNode(all);
      if (isText(last)) put(last, sizeOf(last));
      else put(d.parent(last), placeOf(last) + 1);
    };
    const FORMATS = { bold: ["b", "strong"], italic: ["i", "em"], underline: ["u"], strikethrough: ["s", "strike"] };
    const formatted = (node, tags, host) => {
      for (let at = node; at && at !== host; at = d.parent(at)) if (tags.includes(d.name(at))) return at;
      return null;
    };
    const format = (host, kind) => {
      if (selection.isCollapsed) return;
      const tags = FORMATS[kind];
      const old = formatted(range.startContainer, tags, host);
      if (old) {
        const [first, last] = [d.first(old), d.last(old)];
        old.replaceWith(...old.childNodes);
        if (first) selection.setBaseAndExtent(first, 0, last, sizeOf(last));
        return;
      }
      const wrapper = d.create(tags[0], "");
      wrapper.append(range.extractContents());
      range.insertNode(wrapper);
      selection.setBaseAndExtent(wrapper, 0, wrapper, kids(wrapper).length);
    };

    // ---- O que a pessoa faz. Os programas ouvem antes, e podem dizer que não.

    // O que vai mudar, para quem pergunta.
    const targets = (host, type) => {
      let [start, from, end, to] = range.ends;
      if (range.collapsed && type.startsWith("delete")) {
        const text = shape(host);
        const at = text.find(start, from);
        const isBack = type.endsWith("Backward");
        const other = move(text, at, isBack, type.includes("Word") ? "word" : "character");
        [start, from] = text.point(Math.min(at, other));
        [end, to] = text.point(Math.max(at, other));
      }
      return [new StaticRange({ startContainer: start, startOffset: from, endContainer: end, endOffset: to })];
    };
    const inputs = (host, inputType, data, work, transfer = null) => {
      const about = { inputType, data, dataTransfer: transfer };
      const before = trusted(InputEvent, "beforeinput", about);
      const ranges = targets(host, inputType);
      Object.assign(before, about);
      hide(before, { ranges });
      if (!send(host, before)) return;
      // Quem ouviu pode ter levado a escolha para outro lado.
      if (!isThere || hostOf(selection.focusNode) !== host) return;
      work();
      const after = trusted(InputEvent, "input", { ...about, cancelable: false });
      Object.assign(after, about);
      send(host, after);
      reveal();
    };
    hide(InputEvent.prototype, { getTargetRanges() { return this.ranges ?? []; } });
    // A página anda até o cursor se ver.
    const reveal = () => {
      if (!isThere) return;
      const rect = d.caretRect(selection.focusNode, selection.focusOffset);
      if (!rect) return;
      const height = d.view()[1];
      if (rect[1] < 0) d.scroll(d.view()[2] + rect[1] - 20);
      else if (rect[1] + rect[2] > height) d.scroll(d.view()[2] + rect[1] + rect[2] - height + 20);
    };
    const remove_ = (host, isBack, granularity, inputType) => {
      inputs(host, inputType, null, () => {
        if (!selection.isCollapsed) return eraseSelection(host);
        const text = shape(host);
        const at = text.find(selection.focusNode, selection.focusOffset);
        const other = move(text, at, isBack, granularity);
        erase(host, Math.min(at, other), Math.max(at, other));
      });
    };
    const selectAll = (host) => {
      const text = shape(host);
      selection.setBaseAndExtent(...text.point(0), ...text.point(text.end));
    };
    let aim = null;
    const travel = (host, shift, isBack, granularity) => {
      const text = shape(host);
      const isPlain = !shift && !selection.isCollapsed && granularity === "character";
      let from = text.find(selection.focusNode, selection.focusOffset);
      let to;
      if (isPlain) to = text.find(...(isBack ? [range.startContainer, range.startOffset] : [range.endContainer, range.endOffset]));
      else {
        if (granularity === "line") aim ??= d.caretRect(selection.focusNode, selection.focusOffset)?.[0] ?? null;
        to = move(text, from, isBack, granularity, aim);
      }
      const [node, offset] = text.point(to);
      if (shift) selection.extend(node, offset);
      else selection.collapse(node, offset);
      reveal();
    };
    const ARROWS = { ArrowLeft: [true, "character"], ArrowRight: [false, "character"], ArrowUp: [true, "line"], ArrowDown: [false, "line"], Home: [true, "lineboundary"], End: [false, "lineboundary"] };
    // Diz se a tecla era para aqui.
    const press = (host, key, ctrl, shift) => {
      if (!ARROWS[key] || !key.startsWith("ArrowU") && !key.startsWith("ArrowD")) aim = null;
      if (ARROWS[key]) {
        let [isBack, granularity] = ARROWS[key];
        if (ctrl) granularity = key === "Home" || key === "End" ? "documentboundary" : "word";
        travel(host, shift, isBack, granularity);
      } else if (key === "Backspace") remove_(host, true, ctrl ? "word" : "character", ctrl ? "deleteWordBackward" : "deleteContentBackward");
      else if (key === "Delete") remove_(host, false, ctrl ? "word" : "character", ctrl ? "deleteWordForward" : "deleteContentForward");
      else if (ctrl) {
        if (key === "a") selectAll(host);
        else if (key === "b") inputs(host, "formatBold", null, () => format(host, "bold"));
        else if (key === "i") inputs(host, "formatItalic", null, () => format(host, "italic"));
        else return false;
      } else if (key === "Enter") {
        const isLine = shift || lower(d.get(host, "contenteditable") ?? "") === "plaintext-only";
        inputs(host, isLine ? "insertLineBreak" : "insertParagraph", null, () => (isLine ? insertBreak(host) : insertParagraph(host)));
      } else if ([...key].length === 1) inputs(host, "insertText", key, () => insertText(host, key));
      else return false;
      return true;
    };
    // O sítio das teclas: o que tem o cursor, com a escolha lá dentro.
    const typing = () => {
      const host = hostOf(d.focused());
      if (!host) return null;
      if (!isThere || hostOf(selection.focusNode) !== host) {
        const text = shape(host);
        selection.collapse(...text.point(0));
      }
      return host;
    };
    const oldKey = d.key;
    d.key = (key, ctrl, shift) => {
      if (!oldKey(key, ctrl, shift)) return false;
      const host = typing();
      return !host || !press(host, key, ctrl, shift);
    };

    class DataTransfer {
      constructor() { hide(this, { held: new Map() }); }
      get types() { return [...this.held.keys()]; }
      get files() { return []; }
      get items() { return this.types.map((type) => ({ kind: "string", type, getAsString: (work) => work(this.held.get(type)), getAsFile: () => null })); }
      getData(type) { return this.held.get(type === "text" || type === "Text" ? "text/plain" : lower(type)) ?? ""; }
      setData(type, data) { this.held.set(type === "text" || type === "Text" ? "text/plain" : lower(type), String(data)); }
      clearData(type) {
        if (type === undefined) this.held.clear();
        else this.held.delete(lower(type));
      }
      setDragImage() {}
    }
    // Copiar, cortar e colar. O navegador traz o que está copiado, e leva o que se copiar.
    const clip = (kind, text = "") => {
      const host = typing();
      const node = selection.focusNode;
      const target = (node && (isText(node) ? d.parent(node) : node)) ?? d.focused() ?? document.body;
      const data = new DataTransfer();
      if (kind === "paste") data.setData("text/plain", text);
      const event = trusted(global.ClipboardEvent, kind, {});
      event.clipboardData = data;
      const isAllowed = send(target, event);
      if (kind !== "paste") {
        const copied = isAllowed ? selection.toString() : data.getData("text/plain");
        if (copied) d.copyText(copied);
        if (isAllowed && kind === "cut" && host) inputs(host, "deleteByCut", null, () => eraseSelection(host));
      } else if (isAllowed && host) inputs(host, "insertFromPaste", null, () => insertPlain(host, text), data);
      return isAllowed;
    };
    d.clip = clip;

    const SUPPORTED = new Set("inserttext inserthtml insertparagraph insertlinebreak delete forwarddelete selectall bold italic underline strikethrough copy cut".split(" "));
    hide(Document.prototype, {
      execCommand(command, _, value) {
        const name = lower(command);
        if (!SUPPORTED.has(name)) return false;
        if (name === "copy" || name === "cut") {
          clip(name);
          return true;
        }
        const host = (isThere && hostOf(selection.focusNode)) || hostOf(d.focused());
        if (name === "selectall") {
          if (host) selectAll(host);
          else selection.selectAllChildren(document.body);
          return true;
        }
        if (!host || !isThere || hostOf(selection.focusNode) !== host) return false;
        const done = (inputType, data = null) => {
          const event = trusted(InputEvent, "input", { inputType, data, cancelable: false });
          send(host, event);
        };
        if (name === "inserttext") {
          const data = String(value ?? "");
          insertPlain(host, data);
          done("insertText", data);
        } else if (name === "inserthtml") {
          insertHTML(host, String(value ?? ""));
          done("insertHTML");
        } else if (name === "insertparagraph") {
          insertParagraph(host);
          done("insertParagraph");
        } else if (name === "insertlinebreak") {
          insertBreak(host);
          done("insertLineBreak");
        } else if (name === "delete" || name === "forwarddelete") {
          const isBack = name === "delete";
          if (!selection.isCollapsed) eraseSelection(host);
          else {
            const text = shape(host);
            const at = text.find(selection.focusNode, selection.focusOffset);
            const other = move(text, at, isBack, "character");
            erase(host, Math.min(at, other), Math.max(at, other));
          }
          done(isBack ? "deleteContentBackward" : "deleteContentForward");
        } else {
          format(host, name);
          done("format" + name[0].toUpperCase() + name.slice(1).replace("through", "Through"));
        }
        return true;
      },
      queryCommandSupported(command) { return SUPPORTED.has(lower(command)); },
      queryCommandEnabled(command) { return SUPPORTED.has(lower(command)) && isThere && hostOf(selection.focusNode) !== null; },
      queryCommandState(command) {
        const tags = FORMATS[lower(command)];
        return !!tags && isThere && formatted(selection.focusNode, tags, hostOf(selection.focusNode)) !== null;
      },
      queryCommandValue() { return ""; },
      caretRangeFromPoint(x, y) {
        const hit = d.at(x, y);
        const at = hit && d.caretAt(x, y, hit);
        if (!at) return null;
        const made = new Range();
        made.setStart(...at);
        made.collapse(true);
        return made;
      },
      caretPositionFromPoint(x, y) {
        const made = this.caretRangeFromPoint(x, y);
        return made && { offsetNode: made.startContainer, offset: made.startOffset, getClientRect: () => made.getBoundingClientRect() };
      },
    });

    // ---- O rato e o cursor.

    // Onde se carregou para começar a escolher, e quantas vezes seguidas.
    let drag = null;
    let lastDown = [0, 0, 0, 0];
    const oldDown = d.down;
    d.down = (hit, x, y) => {
      const isAllowed = oldDown(hit, x, y);
      drag = null;
      if (!isAllowed || !isConnected(hit)) return isAllowed;
      const element = isText(hit) ? d.parent(hit) : hit;
      const host = hostOf(element);
      if (!host) return isAllowed;
      const text = shape(host);
      const found = d.caretAt(x, y, element);
      const at = found ? text.find(...found) : text.end;
      const [time, atX, atY, count] = lastDown;
      const times = now() - time < 400 && Math.abs(atX - x) < 4 && Math.abs(atY - y) < 4 ? count + 1 : 1;
      lastDown = [now(), x, y, times];
      aim = null;
      if (times === 1) {
        selection.collapse(...(found && text.find(...found) === at && isText(found[0]) ? found : text.point(at)));
        drag = host;
      } else {
        const kind = times === 2 ? "word" : "paragraph";
        const from = times === 2 ? (isWordy(text.read(at - 1, at)) ? move(text, at, true, kind) : at) : move(text, at, true, kind);
        const to = times === 2 ? (isWordy(text.read(at, at + 1)) ? move(text, at, false, kind) : at) : move(text, at, false, kind);
        selection.setBaseAndExtent(...text.point(from), ...text.point(to));
      }
      // O navegador não escolhe texto por sua conta.
      return false;
    };
    const oldPoint = d.point;
    d.point = (node, x, y) => {
      oldPoint(node, x, y);
      if (!drag || !isConnected(drag) || !isThere) return;
      const found = d.caretAt(x, y, drag);
      if (found && (found[0] !== selection.focusNode || found[1] !== selection.focusOffset)) selection.extend(...found);
    };
    const oldUp = d.up;
    d.up = (node, x, y) => {
      drag = null;
      return oldUp(node, x, y);
    };
    // Quem ganha o cursor sem dizer onde fica com ele no princípio.
    const listen = EventTarget.prototype.addEventListener;
    d.watchFocus = () => {
      listen.call(document, "focus", ({ target }) => {
        if (!d.isNode(target) || hostOf(target) !== target) return;
        if (isThere && d.inside(selection.focusNode, target)) return paint();
        const text = shape(target);
        selection.collapse(...text.point(0));
      }, true);
      listen.call(document, "blur", paint, true);
    };
    // Quem escreve por fora da página (o terminal) começa com tudo escolhido.
    d.rewrite = (node) => {
      d.enter(node);
      const host = hostOf(node);
      if (host) selectAll(host);
    };

    return { Range, StaticRange, Selection, selection, DataTransfer };
  })();
