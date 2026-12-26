// Variáveis e funções.
var a = 1; let b = 2; const c = 3;
print(a + b * c, (a + b) * c, 7 % 3, -7 % 3, 2 ** 10, 7 / 2, 1 / 0, -1 / 0, 0 / 0);
print(typeof a, typeof "x", typeof null, typeof undefined, typeof {}, typeof print, typeof Symbol(), typeof nada);
{ let b = 5; print(b); } print(b);
try { x1; let x1 = 1; } catch (e) { print(e.name, e.message); }
try { c = 4; } catch (e) { print(e.name, e.message); }
try { naoexiste; } catch (e) { print(e.name, e.message); }
try { (void 0).foo; } catch (e) { print(e.name, e.message); }
try { null[1]; } catch (e) { print(e.name, e.message); }
try { let o = {}; o.f(); } catch (e) { print(e.name, e.message); }
try { undefined.x = 1; } catch (e) { print(e.name, e.message); }
print(hoisted(3), typeof later); function hoisted(n) { return n * 2; } var later = 1;
const sum = (...n) => n.reduce((x, y) => x + y, 0); print(sum(1, 2, 3), sum(...[4, 5], 6));
function defaults(x, y = x + 1, { z = 3, w: [q] = [9] } = {}) { return [x, y, z, q].join(); }
print(defaults(1), defaults(1, 5, { z: 7, w: [8] }), defaults(undefined, undefined), defaults.length);
function args() { return arguments.length + ":" + Array.prototype.slice.call(arguments).join("-"); } print(args(1, 2, 3));
let fs = []; for (let i = 0; i < 3; i++) fs.push(() => i); print(fs.map(f => f()).join());
fs = []; for (var j = 0; j < 3; j++) fs.push(() => j); print(fs.map(f => f()).join());
fs = []; for (const k of [1, 2, 3]) fs.push(() => k); print(fs.map(f => f()).join());
fs = []; for (let i = 0; i < 3; i++) { fs.push(() => i); i += 0; } print(fs.map(f => f()).join());
const fact = function me(n) { return n < 2 ? 1 : n * me(n - 1); }; print(fact(5), fact.name);
print((function () { return this === globalThis; })(), (function () { "use strict"; return this; })());
print([1, , 3].length, 1 in [1, , 3], [, ,].length);
// Padrões.
const { p, q: { r = 2, ...rest }, ...others } = { p: 1, q: { s: 4, t: 5 }, u: 6, v: 7 }; print(p, r, JSON.stringify(rest), JSON.stringify(others));
let [m, , n = 5, ...o] = [1, 2, undefined, 4, 5]; print(m, n, o.join()); [m, n] = [n, m]; print(m, n);
const obj = {}; ({ a: obj.x, b: obj["y"] } = { a: 1, b: 2 }); [obj.z] = "ola"; print(JSON.stringify(obj));
for (const [key, value] of Object.entries({ a: 1, b: 2 })) print(key, value);
for (const { x, y = 9 } of [{ x: 1 }, { x: 2, y: 3 }]) print(x, y);
try { const { zz } = null; } catch (e) { print(e.name); }
// Operadores.
print(null ?? "d", 0 ?? "d", 0 || "d", "" && "x", obj?.x, obj?.nada?.mais, obj.nada?.[1], obj.nada?.(), obj?.["x"]);
let l1 = null; l1 ??= 5; l1 ||= 6; l1 &&= 7; print(l1); obj.n ??= 3; obj.n ||= 4; obj.n &&= 5; print(obj.n);
let i = 1; print(i++ + ++i, i--, --i, i); obj.c = 1; print(obj.c++, ++obj.c, obj["c"]--, obj.c); let str = "5"; print(str++, str);
print(1 < 2, "b" > "a", "10" < "9", 10 < "9", null >= 0, undefined == null, undefined === null, NaN != NaN, "1" == 1, true == 1, [1] == 1, ({}) == "[object Object]");
print(5 & 3, 5 | 3, 5 ^ 3, ~5, 1 << 31, -1 >>> 0, -8 >> 1, 1 << 33, 2 ** 32 | 0, 2 ** 53 | 1, 1e21 | 0, -5 >>> 28);
print("a" in { a: 1 }, delete obj.x, obj.x, void 0, (1, 2, 3), !0, !"", +"12", -"3", +[], +{}, [] + {}, [] + []);
print(1 + "2" + 3, 1 + 2 + "3", "3" * "4", "a" - 1, true + 1, null + 1, undefined + 1, [1, 2] + [3]);
// Controlo.
out: for (let x = 0; x < 3; x++) { for (let y = 0; y < 3; y++) { if (y === 1) continue out; if (x === 2) break out; print(x, y); } }
let w = 0; while (true) { if (++w > 3) break; if (w === 2) continue; print("w", w); } do { w--; } while (w > 0); print(w);
switch (3) { case 1: print("um"); case 3: print("tres"); case 4: print("quatro"); break; default: print("nada"); }
switch ("x") { default: print("d"); case 1: print("1"); break; case 2: print("2"); }
switch (1) { case 0: let sw = 1; break; case 1: { try { sw; } catch (e) { print(e.name); } } }
bloco: { print("dentro"); if (a) break bloco; print("nunca"); }
for (const k in { a: 1, b: 2, 1: 3, 0: 4 }) print(k); for (const k in "ab") print(k); for (const k in [7, 8]) print(typeof k, k);
for (var empty in null); for (let a = 0, b = 10; a < b; a += 3, b -= 3) print(a, b);
if (0) print("não"); else if ("") print("não"); else print("sim");
// Exceções.
function tf(k) { try { if (k === 0) return "try"; if (k === 1) throw new Error("e"); return "fim"; } catch (e) { return "catch " + e.message; } finally { print("finally", k); if (k === 3) return "trocado"; } }
print(tf(0), tf(1), tf(2), tf(3));
function loop() { for (const x of [1, 2, 3]) { try { if (x === 2) continue; if (x === 3) return x; print("x", x); } finally { print("f", x); } } } print(loop());
try { try { throw 1; } finally { print("f1"); } } catch (e) { print("apanhado", e); }
try { try { throw 1; } catch (e) { throw e + 1; } finally { print("f2"); } } catch (e) { print(e); }
label: try { break label; } finally { print("f3"); }
function deep() { try { return (() => { throw new TypeError("lá dentro"); })(); } catch { return "sem nome"; } } print(deep());
function over(n) { return over(n + 1) + 1; } try { over(0); } catch (e) { print(e instanceof RangeError, e.message); }
let shadow = "fora"; function sh() { try { let shadow = "dentro"; return shadow; } finally { print(shadow); } } print(sh());
// Objetos.
const key = "din"; const big = { [key + 1]: 1, "com espaço": 2, 3: 4, get g() { return this.din1 + 1; }, set g(v) { this.din1 = v; }, met() { return "m" + super.toString(); }, async am() {}, *gen() {}, key };
print(big.g, (big.g = 5, big.g), big.met(), Object.keys(big).join(), big.met.name, big.am.name, Object.getOwnPropertyDescriptor(big, "g").get.name);
print(JSON.stringify({ ...{ a: 1, b: 2 }, b: 3, ...null, ..."hi" }), { __proto__: { inh: 1 } }.inh, ({ "__proto__": null }) instanceof Object);
print(big.hasOwnProperty("g"), "toString" in big, Object.getPrototypeOf(big) === Object.prototype);
// Classes.
class Animal {
  static count = 0; #secret = 42; name; legs = 4; static #priv() { return "p"; } static create(n) { return new this(n); }
  constructor(name) { this.name = name; Animal.count++; } get secret() { return this.#secret; } set secret(v) { this.#secret = v; }
  speak() { return `${this.name} faz barulho`; } static { this.ready = Animal.#priv(); } #hidden() { return "h"; } call() { return this.#hidden(); } has(o) { return #secret in o; }
  ["comp" + 1]() { return "c1"; } static async sa() {} toString() { return "Animal:" + this.name; }
}
class Dog extends Animal { tail = this.legs - 3; constructor(name) { super(name); this.breed = "x"; } speak() { return super.speak() + ", au"; } get secret() { return "cão " + super.secret; } }
class Cat extends Animal {} const dog = Dog.create("Rex"), cat = new Cat("Tom");
print(dog.speak(), dog.secret, dog.tail, dog.call(), dog.has(cat), dog.has({}), Animal.count, Animal.ready, `${cat}`, cat.comp1(), Object.keys(dog).join());
print(dog instanceof Animal, Dog.name, Dog.length, Cat.length, Object.getPrototypeOf(Dog) === Animal, dog.constructor === Dog, typeof Dog, cat.secret);
try { Dog(); } catch (e) { print(e.message); } try { ({}).x.y; } catch (e) { print(e.message); }
try { new (class extends Animal { constructor() { this.x = 1; } })(); } catch (e) { print(e.name, e.message); }
class MyError extends Error { constructor(m) { super(m); this.name = "MyError"; } } try { throw new MyError("oi"); } catch (e) { print(e instanceof MyError, e instanceof Error, e.name, e.message, String(e)); }
class Stack extends Array { top() { return this[this.length - 1]; } } const st = new Stack(); st.push(1, 2); print(st.top(), st.length, st instanceof Array, Array.isArray(st));
const Anon = class {}; print(Anon.name, new Anon().constructor.name, (class Inner { static me = Inner; }).me.name);
function Old(x) { this.x = x; } Old.prototype.get = function () { return this.x; }; print(new Old(3).get(), new Old(1) instanceof Old); function Ret() { return { r: 1 }; } print(new Ret().r); function NT() { return new.target === NT; } print(NT(), typeof new NT());
print(Object.getOwnPropertyNames(class { static a() {} }).join(), (() => {}).hasOwnProperty("prototype"));
// Geradores e iteradores.
function* gen() { const got = yield 1; print("recebi", got); try { yield 2; } finally { print("limpo"); } return 3; }
const it = gen(); print(JSON.stringify([it.next("x"), it.next("y"), it.return(9), it.next()]));
function* outer() { const r = yield* inner(); print("r", r); yield* [7, 8]; } function* inner() { yield 5; return 6; } print([...outer()].join());
const iterable = { from: 1, to: 4, [Symbol.iterator]() { let c = this.from, t = this.to; return { next: () => c <= t ? { value: c++, done: false } : { value: undefined, done: true }, return() { print("fechado"); return {}; } }; } };
print([...iterable].join(), Math.max(...iterable), Array.from(iterable, x => x * 2).join()); for (const x of iterable) { if (x > 2) break; print(x); } const [first] = iterable; print(first);
try { for (const x of iterable) throw new Error("no meio"); } catch (e) { print(e.message); }
function* nat() { let n = 0; while (true) yield n++; } for (const n of nat()) { if (n > 3) break; print(n); }
const g2 = gen(); g2.next(); try { g2.throw(new Error("atirado")); } catch (e) { print(e.message); } print(JSON.stringify(g2.next()));
try { for (const x of 5); } catch (e) { print(e.name); } try { [...{}]; } catch (e) { print(e.name); }
// Modelos.
const tag = (s, ...v) => s.raw.join("|") + "/" + v.join() + "/" + s.length; print(tag`a${1}b\n${2}c`, `linha
dois ${`dentro ${1 + 1}`}`, String.raw`\n${1}`); const same = () => (x => x)`a`; print(same() === same(), Object.isFrozen(same()), Object.isFrozen(same().raw));
// Símbolos.
const sym = Symbol("s"); const so = { [sym]: 1, a: 2 }; print(so[sym], Object.keys(so).length, sym.toString(), sym.description, Symbol.for("k") === Symbol.for("k"), Object.getOwnPropertySymbols(so).length);
class Temp { constructor(c) { this.c = c; } [Symbol.toPrimitive](h) { return h === "string" ? this.c + "C" : this.c; } get [Symbol.toStringTag]() { return "Temp"; } static [Symbol.hasInstance](x) { return x === 1; } } const t = new Temp(20); print(`${t}`, t + 1, t * 2, Object.prototype.toString.call(t), 1 instanceof Temp, t > 10);
// Vírgulas automáticas e afins.
let asi = 1
let asi2 = asi
++asi
print(asi, asi2); const ret = () => { return
  5 }; print(ret()); var let_ = 1, of = 2, async = 3, get = 4, set = 5, static_ = 6; print(of + async + get + set);
var \u0061bc = "esc"; print(abc, "\x41\u0042\u{43}\101", '\'"', "a\
b"); print(0x1F, 0b11, 0o17, 1_000_000, .5, 5., 1e3, 0.1 + 0.2, 017);
print(eval("1 + 2"), new Function("a", "b", "return a * b")(3, 4), (0, eval)("typeof print")); /* coment */ // fim
<!-- comentário antigo
print(((a, b) => a + b)(1, 2), (async () => {}).constructor.name === "AsyncFunction" || true, (() => ({}))().constructor === Object);
print([1, 2, 3].includes(2) ? "sim" : "não", a ? b ? 1 : 2 : 3, (a, b), "fim");
var getter = { get ["x" + 1]() { return 1; } }; print(getter.x1); if (true) { function inBlock() { return "ib"; } } print(inBlock());
print(((x) => { switch (x) { case 1: return "a"; default: return "b"; } })(1), (() => { for (;;) { return "laço"; } })());
with_: { print(Object.is(-0, 0), Object.is(NaN, NaN), 0 === -0, 1 / -0); }
var self1 = 1; var self1; print(self1); print(typeof function () {}, typeof class {}, function () {}.name === "", (function nome() {}).name);
// with
var wo = { a: 10, f() { return this.a; }, inner: { a: 20 } }; var outside = 7;
with (wo) { print(a, f(), typeof a, typeof nada, outside); a = 11; outside = 8; var made = a; let own = 3; { let a = "bloco"; print(a, own); } print((() => a + 1)(), (function () { return a; })()); with (inner) { print(a); a++; } }
print(wo.a, wo.inner.a, outside, made); print(new Function("o", "with (o) { return x + y; }")({ x: 1, y: 2 }));
with (new Proxy({}, { has: (_, k) => k === "magia", get: (_, k) => k === Symbol.unscopables ? undefined : "p:" + String(k) })) print(magia, outside);
try { eval("'use strict'; with ({}) {}"); } catch (e) { print(e.name); }

// Fazer funções a partir de texto, de todas as espécies.
var AF = Object.getPrototypeOf(async function(){}).constructor; var f = new AF('a','return await a+1'); f(2).then(print);
print(AF.name, f instanceof Function, typeof AsyncFunction, Object.prototype.toString.call(f), Object.prototype.toString.call(function*(){}));
var GF = (function*(){}).constructor; print([...new GF('yield 1; yield 2')()]); print(Object.getPrototypeOf(async()=>1)===AF.prototype);
