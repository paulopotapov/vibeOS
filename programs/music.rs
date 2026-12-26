//! Música escrita em texto. Cada linha é uma voz, e tocam todas ao mesmo tempo:
//!
//!     @square do re mi:2 - fa+la+do5
//!     bum ts tac ts
//!
//! Uma nota tem o nome (do ou C), # ou b, a oitava (4 se não se disser) e, depois de
//! dois pontos, quantos tempos dura (1 se não se disser). + junta notas num acorde e -
//! é silêncio. bum, tac e ts são a bateria. Uma linha que comece por # não conta.
//!
//! @sine e outros mudam o som, @50 o volume, e @:0.5 quanto dura uma nota que não o
//! diga. @90bpm marca a velocidade da música toda.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::system::abi::{self, Tone};

/// As notas da oitava 8, em milésimos de hertz. Cada oitava abaixo é metade.
const TOP: [u32; 12] = [4_186_009, 4_434_922, 4_698_636, 4_978_032, 5_274_041, 5_587_652, 5_919_911, 6_271_927, 6_644_875, 7_040_000, 7_458_620, 7_902_133];
const NAMES: [(&str, i32); 14] = [
    ("sol", 7), ("do", 0), ("re", 2), ("mi", 4), ("fa", 5), ("la", 9), ("si", 11),
    ("c", 0), ("d", 2), ("e", 4), ("f", 5), ("g", 7), ("a", 9), ("b", 11),
];
const WAVES: [(&str, u32); 4] = [("sine", abi::WAVE_SINE), ("square", abi::WAVE_SQUARE), ("triangle", abi::WAVE_TRIANGLE), ("saw", abi::WAVE_SAW)];
/// Uma música de dez minutos já chega.
const LONGEST: f64 = 600_000.0;

/// O tom de uma nota, em milésimos de hertz.
fn frequency(name: &str) -> Option<u32> {
    let name = name.to_ascii_lowercase();
    let (note, rest) = NAMES.iter().find_map(|(start, note)| Some((*note, name.strip_prefix(start)?)))?;
    let (note, rest) = match rest.as_bytes().first() {
        Some(b'#') => (note + 1, &rest[1..]),
        Some(b'b') => (note - 1, &rest[1..]),
        _ => (note, rest),
    };
    let octave = if rest.is_empty() { 4 } else { rest.parse().ok().filter(|octave| (0..=8).contains(octave))? };
    let place = octave * 12 + note;
    (0..108).contains(&place).then(|| TOP[place as usize % 12] >> (8 - place / 12))
}

/// (som, tom, volume, milissegundos no máximo) de uma parte da bateria.
fn drum(name: &str) -> Option<(u32, u32, u32, u32)> {
    match name {
        "bum" => Some((abi::WAVE_DRUM, 150_000, 100, 260)),
        "tac" => Some((abi::WAVE_NOISE, 9_000_000, 70, 140)),
        "ts" => Some((abi::WAVE_NOISE, 24_000_000, 35, 50)),
        _ => None,
    }
}

/// As notas de uma música, com `speed` tempos por minuto se ela não disser outra coisa.
pub fn read(text: &str, speed: u32) -> Result<Vec<Tone>, String> {
    // A velocidade é da música toda, esteja onde estiver.
    let bpm = |word: &str| word.strip_prefix('@')?.strip_suffix("bpm")?.parse().ok();
    let speed: u32 = text.split_whitespace().find_map(bpm).unwrap_or(speed);
    let beat = 60_000.0 / f64::from(speed.clamp(10, 1_000));
    let mut tones = Vec::new();
    for line in text.lines().filter(|line| !line.trim_start().starts_with('#')) {
        let (mut wave, mut volume, mut time, mut usual) = (abi::WAVE_TRIANGLE, 70, 0.0, "1");
        for word in line.split_whitespace() {
            if word == "|" || bpm(word).is_some() {
                continue;
            }
            if let Some(beats) = word.strip_prefix("@:") {
                usual = beats;
                continue;
            }
            if let Some(name) = word.strip_prefix('@') {
                match (WAVES.iter().find(|(other, _)| *other == name), name.parse::<u32>()) {
                    (Some((_, found)), _) => wave = *found,
                    (_, Ok(number)) if number <= 100 => volume = number,
                    _ => return Err(format!("não conheço {word}; há @sine, @square, @triangle, @saw e volumes de @0 a @100, e @120bpm")),
                }
                continue;
            }
            let (notes, beats) = word.split_once(':').unwrap_or((word, usual));
            let beats = beats.parse::<f64>().ok().filter(|beats| *beats > 0.0 && *beats <= 1_000.0);
            let Some(beats) = beats else { return Err(format!("em {word}, depois dos dois pontos vem quantos tempos dura")) };
            let length = beats * beat;
            if time + length > LONGEST {
                return Err(String::from("esta música passa dos dez minutos"));
            }
            for note in notes.split('+').filter(|_| notes != "-") {
                let (wave, frequency, volume, duration) = match drum(note) {
                    Some((wave, frequency, loud, longest)) => (wave, frequency, volume * loud / 70, (length as u32).min(longest)),
                    None => match frequency(note) {
                        Some(frequency) => (wave, frequency, volume, length as u32),
                        None => return Err(format!("não conheço a nota {note}; há do re mi fa sol la si, como do, fa#5 ou sib3:2")),
                    },
                };
                tones.push(Tone { wave, volume: volume.min(100), frequency, delay: time as u32, duration: duration.max(1) });
            }
            time += length;
        }
    }
    tones.sort_by_key(|tone| tone.delay);
    Ok(tones)
}
