
  // ---- As letras que a página traz. Quem as lê e vai buscar é o navegador: aqui só se espera.

  const arrived = () => new Promise((done) => {
    const look = () => (d.missing("") ? setTimeout(look, 30) : done());
    look();
  });
  // Só depois de a página se arrumar é que se sabe quais fazem falta.
  const askLetters = async (font, text = "BESbswy") => {
    if (d.missing(font, text)) await arrived();
  };

  // Umas letras apresentadas por um programa são uma folha de estilo como as outras.
  const present = (face) => once(face, "sheet", () => {
    const sheet = document.createElement("style");
    sheet.textContent = `@font-face { font-family: "${face.family.replace(/["']/g, "")}"; src: ${own(face).source}; font-weight: ${face.weight}; font-style: ${face.style}; unicode-range: ${face.unicodeRange} }`;
    (document.head ?? document.documentElement).append(sheet);
    return sheet;
  });

  class FontFace {
    #load;
    constructor(family, source, { style = "normal", weight = "normal", stretch = "normal", unicodeRange = "U+0-10FFFF", display = "auto" } = {}) {
      const bytes = d.bytes(source);
      assign(this, { family: String(family), style, weight: String(weight), stretch, unicodeRange, display, status: "unloaded" });
      own(this).source = bytes ? `url(data:font/ttf;base64,${btoa(d.decode(bytes, "latin1"))})` : String(source);
      this.loaded = new Promise((done) => { this.#load = done; });
    }
    async load() {
      if (this.status === "unloaded") {
        this.status = "loading";
        // Os jogos carregam-nas antes de as juntarem ao documento.
        present(this);
        await askLetters(`${this.style === "normal" ? "" : "italic"} ${parseInt(this.weight) || (this.weight === "bold" ? 700 : 400)} 16px "${this.family.replace(/["']/g, "")}"`);
        this.status = "loaded";
        this.#load(this);
      }
      return this.loaded;
    }
  }

  class FontFaceSet extends EventTarget {
    #all = new Set();
    get ready() { return once(this, "ready", () => new Promise((done) => setTimeout(() => arrived().then(() => done(this)), 0))); }
    get status() { return d.missing("") ? "loading" : "loaded"; }
    get size() { return this.#all.size; }
    add(face) {
      present(face);
      this.#all.add(face);
      return this;
    }
    delete(face) {
      own(face).sheet?.remove();
      delete own(face).sheet;
      return this.#all.delete(face);
    }
    clear() { for (const face of [...this.#all]) this.delete(face); }
    has(face) { return this.#all.has(face); }
    forEach(work) { for (const face of this) work(face, face, this); }
    [Symbol.iterator]() { return this.#all.keys(); }
    values() { return this.#all.keys(); }
    async load(font, text) {
      await askLetters(font, text);
      return [...this];
    }
    check(font, text = "BESbswy") { return !d.missing(font, text); }
  }
  hide(global, { FontFace, FontFaceSet });
