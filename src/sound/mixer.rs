//! Junta todos os sons num só: notas, que são feitas aqui, e som já gravado que os
//! programas mandam aos bocados. Não sabe nada da placa, por isso também corre nos
//! testes do computador.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::abi::{self, Tone};

/// Valores por segundo, em cada um dos dois lados.
const RATE: u32 = abi::SOUND_RATE;
/// O que um programa pode ter à espera de ser ouvido.
const ROOM: usize = RATE as usize / 5;
const MAX_TONES: usize = 2_048;
const MAX_STREAMS: usize = 16;
/// Um terço do máximo: com o volume do costume, quatro notas juntas não distorcem.
const LEVEL: i64 = 3;
/// Quanto demora uma nota a apagar-se: 50 milissegundos.
const RELEASE: u64 = 2_400;

/// Uma nota a tocar ou à espera da vez.
struct Voice {
    owner: u32,
    wave: u32,
    volume: i64,
    start: u64,
    frames: u64,
    /// Quando se cala. Antes de `frames` se já ninguém a quiser ouvir.
    end: u64,
    /// Uma volta completa da onda são 32 bits.
    phase: u32,
    step: u32,
    noise: u32,
}

struct Stream {
    owner: u32,
    samples: VecDeque<[i16; 2]>,
}

#[derive(Default)]
pub struct Mixer {
    /// Quantos valores já saíram, em cada lado.
    time: u64,
    voices: Vec<Voice>,
    streams: Vec<Stream>,
}

fn frames(milliseconds: u32) -> u64 {
    u64::from(milliseconds) * u64::from(RATE) / 1_000
}

/// O seno, só com contas de inteiros: uma parábola corrigida. O erro não se ouve.
fn sine(phase: u32) -> i32 {
    let x = phase as i32 >> 16;
    let y = x * (32_768 - x.abs()) >> 13;
    (y + ((y * y.abs() >> 15) - y) * 7_373 / 32_768).clamp(-32_767, 32_767)
}

impl Voice {
    fn next(&mut self, at: u64) -> i32 {
        let (phase, step) = (self.phase, self.step);
        self.phase = phase.wrapping_add(step);
        let value = match self.wave {
            abi::WAVE_SINE => sine(phase),
            // Mais baixa: ao mesmo volume parece muito mais alta do que as outras.
            abi::WAVE_SQUARE => if phase < 1 << 31 { 14_000 } else { -14_000 },
            abi::WAVE_TRIANGLE => ((phase as i32 >> 15).abs() - 32_768).clamp(-32_767, 32_767),
            abi::WAVE_SAW => (phase as i32 >> 16) * 5 / 8,
            abi::WAVE_NOISE => {
                if self.phase < phase {
                    self.noise ^= self.noise << 13;
                    self.noise ^= self.noise >> 17;
                    self.noise ^= self.noise << 5;
                }
                self.noise as i32 >> 17
            }
            _ => {
                self.step -= step >> 12;
                sine(phase)
            }
        };
        // Entra depressa, vai baixando, e sai sem estalar.
        let (attack, release) = (192.min(self.frames / 4).max(1), RELEASE.min(self.frames / 3).max(1));
        let left = self.end - at;
        let mut level = 32_768 - (at * 18_000 / self.frames) as i64;
        if at < attack {
            level = level * at as i64 / attack as i64;
        }
        if left < release {
            level = level * left as i64 / release as i64;
        }
        (i64::from(value) * level / 32_768 * self.volume / (100 * LEVEL)) as i32
    }
}

impl Mixer {
    pub const fn new() -> Self {
        Self { time: 0, voices: Vec::new(), streams: Vec::new() }
    }

    pub fn time(&self) -> u64 {
        self.time
    }

    pub fn is_silent(&self) -> bool {
        self.voices.is_empty() && self.streams.iter().all(|stream| stream.samples.is_empty())
    }

    /// Marca estas notas a contar de `start`, ou de agora. Ou cabem todas ou nenhuma.
    pub fn play(&mut self, owner: u32, start: Option<u64>, tones: &[Tone]) -> bool {
        if self.voices.len() + tones.len() > MAX_TONES {
            return false;
        }
        let start = start.unwrap_or(self.time).max(self.time);
        self.voices.extend(tones.iter().filter(|tone| tone.duration > 0).map(|tone| Voice {
            owner,
            wave: tone.wave,
            volume: tone.volume.min(100).into(),
            start: start + frames(tone.delay),
            frames: frames(tone.duration).max(1),
            end: frames(tone.duration).max(1),
            phase: 0,
            // Acima de metade de RATE o som já não seria o pedido.
            step: ((u64::from(tone.frequency) << 32) / (u64::from(RATE) * 1_000)).min(1 << 31) as u32,
            noise: 0x9e37_79b9,
        }));
        true
    }

