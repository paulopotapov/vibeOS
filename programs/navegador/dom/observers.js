  // ---- Quem quer saber quando as coisas se veem ou mudam de tamanho.

  const watchers = new Set();
  let isLookDue = false;
  // Só se olha no quadro seguinte, uma vez, por muito que tenha mudado.
  const lookSoon = () => {
    if (isLookDue || !watchers.size) return;
    isLookDue = true;
    nextFrame(() => {
      isLookDue = false;
      // Como nos outros navegadores, quem vê tamanhos é avisado primeiro.
      for (const watcher of [...watchers].sort((a, b) => a.turn - b.turn)) watcher.look();
    });
  };
  d.observed = lookSoon;
  const watch = (watcher, isOn) => {
    if (isOn) watchers.add(watcher);
    else watchers.delete(watcher);
    d.watching(watchers.size);
  };
  const report = (work, observer, entries) => {
    if (!entries.length) return;
    try { work.call(observer, entries, observer); } catch (thrown) { say(thrown); }
  };
  class IntersectionObserver {
    #inside;
    constructor(work, options) {
      const margin = String(options?.rootMargin ?? "0px").trim().split(/\s+/);
      const sides = [margin[0], margin[1] ?? margin[0], margin[2] ?? margin[0], margin[3] ?? margin[1] ?? margin[0]];
      const thresholds = [options?.threshold ?? 0].flat().map(Number).sort((a, b) => a - b);
      if (thresholds.some((one) => !(one >= 0 && one <= 1))) throw new RangeError("Threshold values must be numbers between 0 and 1");
      const root = options?.root ?? null;
      assign(this, { root, rootMargin: sides.join(" "), thresholds });
      const targets = new Map();
      const measure = (target) => {
        const element = root && root !== document ? root : null;
        let [left, top, right, bottom] = [0, 0, ...d.view().slice(0, 2)];
        if (element) ({ left, top, right, bottom } = element.getBoundingClientRect());
        const [above, after, below, before] = sides.map((side, at) => (parseFloat(side) || 0) * (side.endsWith("%") ? (at % 2 ? right - left : bottom - top) / 100 : 1));
        const bounds = new DOMRect(left - before, top - above, right - left + before + after, bottom - top + above + below);
        const place = target.getBoundingClientRect();
        let x = Math.max(place.left, bounds.left), y = Math.max(place.top, bounds.top);
        let x2 = Math.min(place.right, bounds.right), y2 = Math.min(place.bottom, bounds.bottom);
        // As caixas que deslizam pelo meio também cortam.
        const clip = d.clips(target, element);
        if (clip) [x, y, x2, y2] = [Math.max(x, clip[0]), Math.max(y, clip[1]), Math.min(x2, clip[0] + clip[2]), Math.min(y2, clip[1] + clip[3])];
        const isIntersecting = x2 >= x && y2 >= y && d.box(target) !== null && (!element || element.contains(target));
        const shown = isIntersecting ? new DOMRect(x, y, x2 - x, y2 - y) : new DOMRect(0, 0, 0, 0);
        const area = place.width * place.height;
        const ratio = !isIntersecting ? 0 : area ? Math.min(1, (shown.width * shown.height) / area) : 1;
        return { time: now() - started, target, isIntersecting, intersectionRatio: ratio, boundingClientRect: place, intersectionRect: shown, rootBounds: bounds };
      };
      this.#inside = {
        turn: 1,
        targets,
        look: () => {
          const entries = [];
          for (const [target, old] of targets) {
            const entry = measure(target);
            const step = entry.isIntersecting ? thresholds.filter((one) => one <= entry.intersectionRatio).length : -1;
            if (step === old) continue;
            targets.set(target, step);
            entries.push(entry);
          }
          report(work, this, entries);
        },
      };
    }
    observe(target) {
      if (!d.isNode(target)) throw new TypeError("Failed to execute 'observe' on 'IntersectionObserver': parameter 1 is not of type 'Element'.");
      if (this.#inside.targets.has(target)) return;
      this.#inside.targets.set(target, null);
      watch(this.#inside, true);
      lookSoon();
    }
    unobserve(target) {
      this.#inside.targets.delete(target);
      if (!this.#inside.targets.size) watch(this.#inside, false);
    }
    disconnect() {
      this.#inside.targets.clear();
      watch(this.#inside, false);
    }
    takeRecords() { return []; }
  }
  class ResizeObserver {
    #inside;
    constructor(work) {
      const targets = new Map();
      this.#inside = {
        turn: 0,
        targets,
        look: () => {
          const entries = [];
          for (const [target, old] of targets) {
            const [, , , , wide, tall] = d.metrics(target);
            const side = (name) => parseFloat(d.look(target, "padding-" + name)) || 0;
            const [top, left] = [side("top"), side("left")];
            const width = Math.max(0, wide - left - side("right")), height = Math.max(0, tall - top - side("bottom"));
            const place = target.getBoundingClientRect();
            const seen = old.box === "border-box" ? `${place.width} ${place.height}` : `${width} ${height}`;
            if (seen === old.seen) continue;
            old.seen = seen;
            const size = (inlineSize, blockSize) => [{ inlineSize, blockSize }];
            entries.push({ target, contentRect: new DOMRect(left, top, width, height), borderBoxSize: size(place.width, place.height), contentBoxSize: size(width, height), devicePixelContentBoxSize: size(width, height) });
          }
          report(work, this, entries);
        },
      };
    }
    observe(target, options) {
      if (!d.isNode(target)) throw new TypeError("Failed to execute 'observe' on 'ResizeObserver': parameter 1 is not of type 'Element'.");
      this.#inside.targets.set(target, { box: options?.box, seen: null });
      watch(this.#inside, true);
      lookSoon();
    }
    unobserve(target) {
      this.#inside.targets.delete(target);
      if (!this.#inside.targets.size) watch(this.#inside, false);
    }
    disconnect() {
      this.#inside.targets.clear();
      watch(this.#inside, false);
    }
  }
