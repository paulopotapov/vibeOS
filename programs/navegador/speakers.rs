//! Leva à placa de som o que a página está a tocar. Faz-se um bocadinho de cada vez, sempre com o
//! mesmo avanço: pouco, para o tiro de um jogo se ouvir quando se carrega na tecla, e que chegue
//! para não haver falhas enquanto se arruma a página.

use super::audio::hall::{Hall, RATE};
use super::audio::BLOCK;
use super::*;

/// Quanto som se tem feito de avanço, em milésimos.
const AHEAD: u64 = 80;
/// De quanto em quanto tempo se diz à página onde vai uma música.
const TELL: u64 = 250;

/// Quem manda som para a placa. Também tem de o fazer enquanto um programa da página não larga
/// o navegador, e por isso não está dentro dele.
#[derive(Default)]
struct Speakers {
    hall: Option<Rc<Hall>>,
    /// Até quando já há som feito, para quando não há placa que o diga.
    until: u64,
    is_deaf: bool,
    /// Até onde andou o relógio de uma mesa calada, em blocos.
    blocks: u64,
}

struct Shared(RefCell<Speakers>);

// Só há um fio de execução.
unsafe impl Sync for Shared {}

static SPEAKERS: Shared = Shared(RefCell::new(Speakers { hall: None, until: 0, is_deaf: false, blocks: 0 }));

fn blocks_at(time: u64) -> u64 {
    time * (RATE as u64 / 1000) / BLOCK as u64
}

impl Speakers {
    fn left(&self) -> u64 {
        if self.is_deaf { self.until.saturating_sub(system::time()) } else { system::sound_left() }
    }

    /// Faz o som que falta para o avanço que se quer. Para antes, se for a vez de um programa.
    fn feed(&mut self) {
        let Some(hall) = &self.hall else { return };
        let now = blocks_at(system::time());
        if !hall.is_loud() {
            // Sem ninguém a tocar, o tempo das mesas anda com o relógio.
            hall.pass(now.saturating_sub(self.blocks));
            self.blocks = now;
            return;
        }
        self.blocks = now;
        let mut sound: Vec<[i16; 2]> = Vec::new();
        let wanted = blocks_at(AHEAD.saturating_sub(self.left())) as usize;
        while sound.len() < wanted * BLOCK && !hall.is_waiting() {
            sound.extend(hall.next().press());
        }
        if sound.is_empty() {
            return;
        }
        self.until = self.until.max(system::time()) + (sound.len() / 48) as u64;
        if !self.is_deaf && system::play_samples(&sound).is_err() {
            self.is_deaf = true;
        }
    }
}

/// O que se faz enquanto um programa não larga o navegador.
pub fn feed() {
    if let Ok(mut speakers) = SPEAKERS.0.try_borrow_mut() {
        speakers.feed();
    }
}

impl Browser {
    /// Mantém o som a andar, e conta à página o que acabou.
    pub fn sound(&mut self) {
        let hall = self.page.hall.clone();
        {
            let mut speakers = SPEAKERS.0.borrow_mut();
            // Outra página: o que a de antes ainda tinha para tocar não se ouve.
            if !speakers.hall.as_ref().is_some_and(|old| Rc::ptr_eq(old, &hall)) {
                if speakers.hall.replace(hall.clone()).is_some() {
                    system::stop_sound();
                }
                (speakers.until, speakers.blocks) = (0, blocks_at(system::time()));
            }
        }
        if !hall.is_live() && !hall.has_news() {
            return self.show_sound(false);
        }
        hall.is_muted.set(self.is_muted);
        // Cada programa que faz som responde uma vez por bocado dele.
        for _ in 0..64 {
            feed();
            if !hall.is_waiting() {
                break;
            }
            self.script(|machine, bridge| dom::ask(machine, bridge, "sounded", &[]));
        }
        let now = system::time();
        if hall.has_news() || hall.is_playing() && now >= self.next_told {
            self.next_told = now + TELL;
            self.script(|machine, bridge| dom::ask(machine, bridge, "sounded", &[]));
        }
        self.show_sound(hall.is_loud());
    }

    /// Quanto se pode esperar pela pessoa sem deixar faltar som.
    pub fn quiet_time(&self) -> u64 {
        if self.page.hall.is_loud() { AHEAD / 4 } else { u64::MAX }
    }

    /// O altifalante na barra só aparece quando há o que calar.
    fn show_sound(&mut self, is_loud: bool) {
        let is_loud = is_loud || self.is_muted;
        if core::mem::replace(&mut self.has_sound, is_loud) != is_loud {
            self.is_old = true;
        }
    }

    pub fn mute(&mut self) {
        self.is_muted ^= true;
        self.status = String::from(if self.is_muted { "Som desligado neste navegador." } else { "Som ligado." });
        self.is_old = true;
    }
}

/// O altifalante da barra, com um risco se estiver calado.
pub fn draw_speaker(window: &Window, x: i32, y: i32, is_muted: bool) {
    let color = if is_muted { DIM } else { LIGHT };
    window.fill(x, y + 5, 4, 6, color);
    for step in 0..5 {
        window.fill(x + 4 + step, y + 5 - step, 1, 6 + 2 * step, color);
    }
    if is_muted {
        for step in 0..14 {
            window.fill(x + step, y + 14 - step, 2, 2, WARNING);
        }
    } else {
        window.fill(x + 11, y + 5, 1, 6, color);
        window.fill(x + 14, y + 3, 1, 10, color);
    }
}
