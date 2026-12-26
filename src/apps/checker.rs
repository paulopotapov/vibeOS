//! Confere um programa enquanto se escreve. Quem confere é o próprio `vibe` ou o `asm`, num
//! programa à parte: se rebentasse, o editor não ia com ele.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::program::{self, Outcome};
use crate::rights::{self, Rights};
use crate::scheduler::{self, Id};
use crate::{abi, built_in, clock};

/// Milissegundos sem escrever até valer a pena conferir.
const PAUSE: u64 = 500;
/// De quanto em quanto se vê se já há resposta.
const GLANCE: u64 = 30;

pub struct Mistake {
    /// A contar do zero; `None` se está noutro ficheiro.
    pub line: Option<usize>,
    pub text: String,
}

#[derive(Default)]
pub struct Checker {
    /// O texto que já foi conferido, ou está a ser.
    seen: Option<(String, u64)>,
    due: Option<u64>,
    running: Option<(Id, Arc<Outcome>)>,
    mistake: Option<Mistake>,
}

impl Checker {
    /// Toma nota do que mudou e faz o que estiver na altura. `text` só se pede quando
    /// é mesmo para conferir.
    pub fn follow(&mut self, path: Option<&str>, revision: u64, text: impl Fn() -> String) {
        let Some((path, language)) = path.and_then(|path| Some((path, rights::language(path)?))) else {
            return *self = Self::default();
        };
        if self.running.as_ref().is_some_and(|(id, _)| !scheduler::is_alive(*id)) {
            let report = self.running.take().and_then(|(_, outcome)| outcome.take_report());
            self.mistake = report.and_then(|report| {
                let (line, text) = report.split_once('\n')?;
                Some(Mistake { line: line.parse::<usize>().ok()?.checked_sub(1), text: text.to_string() })
            });
        }
        let now = clock::milliseconds();
        if !self.seen.as_ref().is_some_and(|(old, at)| old == path && *at == revision) {
            // Um ficheiro acabado de abrir confere-se logo.
            self.due = Some(if self.seen.is_some() { now + PAUSE } else { now });
            self.seen = Some((path.to_string(), revision));
        }
        if self.running.is_none() && self.due.is_some_and(|due| due <= now) {
            self.due = None;
            let request = alloc::format!("{}{path}\n{}", abi::CHECK, text());
            let folder = path.rfind('/').map_or("/", |at| &path[..at.max(1)]);
            self.running = built_in::find(language).and_then(|image| program::start("conferir", image, &request, folder, Rights::built_in(language, &request, true, Vec::new())).ok());
        }
    }

    /// Quanto se pode dormir até isto precisar de atenção.
    pub fn pause(&self) -> Option<u64> {
        let due = self.due.map(|due| due.saturating_sub(clock::milliseconds()).max(1));
        self.running.as_ref().map(|_| GLANCE).or(due)
    }

    /// Já está tudo conferido?
    pub fn is_done(&self) -> bool {
        self.running.is_none() && self.due.is_none()
    }

    pub fn hurry(&mut self) {
        self.due = self.due.map(|_| 0);
    }

    pub fn mistake(&self) -> Option<&Mistake> {
        self.mistake.as_ref()
    }
}
