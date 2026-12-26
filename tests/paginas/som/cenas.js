// Pequenas cenas de som. O mesmo programa corre no Chromium, e o que sai dos dois tem de ser igual.
const saw = (context, type = "sawtooth", hertz = 220) => {
  const source = context.createOscillator();
  source.type = type;
  source.frequency.value = hertz;
  source.start();
  return source;
};
// Barulho, mas sempre o mesmo.
const noise = (context, seconds, sides = 1, rate = context.sampleRate) => {
  const buffer = context.createBuffer(sides, Math.round(seconds * rate), rate);
  let seed = 7;
  for (let side = 0; side < sides; side++) {
    const data = buffer.getChannelData(side);
    for (let at = 0; at < data.length; at++) {
      seed = (seed * 16807) % 2147483647;
      data[at] = seed / 1073741824 - 1;
    }
  }
  return buffer;
};
const play = (context, buffer, when = 0) => {
  const source = context.createBufferSource();
  source.buffer = buffer;
  source.start(when);
  return source;
};
const through = (context, source, node) => source.connect(node).connect(context.destination);

const SCENES = {
  sine: (c) => saw(c, "sine", 441).connect(c.destination),
  square: (c) => saw(c, "square", 330).connect(c.destination),
  sawtooth: (c) => saw(c, "sawtooth", 1870).connect(c.destination),
  triangle: (c) => saw(c, "triangle", 97).connect(c.destination),
  detuned: (c) => {
    const source = saw(c, "square", 200);
    source.detune.value = 700;
    source.connect(c.destination);
  },
  slide: (c) => {
    const source = saw(c, "sawtooth", 100);
    source.frequency.setValueAtTime(100, 0);
    source.frequency.exponentialRampToValueAtTime(3000, 0.15);
    source.connect(c.destination);
  },
  custom: (c) => {
    const source = saw(c);
    source.setPeriodicWave(c.createPeriodicWave(new Float32Array([0, 0.3, 0, 0.5, 0.1]), new Float32Array([0, 1, 0.5, 0, 0.7])));
    source.connect(c.destination);
  },
  // Uma nota como as dos jogos: entra depressa, desce até um ponto e vai-se embora.
  note: (c) => {
    const gain = c.createGain();
    gain.gain.setValueAtTime(0, 0);
    gain.gain.linearRampToValueAtTime(1, 0.02);
    gain.gain.exponentialRampToValueAtTime(0.3, 0.08);
    gain.gain.setValueAtTime(0.3, 0.12);
    gain.gain.linearRampToValueAtTime(0, 0.2);
    through(c, saw(c, "square", 440), gain);
  },
  target: (c) => {
    const gain = c.createGain();
    gain.gain.setTargetAtTime(0, 0.05, 0.03);
    through(c, saw(c, "sine", 500), gain);
  },
  curve: (c) => {
    const gain = c.createGain();
    gain.gain.setValueCurveAtTime(new Float32Array([0, 1, 0.2, 0.8, 0]), 0.01, 0.15);
    through(c, saw(c, "sine", 500), gain);
  },
  vibrato: (c) => {
    const [source, wobble, depth] = [saw(c, "sine", 600), saw(c, "sine", 12), c.createGain()];
    depth.gain.value = 80;
    wobble.connect(depth).connect(source.frequency);
    source.connect(c.destination);
  },
  ring: (c) => {
    const gain = c.createGain();
    gain.gain.value = 0;
    saw(c, "sine", 90).connect(gain.gain);
    through(c, saw(c, "sine", 700), gain);
  },
  short: (c) => {
    const source = c.createOscillator();
    source.start(0.0301);
    source.stop(0.1007);
    source.connect(c.destination);
  },
  noise: (c) => play(c, noise(c, 0.1, 2), 0.02).connect(c.destination),
  faster: (c) => {
    const source = play(c, noise(c, 0.2));
    source.playbackRate.value = 1.37;
    source.connect(c.destination);
  },
  resampled: (c) => play(c, noise(c, 0.1, 1, 22050)).connect(c.destination),
  loop: (c) => {
    const source = c.createBufferSource();
    source.buffer = noise(c, 0.05);
    [source.loop, source.loopStart, source.loopEnd] = [true, 0.01, 0.03];
    source.playbackRate.value = 0.8;
    source.connect(c.destination);
    source.start(0, 0.005);
  },
  piece: (c) => {
    const source = c.createBufferSource();
    source.buffer = noise(c, 0.2);
    source.connect(c.destination);
    source.start(0.01, 0.05, 0.06);
  },
  constant: (c) => {
    const source = new ConstantSourceNode(c, { offset: 0.25 });
    source.offset.linearRampToValueAtTime(-0.5, 0.1);
    source.connect(c.destination);
    source.start();
  },
  ...Object.fromEntries(["lowpass", "highpass", "bandpass", "lowshelf", "highshelf", "peaking", "notch", "allpass"].map((type) => [type, (c) => {
    through(c, play(c, noise(c, 0.2)), new BiquadFilterNode(c, { type, frequency: 1200, Q: 3, gain: 9 }));
  }])),
  sweep: (c) => {
    const filter = new BiquadFilterNode(c, { Q: 8 });
    filter.frequency.setValueAtTime(200, 0);
    filter.frequency.exponentialRampToValueAtTime(8000, 0.2);
    through(c, saw(c), filter);
  },
  delay: (c) => through(c, play(c, noise(c, 0.05)), new DelayNode(c, { delayTime: 0.0512 })),
  chorus: (c) => {
    const [delay, wobble, depth] = [new DelayNode(c, { delayTime: 0.004 }), saw(c, "sine", 5), new GainNode(c, { gain: 0.002 })];
    wobble.connect(depth).connect(delay.delayTime);
    through(c, saw(c), delay);
  },
  late: (c) => play(c, noise(c, 0.1), 0.0301).connect(c.destination),
  pan: (c) => through(c, saw(c), new StereoPannerNode(c, { pan: -0.4 })),
  panned: (c) => through(c, play(c, noise(c, 0.2, 2)), new StereoPannerNode(c, { pan: 0.7 })),
  far: (c) => through(c, saw(c, "sine", 300), new PannerNode(c, { positionX: 3, positionY: 1, positionZ: -2 })),
  behind: (c) => through(c, saw(c, "sine", 300), new PannerNode(c, { positionX: -3, positionZ: 5, distanceModel: "linear", maxDistance: 20 })),
  squeeze: (c) => through(c, saw(c), new DynamicsCompressorNode(c)),
  loud: (c) => {
    const loud = new GainNode(c, { gain: 4 });
    loud.gain.setValueAtTime(0.1, 0.1);
    saw(c, "square", 150).connect(loud);
    through(c, loud, new DynamicsCompressorNode(c, { threshold: -40, ratio: 6, knee: 10, attack: 0.01, release: 0.1 }));
  },
  shape: (c) => through(c, saw(c, "sine", 250), new WaveShaperNode(c, { curve: new Float32Array([-0.6, -0.5, 0, 0.8, 0.9]) })),
  room: (c) => {
    const room = noise(c, 0.12, 2);
    for (const side of [0, 1]) room.getChannelData(side).forEach((value, at, all) => { all[at] = value * (1 - at / all.length) ** 2; });
    through(c, play(c, noise(c, 0.03)), new ConvolverNode(c, { buffer: room }));
  },
  sides: (c) => {
    const [split, join] = [c.createChannelSplitter(2), c.createChannelMerger(2)];
    play(c, noise(c, 0.2, 2)).connect(split);
    split.connect(join, 0, 1);
    split.connect(join, 1, 0);
    join.connect(c.destination);
  },
};
const LENGTH = 9600;
const render = async (name) => {
  const context = new OfflineAudioContext(2, LENGTH, 48000);
  SCENES[name](context);
  const made = await context.startRendering();
  return [made.getChannelData(0), made.getChannelData(1)];
};
