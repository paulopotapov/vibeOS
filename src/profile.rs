//! Onde um programa gasta o tempo. O relógio interrompe cada CPU cem vezes por
//! segundo; se apanhar um programa a trabalhar, conta-se mais uma para a linha em que
//! ele ia. As linhas com mais contas são as que demoram.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ops::Range;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::abi::LINE_BITS;
use crate::arch::IrqGuard;
use crate::debug::Session;
use crate::fs::Node;
use crate::interrupts::TICK_MS;
use crate::sync::Mutex;
use crate::{clock, files};

/// De quantos programas se guardam as contas depois de acabarem.
const KEPT: usize = 8;

pub struct Profile {
    /// Os ficheiros de que o programa é feito, e como estavam quando começou.
    files: Vec<(String, Option<Node>)>,
    /// Como estava o disco, e estes ficheiros, da última vez que se viu se mudaram.
    seen: Mutex<(u32, Vec<Option<Node>>)>,
    code: Range<u64>,
    /// Em que instrução começa cada linha, por ordem.
    places: Vec<(u32, u32)>,
    /// As linhas que aparecem em `places`, por ordem, e quantas vezes lá se passou.
    lines: Vec<u32>,
    counts: Vec<AtomicU32>,
    started: u64,
    /// Zero enquanto corre.
    ended: AtomicU64,
    failure: RefCell<Option<(u32, String)>>,
    /// Quanto valiam as variáveis da última vez que o programa disse.
    values: RefCell<Vec<(u32, String)>>,
    /// Para andar nele linha a linha.
    pub session: Session,
}

// `failure` e `values` só se usam com as IRQs bloqueadas.
unsafe impl Send for Profile {}
unsafe impl Sync for Profile {}

/// O que um programa com isto ligado leva consigo.
pub struct Watch {
    pub profile: Arc<Profile>,
    /// Onde ele escreve a linha em que vai, antes de chamar uma função da linguagem.
    line: *const u64,
}

/// As contas de um ficheiro.
pub struct Heat {
    /// Linha, a contar do zero, e milissegundos.
    pub lines: Vec<(usize, u64)>,
    /// Milissegundos a trabalhar, em todos os ficheiros, e desde que começou.
    pub busy: u64,
    pub elapsed: u64,
}

static RECENT: Mutex<Vec<Arc<Profile>>> = Mutex::new(Vec::new());

impl Heat {
    /// Que parte do trabalho foi isto, de 1 a 100.
    pub fn percent(&self, time: u64) -> u64 {
        let busy = self.busy.max(1);
        ((time * 100 + busy / 2) / busy).max(1)
    }
}

impl Watch {
    /// `line` tem de se poder ler enquanto o programa existir.
    pub unsafe fn new(names: Vec<String>, code: Range<u64>, mut places: Vec<(u32, u32)>, line: *const u64) -> Self {
        places.sort_by_key(|(start, _)| *start);
        let mut lines: Vec<u32> = places.iter().map(|(_, line)| *line).collect();
        lines.sort_unstable();
        lines.dedup();
        let generation = files::generation();
        let files = names.into_iter().map(|name| {
            let node = files::with(|fs| fs.stat(&name)).ok();
            (name, node)
        });
        let files: Vec<_> = files.collect();
        let profile = Arc::new(Profile {
            seen: Mutex::new((generation, files.iter().map(|(_, node)| *node).collect())),
            files,
            code,
            places,
            counts: lines.iter().map(|_| AtomicU32::new(0)).collect(),
            lines,
            started: clock::milliseconds(),
            ended: AtomicU64::new(0),
            failure: RefCell::new(None),
            values: RefCell::new(Vec::new()),
            session: Session::new(),
        });
        let mut recent = RECENT.lock();
        // Do mesmo programa só interessa a última vez.
        recent.retain(|other| other.is_running() || other.name() != profile.name());
        if recent.len() >= KEPT {
            recent.remove(0);
        }
        recent.push(profile.clone());
        Self { profile, line }
    }

