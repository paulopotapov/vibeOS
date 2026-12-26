
  // ---- Som. As contas fazem-se em Rust, na mesa de `audio`; aqui estão os nomes que as
  // páginas conhecem, e o que elas esperam que aconteça.

  // Uma página só faz barulho depois de a pessoa lhe mexer.
  let isTouched = false;
  const patient = new Set();
  const touch = () => {
    if (isTouched) return;
    isTouched = true;
    for (const work of patient) work();
    patient.clear();
  };
  for (const name of ["down", "key", "confirm"]) {
    const work = d[name];
    d[name] = (...given) => { touch(); return work(...given); };
  }

  const audioRate = 48000;
  const finite = (value, name = "value") => {
    value = Number(value);
    if (!Number.isFinite(value)) throw new TypeError(`The provided ${name} is non-finite.`);
    return value;
  };
  const positive = (value, name) => {
    value = finite(value, name);
    if (value < 0) throw new RangeError(`The ${name} provided (${value}) cannot be negative.`);
    return value;
  };
  const floatsOf = (bytes) => new Float32Array(bytes.buffer);
  const closed = () => failure("InvalidStateError", "The AudioContext is closed.");

  class AudioParam {
    constructor(node, index) {
      const [value, minValue, maxValue] = d.dial(own(node).gear, index);
      assign(own(this), { node, index, gear: own(node).gear, desk: own(node.context).desk, defaultValue: value, minValue, maxValue, rate: "a-rate" });
    }
    get defaultValue() { return own(this).defaultValue; }
    get minValue() { return own(this).minValue; }
    get maxValue() { return own(this).maxValue; }
    get value() { return d.dialNow(own(this).gear, own(this).index); }
    set value(value) {
      const mine = own(this);
      d.dialSet(mine.gear, mine.index, finite(value), d.deskTime(mine.desk));
    }
    get automationRate() { return own(this).rate; }
    set automationRate(rate) {
      own(this).rate = rate;
      d.dialSlow(own(this).gear, own(this).index, rate === "k-rate");
    }
    #mark(way, value, time, extra = 0) {
      const mine = own(this);
      if (!d.dialMark(mine.gear, mine.index, way, value, time, extra, d.deskTime(mine.desk))) throw failure("NotSupportedError", "The change overlaps with setValueCurveAtTime().");
      return this;
    }
    setValueAtTime(value, time) { return this.#mark(0, finite(value), positive(time, "time")); }
    linearRampToValueAtTime(value, time) { return this.#mark(1, finite(value), positive(time, "time")); }
    exponentialRampToValueAtTime(value, time) {
      if (Math.fround(finite(value)) === 0) throw new RangeError(`The float target value provided (${value}) should not be in the range (-1.40130e-45, 1.40130e-45).`);
      return this.#mark(2, value, positive(time, "time"));
    }
    setTargetAtTime(value, time, slowness) {
      value = finite(value);
      [time, slowness] = [positive(time, "time"), positive(slowness, "time constant")];
      return slowness === 0 ? this.#mark(0, value, time) : this.#mark(3, value, time, slowness);
    }
    setValueCurveAtTime(values, time, duration) {
      if (values.length < 2) throw failure("InvalidStateError", `The curve length provided (${values.length}) is less than the minimum bound (2).`);
      if (!(finite(duration, "duration") > 0)) throw new RangeError(`The duration provided (${duration}) is less than or equal to the minimum bound (0).`);
      return this.#mark(4, values, positive(time, "time"), duration);
    }
    cancelScheduledValues(time) { return this.#cancel(time, false); }
    cancelAndHoldAtTime(time) { return this.#cancel(time, true); }
    #cancel(time, isHeld) {
      d.dialCancel(own(this).gear, own(this).index, positive(time, "time"), isHeld);
      return this;
    }
  }

  class AudioNode extends EventTarget {
    constructor(context, kind, more, inputs = 1, outputs = 1, extra) {
      super();
      if (!(context instanceof BaseAudioContext)) throw new TypeError("parameter 1 is not of type 'BaseAudioContext'.");
      const { desk } = own(context);
      assign(own(this), { context, inputs, outputs, desk, gear: typeof kind === "string" ? d.gear(desk, kind, more, extra) : kind });
      this.channelCount = 2;
      this.channelCountMode = "max";
      this.channelInterpretation = "speakers";
    }
    get context() { return own(this).context; }
    get numberOfInputs() { return own(this).inputs; }
    get numberOfOutputs() { return own(this).outputs; }
    connect(to, output = 0, input = 0) {
      const mine = own(this);
      if (output >= mine.outputs) throw failure("IndexSizeError", `output index (${output}) exceeds number of outputs (${mine.outputs}).`);
      if (to instanceof AudioParam) {
        const { node, index, gear } = own(to);
        if (node.context !== mine.context) throw failure("InvalidAccessError", "cannot connect to an AudioParam belonging to a different audio context.");
        d.wire(mine.gear, output, gear, index, true);
        return undefined;
      }
      if (!(to instanceof AudioNode)) throw new TypeError("Failed to execute 'connect' on 'AudioNode': Overload resolution failed.");
      if (to.context !== mine.context) throw failure("InvalidAccessError", "cannot connect to an AudioNode belonging to a different audio context.");
      if (input >= to.numberOfInputs) throw failure("IndexSizeError", `input index (${input}) exceeds number of inputs (${to.numberOfInputs}).`);
      d.wire(mine.gear, output, own(to).gear, input, false);
      return to;
    }
    disconnect(to, output = -1) {
      const mine = own(this);
      if (typeof to === "number") [to, output] = [undefined, to];
      d.unwire(mine.desk, mine.gear, output, to ? own(to).gear : null, to instanceof AudioParam ? own(to).index : -1);
    }
  }
  // Os valores de uma peça, pela ordem em que estão em Rust.
  const dials = (Class, names) => {
    names.split(" ").forEach((name, index) => defineProperty(Class.prototype, name, {
      get() { return once(this, name, () => new AudioParam(this, index)); }, configurable: true, enumerable: true,
    }));
  };
  // Põe o que veio nas opções: os números nos valores, o resto tal e qual.
  const setUp = (node, options) => {
    for (const [name, value] of Object.entries(options ?? {})) {
      if (value === undefined) continue;
      if (node[name] instanceof AudioParam) node[name].value = value;
      else if (name in node) node[name] = value;
    }
    return node;
  };

  // O que faz som à hora marcada.
  let lastSource = 0;
  class AudioScheduledSourceNode extends AudioNode {
    start(when = 0) { startSource(this, when, 0, -1); }
    stop(when = 0) {
      const mine = own(this);
      if (!mine.id) throw failure("InvalidStateError", "cannot call stop without calling start first.");
      d.halt(mine.gear, positive(when, "stop time"));
    }
  }
  const startSource = (node, when, offset, length) => {
    const mine = own(node);
    when = positive(when, "start time");
    if (mine.id) throw failure("InvalidStateError", "cannot call start more than once.");
    mine.id = ++lastSource;
    const desk = own(node.context);
    desk.playing.set(mine.id, node);
    d.begin(mine.desk, mine.gear, when, offset, length, mine.id);
    // Quem começa a tocar depois de a pessoa mexer na página quer ser ouvido.
    if (isTouched && desk.isWaiting) node.context.resume?.();
  };
  accessors(AudioScheduledSourceNode.prototype, ["ended"]);

  class GainNode extends AudioNode {
    constructor(context, options) { super(context, "gain"); setUp(this, options); }
  }
  dials(GainNode, "gain");
  class ConstantSourceNode extends AudioScheduledSourceNode {
    constructor(context, options) { super(context, "constant", 0, 0); setUp(this, options); }
  }
  dials(ConstantSourceNode, "offset");
  class PeriodicWave {
    constructor(context, { real, imag, disableNormalization = false } = {}) {
      const size = (real ?? imag)?.length ?? 2;
      if ((real && imag && real.length !== imag.length) || size < 2) throw failure("IndexSizeError", "The lengths of real and imag do not match, or are too short.");
      own(this).wave = d.wave(real ?? new Float32Array(size), imag ?? (real ? new Float32Array(size) : new Float32Array([0, 1])), !!disableNormalization);
    }
  }
  class OscillatorNode extends AudioScheduledSourceNode {
    #type = "sine";
    constructor(context, { periodicWave, type, ...options } = {}) {
      super(context, "wave", 0, 0);
      setUp(this, options);
      if (type !== undefined && !periodicWave) this.type = type;
      if (periodicWave) this.setPeriodicWave(periodicWave);
    }
    get type() { return this.#type; }
    set type(type) {
      if (type === "custom") throw failure("InvalidStateError", "'type' cannot be set directly to 'custom'.  Use setPeriodicWave() to create a custom Oscillator type.");
      if (!["sine", "square", "sawtooth", "triangle"].includes(type)) return;
      this.#type = type;
      d.fit(own(this).gear, type);
    }
    setPeriodicWave(wave) {
      this.#type = "custom";
      d.fit(own(this).gear, own(wave).wave);
    }
  }
  dials(OscillatorNode, "frequency detune");

  // Um som guardado. Enquanto ninguém lhe mexer nas amostras, nem saem de Rust.
  class AudioBuffer {
    constructor({ numberOfChannels = 1, length, sampleRate }) {
      if (!(length > 0) || !(sampleRate >= 3000 && sampleRate <= 768000) || !(numberOfChannels > 0 && numberOfChannels <= 32)) throw failure("NotSupportedError", "The number of channels, frames or the sample rate provided is outside the allowed range.");
      assign(own(this), { count: numberOfChannels, length: Math.floor(length), rate: sampleRate, sides: Array.from({ length: numberOfChannels }, () => new Float32Array(length)) });
    }
    get length() { return own(this).length; }
    get sampleRate() { return own(this).rate; }
    get duration() { return this.length / this.sampleRate; }
    get numberOfChannels() { return own(this).count; }
    getChannelData(side) {
      const mine = own(this);
      if (!(side < mine.count)) throw failure("IndexSizeError", `channel index (${side}) exceeds number of channels (${mine.count}).`);
      mine.sides ??= d.soundSides(mine.sound, mine.rate).map(floatsOf);
      return mine.sides[side];
    }
    copyFromChannel(to, side, start = 0) { to.set(this.getChannelData(side).subarray(start, start + to.length)); }
    copyToChannel(from, side, start = 0) {
      const all = this.getChannelData(side);
      all.set(from.subarray(0, Math.max(0, all.length - start)), start);
    }
  }
  const soundOf = (buffer) => {
    const { sides, rate, sound } = own(buffer);
    return sides ? d.sound(sides, rate) : sound;
  };
  const bufferOf = (sound, rate) => {
    const [ownRate, length, count] = d.soundFacts(sound);
    const buffer = create(AudioBuffer.prototype);
    assign(own(buffer), { sound, rate, count, length: Math.ceil((length * rate) / ownRate - 1e-6) });
    return buffer;
  };
  class AudioBufferSourceNode extends AudioScheduledSourceNode {
    #buffer = null;
    #loop = [false, 0, 0];
    constructor(context, options) { super(context, "tape", 0, 0); setUp(this, options); }
    get buffer() { return this.#buffer; }
    set buffer(buffer) {
      if (buffer !== null && !(buffer instanceof AudioBuffer)) throw new TypeError("Failed to convert value to 'AudioBuffer'.");
      if (buffer && this.#buffer) throw failure("InvalidStateError", "Cannot set buffer to non-null after it has been already been set to a non-null buffer");
      this.#buffer = buffer;
      if (buffer && own(this).id) d.fit(own(this).gear, soundOf(buffer));
    }
    #turn(at, value) {
      this.#loop[at] = value;
      d.fit(own(this).gear, ...this.#loop);
    }
    get loop() { return this.#loop[0]; }
    set loop(value) { this.#turn(0, !!value); }
    get loopStart() { return this.#loop[1]; }
    set loopStart(value) { this.#turn(1, finite(value)); }
    get loopEnd() { return this.#loop[2]; }
    set loopEnd(value) { this.#turn(2, finite(value)); }
    start(when = 0, offset = 0, duration) {
      // As amostras que se ouvem são as que lá estão quando ele começa.
      if (this.#buffer && !own(this).id) d.fit(own(this).gear, soundOf(this.#buffer));
      startSource(this, when, positive(offset, "offset"), duration === undefined ? -1 : positive(duration, "duration"));
    }
  }
  dials(AudioBufferSourceNode, "playbackRate detune");

  class BiquadFilterNode extends AudioNode {
    #type = "lowpass";
    constructor(context, options) { super(context, "filter"); setUp(this, options); }
    get type() { return this.#type; }
    set type(type) {
      if (!["lowpass", "highpass", "bandpass", "lowshelf", "highshelf", "peaking", "notch", "allpass"].includes(type)) return;
      this.#type = type;
      d.fit(own(this).gear, type);
    }
    getFrequencyResponse(hertz, much, turn) {
      const [one, other] = d.response(own(this).gear, hertz).map(floatsOf);
      much.set(one);
      turn.set(other);
    }
  }
  dials(BiquadFilterNode, "frequency detune Q gain");
  class DelayNode extends AudioNode {
    constructor(context, { maxDelayTime = 1, ...options } = {}) {
      if (!(maxDelayTime > 0 && maxDelayTime < 180)) throw failure("NotSupportedError", `The max delay time provided (${maxDelayTime}) is outside the range (0, 180).`);
      super(context, "delay", maxDelayTime);
      setUp(this, options);
    }
  }
  dials(DelayNode, "delayTime");
  class StereoPannerNode extends AudioNode {
    constructor(context, options) { super(context, "pan"); setUp(this, options); }
  }
  dials(StereoPannerNode, "pan");
  class PannerNode extends AudioNode {
    #facts = { refDistance: 1, maxDistance: 10000, rolloffFactor: 1, distanceModel: "inverse" };
    constructor(context, options) {
      super(context, "space");
      assign(this, { panningModel: "equalpower", coneInnerAngle: 360, coneOuterAngle: 360, coneOuterGain: 0 });
      setUp(this, options);
    }
    static fact(name) {
      return {
        get() { return this.#facts[name]; },
        set(value) {
          const facts = this.#facts;
          if (name === "distanceModel" ? !["linear", "inverse", "exponential"].includes(value) : !(finite(value) >= 0)) return;
          facts[name] = value;
          d.fit(own(this).gear, facts.refDistance, facts.maxDistance, facts.rolloffFactor, ["linear", "inverse", "exponential"].indexOf(facts.distanceModel));
        },
        configurable: true, enumerable: true,
      };
    }
    setPosition(x, y, z) { [this.positionX.value, this.positionY.value, this.positionZ.value] = [x, y, z]; }
    setOrientation(x, y, z) { [this.orientationX.value, this.orientationY.value, this.orientationZ.value] = [x, y, z]; }
  }
  for (const name of ["refDistance", "maxDistance", "rolloffFactor", "distanceModel"]) defineProperty(PannerNode.prototype, name, PannerNode.fact(name));
  delete PannerNode.fact;
  dials(PannerNode, "positionX positionY positionZ orientationX orientationY orientationZ");
  class DynamicsCompressorNode extends AudioNode {
    constructor(context, options) { super(context, "squeeze"); setUp(this, options); }
    get reduction() { return d.taken(own(this).gear); }
  }
  dials(DynamicsCompressorNode, "threshold knee ratio attack release");
  class WaveShaperNode extends AudioNode {
    #curve = null;
    constructor(context, options) {
      super(context, "shape");
      this.oversample = "none";
      setUp(this, options);
    }
    get curve() { return this.#curve; }
    set curve(curve) {
      if (curve && curve.length < 2) throw failure("InvalidStateError", `The curve length provided (${curve.length}) is less than the minimum bound (2).`);
      this.#curve = curve && Float32Array.from(curve);
      d.fit(own(this).gear, this.#curve ?? []);
    }
  }
  class ConvolverNode extends AudioNode {
    #buffer = null;
    constructor(context, { disableNormalization = false, buffer, ...options } = {}) {
      super(context, "echo");
      this.normalize = !disableNormalization;
      setUp(this, options);
      if (buffer) this.buffer = buffer;
    }
    get buffer() { return this.#buffer; }
    set buffer(buffer) {
      this.#buffer = buffer;
      d.fit(own(this).gear, buffer && soundOf(buffer), this.normalize ? 1 : 0);
    }
  }
  class ChannelSplitterNode extends AudioNode {
    constructor(context, { numberOfOutputs = 6 } = {}) { super(context, "split", 0, 1, numberOfOutputs); }
  }
  class ChannelMergerNode extends AudioNode {
    constructor(context, { numberOfInputs = 6 } = {}) { super(context, "join", 0, numberOfInputs); }
  }
  class AnalyserNode extends AudioNode {
    #facts = { fftSize: 2048, minDecibels: -100, maxDecibels: -30, smoothingTimeConstant: 0.8 };
    constructor(context, options) { super(context, "ear"); setUp(this, options); }
    static fact(name) {
      return {
        get() { return this.#facts[name]; },
        set(value) {
          value = finite(value);
          const facts = { ...this.#facts, [name]: value };
          if (name === "fftSize" && !(value >= 32 && value <= 32768 && Number.isInteger(Math.log2(value)))) throw failure("IndexSizeError", `The value provided (${value}) is not a power of two between 32 and 32768.`);
          if (facts.minDecibels >= facts.maxDecibels || facts.smoothingTimeConstant < 0 || facts.smoothingTimeConstant > 1) throw failure("IndexSizeError", `The ${name} provided (${value}) is outside the allowed range.`);
          this.#facts = facts;
          d.fit(own(this).gear, facts.fftSize, facts.minDecibels, facts.maxDecibels, facts.smoothingTimeConstant);
        },
        configurable: true, enumerable: true,
      };
    }
    get frequencyBinCount() { return this.fftSize / 2; }
    #heard(isNotes) { return floatsOf(d.heard(own(this).gear, isNotes, this.context.currentTime)); }
    #put(to, from, work) {
      const count = Math.min(to.length, from.length);
      for (let at = 0; at < count; at++) to[at] = work ? work(from[at]) : from[at];
    }
    getFloatFrequencyData(to) { this.#put(to, this.#heard(true)); }
    getFloatTimeDomainData(to) { this.#put(to, this.#heard(false)); }
    getByteTimeDomainData(to) { this.#put(to, this.#heard(false), (value) => Math.max(0, Math.min(255, Math.floor(128 * (value + 1))))); }
    getByteFrequencyData(to) {
      const { minDecibels, maxDecibels } = this.#facts;
      const scale = 255 / (maxDecibels - minDecibels);
      this.#put(to, this.#heard(true), (value) => Math.max(0, Math.min(255, Math.floor(scale * (value - minDecibels)))));
    }
  }
  for (const name of ["fftSize", "minDecibels", "maxDecibels", "smoothingTimeConstant"]) defineProperty(AnalyserNode.prototype, name, AnalyserNode.fact(name));
  delete AnalyserNode.fact;
  class AudioDestinationNode extends AudioNode {
    constructor(context) {
      super(context, d.deskEnd(own(context).desk), 0, 1, 0);
      this.maxChannelCount = 2;
    }
  }
  class MediaElementAudioSourceNode extends AudioNode {
    constructor(context, { mediaElement }) {
      if (own(mediaElement).gearbox) throw failure("InvalidStateError", "HTMLMediaElement already connected previously to a different MediaElementSourceNode.");
      super(context, "gain", 0, 0);
      this.mediaElement = mediaElement;
      own(mediaElement).gearbox = this;
      plug(mediaElement);
    }
  }

  // ---- Programas que fazem o som amostra a amostra.

  // Pega no que uma destas peças ouviu, dá-o ao programa dela, e põe a tocar o que ele fizer.
  const serve = (context) => {
    const { desk, scripts } = own(context);
    for (const id of d.deskWaiting(desk)) {
      const node = scripts.get(id);
      const { gear, size, work } = own(node);
      const heard = d.listen(gear).map(floatsOf);
      const made = [new Float32Array(size), new Float32Array(size)];
      try { work(heard, made); } catch (thrown) { say(thrown); }
      d.speak(gear, made[0], made[1]);
    }
  };
  let lastScript = 0;
  const enlist = (node, size, work) => {
    const mine = own(node);
    assign(mine, { size, work });
    d.scriptId(mine.gear, ++lastScript);
    own(node.context).scripts.set(lastScript, node);
  };
  class AudioProcessingEvent extends Event {
    constructor(type, options) {
      super(type, options);
      assign(this, options);
    }
  }
  const bare = (sides, rate) => {
    const buffer = create(AudioBuffer.prototype);
    assign(own(buffer), { sides, rate, count: sides.length, length: sides[0].length });
    return buffer;
  };
  class ScriptProcessorNode extends AudioNode {
    constructor(context, size, inputs, outputs) {
      size ||= 1024;
      if (!(size >= 256 && size <= 16384 && Number.isInteger(Math.log2(size)))) throw failure("IndexSizeError", `buffer size (${size}) must be 0 or a power of two between 256 and 16384.`);
      super(context, "script", size);
      this.bufferSize = size;
      const rate = context.sampleRate;
      enlist(this, size, (heard, made) => {
        const inputBuffer = bare(inputs === 1 ? [heard[0]] : heard, rate);
        const outputBuffer = bare(outputs === 1 ? [made[0]] : made, rate);
        send(this, new AudioProcessingEvent("audioprocess", { inputBuffer, outputBuffer, playbackTime: context.currentTime + size / rate }));
        if (outputs === 1) made[1] = made[0];
      });
    }
  }
  accessors(ScriptProcessorNode.prototype, ["audioprocess"]);

  let isMaking = null;
  class AudioWorkletProcessor {
    constructor() { this.port = isMaking?.port; }
  }
  class AudioWorklet {
    async addModule(link) {
      const { context } = own(this);
      const { body, status } = await download("GET", absolute(link), new Headers(), null, "cors");
      if (!(status >= 200 && status < 300)) throw failure("AbortError", "Unable to load a worklet's module.");
      const add = (name, Class) => { own(context).processors.set(name, Class); };
      const scope = { registerProcessor: add, AudioWorkletProcessor, sampleRate: context.sampleRate, get currentTime() { return context.currentTime; }, get currentFrame() { return Math.round(context.currentTime * context.sampleRate); } };
      scope.globalThis = scope;
      // Estes programas têm o seu próprio sítio; o que lhes falta vão buscá-lo a este.
      new Function("scope", `with (scope) { (function () { ${d.decode(body, "utf-8")}\n }).call(scope); }`)(scope);
    }
  }
  class AudioWorkletNode extends AudioNode {
    constructor(context, name, { processorOptions, parameterData, numberOfInputs = 1, numberOfOutputs = 1, outputChannelCount } = {}) {
      const Class = own(context).processors.get(name);
      if (!Class) throw failure("InvalidStateError", `The node name '${name}' is not defined in AudioWorkletGlobalScope.`);
      const size = 512;
      super(context, "script", size, numberOfInputs, numberOfOutputs);
      const { port1, port2 } = new MessageChannel();
      this.port = port1;
      const known = Class.parameterDescriptors ?? [];
      // Cada valor é uma peça que só faz o valor dela.
      const params = known.map(({ name, defaultValue = 0 }) => {
        const source = new ConstantSourceNode(context, { offset: parameterData?.[name] ?? defaultValue });
        return [name, source.offset];
      });
      this.parameters = new Map(params);
      isMaking = { port: port2 };
      let processor;
      try { processor = new Class({ processorOptions, parameterData, numberOfInputs, numberOfOutputs, outputChannelCount }); } finally { isMaking = null; }
      let isAlive = true;
      const count = outputChannelCount?.[0] ?? 2;
      enlist(this, size, (heard, made) => {
        for (let at = 0; isAlive && at < size; at += 128) {
          const cut = (side) => side.subarray(at, at + 128);
          const output = made.slice(0, count).map(cut);
          const values = Object.fromEntries(params.map(([name, param]) => [name, new Float32Array([param.value])]));
          isAlive = processor.process(numberOfInputs ? [heard.map(cut)] : [], [output], values) !== false;
        }
        if (count === 1) made[1] = made[0];
      });
    }
  }
  accessors(AudioWorkletNode.prototype, ["processorerror"]);

  // ---- As mesas.

  class AudioListener {
    #place = [0, 0, 0, 0, 0, -1, 0, 1, 0];
    #desk;
    constructor(desk) {
      this.#desk = desk;
      "positionX positionY positionZ forwardX forwardY forwardZ upX upY upZ".split(" ").forEach((name, at) => {
        const set = (value) => this.#set(at, [value]);
        const param = {
          get value() { return this.now(); }, now: () => this.#place[at], set value(value) { set(value); },
          setValueAtTime(value) { set(value); return this; }, linearRampToValueAtTime(value) { set(value); return this; }, exponentialRampToValueAtTime(value) { set(value); return this; },
          setTargetAtTime(value) { set(value); return this; }, cancelScheduledValues() { return this; },
        };
        defineProperty(this, name, { value: param, enumerable: true });
      });
    }
    #set(at, values) {
      values.forEach((value, index) => { this.#place[at + index] = finite(value); });
      d.deskEar(this.#desk, this.#place);
    }
    setPosition(...place) { this.#set(0, place); }
    setOrientation(...way) { this.#set(3, way); }
  }
  class BaseAudioContext extends EventTarget {
    constructor(rate, isLive) {
      super();
      if (new.target === BaseAudioContext) throw new TypeError("Illegal constructor");
      if (!(rate >= 3000 && rate <= 768000)) throw failure("NotSupportedError", `The hardware sample rate provided (${rate}) is outside the range [3000, 768000].`);
      const desk = d.desk(rate, isLive);
      assign(own(this), { desk, rate, state: "suspended", playing: new Map(), scripts: new Map(), processors: new Map(), isWaiting: false });
      own(this).destination = new AudioDestinationNode(this);
      own(this).listener = new AudioListener(desk);
      own((this.audioWorklet = new AudioWorklet())).context = this;
    }
    get destination() { return own(this).destination; }
    get listener() { return own(this).listener; }
    get sampleRate() { return own(this).rate; }
    get currentTime() { return d.deskTime(own(this).desk); }
    get state() { return own(this).state; }
    createGain() { return new GainNode(this); }
    createOscillator() { return new OscillatorNode(this); }
    createBufferSource() { return new AudioBufferSourceNode(this); }
    createConstantSource() { return new ConstantSourceNode(this); }
    createBiquadFilter() { return new BiquadFilterNode(this); }
    createDelay(maxDelayTime) { return new DelayNode(this, { maxDelayTime }); }
    createStereoPanner() { return new StereoPannerNode(this); }
    createPanner() { return new PannerNode(this); }
    createDynamicsCompressor() { return new DynamicsCompressorNode(this); }
    createWaveShaper() { return new WaveShaperNode(this); }
    createConvolver() { return new ConvolverNode(this); }
    createAnalyser() { return new AnalyserNode(this); }
    createChannelSplitter(numberOfOutputs) { return new ChannelSplitterNode(this, { numberOfOutputs }); }
    createChannelMerger(numberOfInputs) { return new ChannelMergerNode(this, { numberOfInputs }); }
    createScriptProcessor(size = 0, inputs = 2, outputs = 2) { return new ScriptProcessorNode(this, size, inputs, outputs); }
    createPeriodicWave(real, imag, options) { return new PeriodicWave(this, { real, imag, ...options }); }
    createBuffer(numberOfChannels, length, sampleRate) { return new AudioBuffer({ numberOfChannels, length, sampleRate }); }
    async decodeAudioData(data, good, bad) {
      const bytes = d.bytes(data);
      if (!bytes) throw new TypeError("parameter 1 is not of type 'ArrayBuffer'.");
      await undefined;
      const sound = d.soundFrom(bytes, this.sampleRate);
      if (!sound) {
        const wrong = failure("EncodingError", "Unable to decode audio data");
        bad?.(wrong);
        throw wrong;
      }
      const buffer = bufferOf(sound, this.sampleRate);
      good?.(buffer);
      return buffer;
    }
  }
  accessors(BaseAudioContext.prototype, ["statechange"]);
  // Conta a quem estava à espera que estas peças já acabaram.
  const finish = (context) => {
    const mine = own(context);
    for (const id of d.deskOver(mine.desk)) {
      const node = mine.playing.get(id);
      mine.playing.delete(id);
      if (node) send(node, new Event("ended"));
    }
  };
  const setState = (context, state) => {
    if (own(context).state === state) return;
    own(context).state = state;
    later(() => send(context, new Event("statechange")));
  };

  const live = new Set();
  class AudioContext extends BaseAudioContext {
    constructor({ sampleRate = audioRate } = {}) {
      super(sampleRate, true);
      this.baseLatency = 0.01;
      this.outputLatency = 0.08;
      live.add(this);
      own(this).isWaiting = true;
      if (isTouched) this.resume();
    }
    async resume() {
      const mine = own(this);
      if (mine.state === "closed") throw closed();
      if (!isTouched) await new Promise((done) => patient.add(done));
      if (mine.state === "closed") return;
      mine.isWaiting = false;
      d.deskRun(mine.desk, true);
      setState(this, "running");
    }
    async suspend() {
      const mine = own(this);
      if (mine.state === "closed") throw closed();
      mine.isWaiting = false;
      d.deskRun(mine.desk, false);
      setState(this, "suspended");
    }
    async close() {
      if (own(this).state === "closed") throw closed();
      d.deskClose(own(this).desk);
      live.delete(this);
      setState(this, "closed");
    }
    getOutputTimestamp() { return { contextTime: Math.max(0, this.currentTime - this.outputLatency), performanceTime: performance.now() }; }
    createMediaElementSource(mediaElement) { return new MediaElementAudioSourceNode(this, { mediaElement }); }
    createMediaStreamSource() { throw failure("NotSupportedError", "There is no microphone."); }
    createMediaStreamDestination() { throw failure("NotSupportedError", "Streams are not supported."); }
  }
  class OfflineAudioCompletionEvent extends Event {
    constructor(type, { renderedBuffer }) {
      super(type);
      this.renderedBuffer = renderedBuffer;
    }
  }
  class OfflineAudioContext extends BaseAudioContext {
    #stops = [];
    #go = null;
    constructor(count, length, rate) {
      if (typeof count === "object") ({ numberOfChannels: count = 1, length, sampleRate: rate } = count);
      if (!(length > 0) || !(count > 0 && count <= 32)) throw failure("NotSupportedError", `The number of channels or frames provided (${count}, ${length}) is outside the allowed range.`);
      super(rate, false);
      assign(own(this), { count, length: Math.floor(length) });
    }
    get length() { return own(this).length; }
    async startRendering() {
      const { desk, count, length, rate, state } = own(this);
      if (state !== "suspended" || own(this).isUsed) throw failure("InvalidStateError", "cannot call startRendering more than once");
      own(this).isUsed = true;
      setState(this, "running");
      const buffer = new AudioBuffer({ numberOfChannels: count, length, sampleRate: rate });
      const sides = own(buffer).sides;
      for (let at = 0; at < length;) {
        const stop = this.#stops.find((stop) => stop.at <= at);
        if (stop) {
          this.#stops.splice(this.#stops.indexOf(stop), 1);
          setState(this, "suspended");
          const { promise, resolve } = Promise.withResolvers();
          this.#go = resolve;
          stop.done();
          await promise;
          setState(this, "running");
          continue;
        }
        const until = Math.min(length, at + 48000, ...this.#stops.map((stop) => stop.at));
        const made = d.deskMake(desk, Math.ceil((until - at) / 128) * 128).map(floatsOf);
        const mixed = count === 1 ? [made[0].map((value, index) => (value + made[1][index]) / 2)] : made;
        mixed.forEach((side, index) => sides[index]?.set(side.subarray(0, length - at), at));
        at += made[0].length;
        serve(this);
        finish(this);
        // Quem espera por muito som também quer mexer na página.
        if (at < length && at % 48000 < 128) await new Promise((done) => later(done));
      }
      setState(this, "closed");
      later(() => send(this, new OfflineAudioCompletionEvent("complete", { renderedBuffer: buffer })));
      return buffer;
    }
    async suspend(time) {
      const at = Math.ceil((positive(time, "time") * this.sampleRate) / 128) * 128;
      return new Promise((done) => this.#stops.push({ at, done }));
    }
    async resume() {
      if (!this.#go) throw failure("InvalidStateError", "cannot resume an offline context that has not started");
      this.#go();
    }
  }
  accessors(OfflineAudioContext.prototype, ["complete"]);

  // ---- As etiquetas `<audio>`. O `<video>` toca o som, se for dos que se sabem ler.

  const playing = new Set();
  const mediaOf = (node) => once(node, "media", () => ({
    player: null, error: null, ready: 0, network: 0, turn: 0, isPaused: true, isSeeking: false, isMuted: d.get(node, "muted") !== null, volume: 1, speed: 1, told: 0, waiting: [], from: "", over: false, isLost: false,
  }));
  const notify = (node, ...names) => names.forEach((name) => send(node, new Event(name)));
  const factsOf = (node) => {
    const media = mediaOf(node);
    if (!media.player) return [0, NaN, false, false];
    const facts = d.playerFacts(media.player);
    media.over ||= facts[3];
    return facts;
  };
  // Se há de tocar e com que volume, conforme o que foram pedindo.
  const steer = (node) => {
    const media = mediaOf(node);
    if (!media.player) return;
    d.playerSet(media.player, "volume", media.isMuted ? 0 : media.volume);
    d.playerSet(media.player, "speed", media.speed);
    d.playerSet(media.player, "loop", node.loop ? 1 : 0);
    d.playerSet(media.player, "play", media.isPaused ? 0 : 1);
    if (media.isPaused) playing.delete(node);
    else playing.add(node);
    showMedia(node);
  };
  // Quando o som vai para uma mesa, é ela que o ouve.
  const plug = (node) => {
    const mine = own(node);
    if (!mine.gearbox || !mine.media?.player) return;
    const { gear, desk } = own(mine.gearbox);
    const source = d.gear(desk, "media", 0, mine.media.player);
    if (mine.media.isOpen) return d.wire(source, 0, gear, 0, false);
    // O som de um site que não deu licença toca, mas aqui só entra silêncio.
    const door = d.gear(desk, "gain", 0, 0);
    d.dialSet(door, 0, 0, 0);
    d.wire(source, 0, door, 0, false);
    d.wire(door, 0, gear, 0, false);
  };
  const canPlay = (kind) => {
    kind = lower(kind).trim();
    if (/^audio\/(mpeg|mp3|x-mp3|x-mpeg)(;|$)/.test(kind)) return /codecs/.test(kind) && !/codecs="?(mp3|mp4a\.(69|6b|40\.34))/.test(kind) ? "" : "probably";
    if (/^audio\/(wav|wave|x-wav|vnd\.wave)(;|$)/.test(kind)) return /codecs/.test(kind) ? (/codecs="?1"?$/.test(kind) ? "probably" : "") : "maybe";
    return "";
  };
  // Os sítios de onde o som pode vir, dos que se sabem ler.
  const linksOf = (node) => {
    const link = d.get(node, "src");
    if (link !== null) return [link];
    return d.children(node, true).filter((child) => child.tagName === "SOURCE" && (!child.type || canPlay(child.type))).map((child) => d.get(child, "src")).filter(Boolean);
  };
  const openMedia = async (node) => {
    const media = mediaOf(node);
    const turn = ++media.turn;
    const isOld = () => turn !== media.turn;
    if (media.player) d.playerSet(media.player, "play", 0);
    if (media.network) later(() => notify(node, "emptied"));
    media.waiting.splice(0).forEach(({ reject }) => reject(failure("AbortError", "The play() request was interrupted by a new load request.")));
    assign(media, { player: null, error: null, isLost: false, isPaused: true, isSeeking: false, over: false, ready: 0, network: 3, from: "" });
    playing.delete(node);
    // O programa que pediu isto ainda pode mudar o resto.
    await null;
    if (isOld()) return;
    const links = linksOf(node).map(absolute).filter(Boolean);
    if (!links.length && d.get(node, "src") === null && !d.children(node, true).some((child) => child.tagName === "SOURCE")) {
      media.network = 0;
      return showMedia(node);
    }
    if (links.length) assign(media, { network: 2, from: links[0] });
    await new Promise((done) => later(() => {
      if (!isOld()) notify(node, "loadstart");
      done();
    }));
    if (isOld()) return;
    for (const link of links) {
      try {
        const { body, status, isOpen } = await download("GET", link, new Headers(), null, d.get(node, "crossorigin") === null ? "sound" : "cors");
        if (isOld()) return;
        const sound = status >= 200 && status < 300 && d.soundFrom(d.bytes(body), 0);
        if (!sound) continue;
        assign(media, { player: d.player(sound), ready: 4, network: 1, from: link, isOpen });
        plug(node);
        steer(node);
        notify(node, "durationchange", "loadedmetadata", "loadeddata", "progress", "canplay", "canplaythrough", "suspend");
        if (isOld()) return;
        if (!media.isPaused) {
          notify(node, "playing");
          media.waiting.splice(0).forEach(({ resolve }) => resolve());
        } else if (node.autoplay && isTouched) node.play().catch(nothing);
        return;
      } catch {
        if (isOld()) return;
      }
    }
    assign(media, { isLost: true, network: 3 });
    showMedia(node);
    if (d.get(node, "src") !== null) {
      media.error = { code: 4, message: "MEDIA_ELEMENT_ERROR: Format error" };
      notify(node, "error");
    }
    media.waiting.splice(0).forEach(({ reject }) => reject(failure("NotSupportedError", "Failed to load because no supported source was found.")));
    if (media.error && !media.isPaused) {
      media.isPaused = true;
      later(() => notify(node, "pause"));
    } else d.children(node, true).filter((child) => child.tagName === "SOURCE").forEach((child) => send(child, new Event("error", { bubbles: false })));
  };
  const needMedia = (node) => { if (!mediaOf(node).turn) openMedia(node); };
  const timeRanges = (node) => {
    const [, length] = factsOf(node);
    const end = () => length;
    return length > 0 ? { length: 1, start: () => 0, end } : { length: 0, start: () => { throw failure("IndexSizeError", "The index provided (0) is greater than the maximum bound (0)."); }, end: () => { throw failure("IndexSizeError", "The index provided (0) is greater than the maximum bound (0)."); } };
  };
  hide(HTMLMediaElement.prototype, {
    canPlayType: canPlay,
    get preload() {
      const kind = lower(d.get(this, "preload") ?? "metadata");
      return kind === "" ? "auto" : ["none", "auto"].includes(kind) ? kind : "metadata";
    },
    set preload(value) { this.setAttribute("preload", value); },
    load() { openMedia(this); },
    play() {
      const media = mediaOf(this);
      if (!isTouched) return Promise.reject(failure("NotAllowedError", "play() can only be initiated by a user gesture."));
      needMedia(this);
      if (media.isLost) return Promise.reject(failure("NotSupportedError", "Failed to load because no supported source was found."));
      const [at, length] = factsOf(this);
      if (media.over || (length > 0 && at >= length)) {
        media.over = false;
        d.playerSet(media.player, "at", 0);
      }
      const wasPaused = media.isPaused;
      media.isPaused = false;
      steer(this);
      const isReady = !!media.player;
      return new Promise((resolve, reject) => {
        if (!isReady) media.waiting.push({ resolve, reject });
        later(() => {
          if (wasPaused) notify(this, "play", isReady ? "playing" : "waiting");
          if (isReady) resolve();
        });
      });
    },
    pause() {
      const media = mediaOf(this);
      if (media.isPaused) return;
      media.isPaused = true;
      steer(this);
      later(() => notify(this, "timeupdate", "pause"));
      media.waiting.splice(0).forEach(({ reject }) => reject(failure("AbortError", "The play() request was interrupted by a call to pause().")));
    },
    fastSeek(time) { this.currentTime = time; },
    get paused() { return mediaOf(this).isPaused; },
    get ended() {
      const [at, length] = factsOf(this);
      return mediaOf(this).over || (length > 0 && at >= length && !this.loop);
    },
    get seeking() { return mediaOf(this).isSeeking; },
    get error() { return mediaOf(this).error; },
    get readyState() { return mediaOf(this).ready; },
    get networkState() { return mediaOf(this).network; },
    get currentSrc() { return mediaOf(this).from; },
    get duration() { return factsOf(this)[1]; },
    get buffered() { return timeRanges(this); },
    get seekable() { return timeRanges(this); },
    get played() { return timeRanges(this); },
    get currentTime() { return factsOf(this)[0]; },
    set currentTime(time) {
      const media = mediaOf(this);
      time = finite(time);
      if (!media.player) return;
      media.over = false;
      media.isSeeking = true;
      d.playerSet(media.player, "at", time);
      steer(this);
      later(() => {
        notify(this, "seeking");
        media.isSeeking = false;
        notify(this, "timeupdate", "seeked");
      });
      later(() => notify(this, "canplay", ...(media.isPaused ? [] : ["playing"]), "canplaythrough"));
    },
    get volume() { return mediaOf(this).volume; },
    set volume(volume) {
      volume = finite(volume);
      if (volume < 0 || volume > 1) throw failure("IndexSizeError", `The volume provided (${volume}) is outside the range [0, 1].`);
      const media = mediaOf(this);
      if (media.volume === volume) return;
      media.volume = volume;
      steer(this);
      later(() => notify(this, "volumechange"));
    },
    get muted() { return mediaOf(this).isMuted; },
    set muted(value) {
      const media = mediaOf(this);
      if (media.isMuted === !!value) return;
      media.isMuted = !!value;
      steer(this);
      later(() => notify(this, "volumechange"));
    },
    get defaultMuted() { return d.get(this, "muted") !== null; },
    set defaultMuted(value) { this.toggleAttribute("muted", !!value); },
    get playbackRate() { return mediaOf(this).speed; },
    set playbackRate(speed) {
      mediaOf(this).speed = finite(speed);
      steer(this);
      later(() => notify(this, "ratechange"));
    },
    defaultPlaybackRate: 1, preservesPitch: true, textTracks: [], mediaKeys: null, srcObject: null,
    addTextTrack() { return { addCue: nothing, cues: [], mode: "disabled" }; },
    setSinkId: async () => {},
  });
  hide(HTMLMediaElement, { NETWORK_EMPTY: 0, NETWORK_IDLE: 1, NETWORK_LOADING: 2, NETWORK_NO_SOURCE: 3, HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4 });

  // O navegador passa por aqui quando algo acabou, quando um programa tem de fazer som, e de vez
  // em quando enquanto uma música toca.
  d.sounded = () => {
    for (const context of live) {
      serve(context);
      finish(context);
    }
    for (const node of [...playing]) {
      const media = mediaOf(node);
      const [, , isPlaying] = factsOf(node);
      if (!isPlaying && media.over) {
        media.isPaused = true;
        steer(node);
        notify(node, "timeupdate", "pause", "ended");
      } else if (now() - media.told >= 250) {
        media.told = now();
        showMedia(node);
        notify(node, "timeupdate");
      }
    }
  };
  // ---- O leitor que se vê na página, para as etiquetas com `controls`. É um desenho como os dos
  // programas, feito aqui.

  const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
  // Onde começa e acaba a linha do tempo, num leitor desta largura.
  const lineOf = (width) => [width < 220 ? 48 : 138, width - 58];
  const showMedia = (node) => {
    if (d.name(node) !== "audio" || !node.controls) return;
    const media = mediaOf(node);
    const [at, length] = factsOf(node);
    const state = media.isLost ? "não dá para tocar" : `${media.isPaused ? "parado" : "a tocar"}, ${clock(at)} de ${clock(length || 0)}${media.isMuted ? ", calado" : ""}`;
    const { width, height } = node.getBoundingClientRect();
    if (width < 60 || height < 20) return;
    const look = `${state} ${width} ${height}`;
    if (media.look === look && media.isPaused) return;
    media.look = look;
    d.note(node, state);
    if (media.size !== `${width} ${height}`) {
      media.size = `${width} ${height}`;
      if (media.brush) d.resize(node, width, height);
      else media.brush = d.easel(node, width, height);
    }
    const [brush, middle] = [media.brush, height / 2];
    const ink = media.isLost ? "#9aa0a6" : "#202124";
    const shape = (color, work) => {
      brush.fillStyle = color;
      brush.beginPath();
      work();
      brush.fill();
    };
    brush.clearRect(0, 0, width, height);
    shape("#f1f3f4", () => brush.roundRect(0, 0, width, height, middle));
    shape(ink, () => {
      if (media.isPaused) {
        brush.moveTo(22, middle - 8);
        brush.lineTo(36, middle);
        brush.lineTo(22, middle + 8);
      } else {
        brush.rect(22, middle - 7, 4, 14);
        brush.rect(31, middle - 7, 4, 14);
      }
    });
    const [from, to] = lineOf(width);
    if (from > 48) {
      brush.font = "13px sans-serif";
      brush.textBaseline = "middle";
      brush.fillText(media.isLost ? "Sem som" : `${clock(at)} / ${clock(length || 0)}`, 48, middle);
    }
    const part = length > 0 ? at / length : 0;
    shape("#c4c7ca", () => brush.roundRect(from, middle - 2, to - from, 4, 2));
    if (length > 0) {
      shape(ink, () => brush.roundRect(from, middle - 2, (to - from) * part, 4, 2));
      shape(ink, () => brush.arc(from + (to - from) * part, middle, 6, 0, 7));
    }
    // O altifalante, com um risco se estiver calado.
    const x = width - 38;
    shape(ink, () => {
      brush.moveTo(x, middle - 3);
      for (const [right, down] of [[4, -3], [9, -8], [9, 8], [4, 3], [0, 3]]) brush.lineTo(x + right, middle + down);
    });
    brush.strokeStyle = ink;
    brush.lineWidth = 2;
    brush.beginPath();
    if (media.isMuted) {
      brush.moveTo(x - 2, middle + 9);
      brush.lineTo(x + 17, middle - 9);
    } else brush.arc(x + 9, middle, 6, -1, 1);
    brush.stroke();
  };
  const showAllMedia = () => {
    for (const node of d.select(getRoot(), "audio[controls]", false)) showMedia(node);
  };
  // A pessoa carregou no leitor: em tocar, em calar, ou a meio da música.
  const pressMedia = (node, x) => {
    const media = mediaOf(node);
    const { left, width } = node.getBoundingClientRect();
    const [from, to] = lineOf(width);
    x -= left;
    if (x > to + 10) node.muted = !media.isMuted;
    else if (x > from - 6 && media.player) node.currentTime = Math.max(0, Math.min(1, (x - from) / (to - from))) * node.duration;
    else if (media.isPaused) node.play().catch(nothing);
    else node.pause();
  };
  const lift = d.up;
  d.up = (node, x, y) => {
    const isAllowed = lift(node, x, y);
    if (isAllowed && node && d.kind(node) === 1 && d.name(node) === "audio") pressMedia(node, x);
    return isAllowed;
  };
  const tellResized = d.resized;
  d.resized = () => {
    tellResized();
    showAllMedia();
  };
  // Os leitores que vieram na página começam a ir buscar o som.
  const startMedia = () => {
    for (const node of d.select(getRoot(), "audio, video", false)) {
      if (node.preload !== "none" || node.autoplay) needMedia(node);
    }
  };
  const changeStage = d.stage;
  d.stage = (next) => {
    changeStage(next);
    if (next === "ready") startMedia();
    showAllMedia();
  };

  hide(global, {
    AudioParam, AudioNode, AudioScheduledSourceNode, GainNode, ConstantSourceNode, PeriodicWave, OscillatorNode, AudioBuffer, AudioBufferSourceNode, BiquadFilterNode, DelayNode, StereoPannerNode, PannerNode,
    DynamicsCompressorNode, WaveShaperNode, ConvolverNode, ChannelSplitterNode, ChannelMergerNode, AnalyserNode, AudioDestinationNode, MediaElementAudioSourceNode, AudioProcessingEvent, ScriptProcessorNode,
    AudioWorklet, AudioWorkletNode, AudioListener, BaseAudioContext, AudioContext, webkitAudioContext: AudioContext, OfflineAudioContext, webkitOfflineAudioContext: OfflineAudioContext, OfflineAudioCompletionEvent,
  });
