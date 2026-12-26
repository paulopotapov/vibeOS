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
})(globalThis);
