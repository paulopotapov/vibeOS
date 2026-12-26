const log = (...v) => print(...v);
log("início");
Promise.resolve(1).then(v => { log("then", v); return v + 1; }).then(v => log("then", v));
(async () => { log("async a"); await null; log("async b"); const v = await new Promise(r => r(5)); log("async c", v); return "ok"; })().then(log);
Promise.reject(new Error("mau")).catch(e => log("catch", e.message)).finally(() => log("finally"));
queueMicrotask(() => log("micro"));
async function fails() { throw new TypeError("falhou"); } fails().catch(e => log(e.name));
async function tries() { try { await fails(); } catch (e) { log("apanhei", e.message); } finally { log("no fim"); } return 1; } tries();
Promise.all([1, Promise.resolve(2), new Promise(r => queueMicrotask(() => r(3)))]).then(v => log("all", v.join()));
Promise.allSettled([Promise.reject(1), 2]).then(v => log(JSON.stringify(v)));
Promise.race([new Promise(() => {}), Promise.resolve("race")]).then(log); Promise.any([Promise.reject(1), Promise.resolve("any")]).then(log); Promise.any([Promise.reject(1)]).catch(e => log(e.constructor.name, e.errors.join()));
const thenable = { then(r) { log("thenable"); r("tv"); } }; Promise.resolve(thenable).then(log); (async () => log(await thenable))();
async function* agen() { yield 1; await null; yield Promise.resolve(2); try { yield 3; } finally { log("agen limpo"); } }
(async () => { for await (const x of agen()) { log("for await", x); if (x === 3) break; } for await (const x of [Promise.resolve("s1"), "s2"]) log(x); const g = agen(); log(JSON.stringify(await g.next()), JSON.stringify(await g.return(7)), JSON.stringify(await g.next())); })();
class Q { async m() { return this.v; } v = 3; static async s() { return (await new Q().m()) * 2; } } Q.s().then(v => log("Q", v));
const chain = Promise.resolve(); let order = []; for (let i = 0; i < 3; i++) chain.then(() => order.push(i)); chain.then(() => log(order.join()));
(async () => { const results = await Promise.all([1, 2, 3].map(async x => { await null; return x * 2; })); log(results.join()); })();
new Promise((_, reject) => reject("r")).then(() => log("nunca"), r => log("rejeitado", r)); new Promise(() => { throw "dentro"; }).catch(log); let resolve; const later = new Promise(r => resolve = r); later.then(v => log("depois", v)); resolve("x"); resolve("y");
(async () => { const it = agen()[Symbol.asyncIterator](); log(typeof it.next, (await it.next()).value); let n = 0; while (n < 3) { n++; await n; } log("ciclo", n); label: for (const a of [1, 2, 3, 4, 5, 6, 7, 8, 9]) { for (const b of [1, 2]) { await b; if (b === 1) continue label; log("nunca"); } } log("saiu"); })();
Promise.resolve().then(() => { throw new RangeError("encadeado"); }).then(() => log("não")).catch(e => { log(e.message); return "recuperado"; }).then(log); class SP extends Promise {} log(new SP(() => {}) instanceof SP, SP.resolve(1) instanceof SP, SP.resolve(1).then(() => {}) instanceof SP);
log("fim do programa");
{
  const feita = new Promise((dar) => dar(1));
  const Outra = function (fazer) { this.eu = "outra"; fazer((valor) => log("outra", valor), () => {}); };
  (feita.constructor = {})[Symbol.species] = Outra;
  const nova = feita.then((um) => um + 1);
  log(nova instanceof Outra, nova.eu, typeof Promise.prototype.finally);
}
