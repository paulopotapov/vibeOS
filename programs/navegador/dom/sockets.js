  // ---- Ligações que ficam abertas: `EventSource` e `WebSocket`.

  const CloseEvent = kindOfEvent("CloseEvent", { code: 0, reason: "", wasClean: false });

  class EventSource extends EventTarget {
    #stopper = null;
    #retry = 3000;
    #lastId = "";
    constructor(address, options) {
      super();
      const url = absolute(address);
      if (url === null) throw failure("SyntaxError", `Cannot open an EventSource to '${address}'.`);
      this.url = url;
      this.withCredentials = !!options?.withCredentials;
      this.readyState = 0;
      this.#connect();
    }
    async #connect() {
      const stopper = (this.#stopper = new AbortController());
      const headers = new Headers({ accept: "text/event-stream" });
      if (this.#lastId) headers.set("last-event-id", this.#lastId);
      let answer = null;
      try {
        answer = await request("GET", this.url, headers, null, "cors", { credentials: this.withCredentials ? "include" : "same-origin", signal: stopper.signal });
        const kind = new Headers(answer.headers).get("content-type") ?? "";
        if (answer.status !== 200 || !/^text\/event-stream\b/i.test(kind)) {
          stopper.abort();
          this.readyState = 2;
          return void send(this, new Event("error"));
        }
        if (this.readyState === 2) return;
        this.readyState = 1;
        send(this, new Event("open"));
        await this.#listen(answer.stream, URL.parse(answer.address)?.origin ?? "");
      } catch {}
      // Caiu: volta-se a ligar daqui a um bocado.
      if (this.readyState === 2) return;
      this.readyState = 0;
      send(this, new Event("error"));
      later(() => { if (this.readyState === 0 && stopper === this.#stopper) this.#connect(); }, this.#retry);
    }
    async #listen(stream, origin) {
      const decoder = new TextDecoder();
      let text = "";
      let kind = "";
      let data = [];
      for await (const piece of stream) {
        text += decoder.decode(piece, { stream: true });
        // Um `\r` no fim pode ainda ter um `\n` a caminho.
        const lines = text.split(/\r\n|\n|\r(?!$)/);
        text = lines.pop();
        for (const line of lines) {
          if (this.readyState === 2) return;
          if (line === "") {
            if (data.length) send(this, new MessageEvent(kind || "message", { data: data.join("\n"), lastEventId: this.#lastId, origin }));
            [kind, data] = ["", []];
            continue;
          }
          const at = line.indexOf(":");
          if (at === 0) continue;
          const name = at < 0 ? line : line.slice(0, at);
          const value = at < 0 ? "" : line.slice(at + (line[at + 1] === " " ? 2 : 1));
          if (name === "data") data.push(value);
          else if (name === "event") kind = value;
          else if (name === "id" && !value.includes("\0")) this.#lastId = value;
          else if (name === "retry" && /^\d+$/.test(value)) this.#retry = Number(value);
        }
      }
    }
    close() {
      this.readyState = 2;
      this.#stopper?.abort();
    }
  }
  accessors(EventSource.prototype, ["open", "message", "error"]);
  for (const object of [EventSource, EventSource.prototype]) hide(object, { CONNECTING: 0, OPEN: 1, CLOSED: 2 });

  // O SHA-1, que só serve para o servidor de um `WebSocket` provar que percebeu o pedido.
  const sha1 = (bytes) => {
    const all = new Uint8Array((bytes.length + 72) & ~63);
    all.set(bytes);
    all[bytes.length] = 0x80;
    new DataView(all.buffer).setUint32(all.length - 4, bytes.length * 8);
    const turn = (word, by) => (word << by) | (word >>> (32 - by));
    const state = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    const view = new DataView(all.buffer);
    const words = new Array(80);
    for (let start = 0; start < all.length; start += 64) {
      let [a, b, c, e, f] = state;
      for (let at = 0; at < 80; at++) {
        words[at] = at < 16 ? view.getInt32(start + at * 4) : turn(words[at - 3] ^ words[at - 8] ^ words[at - 14] ^ words[at - 16], 1);
        const mixed = at < 20 ? (b & c) | (~b & e) : at < 40 ? b ^ c ^ e : at < 60 ? (b & c) | (b & e) | (c & e) : b ^ c ^ e;
        const fixed = [0x5a827999, 0x6ed9eba1, 0x8f1bbcdc, 0xca62c1d6][(at / 20) | 0];
        [a, b, c, e, f] = [(turn(a, 5) + mixed + f + fixed + words[at]) | 0, a, turn(b, 30), c, e];
      }
      [a, b, c, e, f].forEach((word, at) => { state[at] = (state[at] + word) | 0; });
    }
    const out = new DataView(new ArrayBuffer(20));
    state.forEach((word, at) => out.setInt32(at * 4, word));
    return new Uint8Array(out.buffer);
  };
  const base64Of = (bytes) => btoa(String.fromCharCode(...bytes));
  // Quanto pode ter uma mensagem.
  const MOST_MESSAGE = 16 << 20;

  class WebSocket extends EventTarget {
    #id = 0;
    #raw = new Uint8Array(0);
    #parts = [];
    #partKind = 0;
    #size = 0;
    #closing = null;
    binaryType = "blob";
    extensions = "";
    protocol = "";
    readyState = 0;
    bufferedAmount = 0;
    constructor(address, protocols = []) {
      super();
      const url = URL.parse(absolute(address) ?? "");
      const scheme = { "ws:": "http:", "wss:": "https:", "http:": "http:", "https:": "https:" }[url?.protocol];
      if (!scheme || url.hash) throw failure("SyntaxError", `Failed to construct 'WebSocket': the URL '${address}' is invalid.`);
      const names = typeof protocols === "string" ? [protocols] : [...protocols].map(String);
      if (new Set(names).size !== names.length || names.some((name) => !/^[!#$%&'*+.^`|~\w-]+$/.test(name))) throw failure("SyntaxError", "Invalid subprotocol");
      const rest = url.href.slice(url.protocol.length);
      this.url = (scheme === "https:" ? "wss:" : "ws:") + rest;
      const key = base64Of(crypto.getRandomValues(new Uint8Array(16)));
      const headers = [["sec-websocket-key", key]];
      if (names.length) headers.push(["sec-websocket-protocol", names.join(", ")]);
      this.#id = ++lastAsk;
      asked.set(this.#id, {
        head: ({ status, headers: all }) => {
          const got = new Headers(all);
          const proof = base64Of(sha1(d.encode(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11")));
          const chosen = got.get("sec-websocket-protocol") ?? "";
          if (status !== 101 || got.get("sec-websocket-accept") !== proof || (chosen && !names.includes(chosen))) return this.#drop(1006, "", false);
          this.protocol = chosen;
          this.readyState = 1;
          send(this, new Event("open"));
        },
        data: (bytes) => this.#arrived(bytes),
        end: () => this.#drop(1006, "", false),
      });
      d.ask(this.#id, "GET", scheme + rest, headers, null, "websocket", "include", "follow");
    }
    // Uma mensagem para o servidor vai sempre baralhada com quatro bytes ao acaso.
    #frame(kind, data) {
      const length = data.length;
      const head = length < 126 ? 2 : length < 65536 ? 4 : 10;
      const out = new Uint8Array(head + 4 + length);
      const view = new DataView(out.buffer);
      out[0] = 0x80 | kind;
      out[1] = 0x80 | (length < 126 ? length : length < 65536 ? 126 : 127);
      if (head === 4) view.setUint16(2, length);
      else if (head === 10) view.setUint32(6, length);
      const mask = crypto.getRandomValues(out.subarray(head, head + 4));
      for (let at = 0; at < length; at++) out[head + 4 + at] = data[at] ^ mask[at & 3];
      d.transmit(this.#id, out);
    }
    send(data) {
      if (this.readyState === 0) throw failure("InvalidStateError", "Still in CONNECTING state.");
      if (this.readyState !== 1) return;
      if (data instanceof Blob) return this.#frame(2, bytesOf(data));
      const bytes = d.bytes(data);
      if (bytes) this.#frame(2, bytes);
      else this.#frame(1, d.encode(String(data)));
    }
    close(code, reason = "") {
      if (code !== undefined && code !== 1000 && (code < 3000 || code > 4999)) throw failure("InvalidAccessError", "The code must be either 1000, or between 3000 and 4999.");
      const text = d.encode(String(reason));
      if (text.length > 123) throw failure("SyntaxError", "The message must not be greater than 123 bytes.");
      if (this.readyState > 1) return;
      if (this.readyState === 0) {
        this.readyState = 2;
        return void later(() => this.#drop(1006, "", false));
      }
      this.readyState = 2;
      this.#frame(8, code === undefined ? text.slice(0, 0) : Uint8Array.from([code >> 8, code & 255, ...text]));
      // Se o servidor não se despedir, desliga-se na mesma.
      later(() => this.#drop(1006, "", false), 10000);
    }
    #drop(code, reason, wasClean) {
      if (this.readyState === 3) return;
      const failed = !wasClean && this.readyState !== 2;
      this.readyState = 3;
      give(this.#id);
      if (failed) send(this, new Event("error"));
      send(this, new CloseEvent("close", { code, reason, wasClean }));
    }
    #arrived(bytes) {
      if (this.#raw.length) {
        const all = new Uint8Array(this.#raw.length + bytes.length);
        all.set(this.#raw);
        all.set(bytes, this.#raw.length);
        bytes = all;
      }
      let at = 0;
      while (this.readyState === 1 || this.readyState === 2) {
        if (bytes.length - at < 2) break;
        const [first, second] = [bytes[at], bytes[at + 1]];
        let length = second & 127;
        let head = 2;
        const extra = length === 126 ? 2 : length === 127 ? 8 : 0;
        if (bytes.length - at < 2 + extra) break;
        if (extra) {
          length = 0;
          for (let i = 0; i < extra; i++) length = length * 256 + bytes[at + 2 + i];
          head += extra;
        }
        // O servidor não baralha, e sem combinar nada não usa os outros bits.
        if (first & 0x70 || second & 0x80 || length > MOST_MESSAGE) return this.#drop(1002, "", false);
        if (bytes.length - at < head + length) break;
        this.#take(first & 15, !!(first & 0x80), bytes.slice(at + head, at + head + length));
        at += head + length;
      }
      this.#raw = bytes.slice(at);
    }
    #take(kind, isLast, data) {
      if (kind === 9) return this.#frame(10, data);
      if (kind === 10) return;
      if (kind === 8) {
        const code = data.length >= 2 ? (data[0] << 8) | data[1] : 1005;
        // Devolve-se a despedida, se não tiver sido daqui que partiu.
        if (this.readyState === 1) this.#frame(8, data.slice(0, 2));
        this.readyState = 2;
        return this.#drop(code, d.decode(data.slice(2), "utf-8"), true);
      }
      if (kind > 2 || (kind === 0) !== (this.#partKind !== 0)) return this.#drop(1002, "", false);
      this.#partKind ||= kind;
      this.#parts.push(data);
      this.#size += data.length;
      if (this.#size > MOST_MESSAGE) return this.#drop(1009, "", false);
      if (!isLast) return;
      const whole = this.#parts.length === 1 ? this.#parts[0] : bytesOf(new Blob(this.#parts));
      const isText = this.#partKind === 1;
      [this.#parts, this.#partKind, this.#size] = [[], 0, 0];
      if (this.readyState !== 1) return;
      const value = isText ? d.decode(whole, "utf-8") : this.binaryType === "arraybuffer" ? whole.slice().buffer : new Blob([whole]);
      send(this, new MessageEvent("message", { data: value, origin: new URL(this.url).origin }));
    }
  }
  accessors(WebSocket.prototype, ["open", "message", "error", "close"]);
  for (const object of [WebSocket, WebSocket.prototype]) hide(object, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
