//! O som. Uma tarefa entrega à placa, de 10 em 10 milissegundos, a mistura de tudo o
//! que as apps e os programas pediram. Quando ninguém pede nada, a placa para.

use alloc::vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::abi::Tone;
use crate::arch::IrqGuard;
use crate::scheduler::{self, Id};
use crate::settings;
use crate::sync::Mutex;

mod card;
mod mixer;

use card::{Card, PERIOD};
use mixer::Mixer;

/// Bocados de silêncio até parar a placa: um segundo.
const QUIET: usize = 100;
const VOLUME: &str = "som.volume";

static MIXER: Mutex<Mixer> = Mutex::new(Mixer::new());
/// Há algo para tocar, ou o volume mudou.
static NEWS: AtomicBool = AtomicBool::new(false);
/// Quantas vezes se misturou: há de novo lugar para mais som.
static ROUNDS: AtomicU32 = AtomicU32::new(0);
static WORKING: AtomicBool = AtomicBool::new(false);
/// De 0 a 100. O bit de cima cala tudo sem esquecer o valor.
static LOUDNESS: AtomicU32 = AtomicU32::new(80);
const MUTE: u32 = 1 << 31;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    NoCard,
    NoRoom,
}

/// Falso se a máquina não tiver placa de som.
pub fn init() -> bool {
    let Some(card) = Card::open() else { return false };
    if let Some(volume) = settings::get(VOLUME).and_then(|text| text.parse::<u32>().ok()) {
        LOUDNESS.store(volume.min(100), Ordering::Relaxed);
    }
    let card = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(card));
    let started = scheduler::spawn("som", run, card as usize).is_some();
    WORKING.store(started, Ordering::Relaxed);
    started
}

pub fn is_working() -> bool {
    WORKING.load(Ordering::Relaxed)
}

/// O volume, de 0 a 100, e se está calado.
pub fn volume() -> (u32, bool) {
    let value = LOUDNESS.load(Ordering::Relaxed);
    (value & !MUTE, value & MUTE != 0)
}

pub fn set_volume(volume: u32, muted: bool) {
    LOUDNESS.store(volume.min(100) | if muted { MUTE } else { 0 }, Ordering::Relaxed);
    tell();
}

fn tell() {
    let _guard = IrqGuard::new();
    NEWS.store(true, Ordering::Relaxed);
    scheduler::wake(&raw const NEWS as usize);
}

/// Toca estas notas sem esperar que acabem, a contar de `start` (ver `now`) ou já.
pub fn play(owner: Id, start: Option<u64>, tones: &[Tone]) -> Result<(), Error> {
    if !is_working() {
        return Err(Error::NoCard);
    }
    let fits = MIXER.lock().play(owner, start, tones);
    tell();
    if fits { Ok(()) } else { Err(Error::NoRoom) }
}

/// Um som curto de uma app: cada nota é (hertz, começo, duração), em milissegundos.
pub fn chirp(wave: u32, notes: &[(u32, u32, u32)]) {
    let tone = |&(hertz, delay, duration): &(u32, u32, u32)| Tone { wave, volume: 60, frequency: hertz * 1_000, delay, duration };
    let tones: alloc::vec::Vec<Tone> = notes.iter().map(tone).collect();
    // Sem placa, ou com sons a mais, não se ouve e mais nada.
    let _ = play(scheduler::current_id(), None, &tones);
}

/// Até onde já se misturou, em valores.
pub fn now() -> u64 {
    MIXER.lock().time()
}

/// Milissegundos até acabar o que este dono pediu.
pub fn left(owner: Id) -> u64 {
    MIXER.lock().left(owner)
}

pub fn silence(owner: Id) {
    MIXER.lock().forget(|other| other == owner);
}

/// Toca som gravado. Espera até caber tudo; para a meio se quiserem acabar com a tarefa.
pub fn write(owner: Id, mut samples: &[[i16; 2]]) -> Result<(), Error> {
    if !is_working() {
        return Err(Error::NoCard);
    }
    while !samples.is_empty() && !scheduler::is_doomed() {
        let seen = ROUNDS.load(Ordering::Acquire);
        let count = MIXER.lock().write(owner, samples);
        samples = &samples[count..];
        if count > 0 {
            tell();
            continue;
        }
        let _guard = IrqGuard::new();
        if ROUNDS.load(Ordering::Relaxed) == seen {
            scheduler::wait_on(&raw const ROUNDS as usize, Some(scheduler::deadline(200)));
        }
        if !is_working() {
            return Err(Error::NoCard);
        }
    }
    Ok(())
}

extern "C" fn run(card: usize) {
    let mut card = unsafe { alloc::boxed::Box::from_raw(card as *mut Card) };
    let mut saved = volume().0;
    loop {
        {
            let _guard = IrqGuard::new();
            if !NEWS.swap(false, Ordering::Relaxed) {
                scheduler::wait_on(&raw const NEWS as usize, Some(scheduler::deadline(1_000)));
            }
        }
        if !MIXER.lock().is_silent() && perform(&mut card).is_none() {
            break;
        }
        // Só aqui, com tudo calmo: escrever no disco demora.
        let volume = volume().0;
        if volume != saved {
            saved = volume;
            let _ = settings::set(VOLUME, &alloc::format!("{volume}"));
        }
    }
    // A placa deixou de responder. O resto do sistema passa bem sem ela.
    WORKING.store(false, Ordering::Relaxed);
}

/// Toca até haver um segundo de silêncio.
fn perform(card: &mut Card) -> Option<()> {
    let mut sum = vec![0; 2 * PERIOD];
    let mut quiet = 0;
    // Primeiro um bocadinho de avanço, e só depois a placa começa a contar.
    card.start()?;
    while quiet < QUIET {
        while card.send(|out| {
            sum.fill(0);
            let mut mixer = MIXER.lock();
            mixer.forget(|owner| !scheduler::is_alive(owner));
            quiet = if mixer.is_silent() { quiet + 1 } else { 0 };
            mixer.mix(&mut sum);
            drop(mixer);
            let (volume, muted) = volume();
            // O ouvido nota mais as diferenças quando está baixo.
            let volume = if muted { 0 } else { volume * volume * 256 / 10_000 };
            mixer::finish(out, &sum, volume);
        }) {}
        {
            let _guard = IrqGuard::new();
            ROUNDS.fetch_add(1, Ordering::Relaxed);
            scheduler::wake(&raw const ROUNDS as usize);
        }
        card.wait()?;
    }
    card.stop()
}
