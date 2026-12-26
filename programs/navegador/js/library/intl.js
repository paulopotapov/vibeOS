// Intl e os métodos toLocale…. Corre logo a seguir ao prelude.js.
// Línguas: pt-PT, pt-BR, en-US e en-GB. Qualquer outra cai em en-US, sem erro.
// Os números são texto decimal exato: 1.005 arredonda para 1.01, como no Chromium.
(function (global) {
  "use strict";
  const hide = (object, methods) => {
    for (const name of Reflect.ownKeys(methods)) {
      const property = Object.getOwnPropertyDescriptor(methods, name);
      property.enumerable = false;
      Object.defineProperty(object, name, property);
    }
  };
  const NBSP = "\u00a0";
  const pad2 = (n) => String(n).padStart(2, "0");

  // Os nomes. Só o que cada língua muda.
  const EN_MONTHS = "January February March April May June July August September October November December".split(" ");
  const EN_MONTHS_SHORT = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
  const EN_DAYS = "Sunday Monday Tuesday Wednesday Thursday Friday Saturday".split(" ");
  const EN_DAYS_SHORT = "Sun Mon Tue Wed Thu Fri Sat".split(" ");
  const PT_MONTHS = "janeiro fevereiro março abril maio junho julho agosto setembro outubro novembro dezembro".split(" ");
  const PT_MONTHS_SHORT = "jan. fev. mar. abr. mai. jun. jul. ago. set. out. nov. dez.".split(" ");
  const PT_DAYS = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"];
  const PT_DAYS_SHORT = "dom. seg. ter. qua. qui. sex. sáb.".split(" ");

  const EN = {
    decimal: ".", group: ",", minGroup: 1, pct: "", symGap: "", place: "pre", oxford: true,
    months: EN_MONTHS, monthsShort: EN_MONTHS_SHORT, days: EN_DAYS, daysShort: EN_DAYS_SHORT,
    order: "mdy", textual: "en", pad: false, twoYear: true, h12: true, at: " at ",
    and: "and", or: "or", amp: "&", usSymbol: "$",
    compactShort: ["K", "M", "B", "T"],
    compactLong: [[" thousand", " thousand"], [" million", " million"], [" billion", " billion"], [" trillion", " trillion"]],
    ampm: ["AM", "PM"], utc: ["UTC", "Coordinated Universal Time"],
    rel: { auto: { day: ["yesterday", "today", "tomorrow"], unit: { year: ["last year", "this year", "next year"], month: ["last month", "this month", "next month"], week: ["last week", "this week", "next week"], quarter: ["last quarter", "this quarter", "next quarter"] }, now: "now" }, past: "{} ago", future: "in {}" },
  };
  const PT = {
    decimal: ",", group: NBSP, minGroup: 2, pct: "", symGap: NBSP, place: "suf", oxford: false,
    months: PT_MONTHS, monthsShort: PT_MONTHS_SHORT, days: PT_DAYS, daysShort: PT_DAYS_SHORT,
    order: "dmy", textual: "pt", pad: true, twoYear: true, numericMedium: true, h12: false, at: " às ",
    and: "e", or: "ou", amp: "e", usSymbol: "US$",
    compactShort: [" mil", " M", " mM", " Bi"],
    compactLong: [[" mil", " mil"], [" milhão", " milhões"], [" mil milhões", " mil milhões"], [" bilião", " biliões"]],
    ampm: ["AM", "PM"], utc: ["UTC", "Hora Coordenada Universal"],
    rel: { auto: { day: ["ontem", "hoje", "amanhã"], unit: { year: ["ano passado", "este ano", "próximo ano"], month: ["mês passado", "este mês", "próximo mês"], week: ["semana passada", "esta semana", "próxima semana"], quarter: ["trimestre passado", "este trimestre", "próximo trimestre"] }, now: "agora" }, past: "há {}", future: "dentro de {}" },
  };
  const LOCALES = {
    "en-US": EN,
    "en-GB": { ...EN, order: "dmy", textual: "gb", pad: true, twoYear: false, h12: false, usSymbol: "US$" },
    "pt-PT": PT,
    "pt-BR": {
      ...PT, utc: ["UTC", "Horário Universal Coordenado"], decimal: ",", group: ".", minGroup: 1, pct: "", symGap: NBSP, place: "pre", twoYear: false, numericMedium: false,
      compactShort: [" mil", " mi", " bi", " tri"],
      compactLong: [[" mil", " mil"], [" milhão", " milhões"], [" bilhão", " bilhões"], [" trilhão", " trilhões"]],
      rel: { ...PT.rel, past: "há {}", future: "em {}" },
    },
  };

  // Unidades: [curto singular, curto plural, longo singular, longo plural, português singular, português plural].
  const UNITS = {
    byte: ["byte", "byte", "byte", "bytes", "byte", "bytes"],
    kilobyte: ["kB", "kB", "kilobyte", "kilobytes", "kilobyte", "kilobytes"],
    megabyte: ["MB", "MB", "megabyte", "megabytes", "megabyte", "megabytes"],
    gigabyte: ["GB", "GB", "gigabyte", "gigabytes", "gigabyte", "gigabytes"],
    terabyte: ["TB", "TB", "terabyte", "terabytes", "terabyte", "terabytes"],
    millisecond: ["ms", "ms", "millisecond", "milliseconds", "milissegundo", "milissegundos"],
    second: ["sec", "sec", "second", "seconds", "segundo", "segundos"],
    minute: ["min", "min", "minute", "minutes", "minuto", "minutos"],
    hour: ["hr", "hr", "hour", "hours", "hora", "horas"],
    day: ["day", "days", "day", "days", "dia", "dias"],
    week: ["wk", "wks", "week", "weeks", "semana", "semanas"],
    month: ["mth", "mths", "month", "months", "mês", "meses"],
    year: ["yr", "yrs", "year", "years", "ano", "anos"],
    quarter: ["qtr", "qtrs", "quarter", "quarters", "trimestre", "trimestres"],
    celsius: ["°C", "°C", "degree Celsius", "degrees Celsius", "grau Celsius", "graus Celsius"],
    fahrenheit: ["°F", "°F", "degree Fahrenheit", "degrees Fahrenheit", "grau Fahrenheit", "graus Fahrenheit"],
    percent: ["%", "%", "percent", "percent", "por cento", "por cento"],
    kilometer: ["km", "km", "kilometer", "kilometers", "quilómetro", "quilómetros"],
    meter: ["m", "m", "meter", "meters", "metro", "metros"],
    centimeter: ["cm", "cm", "centimeter", "centimeters", "centímetro", "centímetros"],
    millimeter: ["mm", "mm", "millimeter", "millimeters", "milímetro", "milímetros"],
    mile: ["mi", "mi", "mile", "miles", "milha", "milhas"],
    foot: ["ft", "ft", "foot", "feet", "pé", "pés"],
    inch: ["in", "in", "inch", "inches", "polegada", "polegadas"],
    kilogram: ["kg", "kg", "kilogram", "kilograms", "quilograma", "quilogramas"],
    gram: ["g", "g", "gram", "grams", "grama", "gramas"],
    pound: ["lb", "lb", "pound", "pounds", "libra", "libras"],
    liter: ["L", "L", "liter", "liters", "litro", "litros"],
    milliliter: ["mL", "mL", "milliliter", "milliliters", "mililitro", "mililitros"],
    "kilometer-per-hour": ["km/h", "km/h", "kilometer per hour", "kilometers per hour", "quilómetro por hora", "quilómetros por hora"],
    "mile-per-hour": ["mph", "mph", "mile per hour", "miles per hour", "milha por hora", "milhas por hora"],
    "meter-per-second": ["m/s", "m/s", "meter per second", "meters per second", "metro por segundo", "metros por segundo"],
  };
  const NAMES = {
    en: { EUR: ["euro", "euros"], USD: ["US dollar", "US dollars"], GBP: ["British pound", "British pounds"], BRL: ["Brazilian real", "Brazilian reals"], JPY: ["Japanese yen", "Japanese yen"] },
    pt: { EUR: ["euro", "euros"], USD: ["dólar americano", "dólares americanos"], GBP: ["libra esterlina", "libras esterlinas"], BRL: ["real", "reais"], JPY: ["iene", "ienes"] },
  };
  const SYMBOLS = { EUR: "€", USD: "$", GBP: "£", BRL: "R$", JPY: "¥", CNY: "CN¥", INR: "₹", KRW: "₩", CAD: "CA$", AUD: "A$", MXN: "MX$", CHF: "CHF" };
  const NO_CENTS = ["JPY", "KRW", "VND", "CLP", "ISK"];
  const CURRENCIES = ["AUD", "BRL", "CAD", "CHF", "CNY", "EUR", "GBP", "INR", "JPY", "KRW", "MXN", "USD"];

  // Fusos: [deslocamento padrão em minutos, regra de verão]. Os que não estão aqui são UTC.
  const ZONES = {
    "UTC": [0, null], "Europe/Lisbon": [0, "eu"], "Europe/London": [0, "eu"], "Europe/Dublin": [0, "eu"],
    "Europe/Paris": [60, "eu"], "Europe/Berlin": [60, "eu"], "Europe/Madrid": [60, "eu"], "Europe/Rome": [60, "eu"],
    "Europe/Amsterdam": [60, "eu"], "Europe/Brussels": [60, "eu"], "Europe/Vienna": [60, "eu"], "Europe/Zurich": [60, "eu"],
    "Europe/Stockholm": [60, "eu"], "Europe/Oslo": [60, "eu"], "Europe/Copenhagen": [60, "eu"], "Europe/Warsaw": [60, "eu"],
    "Europe/Prague": [60, "eu"], "Europe/Budapest": [60, "eu"], "Europe/Athens": [120, "eu"], "Europe/Helsinki": [120, "eu"],
    "Europe/Kyiv": [120, "eu"], "Europe/Bucharest": [120, "eu"], "Europe/Sofia": [120, "eu"], "Europe/Moscow": [180, null],
    "Europe/Istanbul": [180, null], "America/New_York": [-300, "us"], "America/Toronto": [-300, "us"], "America/Detroit": [-300, "us"],
    "America/Chicago": [-360, "us"], "America/Denver": [-420, "us"], "America/Phoenix": [-420, null],
    "America/Los_Angeles": [-480, "us"], "America/Vancouver": [-480, "us"], "America/Anchorage": [-540, "us"],
    "America/Halifax": [-240, "us"], "Pacific/Honolulu": [-600, null], "America/Mexico_City": [-360, null],
    "America/Bogota": [-300, null], "America/Lima": [-300, null], "America/Caracas": [-240, null],
    "America/Sao_Paulo": [-180, null], "America/Argentina/Buenos_Aires": [-180, null],
    "Asia/Dubai": [240, null], "Asia/Kolkata": [330, null], "Asia/Singapore": [480, null], "Asia/Shanghai": [480, null],
    "Asia/Hong_Kong": [480, null], "Asia/Tokyo": [540, null], "Asia/Seoul": [540, null],
  };
  const ZONE_BY_LOWER = {};
  for (const name of Object.keys(ZONES)) ZONE_BY_LOWER[name.toLowerCase()] = name;
  const US_NAMES = { "-240": ["AST", "ADT"], "-300": ["EST", "EDT"], "-360": ["CST", "CDT"], "-420": ["MST", "MDT"], "-480": ["PST", "PDT"], "-540": ["AKST", "AKDT"] };

  // ---- Línguas ----

  const canonicalTag = (tag) => {
    const text = String(tag);
    if (!/^[A-Za-z]{2,3}(-[A-Za-z]{4})?(-([A-Za-z]{2}|\d{3}))?(-[A-Za-z0-9]{5,8}|-\d[A-Za-z0-9]{3})*$/.test(text)) {
      throw new RangeError(`Incorrect locale information provided`);
    }
    const parts = text.split("-");
    const out = [parts[0].toLowerCase()];
    for (const part of parts.slice(1)) {
      if (part.length === 4 && /^[A-Za-z]{4}$/.test(part)) out.push(part[0].toUpperCase() + part.slice(1).toLowerCase());
      else if (part.length === 2 && /^[A-Za-z]{2}$/.test(part)) out.push(part.toUpperCase());
      else out.push(part.toLowerCase());
    }
    return out.join("-");
  };
  const listOf = (locales) => {
    if (locales === undefined) return [];
    const items = typeof locales === "string" ? [locales] : [...locales];
    const seen = [];
    for (const item of items) {
      const tag = typeof item === "object" && item !== null && item.baseName ? item.baseName : canonicalTag(item);
      if (!seen.includes(tag)) seen.push(tag);
    }
    return seen;
  };
  // A primeira língua que temos; se não há nenhuma, en-US.
  const pickLocale = (locales) => {
    for (const tag of listOf(locales)) {
      const [language, ...rest] = tag.split("-");
      const region = rest.find((part) => /^[A-Z]{2}$/.test(part) || /^\d{3}$/.test(part));
      if (language === "pt") return region === "BR" ? "pt-BR" : "pt-PT";
      if (language === "en") return region === "GB" ? "en-GB" : "en-US";
    }
    return "en-US";
  };

  // ---- Números ----

  // Um número como dígitos e posição da vírgula: valor = 0,d × 10^p. Sem erros de binário.
  const digitsOf = (x) => {
    if (x === 0) return { d: "0", p: 1 };
    const [mantissa, exponent = "0"] = String(x).split("e");
    const [whole, fraction = ""] = mantissa.split(".");
    let d = whole + fraction;
    let p = whole.length + Number(exponent);
    const lead = d.length - d.replace(/^0+/, "").length;
    d = d.slice(lead);
    p -= lead;
    return { d: d.replace(/0+$/, "") || "0", p };
  };
  const increment = (text) => {
    const digits = text.split("");
    for (let i = digits.length - 1; i >= 0; i--) {
      if (digits[i] !== "9") { digits[i] = String(Number(digits[i]) + 1); return digits.join(""); }
      digits[i] = "0";
    }
    return "1" + digits.join("");
  };
  // Fica com `keep` dígitos, arredondando metade para cima (halfExpand).
  const cut = (n, keep) => {
    if (keep >= n.d.length) return n;
    if (keep < 0) return { d: "0", p: 1 };
    let head = n.d.slice(0, keep);
    let p = n.p;
    if (n.d[keep] >= "5") {
      head = increment(head);
      if (head.length > keep) p += 1;
    }
    return { d: head.replace(/0+$/, "") || "0", p };
  };
  const numberOptionRange = (options, name, min, max) => {
    if (options[name] === undefined) return undefined;
    const value = Number(options[name]);
    if (!(value >= min && value <= max)) throw new RangeError(`${name} value is out of range.`);
    return Math.floor(value);
  };

  // Os separadores de milhares: a partir de quantos dígitos, e com que sinal.
  const groupParts = (text, loc, minGroup) => {
    if (minGroup === undefined || text.length < 3 + minGroup) return [{ type: "integer", value: text }];
    const out = [];
    let end = text.length;
    while (end > 0) {
      const start = Math.max(0, end - 3);
      out.unshift({ type: "integer", value: text.slice(start, end) });
      if (start > 0) out.unshift({ type: "group", value: loc.group });
      end = start;
    }
    return out;
  };

  const currencyDigits = (code) => (NO_CENTS.includes(code) ? 0 : 2);
  const currencySymbol = (code, loc, narrow) => {
    if (code === "JPY" && loc === PT) return narrow ? "¥" : "JP¥";
    if (code === "USD" && loc !== EN) return narrow ? "$" : loc.usSymbol;
    if (code === "USD" && narrow) return "$";
    if (code === "CAD" || code === "AUD" || code === "MXN" || code === "CNY") return narrow ? "$" : SYMBOLS[code];
    return SYMBOLS[code] ?? code;
  };
  const currencyName = (code, loc, plural) => {
    const names = NAMES[loc === EN ? "en" : "pt"][code];
    if (!names) return code;
    return names[plural ? 1 : 0];
  };

  class NumberFormat {
    #loc; #o; #bound;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      const loc = LOCALES[pickLocale(locales)];
      const style = options.style ?? "decimal";
      const currency = options.currency === undefined ? undefined : String(options.currency).toUpperCase();
      if (style === "currency" && currency === undefined) throw new TypeError("Currency code is required with currency style.");
      if (style === "unit" && options.unit === undefined) throw new TypeError("Invalid unit argument for style unit.");
      const digits = style === "currency" ? currencyDigits(currency) : 0;
      const o = {
        locale: pickLocale(locales), style, currency, currencyDisplay: options.currencyDisplay ?? "symbol",
        unit: options.unit, unitDisplay: options.unitDisplay ?? "short", notation: options.notation ?? "standard",
        compactDisplay: options.compactDisplay ?? "short", signDisplay: options.signDisplay ?? "auto",
        grouping: options.useGrouping === undefined ? "auto" : options.useGrouping,
        minInt: numberOptionRange(options, "minimumIntegerDigits", 1, 21) ?? 1,
      };
      const minSig = numberOptionRange(options, "minimumSignificantDigits", 1, 21);
      const maxSig = numberOptionRange(options, "maximumSignificantDigits", 1, 21);
      const minFrac = numberOptionRange(options, "minimumFractionDigits", 0, 100);
      const maxFrac = numberOptionRange(options, "maximumFractionDigits", 0, 100);
      if (minSig !== undefined || maxSig !== undefined) {
        o.minSig = minSig ?? 1;
        o.maxSig = maxSig ?? 21;
        if (o.minSig > o.maxSig) throw new RangeError("maximumSignificantDigits value is out of range.");
      } else if (minFrac === undefined && maxFrac === undefined) {
        o.minFrac = digits;
        o.maxFrac = o.notation === "compact" ? 0 : style === "currency" ? digits : style === "percent" ? 0 : 3;
        if (o.notation === "compact") o.compactDefault = true;
      } else {
        o.minFrac = minFrac ?? Math.min(digits, maxFrac);
        o.maxFrac = maxFrac ?? Math.max(digits, minFrac, style === "percent" ? 0 : 3);
        if (o.minFrac > o.maxFrac) throw new RangeError("maximumFractionDigits value is out of range.");
      }
      this.#loc = loc;
      this.#o = o;
    }
    // Um número (ou BigInt, ou texto) como partes: é daqui que sai tudo o resto.
    #parts(value) {
      const o = this.#o, loc = this.#loc;
      let neg, n;
      if (typeof value === "bigint") {
        neg = value < 0n;
        const text = (neg ? -value : value).toString();
        n = { d: text.replace(/0+$/, "") || "0", p: text.length };
      } else {
        const x = Number(value);
        if (Number.isNaN(x)) return [{ type: "nan", value: "NaN" }];
        neg = x < 0 || Object.is(x, -0);
        if (!Number.isFinite(x)) return this.#decorate([{ type: "infinity", value: "∞" }], neg, true);
        n = digitsOf(Math.abs(x));
      }
      if (o.style === "percent" && n.d !== "0") n = { d: n.d, p: n.p + 2 };
      let idx = -1;
      if (o.notation === "compact" && n.d !== "0") idx = Math.max(-1, Math.min(3, Math.floor((n.p - 1) / 3) - 1));
      let body;
      for (;;) {
        const scaled = idx >= 0 ? { d: n.d, p: n.p - 3 * (idx + 1) } : n;
        let rounded;
        if (o.maxSig !== undefined || (o.compactDefault && scaled.p < 2)) {
          rounded = cut(scaled, o.maxSig ?? 2);
          rounded = { d: rounded.d.padEnd(o.minSig ?? 1, "0"), p: rounded.p };
        } else {
          rounded = cut(scaled, scaled.p + o.maxFrac);
        }
        let int = rounded.p > 0 ? rounded.d.padEnd(rounded.p, "0").slice(0, rounded.p) : "0";
        let frac = rounded.p >= 0 ? rounded.d.slice(rounded.p) : "0".repeat(-rounded.p) + rounded.d;
        if (o.maxSig === undefined) frac = frac.replace(/0+$/, "").padEnd(o.minFrac ?? 0, "0");
        int = int.padStart(o.minInt, "0");
        if (o.notation === "compact" && int.length > 3 && idx < 3) { idx++; continue; }
        body = { int, frac };
        break;
      }
      const minGroup = o.grouping === "min2" ? 2 : o.grouping === false ? undefined : loc.minGroup;
      const out = groupParts(body.int, loc, minGroup);
      if (body.frac !== "") out.push({ type: "decimal", value: loc.decimal }, { type: "fraction", value: body.frac });
      const zero = /^0*$/.test(body.int) && /^0*$/.test(body.frac);
      if (idx >= 0) out.push({ type: "compact", value: this.#compactSuffix(idx) });
      return this.#decorate(out, neg, zero);
    }
    #compactSuffix(idx) {
      const loc = this.#loc;
      // Em português o espaço antes de "mil" é um espaço inseparável, como no Chromium.
      const text = this.#o.compactDisplay === "long" ? loc.compactLong[idx][1] : loc.compactShort[idx];
      return loc === EN ? text : text.replace(" ", NBSP);
    }
    // Sinal, símbolo da moeda, unidade e percentagem: o que muda por língua.
    #decorate(number, neg, zero) {
      const o = this.#o, loc = this.#loc;
      const sign = { auto: neg, always: true, exceptZero: !zero, negative: neg && !zero, never: false }[o.signDisplay] ? (neg ? "-" : "+") : "";
      const out = [];
      if (sign) out.push({ type: sign === "-" ? "minusSign" : "plusSign", value: sign });
      if (o.style === "percent") {
        out.push(...number, ...(loc.pct ? [{ type: "literal", value: loc.pct }] : []), { type: "percentSign", value: "%" });
      } else if (o.style === "unit") {
        const unit = UNITS[o.unit];
        if (!unit) throw new RangeError(`Invalid unit argument for style unit: ${o.unit}`);
        const plural = number.length === 1 && number[0].value === "1" ? 0 : 1;
        const isPt = loc.place === "suf" || loc.decimal === ",";
        let text;
        if (o.unitDisplay === "long") text = isPt ? (plural ? unit[5] : unit[4]) : (plural ? unit[3] : unit[2]);
        else text = plural ? unit[1] : unit[0];
        const attached = o.unitDisplay === "narrow" || text.startsWith("°") || text === "%";
        out.push(...number);
        if (!attached) out.push({ type: "literal", value: " " });
        out.push({ type: "unit", value: text });
      } else if (o.style === "currency") {
        const code = o.currency;
        const plural = number.length === 1 && number[0].value === "1" ? 0 : 1;
        if (o.currencyDisplay === "name") {
          out.push(...number, { type: "literal", value: " " }, { type: "currency", value: currencyName(code, loc, plural) });
        } else {
          const symbol = o.currencyDisplay === "code" ? code : currencySymbol(code, loc, o.currencyDisplay === "narrowSymbol");
          const letters = /[A-Za-z]$/.test(symbol);
          if (loc.place === "suf") out.push(...number, { type: "literal", value: NBSP }, { type: "currency", value: symbol });
          else out.push({ type: "currency", value: symbol }, { type: "literal", value: letters || o.currencyDisplay === "code" ? NBSP : loc.symGap }, ...number);
        }
      } else {
        out.push(...number);
      }
      return out;
    }
    format(value) { return this.#parts(value).map((part) => part.value).join(""); }
    get format() {
      if (!this.#bound) this.#bound = (value) => this.#parts(value).map((part) => part.value).join("");
      return this.#bound;
    }
    formatToParts(value) { return this.#parts(value); }
    formatRange(start, end) { return `${this.format(start)}–${this.format(end)}`; }
    resolvedOptions() {
      const o = this.#o;
      const out = { locale: o.locale, numberingSystem: "latn", style: o.style };
      if (o.currency !== undefined) Object.assign(out, { currency: o.currency, currencyDisplay: o.currencyDisplay, currencySign: "standard" });
      if (o.unit !== undefined) Object.assign(out, { unit: o.unit, unitDisplay: o.unitDisplay });
      Object.assign(out, { minimumIntegerDigits: o.minInt });
      if (o.maxSig !== undefined) Object.assign(out, { minimumSignificantDigits: o.minSig, maximumSignificantDigits: o.maxSig });
      else Object.assign(out, { minimumFractionDigits: o.minFrac, maximumFractionDigits: o.maxFrac });
      return Object.assign(out, { useGrouping: o.grouping === false ? false : "auto", notation: o.notation, signDisplay: o.signDisplay, roundingMode: "halfExpand" });
    }
  }

  // ---- Datas ----

  // Sem o truque do dia 0 nem horas no Date.UTC: o motor não o faz.
  const monthDays = (year, month) => [31, year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0) ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month];
  const nthSunday = (year, month, n) => {
    if (n === 0) {
      const last = monthDays(year, month);
      return last - new Date(Date.UTC(year, month, last)).getUTCDay();
    }
    const first = new Date(Date.UTC(year, month, 1)).getUTCDay();
    return 1 + ((7 - first) % 7) + 7 * (n - 1);
  };
  const HOUR = 3600000;
  // Verão na Europa (último domingo de março a outubro, 1h UTC) e nos EUA e Canadá (2.º domingo de março a 1.º de novembro).
  const summerTime = (rule, standard, t) => {
    const year = new Date(t + standard * 60000).getUTCFullYear();
    if (rule === "eu") {
      return t >= Date.UTC(year, 2, nthSunday(year, 2, 0)) + HOUR && t < Date.UTC(year, 9, nthSunday(year, 9, 0)) + HOUR;
    }
    const start = Date.UTC(year, 2, nthSunday(year, 2, 2)) + 2 * HOUR - standard * 60000;
    const end = Date.UTC(year, 10, nthSunday(year, 10, 1)) + 2 * HOUR - (standard + 60) * 60000;
    return t >= start && t < end;
  };
  const zoneOffset = (zone, t) => {
    const [standard, rule] = ZONES[zone];
    const summer = rule !== null && summerTime(rule, standard, t);
    return { minutes: standard + (summer ? 60 : 0), summer };
  };
  const zoneLabel = (zone, t, loc, long) => {
    if (zone === "UTC") return long ? loc.utc[1] : loc.utc[0];
    const { minutes, summer } = zoneOffset(zone, t);
    if (!long && loc === EN && US_NAMES[String(ZONES[zone][0])] && ZONES[zone][1] === "us") {
      return US_NAMES[String(ZONES[zone][0])][summer ? 1 : 0];
    }
    const abs = Math.abs(minutes);
    const hours = Math.floor(abs / 60);
    const mins = abs % 60;
    if (minutes === 0 && long) return "GMT";
    if (minutes === 0) return "GMT+0";
    const body = long ? `${pad2(hours)}:${pad2(mins)}` : `${hours}${mins ? ":" + pad2(mins) : ""}`;
    return `GMT${minutes < 0 ? "-" : "+"}${body}`;
  };
  const DATE_STYLES = {
    full: { weekday: "long", month: "long", day: "numeric", year: "numeric" },
    long: { month: "long", day: "numeric", year: "numeric" },
    medium: { month: "short", day: "numeric", year: "numeric" },
    short: { month: "numeric", day: "numeric", year: "numeric" },
  };
  const TIME_STYLES = {
    full: { hour: "numeric", minute: "2-digit", second: "2-digit", timeZoneName: "long" },
    long: { hour: "numeric", minute: "2-digit", second: "2-digit", timeZoneName: "short" },
    medium: { hour: "numeric", minute: "2-digit", second: "2-digit" },
    short: { hour: "numeric", minute: "2-digit" },
  };
  const FIELDS = ["weekday", "year", "month", "day", "hour", "minute", "second", "fractionalSecondDigits", "timeZoneName"];

  // Como o ECMA-402 escolhe os campos: pelo que se pede, ou pelo que se usa por defeito.
  const resolveDateOptions = (options, required, defaults) => {
    const o = { ...options };
    let needDefaults = true;
    if ((required === "date" || required === "any") && ["weekday", "year", "month", "day"].some((k) => o[k] !== undefined)) needDefaults = false;
    if ((required === "time" || required === "any") && ["hour", "minute", "second", "fractionalSecondDigits"].some((k) => o[k] !== undefined)) needDefaults = false;
    if (o.dateStyle !== undefined || o.timeStyle !== undefined) needDefaults = false;
    if (required === "date" && o.timeStyle !== undefined) throw new TypeError("Invalid option: timeStyle");
    if (required === "time" && o.dateStyle !== undefined) throw new TypeError("Invalid option: dateStyle");
    if (needDefaults && (defaults === "date" || defaults === "all")) Object.assign(o, { year: "numeric", month: "numeric", day: "numeric" });
    if (needDefaults && (defaults === "time" || defaults === "all")) Object.assign(o, { hour: "numeric", minute: "numeric", second: "numeric" });
    return o;
  };

  class DateTimeFormat {
    #loc; #o; #bound;
    constructor(locales, options, required = "any", defaults = "date") {
      options = options === undefined ? {} : Object(options);
      const loc = LOCALES[pickLocale(locales)];
      const zoneName = options.timeZone === undefined ? "UTC" : ZONE_BY_LOWER[String(options.timeZone).toLowerCase()] ?? "UTC";
      const o = resolveDateOptions(options, required, defaults);
      const h12 = o.hour12 !== undefined ? !!o.hour12 : o.hourCycle !== undefined ? o.hourCycle === "h11" || o.hourCycle === "h12" : loc.h12;
      this.#loc = loc;
      this.#o = {
        locale: pickLocale(locales), timeZone: zoneName, hour12: h12, dateStyle: o.dateStyle, timeStyle: o.timeStyle,
        ...Object.fromEntries(FIELDS.filter((k) => o[k] !== undefined).map((k) => [k, o[k]])),
      };
      const fields = { ...(o.dateStyle ? DATE_STYLES[o.dateStyle] : {}), ...(o.timeStyle ? TIME_STYLES[o.timeStyle] : {}) };
      for (const k of FIELDS) if (o[k] !== undefined) fields[k] = o[k];
      if (o.dateStyle === "short" && loc.twoYear) fields.year = "2-digit";
      if (o.dateStyle === "medium" && loc.numericMedium) Object.assign(fields, { month: "numeric", year: "numeric" });
      this.#o.fields = fields;
      this.#o.styled = o.dateStyle ?? "";
    }
    #parts(date) {
      const t = date === undefined ? Date.now() : Number(date);
      if (!Number.isFinite(t) || Math.abs(t) > 8.64e15) throw new RangeError("Invalid time value");
      const { fields: f, timeZone: zone, hour12, styled } = this.#o;
      const loc = this.#loc;
      const { minutes } = zoneOffset(zone, t);
      const local = new Date(t + minutes * 60000);
      const v = {
        y: local.getUTCFullYear(), mo: local.getUTCMonth(), d: local.getUTCDate(), wd: local.getUTCDay(),
        h: local.getUTCHours(), mi: local.getUTCMinutes(), s: local.getUTCSeconds(), ms: local.getUTCMilliseconds(),
      };
      const datePieces = this.#datePieces(f, v, loc);
      const timePieces = this.#timePieces(f, v, loc, hour12);
      const out = [...datePieces];
      if (datePieces.length && timePieces.length) {
        const long = styled === "full" || styled === "long";
        out.push({ type: "literal", value: long ? loc.at : ", " });
      }
      out.push(...timePieces);
      if (f.timeZoneName !== undefined) {
        // Só com data, o fuso vem depois de uma vírgula: "7/1/2024, PDT".
        if (out.length) out.push({ type: "literal", value: datePieces.length && !timePieces.length ? ", " : " " });
        out.push({ type: "timeZoneName", value: zoneLabel(zone, t, loc, f.timeZoneName === "long") });
      }
      return out;
    }
    #datePieces(f, v, loc) {
      const out = [];
      const put = (type, value) => out.push({ type, value });
      const lit = (value) => out.push({ type: "literal", value });
      const textual = f.month === "long" || f.month === "short" || f.month === "narrow";
      const weekday = f.weekday === undefined ? null
        : f.weekday === "long" ? loc.days[v.wd] : f.weekday === "short" ? loc.daysShort[v.wd] : loc.daysShort[v.wd][0];
      const year = f.year === undefined ? null : f.year === "2-digit" ? pad2(v.y % 100) : String(v.y);
      const day = f.day === undefined ? null : f.day === "2-digit" || (loc.pad && f.month !== undefined && f.month !== "long" && f.month !== "short" && f.month !== "narrow") ? pad2(v.d) : String(v.d);
      if (weekday !== null) {
        put("weekday", weekday);
        if (year !== null || day !== null || f.month !== undefined) lit(", ");
      }
      if (textual) {
        const month = f.month === "long" ? loc.months[v.mo] : f.month === "short" ? loc.monthsShort[v.mo] : loc.months[v.mo][0];
        if (loc.textual === "pt") {
          if (day !== null) { put("day", day); lit(" de "); }
          put("month", month);
          if (year !== null) { lit(" de "); put("year", year); }
        } else if (loc.textual === "gb") {
          if (day !== null) { put("day", day); lit(" "); }
          put("month", month);
          if (year !== null) { lit(" "); put("year", year); }
        } else {
          put("month", month);
          if (day !== null) { lit(" "); put("day", day); }
          if (year !== null) { lit(day !== null ? ", " : " "); put("year", year); }
        }
        return out;
      }
      const month = f.month === undefined ? null : f.month === "2-digit" || loc.pad ? pad2(v.mo + 1) : String(v.mo + 1);
      const order = loc.order === "mdy" ? [["month", month], ["day", day], ["year", year]] : [["day", day], ["month", month], ["year", year]];
      const present = order.filter(([, value]) => value !== null);
      present.forEach(([type, value], i) => { if (i) lit("/"); put(type, value); });
      return out;
    }
    #timePieces(f, v, loc, hour12) {
      const out = [];
      const put = (type, value) => out.push({ type, value });
      const hasHour = f.hour !== undefined;
      if (hasHour) {
        const h = hour12 ? (v.h % 12 || 12) : v.h;
        put("hour", hour12 && f.hour !== "2-digit" ? String(h) : pad2(h));
      }
      if (f.minute !== undefined) {
        if (hasHour) out.push({ type: "literal", value: ":" });
        put("minute", hasHour || f.minute === "2-digit" ? pad2(v.mi) : String(v.mi));
      }
      if (f.second !== undefined) {
        if (hasHour || f.minute !== undefined) out.push({ type: "literal", value: ":" });
        put("second", hasHour || f.second === "2-digit" ? pad2(v.s) : String(v.s));
      }
      if (f.fractionalSecondDigits !== undefined) {
        out.push({ type: "literal", value: "." });
        put("fractionalSecond", String(v.ms).padStart(3, "0").slice(0, Number(f.fractionalSecondDigits)));
      }
      if (hasHour && hour12) { out.push({ type: "literal", value: " " }); put("dayPeriod", loc.ampm[v.h < 12 ? 0 : 1]); }
      return out;
    }
    get format() {
      if (!this.#bound) this.#bound = (date) => this.#parts(date).map((part) => part.value).join("");
      return this.#bound;
    }
    formatToParts(date) { return this.#parts(date); }
    formatRange(start, end) { return `${this.format(start)} – ${this.format(end)}`; }
    resolvedOptions() {
      const o = this.#o;
      const out = { locale: o.locale, calendar: "gregory", numberingSystem: "latn", timeZone: o.timeZone, hourCycle: o.hour12 ? "h12" : "h23", hour12: o.hour12 };
      for (const k of FIELDS) if (o.fields[k] !== undefined) out[k] = o.fields[k];
      if (o.dateStyle) out.dateStyle = o.dateStyle;
      if (o.timeStyle) out.timeStyle = o.timeStyle;
      return out;
    }
  }

  // Os métodos de Date: sem data válida, "Invalid Date".
  const dateText = (self, locales, options, required, defaults) => {
    if (Number.isNaN(+self)) return "Invalid Date";
    return new DateTimeFormat(locales, resolveDateOptions(options === undefined ? {} : options, required, defaults)).format(self);
  };

  // ---- Ordenar ----

  const FROM = "àáâãäåçèéêëìíîïñòóôõöùúûüýÿ";
  const TO = "aaaaaaceeeeiiiinooooouuuuyy";
  const fold = (text) => {
    let out = "";
    for (const ch of text.toLowerCase()) {
      const at = FROM.indexOf(ch);
      out += at === -1 ? ch : TO[at];
    }
    return out;
  };
  // Espaço antes de pontuação, pontuação antes de dígitos, dígitos antes de letras.
  const rank = (ch) => (/\s/.test(ch) ? 0 : /[0-9]/.test(ch) ? 1 : /[a-z\u00C0-\uFFFF]/.test(ch) ? 3 : 2);
  const compareText = (a, b, numeric) => {
    let i = 0, j = 0;
    while (i < a.length && j < b.length) {
      if (numeric && /[0-9]/.test(a[i]) && /[0-9]/.test(b[j])) {
        let ei = i, ej = j;
        while (ei < a.length && /[0-9]/.test(a[ei])) ei++;
        while (ej < b.length && /[0-9]/.test(b[ej])) ej++;
        const x = a.slice(i, ei).replace(/^0+(?=\d)/, ""), y = b.slice(j, ej).replace(/^0+(?=\d)/, "");
        if (x.length !== y.length) return x.length < y.length ? -1 : 1;
        if (x !== y) return x < y ? -1 : 1;
        i = ei; j = ej;
        continue;
      }
      const rx = rank(a[i]), ry = rank(b[j]);
      if (rx !== ry) return rx < ry ? -1 : 1;
      if (a[i] !== b[j]) return a[i] < b[j] ? -1 : 1;
      i++; j++;
    }
    if (i < a.length) return 1;
    if (j < b.length) return -1;
    return 0;
  };

  class Collator {
    #o;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      this.#o = {
        locale: pickLocale(locales), usage: options.usage ?? "sort", sensitivity: options.sensitivity ?? "variant",
        ignorePunctuation: !!options.ignorePunctuation, numeric: !!options.numeric, caseFirst: options.caseFirst ?? "false",
      };
    }
    get compare() {
      if (!this.#bound) this.#bound = (a, b) => this.#compare(String(a), String(b));
      return this.#bound;
    }
    #bound;
    #compare(a, b) {
      const o = this.#o;
      const primary = compareText(fold(a), fold(b), o.numeric);
      if (primary !== 0 || o.sensitivity === "base") return primary;
      // Acentos antes de maiúsculas, e minúscula primeiro: "a" < "á" < "A".
      const accents = compareText(a.toLowerCase(), b.toLowerCase(), o.numeric);
      const cases = () => {
        for (let i = 0; i < Math.min(a.length, b.length); i++) {
          if (a[i] !== b[i] && a[i].toLowerCase() === b[i].toLowerCase()) return a[i] === a[i].toLowerCase() ? -1 : 1;
        }
        return 0;
      };
      if (o.sensitivity === "accent") return accents;
      if (o.sensitivity === "case") return cases();
      return accents !== 0 ? accents : cases();
    }
    resolvedOptions() { return { ...this.#o }; }
  }

  // ---- Listas, plurais, tempo relativo, nomes ----

  class ListFormat {
    #o; #loc;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      this.#loc = LOCALES[pickLocale(locales)];
      this.#o = { locale: pickLocale(locales), type: options.type ?? "conjunction", style: options.style ?? "long" };
    }
    #word() {
      const { type, style } = this.#o;
      if (type === "disjunction") return this.#loc.or;
      if (type === "unit") return "";
      if (style === "long") return this.#loc.and;
      return style === "short" ? this.#loc.amp : "";
    }
    #parts(list) {
      const items = [...list].map(String);
      const { type, style } = this.#o;
      const word = this.#word();
      const out = [];
      items.forEach((item, i) => {
        if (i > 0) {
          const last = i === items.length - 1;
          let sep = ", ";
          if (last && items.length === 2) sep = type === "unit" && style !== "long" ? ", " : word ? ` ${word} ` : ", ";
          else if (last && word) sep = this.#loc.oxford ? `, ${word} ` : ` ${word} `;
          if (type === "unit" && style === "narrow") sep = " ";
          out.push({ type: "literal", value: sep });
        }
        out.push({ type: "element", value: item });
      });
      return out;
    }
    format(list) { return this.#parts(list).map((part) => part.value).join(""); }
    formatToParts(list) { return this.#parts(list); }
    resolvedOptions() { return { ...this.#o }; }
  }

  class PluralRules {
    #o;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      this.#o = { locale: pickLocale(locales), type: options.type ?? "cardinal" };
    }
    select(value) {
      const n = Math.abs(Number(value));
      const english = this.#o.locale.startsWith("en");
      if (this.#o.type === "ordinal") {
        if (!english) return "other";
        const ones = n % 10, tens = n % 100;
        if (ones === 1 && tens !== 11) return "one";
        if (ones === 2 && tens !== 12) return "two";
        if (ones === 3 && tens !== 13) return "few";
        return "other";
      }
      if (english || this.#o.locale === "pt-PT") return n === 1 ? "one" : "other";
      return Math.floor(n) <= 1 ? "one" : "other";
    }
    resolvedOptions() {
      const ordinal = this.#o.type === "ordinal";
      const categories = ordinal && this.#o.locale.startsWith("en") ? ["few", "one", "two", "other"] : this.#o.locale.startsWith("en") ? ["one", "other"] : ["one", "other"];
      return { locale: this.#o.locale, type: this.#o.type, pluralCategories: categories };
    }
  }

  const UNIT_ORDER = ["second", "minute", "hour", "day", "week", "month", "quarter", "year"];
  class RelativeTimeFormat {
    #o; #loc;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      this.#loc = LOCALES[pickLocale(locales)];
      this.#o = { locale: pickLocale(locales), style: options.style ?? "long", numeric: options.numeric ?? "always", numberingSystem: "latn" };
    }
    format(value, unit) {
      const count = Number(value);
      let name = String(unit).replace(/s$/, "");
      if (!UNIT_ORDER.includes(name)) throw new RangeError(`Invalid unit argument for format() '${unit}'`);
      const loc = this.#loc;
      if (this.#o.numeric === "auto") {
        if (name === "second" && count === 0) return loc.rel.auto.now;
        if (name === "minute" && count === 0) return loc === EN ? "this minute" : "neste minuto";
        if (name === "hour" && count === 0) return loc === EN ? "this hour" : "nesta hora";
        if (name === "day" && count >= -1 && count <= 1) return loc.rel.auto.day[count + 1];
        if (name === "day" && count === -2 && loc !== EN) return "anteontem";
        if (name === "day" && count === 2 && loc !== EN) return "depois de amanhã";
        if (loc.rel.auto.unit[name] && count >= -1 && count <= 1 && Number.isInteger(count)) {
          if (loc === EN && this.#o.style !== "long") return loc.rel.auto.unit[name][count + 1].replace(/^(\w+) (\w+)$/, (_, a, b) => `${a} ${({ quarter: "qtr.", month: "mo.", week: "wk.", year: "yr." })[b] ?? b}`);
          return loc.rel.auto.unit[name][count + 1];
        }
      }
      const formatted = new NumberFormat(this.#o.locale).format(Math.abs(count));
      const singular = this.#o.locale === "pt-BR" ? Math.floor(Math.abs(count)) <= 1 : formatted === "1";
      const shortPt = this.#o.style !== "long" && loc !== EN ? { second: "s", minute: "min", hour: "h", week: "sem.", quarter: "trim." }[name] : null;
      const shortName = shortPt ?? (this.#o.style !== "long" && loc === EN ? { second: "sec.", minute: "min.", hour: "hr.", week: "wk.", month: "mo.", quarter: singular ? "qtr." : "qtrs.", year: "yr." }[name] : null);
      const word = shortName ?? (loc === EN ? (singular ? name : `${name}s`) : (UNITS[name] ? (singular ? UNITS[name][4] : UNITS[name][5]) : name));
      const phrase = `${formatted} ${word}`;
      const past = count < 0 || Object.is(count, -0);
      return (past ? loc.rel.past : loc.rel.future).replace("{}", phrase);
    }
    resolvedOptions() { return { ...this.#o }; }
  }

  const REGIONS = { US: ["United States", "Estados Unidos"], GB: ["United Kingdom", "Reino Unido"], PT: ["Portugal", "Portugal"], BR: ["Brazil", "Brasil"], ES: ["Spain", "Espanha"], FR: ["France", "França"], DE: ["Germany", "Alemanha"], IT: ["Italy", "Itália"], JP: ["Japan", "Japão"], CN: ["China", "China"], IN: ["India", "Índia"], MX: ["Mexico", "México"], AR: ["Argentina", "Argentina"], CA: ["Canada", "Canadá"], NL: ["Netherlands", "Países Baixos"], AO: ["Angola", "Angola"], MZ: ["Mozambique", "Moçambique"] };
  const LANGUAGE_NAMES = { en: ["English", "inglês"], pt: ["Portuguese", "português"], "pt-PT": ["European Portuguese", "português europeu"], "pt-BR": ["Brazilian Portuguese", "português brasileiro"], es: ["Spanish", "espanhol"], fr: ["French", "francês"], de: ["German", "alemão"], it: ["Italian", "italiano"], ja: ["Japanese", "japonês"], zh: ["Chinese", "chinês"], ru: ["Russian", "russo"], ar: ["Arabic", "árabe"] };
  class DisplayNames {
    #o;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      if (options.type === undefined) throw new TypeError("Required option type is missing.");
      this.#o = { locale: pickLocale(locales), style: options.style ?? "long", type: options.type, fallback: options.fallback ?? "code" };
    }
    of(code) {
      const key = String(code);
      const tables = { region: REGIONS, language: LANGUAGE_NAMES, currency: NAMES.en };
      const table = tables[this.#o.type];
      const name = table && table[this.#o.type === "currency" ? key.toUpperCase() : key];
      if (this.#o.type === "currency" && name) return name[0].replace(/^./, (c) => c.toUpperCase());
      if (this.#o.type === "region" && name) return name[this.#o.locale.startsWith("pt") ? 1 : 0];
      if (this.#o.type === "language" && name) return name[this.#o.locale.startsWith("pt") ? 1 : 0];
      return this.#o.fallback === "none" ? undefined : key;
    }
    resolvedOptions() { return { ...this.#o }; }
  }

  // Segmentos: letras com acento e emojis com ligação ficam juntos.
  const isExtend = (c) => (c >= 0x300 && c <= 0x36f) || (c >= 0x1ab0 && c <= 0x1aff) || (c >= 0x20d0 && c <= 0x20ff) || (c >= 0xfe00 && c <= 0xfe0f) || (c >= 0x1f3fb && c <= 0x1f3ff) || (c >= 0xe0020 && c <= 0xe007f);
  const isRegional = (c) => c >= 0x1f1e6 && c <= 0x1f1ff;
  const graphemes = (text) => {
    const out = [];
    let cur = "";
    let last = 0;
    let prevZwj = false;
    for (const ch of text) {
      const c = ch.codePointAt(0);
      const join = cur !== "" && (isExtend(c) || c === 0x200d || prevZwj || (isRegional(c) && cur.length === 2 && isRegional(cur.codePointAt(0))) || (c === 0x0a && last === 0x0d));
      if (join) cur += ch;
      else { if (cur !== "") out.push(cur); cur = ch; }
      prevZwj = c === 0x200d;
      last = c;
    }
    if (cur !== "") out.push(cur);
    return out;
  };
  const wordChar = (ch) => /[0-9A-Za-z\u00AA\u00B5\u00BA\u00C0-\u00D6\u00D8-\u00F6\u00F8-\u024F\u0370-\u03FF\u0400-\u04FF]/.test(ch);
  const splitSegments = (text, granularity) => {
    if (granularity === "grapheme") return graphemes(text).map((segment) => ({ segment }));
    if (granularity === "sentence") {
      const out = [];
      let cur = "";
      const chars = [...text];
      for (let i = 0; i < chars.length; i++) {
        cur += chars[i];
        if (".!?".includes(chars[i]) && (i + 1 === chars.length || /\s/.test(chars[i + 1]))) {
          while (i + 1 < chars.length && /\s/.test(chars[i + 1])) cur += chars[++i];
          out.push({ segment: cur });
          cur = "";
        }
      }
      if (cur !== "") out.push({ segment: cur });
      return out;
    }
    const out = [];
    const units = graphemes(text);
    for (let i = 0; i < units.length; i++) {
      const unit = units[i];
      if (wordChar(unit)) {
        let word = unit;
        while (i + 1 < units.length && (wordChar(units[i + 1]) || ((units[i + 1] === "'" || units[i + 1] === "." || units[i + 1] === "’") && wordChar(units[i + 2] ?? "") && wordChar(word.slice(-1))))) {
          word += units[++i];
        }
        out.push({ segment: word, isWordLike: true });
      } else if (/\s/.test(unit)) {
        let run = unit;
        while (i + 1 < units.length && /\s/.test(units[i + 1])) run += units[++i];
        out.push({ segment: run, isWordLike: false });
      } else {
        out.push({ segment: unit, isWordLike: false });
      }
    }
    return out;
  };
  class Segmenter {
    #o;
    constructor(locales, options) {
      options = options === undefined ? {} : Object(options);
      const granularity = options.granularity ?? "grapheme";
      if (!["grapheme", "word", "sentence"].includes(granularity)) throw new RangeError(`Value ${granularity} out of range for Intl.Segmenter options property granularity`);
      this.#o = { locale: pickLocale(locales), granularity };
    }
    segment(input) {
      const text = String(input);
      let at = 0;
      const list = [];
      for (const piece of splitSegments(text, this.#o.granularity)) {
        const item = { segment: piece.segment, index: at, input: text };
        if (this.#o.granularity === "word") item.isWordLike = !!piece.isWordLike;
        list.push(item);
        at += piece.segment.length;
      }
      return {
        containing(index = 0) {
          const n = Number(index);
          return list.find((item) => n >= item.index && n < item.index + item.segment.length);
        },
        [Symbol.iterator]() { return list[Symbol.iterator](); },
      };
    }
    resolvedOptions() { return { ...this.#o }; }
  }

  // Etiquetas de língua: Intl.Locale.
  class Locale {
    #tag;
    constructor(tag, options) {
      const base = canonicalTag(typeof tag === "object" && tag !== null ? tag.baseName : tag);
      const parts = base.split("-");
      const script = parts.find((part, i) => i > 0 && part.length === 4);
      const region = parts.find((part, i) => i > 0 && (part.length === 2 || /^\d{3}$/.test(part)));
      const rest = parts.filter((part) => part !== script && part !== region);
      this.#tag = [rest[0], ...(options?.script ? [options.script] : script ? [script] : []), ...(options?.region ? [options.region] : region ? [region] : [])].join("-");
    }
    get baseName() { return this.#tag; }
    get language() { return this.#tag.split("-")[0]; }
    get region() { return this.#tag.split("-").find((part) => /^[A-Z]{2}$/.test(part)); }
    get script() { return this.#tag.split("-").find((part) => part.length === 4); }
    maximize() {
      const language = this.language;
      const script = this.script ?? "Latn";
      const region = this.region ?? (language === "pt" ? "BR" : language === "en" ? "US" : "");
      return new Locale([language, script, region].filter(Boolean).join("-"));
    }
    minimize() { return new Locale(this.language); }
    toString() { return this.#tag; }
  }

  // ---- Intl, e os métodos que o usam ----

  const Intl = { NumberFormat, DateTimeFormat, Collator, PluralRules, ListFormat, RelativeTimeFormat, DisplayNames, Segmenter, Locale };
  for (const name of Object.keys(Intl)) {
    const Own = Intl[name];
    Object.defineProperty(Own.prototype, Symbol.toStringTag, { value: `Intl.${name}`, configurable: true });
    if (name === "NumberFormat" || name === "DateTimeFormat" || name === "Collator") {
      // `Intl.NumberFormat("pt")` também funciona sem `new`.
      Intl[name] = new Proxy(Own, { apply: (_, __, rest) => new Own(...rest) });
    }
    hide(Intl[name], { supportedLocalesOf: (all) => listOf(all) });
  }
  hide(Intl, {
    getCanonicalLocales: (all) => listOf(all),
    supportedValuesOf: (key) => {
      const table = {
        calendar: ["gregory"], collation: ["standard"], numberingSystem: ["latn"], currency: CURRENCIES,
        timeZone: Object.keys(ZONES).filter((name) => name !== "UTC").sort(), unit: Object.keys(UNITS).sort(),
      };
      if (!table[key]) throw new RangeError(`Invalid key : ${key}`);
      return table[key].slice();
    },
  });
  Object.defineProperty(Intl, Symbol.toStringTag, { value: "Intl", configurable: true });
  hide(global, { Intl });

  // Os métodos de sempre passam por aqui.
  hide(Number.prototype, { toLocaleString(locales, options) { return new NumberFormat(locales, options).format(this); } });
  // Aqui um BigInt é um número como os outros: o motor não tem BigInt.prototype.
  if (typeof BigInt === "function" && BigInt.prototype) {
    hide(BigInt.prototype, { toLocaleString(locales, options) { return new NumberFormat(locales, options).format(this); } });
  }
  hide(Date.prototype, {
    toLocaleDateString(locales, options) { return dateText(this, locales, options, "date", "date"); },
    toLocaleTimeString(locales, options) { return dateText(this, locales, options, "time", "time"); },
    toLocaleString(locales, options) { return dateText(this, locales, options, "any", "all"); },
  });
  hide(Array.prototype, {
    toLocaleString(locales, options) {
      return [...this].map((item) => (item === undefined || item === null ? "" : item.toLocaleString(locales, options))).join(",");
    },
  });
  hide(String.prototype, {
    localeCompare(that, locales, options) { return new Collator(locales, options).compare(String(this), String(that)); },
  });
})(globalThis);
