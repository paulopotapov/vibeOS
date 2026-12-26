// Medidas do motor, para o `tests/js_bench.rs`: cada linha é um custo que uma aplicação grande paga muito.
function T(name, work) { const start = Date.now(); const got = work(); print(name + " " + (Date.now() - start) + " ms " + got); }
T("ler propriedades", () => { const o = {a:1,b:2,c:3,d:4,e:5,f:6,g:7,h:8,i:9,j:10,k:11,l:12}; let s = 0; for (let n = 0; n < 1e6; n++) s += o.a + o.f + o.l; return s; });
T("escrever propriedades", () => { const o = {a:0,b:0,c:0,d:0,e:0,f:0,g:0,h:0,i:0,j:0}; for (let n = 0; n < 1e6; n++) { o.a = n; o.j = n; } return o.a + o.j; });
T("chamar funções", () => { function f(a, b) { return a + b; } let s = 0; for (let n = 0; n < 2e6; n++) s = f(s, 1); return s; });
T("chamar métodos", () => { class A { x = 1; get y() { return this.x; } m(a) { return a + this.x; } } class B extends A { n(a) { return this.m(a); } } const b = new B(); let s = 0; for (let n = 0; n < 1e6; n++) s = b.n(s) + b.y - 1; return s; });
T("criar objetos", () => { let last; for (let n = 0; n < 5e5; n++) last = {a: n, b: "x", c: null, d: last && last.a, e: 1, f: 2}; return last.d; });
T("criar listas", () => { let s = 0; for (let n = 0; n < 3e5; n++) { const a = [n, n + 1, n + 2]; const [x, , z] = a; s += x + z + [...a].length; } return s; });
T("listas densas", () => { const a = []; for (let n = 0; n < 1e6; n++) a.push(n); let s = 0; for (let k = 0; k < 2; k++) for (let n = 0; n < a.length; n++) s += a[n]; return s + a.map(v => v * 2).filter(v => v % 4).reduce((t, v) => t + v, 0); });
T("closures", () => { let s = 0; for (let n = 0; n < 5e5; n++) { const f = () => n; s += f(); } return s; });
T("textos", () => { let s = ""; for (let n = 0; n < 2e5; n++) s += "ab"; let t = `${s.length}`; for (let n = 0; n < 5e4; n++) t = "<" + n + ">" + t.slice(0, 20); return s.length + t.split(">").join("").length + s.charCodeAt(1000); });
T("Map e Set", () => { const m = new Map(), s = new Set(); for (let n = 0; n < 2e5; n++) { m.set("k" + n, n); s.add(n); } let t = 0; for (let n = 0; n < 2e5; n++) t += m.get("k" + n) + (s.has(n) ? 1 : 0); return t; });
T("lixo com 100 MB vivos", () => { const keep = []; for (let n = 0; n < 250000; n++) keep.push({id: n, name: "n" + n, tags: [n], next: null}); let x; for (let n = 0; n < 2e6; n++) x = {n}; return keep.length + x.n; });
