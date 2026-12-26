//! Toca um ficheiro .wav, uma música escrita em texto, ou notas dadas logo ali.
#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod system;
mod music;
#[allow(dead_code)]
mod wav;

use alloc::string::String;
use alloc::vec::Vec;
use system::abi;
use wav::Wav;

const SPEED: u32 = 120;

fn stop(reason: &str) -> ! {
    println!("{reason}");
    system::exit(1)
}

fn failed(error: i64) -> ! {
    stop(match error {
        abi::NOT_FOUND => "Este computador não tem som.",
        _ => "São notas a mais.",
    })
}

fn play_wav(wav: &Wav) {
    let seconds = wav.milliseconds() / 1_000;
    println!("{}:{:02} de som. Ctrl+C para parar.", seconds / 60, seconds % 60);
    let mut index = 0;
    loop {
        let part: Vec<[i16; 2]> = (index..index + 4_800).map_while(|index| wav.sample(index)).collect();
        if part.is_empty() {
            return;
        }
        index += part.len() as u64;
        if let Err(error) = system::play_samples(&part) {
            failed(error);
        }
    }
}

#[no_mangle]
fn main() {
    let arguments = system::arguments();
    let name = arguments.trim().trim_matches('"');
    if name.is_empty() {
        println!("Toca um ficheiro .wav, ou notas: play do re mi:2 sol+si+re5");
        return;
    }
    let text = match system::read_file(name) {
        Ok(data) => match Wav::open(&data) {
            Some(wav) => {
                play_wav(&wav);
                return system::finish_sound();
            }
            None => String::from_utf8(data).unwrap_or_else(|_| stop("não sei tocar este ficheiro; só .wav e música em texto")),
        },
        Err(_) if name.contains(['/', '.']) => stop("não encontro esse ficheiro"),
        Err(_) => String::from(name),
    };
    let tones = music::read(&text, SPEED).unwrap_or_else(|reason| stop(&reason));
    if let Err(error) = system::play_tones(&tones) {
        failed(error);
    }
    system::finish_sound();
}