    /// Junta som gravado ao que este dono já tem à espera. Devolve quanto coube.
    pub fn write(&mut self, owner: u32, samples: &[[i16; 2]]) -> usize {
        let index = match self.streams.iter().position(|stream| stream.owner == owner) {
            Some(index) => index,
            None if self.streams.len() == MAX_STREAMS => return 0,
            None => {
                self.streams.push(Stream { owner, samples: VecDeque::with_capacity(ROOM) });
                self.streams.len() - 1
            }
        };
        let queue = &mut self.streams[index].samples;
        let count = samples.len().min(ROOM - queue.len());
        queue.extend(&samples[..count]);
        count
    }

    /// Milissegundos até acabar tudo o que este dono pediu.
    pub fn left(&self, owner: u32) -> u64 {
        let voices = self.voices.iter().filter(|voice| voice.owner == owner).map(|voice| voice.start + voice.end - self.time);
        let streams = self.streams.iter().filter(|stream| stream.owner == owner).map(|stream| stream.samples.len() as u64);
        (voices.chain(streams).max().unwrap_or(0) * 1_000).div_ceil(RATE.into())
    }

    /// Cala o que estes donos ainda tinham para tocar. As notas a meio saem sem estalar.
    pub fn forget(&mut self, gone: impl Fn(u32) -> bool) {
        let time = self.time;
        self.voices.retain_mut(|voice| {
            if gone(voice.owner) {
                voice.end = voice.end.min((time + RELEASE).saturating_sub(voice.start));
                return voice.start < time;
            }
            true
        });
        self.streams.retain(|stream| !gone(stream.owner));
    }

    /// Soma os próximos valores: esquerda, direita, esquerda, direita...
    pub fn mix(&mut self, sum: &mut [i32]) {
        let count = (sum.len() / 2) as u64;
        let end = self.time + count;
        for voice in self.voices.iter_mut().filter(|voice| voice.start < end) {
            let first = voice.start.max(self.time);
            for frame in first..end.min(voice.start + voice.end) {
                let value = voice.next(frame - voice.start);
                let at = 2 * (frame - self.time) as usize;
                sum[at] += value;
                sum[at + 1] += value;
            }
        }
        self.voices.retain(|voice| voice.start + voice.end > end);
        for stream in &mut self.streams {
            let count = stream.samples.len().min(count as usize);
            let (first, second) = stream.samples.as_slices();
            let split = first.len().min(count);
            add(&mut sum[..2 * split], first[..split].as_flattened());
            add(&mut sum[2 * split..2 * count], second[..count - split].as_flattened());
            stream.samples.drain(..count);
        }
        self.time = end;
    }
}

/// `sound.s` faz estas contas mais depressa; aqui estão por extenso, para os testes.
#[cfg(not(target_arch = "aarch64"))]
fn add(sum: &mut [i32], samples: &[i16]) {
    sum.iter_mut().zip(samples).for_each(|(sum, sample)| *sum += i32::from(*sample));
}

#[cfg(not(target_arch = "aarch64"))]
pub fn finish(out: &mut [i16], sum: &[i32], volume: u32) {
    out.iter_mut().zip(sum).for_each(|(out, sum)| *out = (sum * volume as i32 >> 8).clamp(-32_768, 32_767) as i16);
}

#[cfg(target_arch = "aarch64")]
unsafe extern "C" {
    fn mix_samples(sum: *mut i32, samples: *const i16, count: usize);
    fn finish_samples(out: *mut i16, sum: *const i32, count: usize, volume: u32);
}

#[cfg(target_arch = "aarch64")]
fn add(sum: &mut [i32], samples: &[i16]) {
    unsafe { mix_samples(sum.as_mut_ptr(), samples.as_ptr(), sum.len().min(samples.len())) };
}

/// Passa a soma a valores para a placa. `volume` vai de 0 a 256.
#[cfg(target_arch = "aarch64")]
pub fn finish(out: &mut [i16], sum: &[i32], volume: u32) {
    unsafe { finish_samples(out.as_mut_ptr(), sum.as_ptr(), out.len().min(sum.len()), volume) };
}
