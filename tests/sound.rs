//! O som, sem placa: a mistura, as notas escritas em texto e os ficheiros .wav.

#[path = "../src/sound/mixer.rs"]
mod mixer;
#[path = "../programs/music.rs"]
mod music;
#[path = "../programs/wav.rs"]
mod wav;

/// Os programas chegam a `abi` por aqui.
mod system {
    pub(super) use crate::abi;
}

use crate::abi::{Tone, WAVE_DRUM, WAVE_SINE, WAVE_TRIANGLE};
use mixer::Mixer;
use wav::Wav;

const RATE: usize = 48_000;

fn mix(mixer: &mut Mixer, frames: usize) -> Vec<i32> {
    let mut sum = vec![0; 2 * frames];
    sum.chunks_mut(960).for_each(|part| mixer.mix(part));
    assert!(sum.chunks(2).all(|pair| pair[0] == pair[1]));
    sum.into_iter().step_by(2).collect()
}

/// Quantas vezes por segundo passa de negativo a positivo.
fn pitch(samples: &[i32]) -> usize {
    samples.windows(2).filter(|pair| pair[0] < 0 && pair[1] >= 0).count() * RATE / samples.len()
}

fn tone(wave: u32, frequency: u32, delay: u32, duration: u32) -> Tone {
    Tone { wave, volume: 100, frequency, delay, duration }
}

#[test]
fn tones_start_and_end_on_time() {
    for wave in 0..=WAVE_DRUM {
        let mut mixer = Mixer::new();
        assert!(mixer.is_silent());
        assert!(mixer.play(1, None, &[tone(wave, 440_000, 100, 1_000)]));
        assert_eq!(mixer.left(1), 1_100);
        assert_eq!(mixer.left(2), 0);
        let sound = mix(&mut mixer, RATE * 3 / 2);
        assert!(sound[..4_800].iter().chain(&sound[52_800..]).all(|value| *value == 0));
        let loud = sound.iter().map(|value| value.abs()).max().unwrap();
        assert!((3_000..12_000).contains(&loud), "{wave}: {loud}");
        assert!(mixer.is_silent());
        if wave < 4 {
            assert!((435..=445).contains(&pitch(&sound[9_600..48_000])), "{wave}: {}", pitch(&sound[9_600..48_000]));
        }
        // Nem ao entrar nem ao sair dá um salto que se oiça como um estalo.
        if wave == WAVE_SINE || wave == WAVE_TRIANGLE {
            assert!(sound.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 800));
        }
    }
}

#[test]
fn whoever_leaves_goes_silent() {
    let mut mixer = Mixer::new();
    mixer.play(1, None, &[tone(WAVE_SINE, 440_000, 0, 5_000), tone(WAVE_SINE, 440_000, 1_000, 5_000)]);
    mixer.play(2, None, &[tone(WAVE_SINE, 440_000, 500, 100)]);
    mix(&mut mixer, 4_800);
    mixer.forget(|owner| owner == 1);
    assert!(mixer.left(1) <= 50);
    let sound = mix(&mut mixer, RATE);
    assert!(sound[..2_000].iter().any(|value| *value != 0));
    assert!(sound[2_400..19_200].iter().all(|value| *value == 0));
    assert!(sound[19_200..24_000].iter().any(|value| *value != 0));
}

#[test]
fn recorded_sound_comes_out_as_it_went_in() {
    let mut mixer = Mixer::new();
    let samples: Vec<[i16; 2]> = (0..20_000).map(|index| [index as i16, -(index as i16)]).collect();
    let mut sent = 0;
    let mut heard = Vec::new();
    while heard.len() < samples.len() {
        sent += mixer.write(7, &samples[sent..]);
        let mut sum = vec![0; 960];
        mixer.mix(&mut sum);
        let mut out = vec![0; 960];
        mixer::finish(&mut out, &sum, 256);
        heard.extend(out.chunks(2).map(|pair| [pair[0], pair[1]]));
    }
    assert_eq!(heard[..samples.len()], samples);
    let mut out = [0; 4];
    mixer::finish(&mut out, &[100_000, -100_000, 1_000, -2], 128);
    assert_eq!(out, [32_767, -32_768, 500, -1]);
}

