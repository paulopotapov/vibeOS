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

  // Línguas: as que mais se usam, e só o que mais se pede.
  const LANGUAGES = {
    en: {
      group: ",", decimal: ".", least: 1, order: "mdy", between: "/", twelve: true,
      months: "January February March April May June July August September October November December".split(" "),
      days: "Sunday Monday Tuesday Wednesday Thursday Friday Saturday".split(" "),
    },
    pt: {
      group: "\u00a0", decimal: ",", least: 2, order: "dmy", between: "/", of: " de ",
      months: "janeiro fevereiro março abril maio junho julho agosto setembro outubro novembro dezembro".split(" "),
      days: "domingo segunda-feira terça-feira quarta-feira quinta-feira sexta-feira sábado".split(" "),
    },
    es: {
      group: ".", decimal: ",", least: 2, order: "dmy", between: "/", of: " de ",
      months: "enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre".split(" "),
      days: "domingo lunes martes miércoles jueves viernes sábado".split(" "),
    },
    fr: {
      group: "\u202f", decimal: ",", least: 1, order: "dmy", between: "/", of: " ",
      months: "janvier février mars avril mai juin juillet août septembre octobre novembre décembre".split(" "),
      days: "dimanche lundi mardi mercredi jeudi vendredi samedi".split(" "),
    },
    de: {
      group: ".", decimal: ",", least: 1, order: "dmy", between: ".", of: " ", dot: true,
      months: "Januar Februar März April Mai Juni Juli August September Oktober November Dezember".split(" "),
      days: "Sonntag Montag Dienstag Mittwoch Donnerstag Freitag Samstag".split(" "),
    },
  };
  LANGUAGES["pt-BR"] = { ...LANGUAGES.pt, group: ".", least: 1 };
  const DEFAULT = "pt-PT";
  const pick = (wanted) => {
    const name = String((Array.isArray(wanted) ? wanted[0] : wanted) || DEFAULT);
    const known = LANGUAGES[name] || LANGUAGES[name.split("-")[0]];
    return known ? [name, known] : ["en-US", LANGUAGES.en];
  };
  const COINS = { EUR: "€", USD: "$", GBP: "£", BRL: "R$", JPY: "¥", CNY: "CN¥", INR: "₹", CHF: "CHF" };

  class NumberFormat {
    #name; #language; #options;
    constructor(wanted, options = {}) {
      [this.#name, this.#language] = pick(wanted);
      const isCoin = options.style === "currency";
      const places = options.currency === "JPY" ? 0 : 2;
      const least = options.minimumFractionDigits ?? (isCoin ? places : 0);
      const most = options.maximumFractionDigits ?? Math.max(least, isCoin ? places : options.style === "percent" ? 0 : 3);
      this.#options = { ...options, minimumFractionDigits: Math.min(least, most), maximumFractionDigits: most };
    }
    #plain(number) {
      const { minimumFractionDigits: least, maximumFractionDigits: most, minimumIntegerDigits = 1, maximumSignificantDigits, useGrouping = true } = this.#options;
      if (!isFinite(number)) return isNaN(number) ? "NaN" : "∞";
      let text = maximumSignificantDigits ? String(Number(number.toPrecision(maximumSignificantDigits))) : number.toFixed(most);
      let [whole, part = ""] = text.split(".");
      if (!maximumSignificantDigits) while (part.length > least && part.endsWith("0")) part = part.slice(0, -1);
      whole = whole.padStart(minimumIntegerDigits, "0");
      if (useGrouping && whole.length >= 3 + this.#language.least) whole = whole.replace(/\B(?=(\d{3})+$)/g, this.#language.group);
      return part ? whole + this.#language.decimal + part : whole;
    }
    format(value) {
      const { style, currency, unit, notation } = this.#options;
      let number = Number(value);
      let suffix = "";
      if (style === "percent") number *= 100;
      if (notation === "compact") {
        for (const [size, letter] of [[1e9, "B"], [1e6, "M"], [1e3, "K"]]) {
          if (Math.abs(number) >= size) { number = Number((number / size).toPrecision(2)); suffix = letter; break; }
        }
      }
      const sign = number < 0 ? "-" : this.#options.signDisplay === "always" ? "+" : "";
      const text = this.#plain(Math.abs(number)) + suffix;
      if (style === "percent") return `${sign}${text}%`;
      if (style === "unit") return `${sign}${text} ${unit}`;
      if (style !== "currency") return sign + text;
      const coin = COINS[currency] ?? currency;
      if (this.#language.decimal === ".") return `${sign}${coin}${coin.length > 2 ? "\u00a0" : ""}${text}`;
      return this.#name === "pt-BR" ? `${sign}${coin}\u00a0${text}` : `${sign}${text}\u00a0${coin}`;
    }
    formatToParts(value) { return [{ type: "literal", value: this.format(value) }]; }
    resolvedOptions() { return { locale: this.#name, numberingSystem: "latn", ...this.#options }; }
  }

  class DateTimeFormat {
    #name; #language; #options;
    constructor(wanted, options = {}) {
      [this.#name, this.#language] = pick(wanted);
      options = { ...options };
      const { dateStyle, timeStyle } = options;
      if (dateStyle) {
        options.day = "numeric";
        options.month = { short: "2-digit", medium: "short" }[dateStyle] ?? "long";
        options.year = dateStyle === "short" ? "2-digit" : "numeric";
        if (dateStyle === "full") options.weekday = "long";
      }
      if (timeStyle) {
        options.hour = options.minute = "2-digit";
        if (timeStyle !== "short") options.second = "2-digit";
      }
      const asks = ["weekday", "year", "month", "day", "hour", "minute", "second"].some((name) => options[name]);
      if (!asks) options.year = options.month = options.day = "numeric";
      this.#options = options;
    }
    format(value) {
      const date = value === undefined ? new Date() : new Date(value);
      if (isNaN(date)) throw new RangeError("Invalid time value");
      const { weekday, year, month, day, hour, minute, second, timeZone, hour12 } = this.#options;
      const read = (name) => (timeZone === "UTC" ? date["getUTC" + name]() : date["get" + name]());
      const language = this.#language;
      const two = (number) => String(number).padStart(2, "0");
      const cut = (word, size) => (size === "long" ? word : language === LANGUAGES.en ? word.slice(0, 3) : word.slice(0, 3) + (size === "short" ? "." : ""));
      const isWord = month === "long" || month === "short" || month === "narrow";
      const parts = {
        d: day && (day === "2-digit" || (!isWord && language.order === "dmy" && language.between === "/") ? two(read("Date")) : String(read("Date"))),
        m: month && (isWord ? cut(language.months[read("Month")], month) : month === "2-digit" || (language.order === "dmy" && language.between === "/") ? two(read("Month") + 1) : String(read("Month") + 1)),
        y: year && (year === "2-digit" ? two(read("FullYear") % 100) : String(read("FullYear"))),
      };
      let text;
      if (!isWord) {
        text = [...language.order].map((name) => parts[name]).filter(Boolean).join(language.between);
      } else if (language.order === "mdy") {
        text = [parts.m, parts.d].filter(Boolean).join(" ") + (parts.y ? (parts.d ? ", " : " ") + parts.y : "");
      } else {
        const start = parts.d && language.dot ? parts.d + "." : parts.d;
        text = [start, parts.m, parts.y].filter(Boolean).join(language.of);
      }
      if (weekday) text = cut(language.days[read("Day")], weekday) + (text ? ", " + text : "");
      if (hour || minute || second) {
        const isTwelve = hour12 ?? language.twelve ?? false;
        const hours = read("Hours");
        const shown = isTwelve ? hours % 12 || 12 : hours;
        const clock = [hour && (isTwelve && hour !== "2-digit" ? String(shown) : two(shown)), minute && two(read("Minutes")), second && two(read("Seconds"))];
        const time = clock.filter(Boolean).join(":") + (isTwelve && hour ? (hours < 12 ? " AM" : " PM") : "");
        text += (text ? ", " : "") + time;
      }
      return text;
    }
    formatToParts(value) { return [{ type: "literal", value: this.format(value) }]; }
    formatRange(from, to) { return `${this.format(from)} – ${this.format(to)}`; }
    resolvedOptions() { return { locale: this.#name, calendar: "gregory", timeZone: "Europe/Lisbon", ...this.#options }; }
  }

  class PluralRules {
    #name; #isOrder;
    constructor(wanted, options = {}) { [this.#name] = pick(wanted); this.#isOrder = options.type === "ordinal"; }
    select(number) {
      if (!this.#isOrder || !this.#name.startsWith("en")) return number === 1 ? "one" : "other";
      const last = number % 10, two = number % 100;
      return last === 1 && two !== 11 ? "one" : last === 2 && two !== 12 ? "two" : last === 3 && two !== 13 ? "few" : "other";
    }
    resolvedOptions() { return { locale: this.#name }; }
  }
  class Collator {
    #isNumber;
    constructor(_, options = {}) { this.#isNumber = options.numeric; this.compare = this.compare.bind(this); }
    compare(left, right) {
      left = String(left);
      right = String(right);
      if (!this.#isNumber) return left.localeCompare(right);
      const cut = (text) => text.split(/(\d+)/);
      const [a, b] = [cut(left), cut(right)];
      for (let at = 0; at < Math.min(a.length, b.length); at++) {
        const order = at % 2 ? a[at] - b[at] : a[at].localeCompare(b[at]);
        if (order) return Math.sign(order);
      }
      return Math.sign(a.length - b.length);
    }
    resolvedOptions() { return { locale: DEFAULT }; }
  }
  class ListFormat {
    #word;
    constructor(wanted, options = {}) {
      const isPt = pick(wanted)[0].startsWith("pt");
      this.#word = options.type === "disjunction" ? (isPt ? " ou " : " or ") : isPt ? " e " : " and ";
    }
    format(items) {
      const all = [...items];
      const last = all.pop() ?? "";
      return all.length ? all.join(", ") + this.#word + last : last;
    }
  }
  class RelativeTimeFormat {
    #isPt;
    constructor(wanted) { this.#isPt = pick(wanted)[0].startsWith("pt"); }
    format(value, unit) {
      unit = unit.replace(/s$/, "");
      const count = Math.abs(value);
      if (!this.#isPt) return value < 0 || Object.is(value, -0) ? `${count} ${unit}${count === 1 ? "" : "s"} ago` : `in ${count} ${unit}${count === 1 ? "" : "s"}`;
      const [one, many] = { second: ["segundo", "segundos"], minute: ["minuto", "minutos"], hour: ["hora", "horas"], day: ["dia", "dias"], week: ["semana", "semanas"], month: ["mês", "meses"], quarter: ["trimestre", "trimestres"], year: ["ano", "anos"] }[unit];
      const name = count === 1 ? one : many;
      return value < 0 || Object.is(value, -0) ? `há ${count} ${name}` : `dentro de ${count} ${name}`;
    }
  }
  const Intl = { NumberFormat, DateTimeFormat, PluralRules, Collator, ListFormat, RelativeTimeFormat };
  for (const name of Object.keys(Intl)) {
    hide(Intl[name], { supportedLocalesOf: (all) => [].concat(all ?? []) });
    // `Intl.NumberFormat("pt")` também funciona sem `new`.
    const Own = Intl[name];
    Intl[name] = new Proxy(Own, { apply: (_, __, rest) => new Own(...rest) });
  }
  Intl.getCanonicalLocales = (all) => [].concat(all ?? []);
  Object.defineProperty(Intl, Symbol.toStringTag, { value: "Intl" });
  hide(Intl, { ...Intl });
  hide(global, { Intl });
  hide(Number.prototype, { toLocaleString(wanted, options) { return new NumberFormat(wanted, options).format(this); } });
  hide(Date.prototype, {
    toLocaleDateString(wanted, options) { return isNaN(this) ? "Invalid Date" : new DateTimeFormat(wanted, options).format(this); },
    toLocaleTimeString(wanted, options = {}) {
      if (isNaN(this)) return "Invalid Date";
      const asks = ["hour", "minute", "second", "timeStyle"].some((name) => options[name]);
      return new DateTimeFormat(wanted, asks ? options : { ...options, hour: "numeric", minute: "numeric", second: "numeric" }).format(this);
    },
    toLocaleString(wanted, options = {}) {
      if (isNaN(this)) return "Invalid Date";
      const asks = Object.keys(options).some((name) => !["timeZone", "hour12"].includes(name));
      const all = { year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", second: "numeric" };
      return new DateTimeFormat(wanted, asks ? options : { ...all, ...options }).format(this);
    },
  });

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
        if (value instanceof Error) { const made = keep(new value.constructor(value.message)); return made; }
        const made = keep(Array.isArray(value) ? new Array(value.length) : {});
        for (const key of Object.keys(value)) made[key] = copy(value[key]);
        return made;
      };
      return copy(value);
    },
  });
})(globalThis);
