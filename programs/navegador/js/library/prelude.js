// O que é mais fácil escrever em JavaScript do que em Rust. Corre antes da página.
(function (global) {
  "use strict";
  const hide = (object, methods) => {
    for (const name of Reflect.ownKeys(methods)) {
      const property = Object.getOwnPropertyDescriptor(methods, name);
      property.enumerable = false;
      Object.defineProperty(object, name, property);
    }
  };

  // Promessas.
  const gather = (promises, each, finish) => new Promise((resolve, reject) => {
    const results = [];
    let left = 1;
    let at = 0;
    const done = () => { if (--left === 0) finish(results, resolve, reject); };
    for (const item of promises) {
      const place = at++;
      left++;
      results.push(undefined);
      each(Promise.resolve(item), (value) => { results[place] = value; done(); }, resolve, reject);
    }
    done();
  });
  hide(Promise, {
    all: (promises) => gather(promises, (promise, keep, _, reject) => promise.then(keep, reject), (all, resolve) => resolve(all)),
    allSettled: (promises) => gather(
      promises,
      (promise, keep) => promise.then((value) => keep({ status: "fulfilled", value }), (reason) => keep({ status: "rejected", reason })),
      (all, resolve) => resolve(all),
    ),
    any: (promises) => gather(
      promises,
      (promise, keep, resolve) => promise.then(resolve, keep),
      (all, _, reject) => reject(new AggregateError(all, "All promises were rejected")),
    ),
    race: (promises) => new Promise((resolve, reject) => {
      for (const item of promises) Promise.resolve(item).then(resolve, reject);
    }),
    withResolvers() {
      let resolve, reject;
      const promise = new Promise((keep, fail) => { resolve = keep; reject = fail; });
      return { promise, resolve, reject };
    },
    try: (work, ...rest) => new Promise((resolve) => resolve(work(...rest))),
  });
  hide(Promise.prototype, {
    catch(broken) { return this.then(undefined, broken); },
    finally(work) {
      if (typeof work !== "function") return this.then(work, work);
      return this.then(
        (value) => Promise.resolve(work()).then(() => value),
        (reason) => Promise.resolve(work()).then(() => { throw reason; }),
      );
    },
  });

  // Os iteradores também têm `map`, `filter` e companhia.
  const IteratorPrototype = Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]()));
  function Iterator() {}
  Object.defineProperty(Iterator, "prototype", { value: IteratorPrototype });
  hide(global, { Iterator });
  hide(Iterator, { from: (source) => (function* () { yield* source[Symbol.iterator] ? source : { [Symbol.iterator]: () => source }; })() });
  hide(IteratorPrototype, {
    constructor: Iterator,
    *map(change) { let at = 0; for (const value of this) yield change(value, at++); },
    *filter(test) { let at = 0; for (const value of this) if (test(value, at++)) yield value; },
    *take(count) { if (count > 0) for (const value of this) { yield value; if (--count <= 0) return; } },
    *drop(count) { for (const value of this) if (count-- <= 0) yield value; },
    *flatMap(change) { let at = 0; for (const value of this) yield* change(value, at++); },
    toArray() { return [...this]; },
    forEach(work) { let at = 0; for (const value of this) work(value, at++); },
    some(test) { let at = 0; for (const value of this) if (test(value, at++)) return true; return false; },
    every(test) { let at = 0; for (const value of this) if (!test(value, at++)) return false; return true; },
    find(test) { let at = 0; for (const value of this) if (test(value, at++)) return value; },
    reduce(join, ...start) {
      let has = start.length > 0, total = start[0], at = 0;
      for (const value of this) {
        total = has ? join(total, value, at) : value;
        has = true;
        at++;
      }
      if (!has) throw new TypeError("Reduce of empty iterator with no initial value");
      return total;
    },
  });
  hide(Array, {
    async fromAsync(source, change) {
      const all = [];
      const isList = source[Symbol.asyncIterator] || source[Symbol.iterator];
      for await (const value of isList ? source : Array.from(source)) all.push(change ? await change(value, all.length) : value);
      return all;
    },
  });

  // Conjuntos.
  hide(Set.prototype, {
    union(other) { return new Set([...this, ...other.keys()]); },
    intersection(other) { return new Set([...this].filter((value) => other.has(value))); },
    difference(other) { return new Set([...this].filter((value) => !other.has(value))); },
    symmetricDifference(other) { return new Set([...this.difference(other), ...[...other.keys()].filter((value) => !this.has(value))]); },
    isSubsetOf(other) { return [...this].every((value) => other.has(value)); },
    isSupersetOf(other) { return [...other.keys()].every((value) => this.has(value)); },
    isDisjointFrom(other) { return ![...this].some((value) => other.has(value)); },
  });
  hide(Map, {
    groupBy(source, group) {
      const map = new Map();
      let at = 0;
      for (const value of source) {
        const key = group(value, at++);
        map.has(key) ? map.get(key).push(value) : map.set(key, [value]);
      }
      return map;
    },
  });

  // O que se usa para largar coisas com `using`.
  for (const name of ["dispose", "asyncDispose"]) {
    if (!Symbol[name]) Object.defineProperty(Symbol, name, { value: Symbol.for("Symbol." + name) });
  }

  // O que `using` junta: larga-se pela ordem contrária, e um erro não apaga o outro.
  if (!globalThis.SuppressedError) {
    hide(globalThis, { SuppressedError: class SuppressedError extends Error {
      constructor(error, suppressed, message) { super(message); hide(this, { error, suppressed }); }
    } });
    hide(SuppressedError.prototype, { name: "SuppressedError" });
  }
  hide(globalThis, { __using() {
    const list = [];
    let failed = false, error;
    const add = (next) => { error = failed ? new SuppressedError(next, error) : next; failed = true; };
    const last = () => { if (failed) throw error; };
    return {
      use(value, isAsync) {
        if (value === null || value === undefined) { if (isAsync) list.push([value, () => {}]); return value; }
        const method = (isAsync && value[Symbol.asyncDispose]) || value[Symbol.dispose];
        if (typeof method !== "function") throw new TypeError("Symbol(Symbol.dispose) is not a function");
        list.push([value, method, isAsync]);
        return value;
      },
      fail: add,
      end() {
        const step = () => {
          while (list.length) {
            const [value, method, isAsync] = list.pop();
            try {
              const result = method.call(value);
              if (isAsync) return Promise.resolve(result).then(step, (e) => { add(e); return step(); });
            } catch (e) { add(e); }
          }
          last();
        };
        return step();
      },
    };
  } });

  hide(Math, { f16round(number) { return new Float16Array([+number])[0]; } });

  hide(Error, { isError(value) { return Object.prototype.toString.call(value) === "[object Error]" && value instanceof Error; } });
  hide(RegExp, {
    escape(text) {
      if (typeof text !== "string") throw new TypeError("RegExp.escape: input is not a string");
      const hex = (code) => code < 256 ? "\\x" + code.toString(16).padStart(2, "0") : "\\u" + code.toString(16).padStart(4, "0");
      return Array.from(text, (letter, at) => {
        if (at === 0 && /[0-9a-zA-Z]/.test(letter)) return hex(letter.charCodeAt(0));
        if ("^$\\.*+?()[]{}|/".includes(letter)) return "\\" + letter;
        const control = "\t\n\v\f\r".indexOf(letter);
        if (control >= 0) return "\\" + "tnvfr"[control];
        if (",-=<>#&!%:;@~'`\"".includes(letter) || /\s/.test(letter)) return hex(letter.charCodeAt(0));
        return letter;
      }).join("");
    },
  });
  for (const Kind of [Map, WeakMap]) {
    hide(Kind.prototype, {
      getOrInsert(key, value) { if (this.has(key)) return this.get(key); this.set(key, value); return value; },
      getOrInsertComputed(key, make) { if (this.has(key)) return this.get(key); const value = make(key); this.set(key, value); return value; },
    });
  }
  hide(DataView.prototype, {
    getBigUint64(at, little) {
      const first = this.getUint32(at, little), second = this.getUint32(at + 4, little);
      const [low, high] = little ? [first, second] : [second, first];
      return BigInt(high) << 32n | BigInt(low);
    },
    getBigInt64(at, little) { return BigInt.asIntN(64, this.getBigUint64(at, little)); },
    setBigUint64(at, value, little) {
      const all = BigInt.asUintN(64, value);
      const low = Number(all & 0xffffffffn), high = Number(all >> 32n);
      this.setUint32(at, little ? low : high, little);
      this.setUint32(at + 4, little ? high : low, little);
    },
    setBigInt64(at, value, little) { this.setBigUint64(at, value, little); },
  });
  // Sem outras linhas de execução ao mesmo tempo, cada conta já é indivisível.
  const change = (work) => (list, at, value) => { const old = list[at]; list[at] = work(old, value); return old; };
  hide(global, {
    Atomics: {
      add: change((old, value) => old + value), sub: change((old, value) => old - value),
      and: change((old, value) => old & value), or: change((old, value) => old | value), xor: change((old, value) => old ^ value),
      exchange: change((old, value) => value),
      load: (list, at) => list[at],
      store: (list, at, value) => (list[at] = value),
      compareExchange(list, at, wanted, value) { const old = list[at]; if (old === wanted) list[at] = value; return old; },
      notify: () => 0,
    },
  });

  // Aqui nada se deita fora à socapa: a referência fraca é forte.
  class WeakRef {
    #target;
    constructor(target) { this.#target = target; }
    deref() { return this.#target; }
  }
  class FinalizationRegistry {
    register() {}
    unregister() { return false; }
  }
  hide(global, { WeakRef, FinalizationRegistry });

  // Uma cópia inteira de um valor.
  hide(global, {
    structuredClone(value) {
      const seen = new Map();
      const copy = (value) => {
        if (typeof value === "function" || typeof value === "symbol") throw Object.assign(new Error("The value could not be cloned."), { name: "DataCloneError" });
        if (typeof value !== "object" || value === null) return value;
        if (seen.has(value)) return seen.get(value);
        const keep = (made) => { seen.set(value, made); return made; };
        if (value instanceof Date) return keep(new Date(value.getTime()));
        if (value instanceof RegExp) return keep(new RegExp(value.source, value.flags));
        if (value instanceof ArrayBuffer) return keep(value.slice(0));
        if (ArrayBuffer.isView(value)) return keep(value.slice());
        if (value instanceof Map) { const made = keep(new Map()); for (const [key, inner] of value) made.set(copy(key), copy(inner)); return made; }
        if (value instanceof Set) { const made = keep(new Set()); for (const inner of value) made.add(copy(inner)); return made; }
        if (value instanceof Error) {
          const made = keep(new value.constructor(value.message));
          if (Object.hasOwn(value, "cause")) Object.defineProperty(made, "cause", { value: copy(value.cause), writable: true, configurable: true });
          return made;
        }
        const made = keep(Array.isArray(value) ? new Array(value.length) : {});
        for (const key of Object.keys(value)) made[key] = copy(value[key]);
        return made;
      };
      return copy(value);
    },
  });

  hide(Proxy, {
    revocable(target, handler) {
      if (handler === null || typeof handler !== "object") throw new TypeError("Cannot create proxy with a non-object as target or handler");
      let inside = handler;
      // Cada armadilha é pedida na hora: depois de revogado, pedir já é um erro.
      const traps = new Proxy({}, {
        get(_, name) {
          if (inside === null) throw new TypeError(`Cannot perform '${String(name)}' on a proxy that has been revoked`);
          const trap = inside[name];
          return typeof trap === "function" ? trap.bind(inside) : trap;
        },
      });
      return { proxy: new Proxy(target, traps), revoke() { inside = null; } };
    },
  });

  // Soma sem perder casas: guarda os restos de cada passo.
  hide(Math, {
    sumPrecise(numbers) {
      const parts = [];
      let special = 0;
      let isMinusZero = true;
      for (let x of numbers) {
        if (typeof x !== "number") throw new TypeError("Math.sumPrecise needs numbers");
        if (!Object.is(x, -0)) isMinusZero = false;
        if (!Number.isFinite(x)) { special += x; continue; }
        let kept = 0;
        for (let y of parts) {
          if (Math.abs(x) < Math.abs(y)) [x, y] = [y, x];
          const high = x + y;
          const low = y - (high - x);
          if (low) parts[kept++] = low;
          x = high;
        }
        parts.length = kept;
        parts.push(x);
      }
      if (special !== 0 || Number.isNaN(special)) return special;
      return isMinusZero ? -0 : parts.reduce((sum, x) => sum + x, 0);
    },
  });

  // `Uint8Array` em base64 e em hexadecimal.
  const digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const bytesOf = (bytes) => {
    if (!(bytes instanceof Uint8Array)) throw new TypeError("this is not a Uint8Array");
    return bytes;
  };
  hide(Uint8Array.prototype, {
    toHex() { return Array.from(bytesOf(this), (byte) => (byte < 16 ? "0" : "") + byte.toString(16)).join(""); },
    toBase64(options) {
      const bytes = bytesOf(this);
      let text = "";
      for (let at = 0; at < bytes.length; at += 3) {
        const three = (bytes[at] << 16) | (bytes[at + 1] << 8) | bytes[at + 2];
        const count = Math.min(bytes.length - at, 3) + 1;
        for (let place = 0; place < 4; place++) text += place < count ? digits[(three >> (18 - 6 * place)) & 63] : "=";
      }
      if (options?.omitPadding) text = text.replace(/=+$/, "");
      return options?.alphabet === "base64url" ? text.replace(/\+/g, "-").replace(/\//g, "_") : text;
    },
  });
  hide(Uint8Array, {
    fromHex(text) {
      if (typeof text !== "string") throw new TypeError("fromHex needs a string");
      if (text.length % 2 || /[^0-9a-f]/i.test(text)) throw new SyntaxError("Invalid hex string");
      return Uint8Array.from({ length: text.length / 2 }, (_, at) => parseInt(text.slice(2 * at, 2 * at + 2), 16));
    },
    fromBase64(text, options) {
      if (typeof text !== "string") throw new TypeError("fromBase64 needs a string");
      let clean = text.replace(/[\t\n\f\r ]/g, "");
      if (options?.alphabet === "base64url") {
        if (/[+/]/.test(clean)) throw new SyntaxError("Invalid base64 string");
        clean = clean.replace(/-/g, "+").replace(/_/g, "/");
      }
      clean = clean.replace(/={1,2}$/, "");
      if (clean.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(clean)) throw new SyntaxError("Invalid base64 string");
      const out = new Uint8Array(Math.floor((clean.length * 3) / 4));
      let held = 0, bits = 0, at = 0;
      for (const letter of clean) {
        held = ((held << 6) | digits.indexOf(letter)) & 0xffffff;
        bits += 6;
        if (bits >= 8) out[at++] = (held >> (bits -= 8)) & 255;
      }
      return out;
    },
  });
})(globalThis);
