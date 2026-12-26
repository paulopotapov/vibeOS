// Membros privados das classes, caso a caso.
function t(name, fn) {
  try { print(name, JSON.stringify(fn())); }
  catch (e) { print(name, "!", e.constructor.name); }
}
async function ta(name, fn) {
  try { print(name, JSON.stringify(await fn())); }
  catch (e) { print(name, "!", e.constructor.name); }
}
t("method", () => { class A { #m(a) { return a + 1; } run() { return this.#m(1); } } return new A().run(); });
t("same", () => { class A { #m() {} static same() { return new A().#m === new A().#m; } } return A.same(); });
t("mname", () => { class A { #m() {} #f = () => 1; #g; get #x() { return 1; } n() { this.#g ??= function () {}; return [this.#m.name, this.#f.name, this.#g.name]; } } return new A().n(); });
t("static", () => { class A { static #n = 1; static #m() { return this.#n; } static get #g() { return 2; } static run() { return [this.#m(), A.#g]; } } return A.run(); });
t("staticSub", () => { class A { static #n = 1; static run() { return this.#n; } } class B extends A {} return B.run(); });
t("accessors", () => { class A { #v = 1; get #x() { return this.#v; } set #x(v) { this.#v = v * 2; } run() { this.#x = 5; this.#x += 1; this.#x++; return this.#x; } } return new A().run(); });
t("noSetter", () => { class A { get #x() { return 1; } run() { this.#x = 2; } } return new A().run(); });
t("noGetter", () => { class A { set #x(v) {} run() { return this.#x; } } return new A().run(); });
t("writeMethod", () => { class A { #m() {} run() { this.#m = 1; } } return new A().run(); });
t("before", () => { class A { a = this.#b; #b = 1; } return new A(); });
t("beforeWrite", () => { class A { a = (this.#b = 2); #b = 1; } return new A(); });
t("methodInInit", () => { class A { a = this.#m(); #m() { return 3; } } return new A().a; });
t("overridden", () => { class A { constructor() { this.r = this.hook(); } hook() { return 0; } } class B extends A { #p = 1; hook() { return this.#p; } } return new B(); });
t("overriddenMethod", () => { class A { constructor() { this.r = this.hook(); } } class B extends A { #p() {} hook() { return this.#p(); } } return new B(); });
t("overriddenIn", () => { class A { constructor() { this.r = this.hook(); } } class B extends A { #p() {} hook() { return #p in this; } } return new B().r; });
t("sameName", () => { class A { #e() { return "a"; } a() { return this.#e(); } } class B extends A { #e = 5; b() { return this.#e; } } const b = new B(); return [b.a(), b.b()]; });
t("sameName2", () => { class A { #o = 1; a() { return this.#o; } } class B extends A { #o() { return 2; } b() { return this.#o(); } } class C extends B { get #o() { return 3; } c() { return this.#o; } } const c = new C(); return [c.a(), c.b(), c.c()]; });
t("unrelated", () => { class A { #h() { return 1; } static h(o) { return o.#h(); } } class B { #h() { return 2; } } return A.h(new B()); });
t("shadow", () => { class A { #x = 1; #y = 9; run() { class B { #x = 2; get(o) { return [this.#x, o.#y]; } } return [new B().get(this), this.#x]; } } return new A().run(); });
t("nestedOuter", () => { class A { #m() { return "outer"; } run() { const self = this; return new (class { go() { return self.#m(); } })().go(); } } return new A().run(); });
t("loop", () => { const all = []; for (let i = 0; i < 3; i++) all.push(class { #v = i; static read(o) { return o.#v; } static has(o) { return #v in o; } }); const o = new all[0](); return [all[0].read(o), all[1].has(o), all[2].has(new all[2]())]; });
t("factoryThrow", () => { const f = () => class { #m() {} static call(o) { o.#m(); return 1; } }; const A = f(), B = f(); return A.call(new B()); });
t("several", () => { class A { #a = 1; g() { return this.#a; } } class B { #a = 2; g() { return this.#a; } } class C { #a() { return 3; } g() { return this.#a(); } } return [new A().g(), new B().g(), new C().g()]; });
t("arrows", () => { class A { #n = 1; #m() { return this.#n; } run() { return [1, 2].map(x => this.#m() + x); } f = () => this.#m(); } return [new A().run(), new A().f()]; });
t("optCall", () => { class A { #f; #g = () => 7; run() { return [this.#f?.() ?? "none", this.#g?.(), this?.#g(), this.#f?.x ?? 0]; } } return new A().run(); });
t("optNull", () => { class A { #f = 1; static run(o) { return o?.#f ?? "u"; } } return [A.run(null), A.run(new A())]; });
t("logical", () => { class A { #x; #y = 1; #z = 0; run() { this.#x ??= 4; this.#y &&= 5; this.#z ||= 6; this.#x ??= 9; return [this.#x, this.#y, this.#z]; } } return new A().run(); });
t("incr", () => { class A { #x = 1; run() { return [this.#x++, ++this.#x, this.#x--, --this.#x, this.#x += 10, this.#x **= 2]; } } return new A().run(); });
t("in", () => { class A { #x; #m() {} static has(o) { return [#x in o, #m in o]; } } return [A.has(new A()), A.has({}), A.has(A.prototype), A.has(Object.create(new A()))]; });
t("inPrimitive", () => { class A { #x; static has(o) { return #x in o; } } return A.has(1); });
t("objectCreate", () => { class A { #m() {} static run(o) { o.#m(); return 1; } } return A.run(Object.create(A.prototype)); });
t("protoChanged", () => { class A { #m() { return 1; } static run(o) { return o.#m(); } } const a = new A(); Object.setPrototypeOf(a, null); return A.run(a); });
t("inherited", () => { class A { #x = 1; static get(o) { return o.#x; } } return A.get(Object.create(new A())); });
t("destructure", () => { class A { #a; #b; #r; run() { [this.#a, this.#b = 2] = [1]; ({ x: this.#a, ...this.#r } = { x: 8, y: 1 }); for (this.#b of [3]) {} return [this.#a, this.#b, this.#r]; } } return new A().run(); });
t("destructureFrom", () => { class A { #o = { p: 1 }; run() { const { p } = this.#o; return p; } } return new A().run(); });
t("builtinArray", () => { class L extends Array { #t = 1; #s() { return this.length + this.#t; } run() { this.push(1, 2); return [this.#s(), Object.keys(this)]; } } return new L().run(); });
t("builtinMap", () => { class M extends Map { #hits = 0; get(k) { this.#hits++; return super.get(k); } get hits() { return this.#hits; } } const m = new M([[1, 2]]); m.get(1); return m.hits; });
t("builtinError", () => { class E extends Error { #c = 3; get c() { return this.#c; } } return new E("x").c; });
t("builtinPromise", () => { class P extends Promise { #t = 1; get t() { return this.#t; } } return new P(() => {}).t; });
t("extendsNull", () => { class A extends null { #x = 1; constructor() { return Object.create(A.prototype); } } return new A(); });
t("returnOther", () => { class Base { constructor(o) { return o; } } class Stamp extends Base { #m() { return 1; } #v = 2; static read(o) { return [o.#m(), o.#v]; } } const o = {}; new Stamp(o); return [Stamp.read(o), Object.keys(o)]; });
t("twice", () => { class Base { constructor(o) { return o; } } class S extends Base { #v; } const o = {}; new S(o); new S(o); return 1; });
t("twiceMethod", () => { class Base { constructor(o) { return o; } } class S extends Base { #v() {} } const o = {}; new S(o); new S(o); return 1; });
t("proxy", () => { class A { #x = 1; get() { return this.#x; } } return new Proxy(new A(), {}).get(); });
t("proxyStamp", () => { let seen = []; class Base { constructor() { return new Proxy({}, { get(t, k) { seen.push(k); }, defineProperty(t, k) { seen.push(k); return true; } }); } } class S extends Base { #v = 4; static read(o) { return o.#v; } } return [S.read(new S()), seen.length]; });
t("frozen", () => { class A { #x = 1; up() { Object.freeze(this); this.#x = 2; return [this.#x, Object.isFrozen(this), Object.getOwnPropertyNames(this), Reflect.ownKeys(this).length]; } } return new A().up(); });
t("emptyFrozen", () => { class A { #x = 1; } const a = Object.preventExtensions(new A()); return [Object.isFrozen(a), Object.isSealed(a)]; });
t("hidden", () => { class A { #x = 1; y = 2; } return [JSON.stringify(new A()), Object.assign({}, new A()), { ...new A() }]; });
t("computed", () => { const k = "d"; class A { ["a" + "b"]() { return 1; } [k] = 2; get [k + "e"]() { return 3; } static [k]() { return 4; } #p = 5; q() { return this.#p; } } const a = new A(); return [a.ab(), a.d, a.de, A.d(), a.q()]; });
t("superInPrivate", () => { class A { hi() { return "A"; } static s() { return "S"; } } class B extends A { #m() { return super.hi(); } get #g() { return super.hi(); } static #n() { return super.s(); } f = () => super.hi(); run() { return [this.#m(), this.#g, B.#n(), this.f()]; } } return new B().run(); });
t("staticBlock", () => { let r; class A { static #x = 1; static { this.#x += 1; r = A.#x; } static { r += this.#x; } } return r; });
t("minified", () => { class A { #e; #t = 0; static{this.n=1} constructor(e) { this.#e = e, this.#t++, this.#o(); } #o() { return this.#t += 1, this.#e(); } #h = () => this.#t; r() { return this.#h(); } } let c = 0; const a = new A(() => c++); return [a.r(), c, A.n]; });
t("newPrivate", () => { class A { #C = class { v = 1 }; make() { return new this.#C().v + new this.#C.name.constructor("x").length; } } return new A().make(); });
t("tagged", () => { class A { #t(s) { return this.n + s[0]; } n = "n"; run() { return this.#t`x`; } } return new A().run(); });
t("chainCall", () => { class A { #next; #v; constructor(v, n) { this.#v = v; this.#next = n; } last() { return this.#next?.last() ?? this.#v; } third() { return this.#next.#next.#v; } } return [new A(1, new A(2, new A(3))).last(), new A(1, new A(2, new A(3))).third()]; });
t("lazyNested", () => { class A { #x = 1; make() { return function () { return function (o) { return o.#x; }; }; } } return new A().make()()(new A()); });
t("classInField", () => { class A { #x = 1; B = class { static read(o) { return o.#x; } }; } const a = new A(); return a.B.read(a); });
t("heritage", () => { class A { #x = 1; make() { const self = this; return class extends (self.#x, Object) { #x = 2; v = this.#x + self.#x; }; } } return new (new A().make())().v; });
t("notObject", () => { class A { #x = 1; static read(o) { return o.#x; } } return A.read("s"); });
t("undef", () => { class A { #x = 1; static read(o) { return o.#x; } } return A.read(undefined); });
t("writeOther", () => { class A { #x = 1; static write(o) { o.#x = 1; } } return A.write({}); });
t("manyClasses", () => { let sum = 0; const keep = []; for (let i = 0; i < 300; i++) { class P { #a = { i }; #m() { return this.#a.i; } static #s = [i]; get v() { return this.#m() + P.#s[0]; } } keep.push(new P()); if (i % 3 == 0) keep.shift(); } for (const k of keep) sum += k.v; return [keep.length, sum]; });
(async () => {
  await ta("async", async () => { class A { #x = 1; async #m() { await null; return this.#x; } static async #s() { return 2; } async run() { return [await this.#m(), await A.#s()]; } } return new A().run(); });
  await ta("generator", async () => { class A { #x = 1; *#g() { yield this.#x; yield 2; } static *#s() { yield 3; } async *#a() { yield await this.#x; } async run() { const r = [...this.#g(), ...A.#s()]; for await (const v of this.#a()) r.push(v); return r; } } return new A().run(); });
  await ta("asyncArrow", async () => { class A { #x = 1; #f = async () => { await 0; return this.#x; }; run() { return Promise.resolve().then(() => this.#f()); } } return new A().run(); });
  await ta("awaitField", async () => { class A { #x = Promise.resolve(5); async run() { return await this.#x; } } return new A().run(); });
})();
// Métodos compridos, que o motor só traduz quando se chamam.
t("lazy", () => {
  const make = (tag) => class Long {
    #value = 1;
    [tag + "Name"] = () => this.#value;
    static [tag] = 1;
    #helper(amount) { const some = "a long enough body to be left for later, padding padding padding padding padding"; return this.#value + amount + (some.length > 0 ? 0 : 1); }
    run(other) {
      const some = "a long enough body to be left for later, padding padding padding padding padding padding";
      const inner = function (o) { const more = "another long body so that this one is left for later too, padding padding"; return o.#helper(2) + (#value in o ? o.#value : 0) + more.length * 0; };
      return [this.#helper(1), inner(other), this[tag + "Name"](), some.length > 0, Long[tag]];
    }
  };
  const A = make("a"), B = make("b");
  return [new A().run(new A()), new B().run(new B())];
});
// A queixa diz o nome que se chamou.
for (const call of [(o) => o.run(), (o) => o.other()]) {
  class A { #e = 1; run() { this.#e(); } other() { A.#s.#e(); } static #s = new A(); }
  try { call(new A()); } catch (e) { print(e.message.replace(/\[(#\w+)\]/g, ".$1")); }
}
