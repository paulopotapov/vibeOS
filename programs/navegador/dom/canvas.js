
  // ---- Desenhos feitos por programas. Quase tudo se faz em Rust, no `easel`.

  class CanvasRenderingContext2D {
    constructor() { throw new TypeError("Illegal constructor"); }
    getContextAttributes() { return { alpha: true, colorSpace: "srgb", desynchronized: false, willReadFrequently: false }; }
    isContextLost() { return false; }
    getTransform() { return new DOMMatrix(d.matrix(this)); }
    measureText(text) {
      const [width, size, base] = d.measure(this, text);
      const start = { center: width / 2, right: width, end: width }[this.textAlign] ?? 0;
      return create(TextMetrics.prototype, Object.getOwnPropertyDescriptors({
        width, actualBoundingBoxLeft: start, actualBoundingBoxRight: width - start,
        actualBoundingBoxAscent: (base - 0.2) * size, actualBoundingBoxDescent: Math.max(0, 0.75 - base) * size,
        fontBoundingBoxAscent: base * size, fontBoundingBoxDescent: (1 - base) * size,
        emHeightAscent: base * size, emHeightDescent: (1 - base) * size, alphabeticBaseline: (base - 0.75) * size,
      }));
    }
    createImageData(width, height) {
      return typeof width === "object" ? new ImageData(width.width, width.height) : new ImageData(Math.abs(width), Math.abs(height));
    }
    getImageData(x, y, width, height) {
      [x, y, width, height] = [x, y, width, height].map((value) => Math.trunc(value));
      if (!width || !height) throw failure("IndexSizeError", `The source ${width ? "height" : "width"} is 0.`);
      // Uma medida para trás conta para o outro lado.
      if (width < 0) [x, width] = [x + width, -width];
      if (height < 0) [y, height] = [y + height, -height];
      return new ImageData(new Uint8ClampedArray(d.dots(this, x, y, width, height).buffer), width, height);
    }
    putImageData(image, x, y, left = 0, top = 0, width = image.width, height = image.height) {
      if (!(image instanceof ImageData)) throw new TypeError("parameter 1 is not of type 'ImageData'.");
      if (width < 0) [left, width] = [left + width, -width];
      if (height < 0) [top, height] = [top + height, -height];
      // O que sobra para cima ou para a esquerda da imagem não existe.
      if (left < 0) [left, width] = [0, width + left];
      if (top < 0) [top, height] = [0, height + top];
      d.putDots(this, image.data, image.width, x, y, left, top, width, height);
    }
    drawFocusIfNeeded() {}
  }
  class CanvasGradient { constructor() { throw new TypeError("Illegal constructor"); } }
  class CanvasPattern { constructor() { throw new TypeError("Illegal constructor"); } }
  class TextMetrics { constructor() { throw new TypeError("Illegal constructor"); } }
  class Path2D {
    constructor(from) { return Object.setPrototypeOf(d.path(from), new.target.prototype); }
  }
  d.teach(CanvasRenderingContext2D.prototype, Path2D.prototype, CanvasGradient.prototype, CanvasPattern.prototype, failure);

  class ImageData {
    constructor(data, width, height) {
      if (typeof data === "number") [data, width, height] = [null, data, width];
      if (!(width > 0) || (height !== undefined && !(height > 0))) throw failure("IndexSizeError", "The source width or height is zero or not a number.");
      data ??= new Uint8ClampedArray(width * height * 4);
      height ??= Math.ceil(data.length / 4 / width);
      if (!data.length || data.length !== width * height * 4) throw failure("InvalidStateError", "The input data length is not equal to (4 * width * height).");
      const hold = (name, value) => defineProperty(this, name, { value, enumerable: true });
      hold("data", data);
      hold("width", width);
      hold("height", height);
      hold("colorSpace", "srgb");
    }
  }

  const sizeOf = (canvas, name, usual) => {
    const size = parseInt(d.get(canvas, name));
    return size >= 0 ? size : usual;
  };
  const brushOf = (canvas) => (own(canvas).context ??= d.easel(canvas));
  // Uma folha solta com o que está noutra, ou numa imagem.
  const copyOf = (from, width, height, x = 0, y = 0) => {
    const canvas = d.create("canvas", "");
    d.put(canvas, "width", String(width));
    d.put(canvas, "height", String(height));
    const brush = brushOf(canvas);
    if (from instanceof ImageData) brush.putImageData(from, -x, -y);
    else brush.drawImage(from, -x, -y);
    canvas.close = () => {};
    return canvas;
  };
  const base64 = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at += 3072) text += btoa(String.fromCharCode(...bytes.subarray(at, at + 3072)));
    return text;
  };
  const createImageBitmap = async (from, x, y, width, height) => {
    if (from instanceof Blob) {
      const image = document.createElement("img");
      image.src = `data:${from.type || "image/png"};base64,${base64(bytesOf(from))}`;
      await new Promise((done, refuse) => {
        image.onload = done;
        image.onerror = () => refuse(failure("InvalidStateError", "The source image could not be decoded."));
      });
      from = image;
    }
    if (typeof x !== "number") [x, y, width, height] = [0, 0, from.naturalWidth ?? from.width, from.naturalHeight ?? from.height];
    return copyOf(from, width, height, x, y);
  };
  // Uma folha que não está na página é um `<canvas>` como os outros.
  function OffscreenCanvas(width, height) {
    if (!new.target) throw new TypeError("Please use the 'new' operator.");
    const canvas = d.create("canvas", "");
    d.put(canvas, "width", String(width));
    d.put(canvas, "height", String(height));
    return canvas;
  }
  OffscreenCanvas.prototype = HTMLCanvasElement.prototype;

  class DOMPoint {
    constructor(x = 0, y = 0, z = 0, w = 1) { Object.assign(this, { x, y, z, w }); }
    static fromPoint({ x, y, z, w } = {}) { return new this(x, y, z, w); }
    matrixTransform(matrix) { return DOMMatrix.fromMatrix(matrix).transformPoint(this); }
    toJSON() { return { ...this }; }
  }
  // Só as contas do plano: aqui não há três dimensões.
  class DOMMatrix {
    constructor(from = [1, 0, 0, 1, 0, 0]) {
      if (typeof from === "string") from = (from.match(/-?[\d.]+(e-?\d+)?/gi) ?? [1, 0, 0, 1, 0, 0]).map(Number);
      const [a, b, c, d, e, f] = from.length === 16 ? [0, 1, 4, 5, 12, 13].map((at) => from[at]) : from;
      Object.assign(this, { a, b, c, d, e, f });
    }
    static fromMatrix({ a = 1, b = 0, c = 0, d = 1, e = 0, f = 0 } = {}) { return new this([a, b, c, d, e, f]); }
    static fromFloat32Array(list) { return new this([...list]); }
    static fromFloat64Array(list) { return new this([...list]); }
    get is2D() { return true; }
    get isIdentity() { return `${[this.a, this.b, this.c, this.d, this.e, this.f]}` === "1,0,0,1,0,0"; }
    multiply(other = {}) { return DOMMatrix.fromMatrix(this).multiplySelf(other); }
    translate(x, y) { return DOMMatrix.fromMatrix(this).translateSelf(x, y); }
    scale(x, y) { return DOMMatrix.fromMatrix(this).scaleSelf(x, y); }
    rotate(angle) { return DOMMatrix.fromMatrix(this).rotateSelf(angle); }
    inverse() { return DOMMatrix.fromMatrix(this).invertSelf(); }
    multiplySelf({ a = 1, b = 0, c = 0, d = 1, e = 0, f = 0 }) {
      const { a: ma, b: mb, c: mc, d: md, e: me, f: mf } = this;
      return Object.assign(this, { a: ma * a + mc * b, b: mb * a + md * b, c: ma * c + mc * d, d: mb * c + md * d, e: ma * e + mc * f + me, f: mb * e + md * f + mf });
    }
    preMultiplySelf(other) { return Object.assign(this, DOMMatrix.fromMatrix(other).multiplySelf(this)); }
    translateSelf(e = 0, f = 0) { return this.multiplySelf({ e, f }); }
    scaleSelf(a = 1, d = a) { return this.multiplySelf({ a, d }); }
    rotateSelf(angle = 0) {
      const [sin, cos] = [Math.sin((angle * Math.PI) / 180), Math.cos((angle * Math.PI) / 180)];
      return this.multiplySelf({ a: cos, b: sin, c: -sin, d: cos });
    }
    invertSelf() {
      const { a, b, c, d, e, f } = this;
      const area = a * d - b * c;
      return Object.assign(this, { a: d / area, b: -b / area, c: -c / area, d: a / area, e: (c * f - d * e) / area, f: (b * e - a * f) / area });
    }
    transformPoint({ x = 0, y = 0, z = 0, w = 1 } = {}) { return new DOMPoint(this.a * x + this.c * y + this.e * w, this.b * x + this.d * y + this.f * w, z, w); }
    toFloat32Array() { const { a, b, c, d, e, f } = this; return new Float32Array([a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1]); }
    toString() { return `matrix(${[this.a, this.b, this.c, this.d, this.e, this.f].join(", ")})`; }
  }
  for (const [name, letter] of Object.entries({ m11: "a", m12: "b", m21: "c", m22: "d", m41: "e", m42: "f" })) {
    defineProperty(DOMMatrix.prototype, name, { get() { return this[letter]; }, set(value) { this[letter] = value; }, configurable: true });
  }
  hide(global, {
    CanvasRenderingContext2D, OffscreenCanvasRenderingContext2D: CanvasRenderingContext2D, CanvasGradient, CanvasPattern, TextMetrics, Path2D, ImageData, OffscreenCanvas,
    ImageBitmap: HTMLCanvasElement, createImageBitmap, DOMPoint, DOMPointReadOnly: DOMPoint, DOMMatrix, DOMMatrixReadOnly: DOMMatrix,
  });