#[test]
fn reads_music() {
    let song = music::read("# nada\n@90bpm do la:2 | - DO#5\n@sine @50 @:0.5 fa+la3 sib bum", 120).unwrap();
    let beat = 60_000 / 90;
    let has = |wave, volume, frequency: u32, delay: u32, duration: u32| {
        let near = |a: u32, b: u32| a.abs_diff(b) <= 2;
        assert!(
            song.iter().any(|tone| (tone.wave, tone.volume) == (wave, volume) && near(tone.frequency, frequency) && near(tone.delay, delay) && near(tone.duration, duration)),
            "{frequency}: {song:?}"
        );
    };
    has(WAVE_TRIANGLE, 70, 261_626, 0, beat);
    has(WAVE_TRIANGLE, 70, 440_000, beat, 2 * beat);
    has(WAVE_TRIANGLE, 70, 554_365, 4 * beat, beat);
    has(WAVE_SINE, 50, 349_228, 0, beat / 2);
    has(WAVE_SINE, 50, 220_000, 0, beat / 2);
    has(WAVE_SINE, 50, 466_164, beat / 2, beat / 2);
    has(WAVE_DRUM, 71, 150_000, beat, 260);
    assert_eq!(song.len(), 7);
    for wrong in ["ze", "do:x", "do:0", "do:-1", "do9", "do:99999", "@nada", "@101", "+", "do+", "sib8:1e999"] {
        assert!(music::read(wrong, 120).is_err() || wrong == "sib8:1e999", "{wrong}");
    }
}

fn wav(kind: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    let mut file = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
    file.extend(kind.to_le_bytes());
    file.extend(channels.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend([0; 6]);
    file.extend(bits.to_le_bytes());
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

#[test]
fn reads_wav_files() {
    let shorts: Vec<u8> = [100i16, -100, 300, -300].iter().flat_map(|value| value.to_le_bytes()).collect();
    let file = wav(1, 2, 24_000, 16, &shorts);
    let sound = Wav::open(&file).unwrap();
    let all: Vec<[i16; 2]> = (0..).map_while(|index| sound.sample(index)).collect();
    // A metade da velocidade, o que falta fica a meio caminho.
    assert_eq!(all, [[100, -100], [200, -200], [300, -300], [300, -300]]);

    let first = |kind, bits, data: &[u8]| Wav::open(&wav(kind, 1, 48_000, bits, data)).and_then(|wav| wav.sample(0));
    assert_eq!(first(1, 8, &[192]), Some([16_384; 2]));
    assert_eq!(first(1, 24, &[9, 0, 64]), Some([16_384; 2]));
    assert_eq!(first(1, 32, &[9, 9, 0, 64]), Some([16_384; 2]));
    assert_eq!(first(3, 32, &0.5f32.to_le_bytes()), Some([16_383; 2]));
    assert_eq!(first(3, 32, &f32::NAN.to_le_bytes()), Some([0; 2]));
    assert_eq!(first(2, 4, &[1]), None);
    assert_eq!(first(1, 16, &[]), None);

    // Um ficheiro estragado não toca, ou toca mal, mas nunca rebenta.
    let mut random = crate::Random(3);
    for _ in 0..20_000 {
        let mut bad = file.clone();
        for _ in 0..1 + random.below(4) {
            let at = random.below(bad.len());
            bad[at] = random.next() as u8;
        }
        bad.truncate(random.below(bad.len() + 1));
        if let Some(sound) = Wav::open(&bad) {
            assert!((0..50).filter(|index| sound.sample(index * 7).is_some()).count() <= 50);
            sound.milliseconds();
        }
    }
}
