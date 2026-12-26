  // ---- Correntes (Streams): coisas que chegam aos bocados.

  const flows = new WeakMap();
  const settled = () => {
    const made = Promise.withResolvers();
    made.promise.catch(nothing);
    return made;
  };
  class ReadableStreamDefaultReader {
    #flow;
    #closed = settled();
    constructor(stream) {
      const flow = flows.get(stream);
      if (flow.reader) throw new TypeError("ReadableStream is locked");
      this.#flow = flow;
      flow.reader = this.#closed;
      flow.tell();
    }
    #mine() {
      if (!this.#flow) throw new TypeError("Reader was released");
      return this.#flow;
    }
    get closed() { return this.#closed.promise; }
    read() {
      try { return this.#mine().read(); } catch (thrown) { return Promise.reject(thrown); }
    }
    cancel(reason) { return this.#mine().cancel(reason); }
    releaseLock() {
      const flow = this.#flow;
      if (!flow) return;
      flow.reader = this.#flow = null;
      const reason = new TypeError("Reader was released");
      for (const wanted of flow.wanted.splice(0)) wanted.reject(reason);
      this.#closed.reject(reason);
    }
  }
  class ReadableStream {
    constructor(source = {}, strategy = {}) {
      const room = strategy.highWaterMark ?? 1;
      const sizeOf = strategy.size ?? (() => 1);
      const flow = {
        pieces: [], wanted: [], held: 0, state: "open", reason: undefined, reader: null, isDisturbed: false,
        isStarted: false, isPulling: false, isAgain: false, isClosing: false,
      };
      flows.set(this, flow);
      const control = {
        get desiredSize() { return flow.state === "errored" ? null : flow.state === "closed" ? 0 : room - flow.held; },
        enqueue(piece) {
          if (flow.state !== "open" || flow.isClosing) throw new TypeError("Cannot enqueue: the stream is closed");
          if (flow.wanted.length) flow.wanted.shift().resolve({ value: piece, done: false });
          else {
            const size = Number(sizeOf(piece)) || 0;
            flow.held += size;
            flow.pieces.push([piece, size]);
          }
          pull();
        },
        close() {
          if (flow.state !== "open" || flow.isClosing) return;
          flow.isClosing = true;
          if (!flow.pieces.length) finish();
        },
        error(reason) {
          if (flow.state !== "open") return;
          Object.assign(flow, { state: "errored", reason, pieces: [], held: 0 });
          for (const wanted of flow.wanted.splice(0)) wanted.reject(reason);
          flow.tell();
        },
      };
      const finish = () => {
        flow.state = "closed";
        for (const wanted of flow.wanted.splice(0)) wanted.resolve({ value: undefined, done: true });
        flow.tell();
      };
      const pull = () => {
        if (!source.pull || !flow.isStarted || flow.state !== "open" || flow.isClosing) return;
        if (!flow.wanted.length && room - flow.held <= 0) return;
        if (flow.isPulling) return void (flow.isAgain = true);
        flow.isPulling = true;
        new Promise((resolve) => resolve(source.pull(control))).then(() => {
          flow.isPulling = false;
          if (flow.isAgain) {
            flow.isAgain = false;
            pull();
          }
        }, control.error);
      };
      // Quem lê fica a saber quando acaba.
      flow.tell = () => {
        if (flow.state === "closed") flow.reader?.resolve();
        else if (flow.state === "errored") flow.reader?.reject(flow.reason);
      };
      flow.read = () => {
        flow.isDisturbed = true;
        if (flow.pieces.length) {
          const [value, size] = flow.pieces.shift();
          flow.held -= size;
          if (flow.isClosing && !flow.pieces.length) finish();
          else pull();
          return Promise.resolve({ value, done: false });
        }
        if (flow.state === "closed") return Promise.resolve({ value: undefined, done: true });
        if (flow.state === "errored") return Promise.reject(flow.reason);
        const wanted = Promise.withResolvers();
        flow.wanted.push(wanted);
        pull();
        return wanted.promise;
      };
      flow.cancel = (reason) => {
        flow.isDisturbed = true;
        if (flow.state === "errored") return Promise.reject(flow.reason);
        if (flow.state === "closed") return Promise.resolve();
        Object.assign(flow, { pieces: [], held: 0 });
        finish();
        return new Promise((resolve) => resolve(source.cancel?.(reason))).then(nothing);
      };
      new Promise((resolve) => resolve(source.start?.(control))).then(() => {
        flow.isStarted = true;
        pull();
      }, control.error);
    }
    static from(all) {
      let steps;
      return new ReadableStream({
        start() { steps = all[Symbol.asyncIterator]?.() ?? all[Symbol.iterator](); },
        async pull(control) {
          const { value, done } = await steps.next();
          if (done) control.close();
          else control.enqueue(await value);
        },
        cancel(reason) { return steps.return?.(reason); },
      }, { highWaterMark: 0 });
    }
    get locked() { return !!flows.get(this).reader; }
    getReader() { return new ReadableStreamDefaultReader(this); }
    cancel(reason) { return this.locked ? Promise.reject(new TypeError("ReadableStream is locked")) : flows.get(this).cancel(reason); }
    tee() {
      const reader = this.getReader();
      const controls = [];
      const gone = [false, false];
      let reading = null;
      const pull = () => (reading ??= reader.read().then(({ value, done }) => {
        reading = null;
        controls.forEach((control, at) => {
          if (gone[at]) return;
          if (done) control.close();
          else control.enqueue(value);
        });
      }, (reason) => controls.forEach((control) => control.error(reason))));
      return [0, 1].map((at) => new ReadableStream({
        start(control) { controls[at] = control; },
        pull,
        cancel(reason) {
          gone[at] = true;
          if (gone[0] && gone[1]) return reader.cancel(reason);
        },
      }));
    }
    async pipeTo(target, { preventClose, preventAbort, preventCancel, signal } = {}) {
      const reader = this.getReader();
      const writer = target.getWriter();
      let stop;
      const stopped = new Promise((_, reject) => { stop = () => reject(signal.reason); });
      stopped.catch(nothing);
      signal?.addEventListener("abort", stop, { once: true });
      let isReading = true;
      try {
        signal?.throwIfAborted();
        for (;;) {
          isReading = false;
          await Promise.race([writer.ready, stopped]);
          isReading = true;
          const { value, done } = await Promise.race([reader.read(), stopped]);
          if (done) break;
          isReading = false;
          const written = writer.write(value);
          written.catch(nothing);
          await Promise.race([written, stopped]);
        }
        if (!preventClose) await writer.close();
      } catch (thrown) {
        // Quem falhou avisa o outro lado.
        if (signal?.aborted || isReading) { if (!preventAbort) await writer.abort(thrown).catch(nothing); }
        if (signal?.aborted || !isReading) { if (!preventCancel) await reader.cancel(thrown).catch(nothing); }
        throw thrown;
      } finally {
        signal?.removeEventListener("abort", stop);
        reader.releaseLock();
        writer.releaseLock();
      }
    }
    pipeThrough({ readable, writable }, options) {
      this.pipeTo(writable, options).catch(nothing);
      return readable;
    }
    values({ preventCancel } = {}) {
      const reader = this.getReader();
      return {
        async next() {
          const step = await reader.read();
          if (step.done) reader.releaseLock();
          return step;
        },
        async return(value) {
          if (!preventCancel) await reader.cancel(value);
          reader.releaseLock();
          return { value, done: true };
        },
        [Symbol.asyncIterator]() { return this; },
      };
    }
    [Symbol.asyncIterator](options) { return this.values(options); }
  }
  // Já alguém leu daqui?
  const isRead = (stream) => flows.get(stream).isDisturbed;

  class WritableStreamDefaultWriter {
    #flow;
    constructor(flow) {
      if (flow.writer) throw new TypeError("WritableStream is locked");
      this.#flow = flow.writer = flow;
    }
    get closed() { return this.#flow.closed.promise; }
    get ready() { return this.#flow.tail.then(nothing, nothing); }
    get desiredSize() { return 1; }
    write(piece) { return this.#flow.write(piece); }
    close() { return this.#flow.close(); }
    abort(reason) { return this.#flow.abort(reason); }
    releaseLock() { this.#flow.writer = null; }
  }
  const sinks = new WeakMap();
  class WritableStream {
    constructor(sink = {}) {
      const flow = { writer: null, isDone: false, failed: null, closed: settled() };
      sinks.set(this, flow);
      const fail = (reason) => {
        if (flow.failed) return;
        flow.failed = { reason };
        flow.closed.reject(reason);
      };
      const control = { error: fail, signal: new AbortController().signal };
      // Uma escrita de cada vez, pela ordem em que vieram.
      flow.tail = new Promise((resolve) => resolve(sink.start?.(control))).catch(fail);
      const after = (work) => {
        const done = flow.tail.then(() => {
          if (flow.failed) throw flow.failed.reason;
          return work();
        });
        flow.tail = done.catch(fail);
        return done;
      };
      flow.write = (piece) => {
        if (flow.isDone) return Promise.reject(new TypeError("Cannot write to a closed stream"));
        return after(() => sink.write?.(piece, control));
      };
      flow.close = () => {
        if (flow.isDone) return Promise.reject(new TypeError("Stream is already closed"));
        flow.isDone = true;
        return after(async () => {
          await sink.close?.();
          flow.closed.resolve();
        });
      };
      flow.abort = async (reason) => {
        if (flow.failed || flow.isDone) return;
        fail(reason);
        await sink.abort?.(reason);
      };
    }
    get locked() { return !!sinks.get(this).writer; }
    getWriter() { return new WritableStreamDefaultWriter(sinks.get(this)); }
    close() { return sinks.get(this).close(); }
    abort(reason) { return sinks.get(this).abort(reason); }
  }

  class TransformStream {
    #readable;
    #writable;
    constructor(work = {}) {
      let out;
      let wake = null;
      const control = {
        enqueue: (piece) => out.enqueue(piece),
        error: (reason) => out.error(reason),
        terminate: () => out.close(),
        get desiredSize() { return out.desiredSize; },
      };
      const run = async (method, ...all) => {
        try { await method?.apply(work, all); } catch (thrown) {
          out.error(thrown);
          throw thrown;
        }
      };
      this.#readable = new ReadableStream({
        start(made) { out = made; },
        pull() { wake?.(); },
        cancel: (reason) => work.cancel?.(reason),
      }, { highWaterMark: 0 });
      const started = new Promise((resolve) => resolve(work.start?.(control)));
      this.#writable = new WritableStream({
        start: () => started,
        write: (piece) => (work.transform ? run(work.transform, piece, control) : out.enqueue(piece)),
        async close() {
          await run(work.flush, control);
          out.close();
        },
        abort: (reason) => out.error(reason),
      });
    }
    get readable() { return this.#readable; }
    get writable() { return this.#writable; }
  }
  class TextDecoderStream extends TransformStream {
    constructor(label, options) {
      const decoder = new TextDecoder(label, options);
      const give = (text, control) => { if (text) control.enqueue(text); };
      super({
        transform(piece, control) { give(decoder.decode(piece, { stream: true }), control); },
        flush(control) { give(decoder.decode(), control); },
      });
      this.encoding = decoder.encoding;
    }
  }
  class TextEncoderStream extends TransformStream {
    constructor() {
      super({ transform(piece, control) { control.enqueue(d.encode(String(piece))); } });
      this.encoding = "utf-8";
    }
  }
  const streamOf = (read) => new ReadableStream({
    async pull(control) {
      control.enqueue(await read());
      control.close();
    },
  }, { highWaterMark: 0 });