    /// Chamado a cada toque do relógio, com o programa parado em `at`, ou a zero se foi
    /// apanhado a meio de um pedido ao kernel.
    pub fn tick(&self, at: u64) {
        let profile = &*self.profile;
        let line = if profile.code.contains(&at) {
            let instruction = ((at - profile.code.start) / 4) as u32;
            let next = profile.places.partition_point(|(start, _)| *start <= instruction);
            next.checked_sub(1).map(|index| profile.places[index].1)
        } else {
            Some(unsafe { self.line.read_volatile() } as u32)
        };
        if let Some(index) = line.and_then(|line| profile.lines.binary_search(&line).ok()) {
            profile.counts[index].fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.profile.ended.store(clock::milliseconds().max(1), Ordering::Relaxed);
    }
}

/// Uma linha do ficheiro dela, a contar do zero.
fn place(line: u32) -> usize {
    (line as usize & ((1 << LINE_BITS) - 1)).saturating_sub(1)
}

impl Profile {
    pub fn name(&self) -> &str {
        self.files.first().map_or("", |(name, _)| name)
    }

    pub fn is_running(&self) -> bool {
        self.ended.load(Ordering::Relaxed) == 0
    }

    /// O ficheiro com este nome, se continua como estava quando o programa começou.
    fn file(&self, path: &str, now: Option<Node>) -> Option<usize> {
        self.files.iter().position(|(name, node)| name == path && *node == now)
    }

    /// Continua este ficheiro como estava quando o programa começou?
    pub fn is_same(&self, path: &str, now: Option<Node>) -> bool {
        self.file(path, now).is_some()
    }

    pub fn heat(&self, path: &str, now: Option<Node>) -> Option<Heat> {
        let file = self.file(path, now)?;
        let time = |count: &AtomicU32| u64::from(count.load(Ordering::Relaxed)) * TICK_MS;
        let all = self.lines.iter().zip(&self.counts).map(|(line, count)| (*line, time(count)));
        let here = all.clone().filter(|(line, time)| (line >> LINE_BITS) as usize == file && *time > 0);
        let ended = match self.ended.load(Ordering::Relaxed) {
            0 => clock::milliseconds(),
            ended => ended,
        };
        Some(Heat {
            lines: here.map(|(line, time)| (place(line), time)).collect(),
            busy: all.map(|(_, time)| time).sum(),
            elapsed: ended - self.started,
        })
    }

    /// Guarda porque parou o programa. O texto começa pela linha.
    pub fn fail(&self, text: &str) {
        let failure = text.split_once('\n').and_then(|(line, reason)| Some((line.parse().ok()?, String::from(reason))));
        let _guard = IrqGuard::new();
        *self.failure.borrow_mut() = failure;
    }

    /// Algum dos ficheiros mudou desde a última vez que se perguntou?
    pub fn has_changed(&self) -> bool {
        let mut seen = self.seen.lock();
        let generation = files::generation();
        if seen.0 == generation {
            return false;
        }
        let now: Vec<_> = self.files.iter().map(|(name, _)| files::with(|fs| fs.stat(name)).ok()).collect();
        let changed = now != seen.1;
        *seen = (generation, now);
        changed
    }

    pub fn code(&self) -> Range<u64> {
        self.code.clone()
    }

    /// Onde começa cada linha, por ordem.
    pub fn marks(&self) -> impl DoubleEndedIterator<Item = u64> + '_ {
        self.places.iter().map(|(start, _)| self.code.start + u64::from(*start) * 4)
    }

    /// A linha da instrução que está neste endereço, se for mesmo uma.
    pub fn line_of(&self, address: u64) -> Option<u32> {
        let instruction = (address.checked_sub(self.code.start).filter(|_| self.code.contains(&address))? / 4) as u32;
        let index = self.places.binary_search_by_key(&instruction, |(start, _)| *start).ok()?;
        Some(self.places[index].1)
    }

