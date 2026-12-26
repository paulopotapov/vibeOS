
  // ---- As animações que os programas pedem. O relógio de cada uma está aqui; o aspeto das
  // coisas a meio do caminho decide-se do lado de fora, que recebe os passos e as horas.

  // O tempo da página não anda enquanto um programa corre.
  const lead = now() - d.frame();
  const moment = () => d.frame() + lead - started;
  class AnimationTimeline {
    get currentTime() { return moment(); }
    get duration() { return null; }
  }
  class DocumentTimeline extends AnimationTimeline {}
  const usualTimeline = new DocumentTimeline();
  const AnimationPlaybackEvent = kindOfEvent("AnimationPlaybackEvent", { currentTime: null, timelineTime: null });

  const camel = (name) => (name === "float" ? "cssFloat" : name.startsWith("--") ? name : name.replace(/^-(?=webkit)/, "").replace(/-([a-z])/g, (_, letter) => letter.toUpperCase()));
  const readEase = (value) => {
    const text = lower(value).trim();
    if (d.ease(text, 0) === null) throw new TypeError(`'${value}' is not a valid value for easing`);
    return text;
  };
  const oneOf = (value, all, name) => {
    if (!all.includes(value)) throw new TypeError(`The provided value '${value}' is not a valid enum value of type ${name}.`);
    return value;
  };
  const MIXES = ["replace", "add", "accumulate"];
  const NOT_RULES = new Set(["offset", "easing", "composite", "computedOffset"]);
  const rulesOf = (step) => Object.keys(step).filter((name) => !NOT_RULES.has(name)).sort();
  const toRule = (name) => (name === "cssOffset" ? "offset" : dashed(name));
  const readOffset = (value) => {
    if (value === null || value === undefined) return null;
    value = Number(value);
    if (!(value >= 0 && value <= 1)) throw new TypeError("Offsets must be null or in the range [0,1].");
    return value;
  };
  const listFrom = (value) => (typeof value === "object" && value !== null && value[Symbol.iterator] ? [...value] : [value]);
  // As alturas que ninguém disse ficam à mesma distância umas das outras.
  const spread = (steps) => {
    steps.forEach((step) => { step.computedOffset = step.offset; });
    if (!steps.length) return;
    steps.at(-1).computedOffset ??= 1;
    steps[0].computedOffset ??= 0;
    let last = 0;
    for (let at = 1; at < steps.length; at++) {
      if (steps[at].computedOffset === null) continue;
      const [from, to] = [steps[last].computedOffset, steps[at].computedOffset];
      for (let inner = last + 1; inner < at; inner++) steps[inner].computedOffset = from + ((to - from) * (inner - last)) / (at - last);
      last = at;
    }
  };
  // Os passos vêm numa lista de passos, ou num objeto com uma lista para cada propriedade.
  const readSteps = (given) => {
    if (given === null || given === undefined) return [];
    if (typeof given !== "object") throw new TypeError("Keyframes must be an object, or null or undefined");
    let steps = [];
    if (typeof given[Symbol.iterator] === "function") {
      for (const one of given) {
        if (typeof one !== "object" && one !== undefined) throw new TypeError("Keyframes must be objects, or null or undefined");
        const step = { offset: readOffset(one?.offset), computedOffset: null, easing: String(one?.easing ?? "linear"), composite: one?.composite ?? "auto", rules: new Map() };
        for (const name of one ? rulesOf(one) : []) step.rules.set(toRule(name), String(one[name]));
        steps.push(step);
      }
      const known = steps.map((step) => step.offset).filter((offset) => offset !== null);
      if (known.some((offset, at) => offset < known[at - 1])) throw new TypeError("Offsets must be monotonically non-decreasing.");
      spread(steps);
    } else {
      const places = new Map();
      for (const name of rulesOf(given)) {
        const values = listFrom(given[name]);
        values.forEach((value, at) => {
          const place = values.length > 1 ? at / (values.length - 1) : 1;
          if (!places.has(place)) places.set(place, { offset: null, computedOffset: place, easing: "linear", composite: "auto", rules: new Map() });
          places.get(place).rules.set(toRule(name), String(value));
        });
      }
      steps = [...places.values()].sort((a, b) => a.computedOffset - b.computedOffset);
      const offsets = given.offset === undefined ? [] : listFrom(given.offset).map(readOffset);
      if (offsets.length) {
        steps.forEach((step, at) => { step.offset = offsets[at] ?? null; });
        const known = steps.map((step) => step.offset).filter((offset) => offset !== null);
        if (known.some((offset, at) => offset < known[at - 1])) throw new TypeError("Offsets must be monotonically non-decreasing.");
        spread(steps);
      }
      const eases = given.easing === undefined ? [] : listFrom(given.easing);
      const mixes = given.composite === undefined ? [] : listFrom(given.composite);
      steps.forEach((step, at) => {
        if (eases.length) step.easing = String(eases[at % eases.length]);
        if (mixes.length) step.composite = mixes[at % mixes.length];
      });
    }
    for (const step of steps) {
      step.easing = readEase(step.easing);
      if (step.composite !== "auto") oneOf(step.composite, MIXES, "CompositeOperationOrAuto");
    }
    return steps;
  };

  const FILLS = ["none", "forwards", "backwards", "both", "auto"];
  const DIRECTIONS = ["normal", "reverse", "alternate", "alternate-reverse"];
  const usualTiming = { delay: 0, direction: "normal", duration: "auto", easing: "linear", endDelay: 0, fill: "auto", iterationStart: 0, iterations: 1 };
  const readTiming = (old, given) => {
    if (given === undefined || given === null) return old;
    if (typeof given === "number") given = { duration: given };
    if (typeof given !== "object") return old;
    const timing = { ...old };
    const number = (name, least) => {
      if (given[name] === undefined) return;
      const value = Number(given[name]);
      if (Number.isNaN(value) || (name !== "iterations" && !Number.isFinite(value))) throw new TypeError(`Failed to read the '${name}' property: The provided double value is non-finite.`);
      if (value < least) throw new TypeError(`${name} must be non-negative.`);
      timing[name] = value;
    };
    number("delay", -Infinity);
    number("endDelay", -Infinity);
    number("iterationStart", 0);
    number("iterations", 0);
    if (given.duration !== undefined) {
      const { duration } = given;
      if (typeof duration === "string" ? duration !== "auto" : !(Number(duration) >= 0)) throw new TypeError("duration must be non-negative or auto.");
      timing.duration = typeof duration === "string" ? duration : Number(duration);
    }
    if (given.fill !== undefined) timing.fill = oneOf(String(given.fill), FILLS, "FillMode");
    if (given.direction !== undefined) timing.direction = oneOf(String(given.direction), DIRECTIONS, "PlaybackDirection");
    if (given.easing !== undefined) timing.easing = readEase(given.easing);
    return timing;
  };
  const spanOf = ({ duration, iterations }) => (duration === "auto" || duration === 0 || iterations === 0 ? 0 : duration * iterations);
  const endOf = (effect) => {
    if (!effect) return 0;
    const timing = own(effect).timing;
    return Math.max(timing.delay + spanOf(timing) + timing.endDelay, 0);
  };
  const packed = ({ delay, endDelay, duration, iterations, iterationStart, direction, fill, easing }) =>
    [delay, endDelay, duration === "auto" ? 0 : duration, iterations, iterationStart, direction, fill === "auto" ? "none" : fill, easing];

  // De cada efeito guarda-se como corre, os passos, a quem se faz e que animação o leva.
  const PARTS = { "::before": 1, "::after": 2, ":before": 1, ":after": 2 };
  class AnimationEffect {
    getTiming() { return { ...own(this).timing }; }
    getComputedTiming() {
      const { timing, animation } = own(this);
      const local = animation ? animation.currentTime : null;
      const [, progress, turn] = local === null ? [0, null, 0] : d.spot(packed(timing), local, animation.playbackRate < 0);
      return {
        ...timing, fill: timing.fill === "auto" ? "none" : timing.fill, duration: timing.duration === "auto" ? 0 : timing.duration,
        activeDuration: spanOf(timing), currentIteration: progress === null ? null : turn, endTime: endOf(this), localTime: local, progress,
      };
    }
    updateTiming(given) {
      const mine = own(this);
      mine.timing = readTiming(mine.timing, given);
      if (mine.animation) renew(mine.animation);
    }
  }
  class KeyframeEffect extends AnimationEffect {
    constructor(target, steps, options) {
      super();
      const mine = own(this);
      if (target instanceof KeyframeEffect) return void assign(mine, { ...own(target), animation: null });
      if (target !== null && !(d.isNode(target) && d.kind(target) === 1)) throw new TypeError("Failed to construct 'KeyframeEffect': parameter 1 is not of type 'Element'.");
      const pseudo = options?.pseudoElement ?? null;
      if (pseudo !== null && !/^::?[a-z-]+(\(.*\))?$/.test(pseudo)) throw failure("SyntaxError", `'${pseudo}' is not a valid pseudo-element.`);
      assign(mine, { target, pseudo, composite: oneOf(options?.composite ?? "replace", MIXES, "CompositeOperation"), steps: readSteps(steps), timing: readTiming(usualTiming, options), animation: null, isNew: true });
    }
    get target() { return own(this).target; }
    set target(target) { this.#change({ target }); }
    get pseudoElement() { return own(this).pseudo; }
    set pseudoElement(pseudo) { this.#change({ pseudo }); }
    get composite() { return own(this).composite; }
    set composite(composite) { this.#change({ composite: oneOf(composite, MIXES, "CompositeOperation") }); }
    get iterationComposite() { return "replace"; }
    getKeyframes() {
      return own(this).steps.map(({ offset, computedOffset, easing, composite, rules }) => {
        const step = { offset, computedOffset, easing, composite };
        for (const [name, value] of rules) step[name === "offset" ? "cssOffset" : camel(name)] = value;
        return step;
      });
    }
    setKeyframes(steps) { this.#change({ steps: readSteps(steps) }); }
    #change(news) {
      const mine = own(this);
      if (mine.animation) hideAway(mine.animation);
      assign(mine, news, { isNew: true });
      if (mine.animation) renew(mine.animation);
    }
  }

  // O que se tem de fazer assim que se puder, tudo de uma vez: a página só se arruma no fim.
  let errands = [];
  const soon = (work) => {
    errands.push(work);
    if (errands.length > 1) return;
    later(() => {
      const all = errands;
      errands = [];
      for (const work of all) {
        try { work(); } catch (thrown) { say(thrown); }
      }
    });
  };
  // As que estão a andar, com a hora a que acabam. Há um só temporizador para todas, e as que
  // acabam quase ao mesmo tempo vão juntas.
  const moving = new Map();
  let [alarm, alarmAt] = [0, Infinity];
  const setAlarm = (at) => {
    if (at >= alarmAt) return;
    cancel(alarm);
    alarmAt = at;
    alarm = later(ring, Math.ceil((at - started) / FRAME) * FRAME + started - now());
  };
  const ring = () => {
    alarmAt = Infinity;
    let next = Infinity;
    const over = [];
    for (const [animation, at] of moving) {
      if (at <= now()) over.push(animation);
      else next = Math.min(next, at);
    }
    for (const animation of over) moving.delete(animation);
    for (const animation of over) renew(animation);
    setAlarm(next);
  };

  let lastAnimation = 0;
  const animations = new Map();
  const promised = () => {
    const made = Promise.withResolvers();
    // Quem não quis saber dela não tem de ouvir que foi cancelada.
    made.promise.catch(nothing);
    made.isDone = false;
    return made;
  };
  // Deixa de se ver.
  const hideAway = (animation) => {
    const mine = own(animation);
    if (mine.isDrawn) d.unact(mine.number);
    mine.isDrawn = false;
    animations.delete(mine.number);
  };
  const renew = (animation) => own(animation).update(false, false);

  class Animation extends EventTarget {
    #id = "";
    #effect = null;
    #timeline;
    #start = null;
    #hold = null;
    #before = null;
    #rate = 1;
    #nextRate = null;
    // O que se pediu e ainda não se fez: "play" ou "pause".
    #task = null;
    #ready = promised();
    #finished = promised();
    #isRemoved = false;
    #isKept = false;
    constructor(effect = null, timeline = usualTimeline) {
      super();
      this.#timeline = timeline;
      this.#ready.resolve(this);
      assign(own(this), {
        number: ++lastAnimation,
        update: (didSeek, isNow) => this.#update(didSeek, isNow),
        adopt: (start, hold) => { [this.#start, this.#hold] = [start, hold]; },
        remove: () => this.#remove(),
      });
      this.effect = effect;
    }
    get id() { return this.#id; }
    set id(id) { this.#id = String(id); }
    get effect() { return this.#effect; }
    set effect(effect) {
      if (effect === this.#effect) return;
      if (this.#effect) {
        hideAway(this);
        own(this.#effect).animation = null;
      }
      if (effect) {
        const mine = own(effect);
        if (mine.animation) mine.animation.effect = null;
        assign(mine, { animation: this, isNew: true });
      }
      this.#effect = effect;
      this.#update(false, false);
    }
    get timeline() { return this.#timeline; }
    set timeline(timeline) {
      this.#timeline = timeline;
      this.#update(false, false);
    }
    get #now() { return this.#timeline ? this.#timeline.currentTime : null; }
    get #end() { return endOf(this.#effect); }
    get #wantedRate() { return this.#nextRate ?? this.#rate; }
    get #loose() { return this.#start === null || this.#now === null ? null : (this.#now - this.#start) * this.#rate; }
    get currentTime() { return this.#hold ?? this.#loose; }
    set currentTime(time) {
      if (time === null || time === undefined) {
        if (this.currentTime !== null) throw new TypeError("currentTime may not be changed from resolved to unresolved");
        return;
      }
      time = Number(time);
      if (!Number.isFinite(time)) throw new TypeError("The provided double value is non-finite.");
      this.#seek(time);
      if (this.#task === "pause") {
        this.#hold = time;
        this.#takeRate();
        this.#start = null;
        this.#settle();
      }
      this.#update(true, false);
    }
    #seek(time) {
      if (this.#hold !== null || this.#start === null || this.#now === null || this.#rate === 0) this.#hold = time;
      else this.#start = this.#now - time / this.#rate;
      if (this.#now === null) this.#start = null;
      this.#before = null;
    }
    get startTime() { return this.#start; }
    set startTime(time) {
      time = time === null || time === undefined ? null : Number(time);
      if (this.#now === null && time !== null) this.#hold = null;
      const before = this.currentTime;
      this.#takeRate();
      this.#start = time;
      if (time === null) this.#hold = before;
      else if (this.#rate !== 0) this.#hold = null;
      this.#settle();
      this.#update(true, false);
    }
    get playbackRate() { return this.#rate; }
    set playbackRate(rate) {
      rate = Number(rate);
      if (!Number.isFinite(rate)) throw new TypeError("The provided double value is non-finite.");
      this.#nextRate = null;
      const before = this.currentTime;
      this.#rate = rate;
      if (before !== null) this.currentTime = before;
    }
    updatePlaybackRate(rate) {
      const { playState } = this;
      this.#nextRate = Number(rate);
      if (this.#task) return;
      if (playState === "idle" || playState === "paused") {
        this.#takeRate();
      } else if (playState === "finished") {
        const loose = this.#loose;
        this.#start = loose === null ? null : this.#nextRate === 0 ? this.#now : this.#now - loose / this.#nextRate;
        this.#takeRate();
      } else {
        return this.#play(false);
      }
      this.#update(false, false);
    }
    get playState() {
      const time = this.currentTime;
      const rate = this.#wantedRate;
      if (time === null && this.#start === null && !this.#task) return "idle";
      if (this.#task === "pause" || (this.#start === null && this.#task !== "play")) return "paused";
      return time !== null && ((rate > 0 && time >= this.#end) || (rate < 0 && time <= 0)) ? "finished" : "running";
    }
    get pending() { return this.#task !== null; }
    get replaceState() { return this.#isRemoved ? "removed" : this.#isKept ? "persisted" : "active"; }
    get ready() { return this.#ready.promise; }
    get finished() { return this.#finished.promise; }
    #takeRate() {
      this.#rate = this.#wantedRate;
      this.#nextRate = null;
    }
    // O que estava à espera já se fez.
    #settle() {
      if (this.#task === null) return;
      this.#task = null;
      this.#ready.resolve(this);
    }
    #ask(task) {
      if (this.#task === null) this.#ready = promised();
      this.#task = task;
      soon(() => {
        if (this.#task !== task || this.#now === null) return;
        const time = this.#now;
        if (task === "play") {
          if (this.#hold !== null) {
            this.#takeRate();
            this.#start = this.#rate === 0 ? time : time - this.#hold / this.#rate;
            if (this.#rate !== 0) this.#hold = null;
          } else if (this.#start !== null && this.#nextRate !== null) {
            const at = (time - this.#start) * this.#rate;
            this.#takeRate();
            this.#start = this.#rate === 0 ? time : time - at / this.#rate;
            this.#hold = this.#rate === 0 ? at : null;
          }
        } else {
          if (this.#start !== null && this.#hold === null) this.#hold = (time - this.#start) * this.#rate;
          this.#takeRate();
          this.#start = null;
        }
        this.#settle();
        this.#update(false, false);
      });
      this.#update(false, false);
    }
    play() { this.#play(true); }
    #play(rewinds) {
      const [time, end, rate] = [this.currentTime, this.#end, this.#wantedRate];
      let seek = null;
      if (rewinds && rate >= 0 && (time === null || time < 0 || time >= end)) seek = 0;
      else if (rewinds && rate < 0 && (time === null || time <= 0 || time > end)) {
        if (end === Infinity) throw failure("InvalidStateError", "Failed to execute 'play' on 'Animation': Cannot play reversed Animation with infinite target effect end.");
        seek = end;
      } else if (rate === 0 && time === null) seek = 0;
      if (seek !== null) this.#hold = seek;
      else if (this.#hold === null && this.#task !== "pause" && this.#nextRate === null) return;
      if (this.#hold !== null) this.#start = null;
      this.#before = null;
      this.#ask("play");
    }
    pause() {
      if (this.#task === "pause" || this.playState === "paused") return;
      if (this.currentTime === null) {
        if (this.#wantedRate < 0 && this.#end === Infinity) throw failure("InvalidStateError", "Failed to execute 'pause' on 'Animation': Cannot play reversed Animation with infinite target effect end.");
        this.#hold = this.#wantedRate >= 0 ? 0 : this.#end;
      }
      this.#ask("pause");
    }
    reverse() {
      if (!this.#timeline) throw failure("InvalidStateError", "Failed to execute 'reverse' on 'Animation': Cannot reverse an animation with no active timeline");
      const old = this.#nextRate;
      this.#nextRate = -this.#wantedRate;
      try {
        this.#play(true);
      } catch (thrown) {
        this.#nextRate = old;
        throw thrown;
      }
    }
    finish() {
      const rate = this.#wantedRate;
      if (rate === 0) throw failure("InvalidStateError", "Failed to execute 'finish' on 'Animation': Cannot finish Animation with a playbackRate of 0.");
      if (rate > 0 && this.#end === Infinity) throw failure("InvalidStateError", "Failed to execute 'finish' on 'Animation': Cannot finish Animation with an infinite target effect end.");
      this.#takeRate();
      const limit = rate > 0 ? this.#end : 0;
      this.#seek(limit);
      const time = this.#now;
      if (this.#start === null && time !== null) this.#start = time - limit / rate;
      if (this.#task && this.#start !== null) {
        if (this.#task === "pause") this.#hold = null;
        this.#settle();
      }
      this.#update(true, true);
    }
    cancel() {
      if (this.playState !== "idle") {
        const stopped = failure("AbortError", "The user aborted a request.");
        if (this.#task) {
          this.#task = null;
          this.#takeRate();
          this.#ready.reject(stopped);
          this.#ready = promised();
          this.#ready.resolve(this);
        }
        this.#finished.reject(stopped);
        this.#finished = promised();
        const timelineTime = this.#now;
        soon(() => send(this, trusted(AnimationPlaybackEvent, "cancel", { bubbles: false, cancelable: false, currentTime: null, timelineTime })));
      }
      this.#hold = this.#start = null;
      this.#update(false, false);
    }
    persist() { this.#isKept = true; }
    #remove() {
      if (this.#isKept || this.#isRemoved) return;
      this.#isRemoved = true;
      hideAway(this);
      soon(() => send(this, trusted(AnimationPlaybackEvent, "remove", { bubbles: false, cancelable: false, currentTime: this.currentTime, timelineTime: this.#now })));
    }
    commitStyles() {
      const { target, steps } = own(this.#effect ?? {});
      if (!target) throw failure("InvalidStateError", "Failed to execute 'commitStyles' on 'Animation': Animation's effect has no target element");
      if (!isConnected(target) || d.look(target, "display") === "none") throw failure("InvalidStateError", "Failed to execute 'commitStyles' on 'Animation': Target element is not rendered.");
      const names = new Set(steps.flatMap(({ rules }) => [...rules.keys()]));
      const values = [...names].map((name) => [name, d.look(target, name)]);
      for (const [name, value] of values) if (value !== null) target.style.setProperty(name, value);
    }
    // Vê se já acabou, avisa quem estava à espera, e passa tudo a quem pinta.
    #update(didSeek, isNow) {
      const [now, end] = [this.#now, this.#end];
      const time = didSeek ? this.currentTime : this.#loose;
      if (time !== null && this.#start !== null && !this.#task) {
        if (this.#rate > 0 && time >= end) this.#hold = didSeek ? time : this.#before === null ? end : Math.max(this.#before, end);
        else if (this.#rate < 0 && time <= 0) this.#hold = didSeek ? time : this.#before === null ? 0 : Math.min(this.#before, 0);
        else if (this.#rate !== 0) {
          if (didSeek && this.#hold !== null) this.#start = now - this.#hold / this.#rate;
          this.#hold = null;
        }
      }
      this.#before = this.currentTime;
      const { playState } = this;
      if (playState !== "finished") {
        if (this.#finished.isDone) this.#finished = promised();
      } else if (!this.#finished.isDone) {
        if (isNow) this.#conclude();
        else queueMicrotask(() => { if (this.playState === "finished") this.#conclude(); });
      }
      this.#wait(playState);
      this.#draw(playState);
    }
    #conclude() {
      if (this.#finished.isDone) return;
      this.#finished.isDone = true;
      this.#finished.resolve(this);
      const [currentTime, timelineTime] = [this.currentTime, this.#now];
      soon(() => send(this, trusted(AnimationPlaybackEvent, "finish", { bubbles: false, cancelable: false, currentTime, timelineTime })));
      replaceOld(this);
    }
    // Marca a hora a que há de acabar.
    #wait(playState) {
      moving.delete(this);
      const time = this.currentTime;
      const left = playState !== "running" || this.#task || this.#rate === 0 || time === null ? Infinity : this.#rate > 0 ? (this.#end - time) / this.#rate : time / -this.#rate;
      if (!Number.isFinite(left)) return;
      const at = now() + Math.max(left, 1);
      moving.set(this, at);
      setAlarm(at);
    }
    #draw(playState) {
      const mine = own(this);
      const time = this.currentTime;
      const isRunning = playState === "running" && !this.#task && this.#hold === null;
      if (mine.wind) return mine.wind(time, !isRunning && playState !== "finished");
      const effect = this.#effect && own(this.#effect);
      const part = !effect?.target ? null : effect.pseudo === null ? 0 : PARTS[effect.pseudo] ?? null;
      const isOver = playState === "finished" && !["both", this.#rate < 0 ? "backwards" : "forwards"].includes(effect?.timing.fill);
      if (part === null || time === null || this.#isRemoved || isOver) return hideAway(this);
      const isNew = effect.isNew || !mine.isDrawn;
      const steps = isNew ? effect.steps.map(({ computedOffset, easing, rules }) => [computedOffset, easing, ...[...rules].flat()]) : null;
      d.act(mine.number, effect.target, part, steps, packed(effect.timing), time, isRunning ? this.#rate : 0);
      effect.isNew = false;
      mine.isDrawn = true;
      animations.set(mine.number, this);
    }
  }
  accessors(Animation.prototype, ["finish", "cancel", "remove"]);

  // Uma animação que acabou e ficou à vista deixa de contar quando outras, também acabadas,
  // mandam em tudo o que ela mandava. Senão, ao fim de um tempo eram aos milhares.
  const replaceOld = (animation) => {
    const { target, pseudo } = own(animation.effect ?? {});
    if (!target) return;
    const covered = new Set();
    const mine = [...animations.values()].filter((one) => one.playState === "finished" && one.effect.target === target && one.effect.pseudoElement === pseudo);
    for (const one of mine.sort((a, b) => own(b).number - own(a).number)) {
      const names = own(one.effect).steps.flatMap(({ rules }) => [...rules.keys()]);
      if (names.every((name) => covered.has(name))) own(one).remove();
      else names.forEach((name) => covered.add(name));
    }
  };

  // O que a folha de estilo põe a mexer também se pode apanhar, parar e acabar.
  class CSSAnimation extends Animation {
    get animationName() { return own(this).name; }
  }
  class CSSTransition extends Animation {
    get transitionProperty() { return own(this).name; }
  }
  const animationsOf = (node) => {
    const known = once(node, "motions", () => new Map());
    const found = d.motions(node).map(([part, isAnimation, name, at, isHeld, [delay, endDelay, duration, iterations, iterationStart, direction, fill, easing]]) => {
      const key = `${part} ${isAnimation} ${name}`;
      const old = known.get(key);
      const since = moment() - at;
      if (old && (old.playState === "paused" || Math.abs((old.startTime ?? since) - since) < 100)) return old;
      const effect = new KeyframeEffect(node, null, { pseudoElement: ["::before", "::after"][part - 1] ?? null, duration, delay, endDelay, iterations, iterationStart, direction, fill, easing });
      const animation = isAnimation ? new CSSAnimation(effect) : new CSSTransition(effect);
      const mine = own(animation);
      mine.name = name;
      mine.adopt(isHeld ? null : since, isHeld ? at : null);
      mine.wind = nothing;
      mine.update(false, false);
      mine.wind = (time, isHeld) => {
        if (time === null) known.delete(key);
        if (isConnected(node)) d.wind(node, part, name, time === null || (!isAnimation && animation.playState === "finished") ? null : time, isHeld);
      };
      known.set(key, animation);
      return animation;
    });
    const asked = [...animations.values()].filter((one) => one.effect.target === node && !(one instanceof CSSAnimation || one instanceof CSSTransition));
    return [...found.sort((a, b) => (a instanceof CSSAnimation) - (b instanceof CSSAnimation)), ...asked.sort((a, b) => own(a).number - own(b).number)];
  };
  const everyAnimation = (top) => {
    const nodes = [...(d.kind(top) === 1 ? [top] : []), ...d.select(top, "*", false)];
    const asked = new Set([...animations.values()].map((one) => one.effect.target));
    return nodes.filter((node) => asked.has(node) || d.moves(node)).flatMap(animationsOf);
  };

  hide(Element.prototype, {
    animate(steps, options) {
      const effect = new KeyframeEffect(this, steps, options);
      const animation = new Animation(effect, options?.timeline === null ? null : usualTimeline);
      if (options?.id !== undefined) animation.id = options.id;
      animation.play();
      return animation;
    },
    getAnimations(options) { return isConnected(this) ? options?.subtree ? everyAnimation(this) : animationsOf(this) : []; },
  });
  hide(Document.prototype, {
    get timeline() { return usualTimeline; },
    getAnimations() { return everyAnimation(this); },
    // Aqui muda-se logo de uma vista para a outra, e quem estava à espera fica a saber.
    startViewTransition(change) {
      const work = typeof change === "function" ? change : change?.update;
      const [updateCallbackDone, ready, finished] = [promised(), promised(), promised()];
      later(async () => {
        try {
          await work?.();
          for (const one of [updateCallbackDone, ready, finished]) one.resolve();
        } catch (thrown) {
          for (const one of [updateCallbackDone, ready, finished]) one.reject(thrown);
        }
      });
      return { updateCallbackDone: updateCallbackDone.promise, ready: ready.promise, finished: finished.promise, types: new Set(), skipTransition: nothing };
    },
  });
