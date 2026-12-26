// Faz a tabela das letras que o `\p{...}` das expressões regulares conhece.
//
//   npm pack unicode-match-property-value-ecmascript unicode-property-aliases-ecmascript unicode-canonical-property-names-ecmascript
//   (abrir cada um numa pasta com o nome dele)
//   node tools/unicode.mjs PASTA programs/navegador/js/unicode.bin
//
// Os nomes vêm desses pacotes e as letras vêm do próprio Node. Cada entrada tem os nomes
// separados por `|`, um 10, quantas mudanças há, e a distância entre cada mudança e a de antes:
// a primeira começa um intervalo, a segunda acaba-o, e assim por diante.
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { writeFileSync } from "node:fs";

const [folder, target] = process.argv.slice(2);
const values = createRequire(import.meta.url)(resolve(folder, "unicode-match-property-value-ecmascript/package/data/mappings.js"));
const load = async name => (await import(pathToFileURL(resolve(folder, name, "package/index.mjs")))).default;
const aliases = await load("unicode-property-aliases-ecmascript");
const canonical = await load("unicode-canonical-property-names-ecmascript");

const wanted = new Map();
const add = (pattern, names) => {
  if (!wanted.has(pattern)) wanted.set(pattern, new Set());
  for (const name of names) wanted.get(pattern).add(name);
};
const flip = map => [...map].map(([short, long]) => [long, [long, short]]);
for (const [long, names] of flip(values.get("General_Category"))) add(`gc=${long}`, names);
for (const [long, names] of flip(values.get("Script"))) add(`sc=${long}`, names.map(name => `sc=${name}`));
for (const [long, names] of flip(values.get("Script_Extensions"))) add(`scx=${long}`, names.map(name => `scx=${name}`));
for (const name of canonical) if (!["General_Category", "Script", "Script_Extensions"].includes(name)) add(name, [name]);
for (const [short, long] of aliases) if (wanted.has(long)) add(long, [short]);

const out = [];
const number = value => {
  while (value > 127) { out.push((value & 127) | 128); value >>>= 7; }
  out.push(value);
};
let count = 0;
const known = new Map();
for (const [pattern, names] of wanted) {
  let test;
  try { test = new RegExp(`^\\p{${pattern}}$`, "u"); } catch { continue; }
  const flips = [];
  let was = false;
  for (let code = 0; code <= 0x10ffff; code++) {
    const is = test.test(String.fromCodePoint(code));
    if (is !== was) { flips.push(code); was = is; }
  }
  if (was) flips.push(0x110000);
  // Muitos alfabetos têm as mesmas letras das duas maneiras: ficam juntos.
  const key = flips.join();
  if (known.has(key)) known.get(key).names.push(...names);
  else known.set(key, { names: [...names], flips });
}
for (const { names, flips } of known.values()) {
  out.push(...Buffer.from(names.join("|")), 10);
  number(flips.length);
  let last = 0;
  for (const code of flips) { number(code - last); last = code; }
  count++;
}
writeFileSync(target, Buffer.from(out));
console.log(count, "conjuntos,", out.length, "bytes, Unicode", process.versions.unicode);