    /// A linha em que está esta instrução, mesmo que não comece nela.
    pub fn line_at(&self, address: u64) -> Option<u32> {
        let instruction = (address.checked_sub(self.code.start).filter(|_| self.code.contains(&address))? / 4) as u32;
        let next = self.places.partition_point(|(start, _)| *start <= instruction);
        Some(self.places[next.checked_sub(1)?].1)
    }

    /// O ficheiro de uma destas linhas e a linha dele, a contar do zero.
    pub fn place(&self, line: u32) -> Option<(&str, usize)> {
        Some((self.files.get((line >> LINE_BITS) as usize)?.0.as_str(), place(line)))
    }

    pub fn has(&self, path: &str) -> bool {
        self.files.iter().any(|(name, _)| name == path)
    }

    /// Esta linha de um ficheiro, a contar do zero, escrita como aqui se guarda.
    pub fn line_in(&self, path: &str, line: usize) -> Option<u32> {
        let file = self.files.iter().position(|(name, _)| name == path)?;
        Some((file << LINE_BITS | line + 1) as u32)
    }

    /// Onde começa esta linha do ficheiro ou, se ela não tiver código, a primeira a seguir que
    /// tenha. Pode ser em vários sítios, se for uma que se repete.
    pub fn starts(&self, path: &str, line: usize) -> Vec<u64> {
        let Some(wanted) = self.line_in(path, line) else { return Vec::new() };
        let next = self.lines.partition_point(|line| *line < wanted);
        let Some(line) = self.lines.get(next).filter(|line| *line >> LINE_BITS == wanted >> LINE_BITS) else { return Vec::new() };
        let begins = |index: usize| self.places[index].1 == *line && (index == 0 || self.places[index - 1].1 != *line);
        (0..self.places.len()).filter(|index| begins(*index)).map(|index| self.code.start + u64::from(self.places[index].0) * 4).collect()
    }

    /// Só o que se vê ao lado desta linha.
    pub fn set_value(&self, line: u32, value: String) {
        let old = {
            let _guard = IrqGuard::new();
            let mut values = self.values.borrow_mut();
            match values.iter_mut().find(|(other, _)| *other == line) {
                Some((_, old)) => Some(core::mem::replace(old, value)),
                None => {
                    values.push((line, value));
                    None
                }
            }
        };
        drop(old);
    }

    /// Cada linha do texto é o número de uma do programa e um valor.
    pub fn set_values(&self, text: &str) {
        let values = text.lines().filter_map(|line| line.split_once(' ')).filter_map(|(line, value)| Some((line.parse().ok()?, String::from(value))));
        let values = values.collect();
        let old = {
            let _guard = IrqGuard::new();
            self.values.replace(values)
        };
        drop(old);
    }

    /// Quanto valem as variáveis feitas neste ficheiro, com a linha de cada uma, do zero.
    pub fn values(&self, path: &str, now: Option<Node>) -> Vec<(usize, String)> {
        let Some(file) = self.file(path, now) else { return Vec::new() };
        let _guard = IrqGuard::new();
        let values = self.values.borrow();
        let here = values.iter().filter(|(line, _)| (line >> LINE_BITS) as usize == file);
        here.map(|(line, value)| (place(*line), value.clone())).collect()
    }

    /// O erro que parou o programa, se foi neste ficheiro: a linha, do zero, e a razão.
    pub fn failure(&self, path: &str, now: Option<Node>) -> Option<(usize, String)> {
        let file = self.file(path, now)?;
        let _guard = IrqGuard::new();
        let failure = self.failure.borrow();
        let (line, reason) = failure.as_ref().filter(|(line, _)| (line >> LINE_BITS) as usize == file)?;
        Some((place(*line), reason.clone()))
    }
}

/// O último programa que correu.
pub fn last() -> Option<Arc<Profile>> {
    RECENT.lock().last().cloned()
}

/// A última vez que correu um programa com este ficheiro.
pub fn of(path: &str) -> Option<Arc<Profile>> {
    RECENT.lock().iter().rev().find(|profile| profile.files.iter().any(|(name, _)| name == path)).cloned()
}
