//! Programas: código que corre em EL0, com a sua própria memória. Só chega ao
//! resto do sistema pelos pedidos de `syscalls.rs`. Se fizer algo que não pode,
//! acaba ele e mais nada.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt::Write;
use core::mem::ManuallyDrop;
use core::ops::Range;

use crate::abi::{LOADED, LOADED_END};
use crate::arch::IrqGuard;
use crate::canvas::Canvas;
use crate::debug::{self, Order, Register, Stopped};
use crate::desktop::Window;
use crate::elf;
use crate::fs::Node;
use crate::line::History;
use crate::network::{Line, Server};
use crate::paging::{Access, Pages, Space, PAGE, PROGRAMS};
use crate::profile::Watch;
use crate::rights::Rights;
use crate::scheduler::{self, Id};
use crate::text::Text;
use crate::{memory, registers, step, syscalls, terminal};

const STACK_PAGES: usize = 128; // 512 KiB
const STACK_TOP: usize = PROGRAMS.end - PAGE;
pub const STACK_BOTTOM: usize = STACK_TOP - STACK_PAGES * PAGE;
/// Onde começa a memória que um programa pede enquanto corre.
const HEAP: usize = PROGRAMS.start + (64 << 30);
/// Onde fica o código que ele próprio escreve.
const CODE: usize = PROGRAMS.start + (32 << 30);
// Pelo meio fica o que se põe lá com `LOAD`.
const _: () = assert!(PROGRAMS.start < LOADED as usize && LOADED_END as usize == CODE);

/// O estado de um programa interrompido, tal como `irq.s` o guarda.
#[repr(C)]
#[derive(Clone)]
pub struct Frame {
    pub x: [u64; 32], // O último é só enchimento.
    vectors: [u128; 32],
    fpcr: u64,
    fpsr: u64,
    /// Onde ia.
    pub elr: u64,
    spsr: u64,
}

impl Frame {
    /// Onde ia o programa, se foi ele que se interrompeu e não o kernel.
    pub fn interrupted_program(&self) -> Option<u64> {
        (self.spsr & 0xf == 0).then_some(self.elr)
    }
}

const _: () = assert!(size_of::<Frame>() == 800);

/// Como acabou um programa.
#[derive(Clone, Copy)]
pub enum Ending {
    /// Ainda corre ou, se a tarefa já não existir, alguém acabou com ele.
    Killed,
    Exited(i64),
    Failed(Text<120>),
}

/// Fica com quem pôs o programa a correr, para saber como acabou.
pub struct Outcome {
    ending: Cell<Ending>,
    report: Cell<Option<String>>,
}

// Só se lê e escreve com as IRQs bloqueadas.
unsafe impl Send for Outcome {}
unsafe impl Sync for Outcome {}

impl Outcome {
    pub fn get(&self) -> Ending {
        let _guard = IrqGuard::new();
        self.ending.get()
    }

    /// O recado que o programa deixou. Só se pode levar uma vez.
    pub fn take_report(&self) -> Option<String> {
        let _guard = IrqGuard::new();
        self.report.take()
    }

    fn set(&self, ending: Ending) {
        let _guard = IrqGuard::new();
        self.ending.set(ending);
    }
}

pub struct Program {
    pub space: Space,
    pub arguments: String,
    /// Pasta a partir da qual se contam os nomes dos ficheiros.
    pub directory: String,
    pub window: Option<ManuallyDrop<Window>>,
    /// Quem trata da rede repara que o programa acabou e fecha-as.
    pub connections: [Option<ManuallyDrop<Line>>; 24],
    pub server: Option<ManuallyDrop<Server>>,
    /// O que pode fazer sem perguntar.
    pub rights: Rights,
    /// O que já lhe escreveram, para as setas.
    pub history: History,
    /// Acabaram de carregar em Ctrl+V na janela dele.
    pub can_paste: bool,
    /// Acabaram de carregar em Ctrl+C, ou de escolher algo num menu dele.
    pub can_copy: bool,
    /// Já pode abrir um menu, porque houve um clique.
    pub can_ask: bool,
    /// Já pode abrir outra app, porque acabaram de mexer na janela dele.
    pub can_open: bool,
    /// As folhas à parte onde está a pintar, e onde fica o canto de cada uma.
    pub layers: Vec<(Canvas, (i32, i32))>,
    /// Os nomes do último menu que abriu.
    pub menu: Vec<String>,
    /// Para saber onde gasta o tempo.
    pub watch: Option<Watch>,
    /// Como estavam os últimos ficheiros que leu, no momento em que os leu.
    pub readings: Vec<(String, Node)>,
    entry: usize,
    heap_end: usize,
    code_end: usize,
    /// O código que veio com `LOAD`, se veio algum.
    loaded: Range<u64>,
    /// Onde esse código começa.
    first: u64,
    /// A função de um programa que se compilou a si próprio que diz quanto valem as variáveis.
    pub inspector: u64,
    walk: Walk,
    outcome: Arc<Outcome>,
}

/// Como vai a andar um programa que alguém segue linha a linha. Ver `debug.rs`.
#[derive(Default)]
struct Walk {
    /// A parte do código em que se pode parar.
    code: Range<u64>,
    /// Onde se pôs um `brk`, e a instrução que lá estava.
    patches: Vec<(u64, u32)>,
    /// Outro, posto numa IRQ, que não pode pedir memória.
    nudge: Option<(u64, u32)>,
    /// Anda-se até mudar de linha.
    line: Option<Leaving>,
    /// Corre-se até uma função voltar aqui, com a pilha pelo menos nesta altura.
    back: Option<(u64, u64)>,
    /// Outros sítios onde parar, desta vez.
    until: Vec<u64>,
    /// Como estavam os registos da última vez que parou, e em que linha.
    before: Option<(u32, Vec<(String, String)>)>,
    /// Já se comparou alguma coisa.
    compared: bool,
    /// Como estava o programa quando parou, e a pilha dele, enquanto ele próprio diz quanto valem
    /// as variáveis, e o que disse.
    kept: Option<Box<(Frame, u64)>>,
    told: Option<String>,
    /// A função em que ia da última vez que parou.
    function: String,
}

/// Nenhuma linha: contam-se a partir do um.
const NOWHERE: u32 = 0;
/// Para-se na primeira linha que aparecer.
const ANYWHERE: Leaving = Leaving { from: NOWHERE, last: 0, over: false, height: 0 };

/// A linha de onde se quer sair.
struct Leaving {
    from: u32,
    /// A última instrução por onde se passou: quem voltar atrás começou outra vez.
    last: u64,
    /// As funções que chamar correm de uma vez.
    over: bool,
    /// Onde estava a pilha: abaixo disto é uma função que ela chamou.
    height: u64,
}

unsafe extern "C" {
    fn enter_program(entry: usize, stack: usize, argument: usize) -> !;
}

/// Porque não se conseguiu pôr um programa a correr.
#[derive(Clone, Copy, Debug)]
pub enum Refusal {
    NotProgram,
    NoRoom,
}

/// Prepara um programa e põe-no a correr no terminal desta tarefa.
pub fn start(name: &str, image: &[u8], arguments: &str, directory: &str, rights: Rights) -> Result<(Id, Arc<Outcome>), Refusal> {
    let program = elf::parse(image).ok_or(Refusal::NotProgram)?;
    let mut space = Space::new().ok_or(Refusal::NoRoom)?;
    place(&mut space, &program)?;
    let stack = Pages::new(STACK_PAGES).ok_or(Refusal::NoRoom)?;
    space.map(STACK_BOTTOM, stack, Access::ProgramData).ok_or(Refusal::NotProgram)?;
    let outcome = Arc::new(Outcome { ending: Cell::new(Ending::Killed), report: Cell::new(None) });
    let program = Box::new(Program {
        space,
        arguments: String::from(arguments),
        directory: String::from(directory),
        window: None,
        connections: [const { None }; 24],
        server: None,
        rights,
        history: History::EMPTY,
        can_paste: false,
        can_copy: false,
        can_ask: false,
        can_open: false,
        layers: Vec::new(),
        menu: Vec::new(),
        watch: None,
        readings: Vec::new(),
        entry: program.entry,
        heap_end: HEAP,
        code_end: CODE,
        loaded: 0..0,
        first: 0,
        inspector: 0,
        walk: Walk::default(),
        outcome: outcome.clone(),
    });
    let id = scheduler::spawn_program(name, run, program).ok_or(Refusal::NoRoom)?;
    Ok((id, outcome))
}

/// Põe cada parte de um programa no sítio que ele pede.
fn place(space: &mut Space, program: &elf::Program) -> Result<(), Refusal> {
    for segment in &program.segments {
        let before = segment.address % PAGE;
        let (start, count) = (segment.address - before, before.checked_add(segment.size).ok_or(Refusal::NotProgram)?.div_ceil(PAGE));
        // Uma parte que se escreve e se executa ao mesmo tempo não se aceita.
        let access = match (segment.writable, segment.executable) {
            (true, true) => return Err(Refusal::NotProgram),
            (true, false) => Access::ProgramData,
            (false, true) => Access::ProgramCode,
            (false, false) => Access::ProgramReadOnly,
        };
        if count.saturating_add(space.size() / PAGE) > limit() {
            return Err(Refusal::NoRoom);
        }
        let mut pages = Pages::new(count).ok_or(Refusal::NoRoom)?;
        pages.bytes()[before..before + segment.data.len()].copy_from_slice(segment.data);
        space.map(start, pages, access).ok_or(Refusal::NotProgram)?;
    }
    Ok(())
}

/// Quantas páginas pode ter um programa: metade da RAM, para o kernel nunca ficar
/// sem nenhuma por causa dele.
fn limit() -> usize {
    memory::usage().capacity / 2 / PAGE
}

extern "C" fn run(_: usize) {
    if let Some(program) = scheduler::program() {
        unsafe { enter_program(program.entry, STACK_TOP, 0) };
    }
}

impl Program {
    /// Quantas páginas são estes bytes, se ainda as puder ter.
    fn allowed(&self, bytes: usize) -> Option<usize> {
        let count = bytes.div_ceil(PAGE);
        (count > 0 && count.checked_add(self.space.size() / PAGE)? <= limit()).then_some(count)
    }

    /// Código que o programa escreveu. Fica numa cópia, que se executa mas já não se
    /// muda: nada é as duas coisas ao mesmo tempo.
    pub fn add_code(&mut self, code: &[u8]) -> Option<usize> {
        let mut pages = Pages::new(self.allowed(code.len())?)?;
        pages.bytes()[..code.len()].copy_from_slice(code);
        let (start, size) = (self.code_end, pages.count() * PAGE);
        self.space.map(start, pages, Access::ProgramCode)?;
        self.code_end += size;
        self.rights.stop_compiling();
        Some(start)
    }

    /// Junta a este um programa inteiro. Devolve onde ele começa.
    pub fn load(&mut self, image: &[u8]) -> Result<usize, Refusal> {
        let program = elf::parse(image).ok_or(Refusal::NotProgram)?;
        let fits = |segment: &elf::Segment| segment.address >= LOADED as usize && segment.address + segment.size <= LOADED_END as usize;
        let code = program.segments.iter().find(|segment| segment.executable && (segment.address..segment.address + segment.size).contains(&program.entry));
        let code = code.map(|code| code.address as u64..(code.address + code.size) as u64).ok_or(Refusal::NotProgram)?;
        if !self.loaded.is_empty() || !program.segments.iter().all(fits) {
            return Err(Refusal::NotProgram);
        }
        self.rights.stop_compiling();
        place(&mut self.space, &program)?;
        (self.loaded, self.first) = (code, program.entry as u64);
        Ok(program.entry)
    }

    /// O código que começa em `start` e que o programa escreveu.
    pub fn code_from(&self, start: u64) -> Option<Range<u64>> {
        if self.loaded.contains(&start) {
            return Some(start..self.loaded.end);
        }
        (CODE as u64..self.code_end as u64).contains(&start).then_some(start..self.code_end as u64)
    }

    /// Quantos bytes ainda se lhe dão: até ao limite dele, e sem tirar ao kernel o que é dele.
    pub fn room(&self) -> usize {
        let left = limit().saturating_sub(self.space.size() / PAGE) * PAGE;
        let usage = memory::usage();
        left.min(usage.capacity.saturating_sub(usage.used + (8 << 20)))
    }

    /// Mais memória para o programa. Devolve onde começa.
    pub fn grow(&mut self, bytes: usize) -> Option<usize> {
        let count = self.allowed(bytes)?;
        let start = self.heap_end;
        self.space.map(start, Pages::new(count)?, Access::ProgramData)?;
        self.heap_end += count * PAGE;
        Some(start)
    }

    pub fn exit(&mut self, code: i64) {
        self.outcome.set(Ending::Exited(code));
    }

    pub fn report(&mut self, text: String) {
        let old = {
            let _guard = IrqGuard::new();
            self.outcome.report.replace(Some(text))
        };
        drop(old);
    }

    /// Que linha é esta, e como está tudo ao chegar lá. O Editor mostra-o ao lado dela.
    fn show_registers(&self, frame: &Frame) {
        let registers = registers::all(&frame.x, stack_pointer(), &frame.vectors);
        let Some((watch, line)) = self.watch.as_ref().and_then(|watch| Some((watch, watch.profile.line_of(frame.elr)?))) else {
            return terminal::write_str(&registers::table(&registers));
        };
        let text = registers::line(&registers);
        terminal::write_str(&alloc::format!("linha {line}: {text}\n"));
        watch.profile.set_value(line, text);
    }

    /// Um programa em Assembly quer saber mais do que um endereço: a linha onde parou e o que
    /// estava em cada registo. Falso se não for um desses.
    fn explain(&self, reason: &mut Text<120>, kind: u64, frame: &Frame) -> bool {
        const JUMP: u64 = 0x20;
        let Some(watch) = self.watch.as_ref().filter(|_| !self.loaded.is_empty()) else { return false };
        let profile = &watch.profile;
        terminal::write_str(&registers::table(&registers::all(&frame.x, stack_pointer(), &frame.vectors)));
        // Quem saltou para longe já lá não está, mas um bl deixa em x30 de onde veio.
        let line = if kind == JUMP { profile.line_of(frame.x[30].wrapping_sub(4)) } else { profile.line_of(frame.elr) };
        let Some(line) = line else {
            if self.loaded.contains(&frame.elr) {
                *reason = Text::new(format_args!("passou do fim do codigo: falta um ret, ou um b para algum lado"));
            }
            return true;
        };
        profile.fail(&alloc::format!("{line}\n{}", reason.as_str()));
        let name = profile.name().rsplit('/').next().unwrap_or_default();
        *reason = Text::new(format_args!("{name}, linha {line}: {}", reason.as_str()));
        true
    }

    /// O programa que veio com `LOAD` vai começar: vê-se se alguém o quer parar.
    pub fn begin_walk(&mut self) {
        if self.inspector != 0 {
            return self.begin_lines();
        }
        let Some(watch) = self.watch.as_ref().filter(|_| !self.loaded.is_empty()) else { return };
        self.walk.code = self.loaded.clone();
        let mut targets = debug::stops(&watch.profile);
        if debug::take_hold(watch.profile.name()) {
            self.walk.until.push(self.first);
            targets.push(self.first);
        }
        self.patch(&targets);
    }

    /// Alguém anda a seguir este programa, e a janela de quem o segue não se deve tapar.
    pub fn is_walked(&self) -> bool {
        self.watch.as_ref().is_some_and(|watch| watch.profile.session.is_used())
    }

    fn patch(&mut self, targets: &[u64]) {
        for target in targets {
            if self.walk.code.contains(target) && !self.walk.patches.iter().any(|(at, _)| at == target) {
                if let Some(old) = self.space.patch(*target as usize, BREAK) {
                    self.walk.patches.push((*target, old));
                }
            }
        }
    }

    /// Põe outra vez as instruções que lá estavam.
    fn unpatch(&mut self) {
        let nudge = self.walk.nudge.take();
        for (at, old) in nudge.into_iter().chain(core::mem::take(&mut self.walk.patches)) {
            self.space.patch(at as usize, old);
        }
    }

    /// Chamado numa IRQ que interrompeu o programa em `at`: se alguém o quiser parar, ou mudou
    /// de ideias sobre onde, já não faz mais nenhuma instrução sem o ver.
    pub fn nudge(&mut self, at: u64) {
        let wanted = self.watch.as_ref().is_some_and(|watch| watch.profile.session.has_news());
        if wanted && self.walk.code.contains(&at) && self.walk.nudge.is_none() && !self.is_break(at) {
            self.walk.nudge = self.space.patch(at as usize, BREAK).map(|old| (at, old));
        }
    }

    /// Está aqui um `brk` nosso?
    fn is_break(&self, at: u64) -> bool {
        self.walk.nudge.iter().chain(&self.walk.patches).any(|(other, _)| *other == at)
    }

    fn instruction(&self, at: u64) -> Option<u32> {
        let mut word = None;
        self.space.read(at as usize, 4, |bytes| word = bytes.first_chunk().map(|bytes| u32::from_le_bytes(*bytes)))?;
        word
    }

    /// O programa chegou a um dos nossos `brk`, ou há algo de novo para ele. Se for para parar
    /// aqui, é aqui que fica à espera.
    fn walk(&mut self, frame: &mut Frame) {
        if self.inspector != 0 {
            return self.walk_lines(frame);
        }
        scheduler::protect();
        self.unpatch();
        let wanted = self.watch.as_ref().is_some_and(|watch| watch.profile.session.take_news());
        if wanted || self.has_arrived(frame) {
            self.stop(frame);
            // Se acabarem com ele aqui, não tem nada em mãos.
            scheduler::unprotect();
            let order = self.watch.as_ref().map_or(Order::Continue, |watch| watch.profile.session.wait());
            scheduler::protect();
            self.obey(order, frame.elr);
        }
        let targets = self.targets(frame);
        self.patch(&targets);
        scheduler::unprotect();
    }

    fn has_arrived(&mut self, frame: &Frame) -> bool {
        let at = frame.elr;
        let Some(watch) = &self.watch else { return false };
        if self.walk.until.contains(&at) && watch.profile.line_of(at).is_none() {
            // Antes do programa há umas instruções que ninguém escreveu: para-se a seguir.
            self.walk.until.clear();
            self.walk.line = Some(Leaving { from: NOWHERE, last: at, over: false, height: 0 });
            return false;
        }
        if self.walk.until.contains(&at) || debug::stops(&watch.profile).contains(&at) {
            return true;
        }
        if let Some((to, height)) = self.walk.back {
            if at != to || stack_pointer() < height {
                return false;
            }
            self.walk.back = None;
        }
        let (Some(line), Some(goal)) = (watch.profile.line_of(at), &mut self.walk.line) else { return false };
        let left = line != goal.from || at <= goal.last;
        goal.last = at;
        left
    }

    /// Mostra a quem segue o programa onde ele vai e como está.
    fn stop(&mut self, frame: &Frame) {
        self.walk.line = None;
        self.walk.back = None;
        self.walk.until.clear();
        let Some(watch) = &self.watch else { return };
        let profile = &watch.profile;
        let Some(line) = profile.line_at(frame.elr) else { return };
        let now = registers::all(&frame.x, stack_pointer(), &frame.vectors);
        let before = self.walk.before.take();
        let is_new = |register: &(String, String)| before.as_ref().is_some_and(|(_, before)| !before.contains(register));
        if let Some((from, before)) = &before {
            // Ao lado da linha de onde se veio, o que ela mudou. Um registo que ficou a zero já
            // não está na lista.
            let zero = |(name, _): &&(String, String)| !now.iter().any(|(other, _)| other == name);
            let zeros = before.iter().filter(zero).map(|(name, _)| (name.clone(), String::from("0")));
            let changed: Vec<_> = now.iter().filter(|register| is_new(register)).cloned().chain(zeros).collect();
            profile.set_value(*from, if changed.is_empty() { String::new() } else { registers::line(&changed) });
        }
        let meaning = |value: &str| {
            let address = value.strip_prefix("0x").and_then(|digits| u64::from_str_radix(digits, 16).ok());
            address.map_or_else(String::new, |address| self.meaning(profile, address))
        };
        let show = |register: &(String, String)| {
            let (name, value) = register;
            Register { name: name.clone(), value: value.clone(), meaning: meaning(value), is_new: is_new(register) }
        };
        let mut registers: Vec<Register> = now.iter().map(show).collect();
        let (bits, compared) = step::compared(frame.spsr);
        // Antes do primeiro `cmp` só ia confundir.
        self.walk.compared |= bits != step::NOTHING;
        if self.walk.compared {
            registers.push(Register { name: "cmp".into(), value: bits.into(), meaning: compared.into(), is_new: false });
        }
        profile.session.stop(Stopped { line, function: String::new(), registers });
        debug::show(profile, line);
        self.walk.before = Some((line, now));
    }

    /// O que está num endereço, se for do programa.
    fn meaning(&self, profile: &crate::profile::Profile, address: u64) -> String {
        if self.loaded.contains(&address) {
            // O que fica depois da última linha acaba com o programa.
            let line = profile.line_of(address).and_then(|line| profile.place(line));
            return line.map_or_else(String::new, |(_, line)| alloc::format!("linha {}", line + 1));
        }
        const MOST: usize = 24;
        let mut memory = Vec::new();
        // Pode estar mesmo no fim do que é dele.
        for size in [MOST, 8] {
            memory.clear();
            if self.space.read(address as usize, size, |part| memory.extend_from_slice(part)).is_some() {
                return registers::pointed(&memory);
            }
        }
        String::new()
    }

    fn obey(&mut self, order: Order, at: u64) {
        let Some(watch) = &self.watch else { return };
        let profile = &watch.profile;
        match order {
            Order::Continue => self.walk.before = None,
            Order::Until(line) => {
                self.walk.until = profile.place(line).map(|(path, line)| profile.starts(path, line)).unwrap_or_default();
            }
            Order::Step | Order::Over => {
                self.walk.line = profile.line_at(at).map(|from| Leaving { from, last: at, over: order == Order::Over, height: stack_pointer() });
            }
        }
    }

    /// Onde o programa deve ser apanhado outra vez.
    fn targets(&mut self, frame: &Frame) -> Vec<u64> {
        let at = frame.elr;
        let Some(watch) = &self.watch else { return Vec::new() };
        let profile = &watch.profile;
        let mut targets = debug::stops(profile);
        let Some(word) = self.instruction(at) else { return targets };
        let next = step::next(at, word, &frame.x[..31], frame.spsr);
        if let (Some(goal), None) = (&self.walk.line, self.walk.back) {
            let file = |line: Option<u32>| line.and_then(|line| profile.place(line)).map(|(path, _)| path);
            // Uma função de outro ficheiro não se vê neste Editor: corre de uma vez.
            let Some(back) = next.back.filter(|_| goal.over || goal.from != NOWHERE && file(profile.line_of(next.to)) != file(Some(goal.from))) else {
                return step::past_exclusive(at, |at| self.instruction(at)).unwrap_or_else(|| alloc::vec![next.to]);
            };
            self.walk.back = Some((back, stack_pointer()));
        }
        targets.extend(self.walk.back.map(|(to, _)| to));
        targets.extend(&self.walk.until);
        // Para parar aqui da próxima vez, primeiro é preciso sair daqui.
        if targets.contains(&at) { alloc::vec![next.to] } else { targets }
    }

    // Um programa em .vibe só para no princípio das linhas, onde as variáveis estão todas na pilha
    // ou na mesa. Quem sabe onde é ele próprio: antes de o parar, chama-se a função dele que o diz.

    fn begin_lines(&mut self) {
        self.unpatch();
        let Some(watch) = &self.watch else { return };
        let profile = watch.profile.clone();
        self.walk = Walk { code: profile.code(), ..Walk::default() };
        let mut targets = debug::stops(&profile);
        if debug::take_hold(profile.name()) {
            self.walk.line = Some(ANYWHERE);
            targets.extend(profile.marks());
        }
        self.patch(&targets);
    }

    fn walk_lines(&mut self, frame: &mut Frame) {
        scheduler::protect();
        self.unpatch();
        if self.watch.as_ref().is_some_and(|watch| watch.profile.session.take_news()) {
            self.walk.line = Some(ANYWHERE);
        }
        if self.is_there(frame.elr) {
            self.walk.line = None;
            self.walk.until.clear();
            self.walk.kept = Some(Box::new((frame.clone(), stack_pointer())));
            (frame.x[0], frame.x[1]) = ((frame.elr - self.walk.code.start) / 4, frame.x[29]);
            frame.elr = self.inspector;
        } else {
            let targets = self.line_targets(frame);
            self.patch(&targets);
        }
        scheduler::unprotect();
    }

    fn is_entry(&self, at: u64) -> bool {
        /// `stp x29, x30, [sp, #-16]!`: aqui a função ainda não tem as variáveis no sítio.
        const ENTER: u32 = 0xa9bf_7bfd;
        self.instruction(at) == Some(ENTER)
    }

    /// É nesta linha que se quer parar?
    fn is_there(&mut self, at: u64) -> bool {
        let Some(watch) = &self.watch else { return false };
        let profile = watch.profile.clone();
        let Some(line) = profile.line_of(at).and_then(|_| profile.line_at(at)) else { return false };
        let is_stop = self.walk.until.contains(&at) || debug::stops(&profile).contains(&at);
        if self.is_entry(at) {
            if is_stop {
                self.walk.line = Some(ANYWHERE);
            }
            return false;
        }
        if is_stop {
            return true;
        }
        let Some(goal) = &mut self.walk.line else { return false };
        let file = |line: u32| profile.place(line).map(|(path, _)| path);
        // Uma função de outro ficheiro não se vê neste Editor: corre de uma vez.
        if stack_pointer() < goal.height && (goal.over || file(line) != file(goal.from)) {
            return false;
        }
        let left = line != goal.from || at <= goal.last;
        goal.last = at;
        left
    }

    /// Onde o programa deve ser apanhado outra vez.
    fn line_targets(&self, frame: &Frame) -> Vec<u64> {
        let at = frame.elr;
        let Some(watch) = &self.watch else { return Vec::new() };
        let profile = &watch.profile;
        let mut targets = debug::stops(profile);
        targets.extend(&self.walk.until);
        match &self.walk.line {
            // Basta a função em que se está, e o sítio para onde ela volta. As outras correm sem
            // parar a cada linha.
            Some(goal) if goal.over && self.walk.code.contains(&at) => {
                let before = profile.marks().rev().skip_while(|mark| *mark > at);
                let mut own = true;
                targets.extend(before.take_while(|mark| core::mem::replace(&mut own, !self.is_entry(*mark))));
                targets.extend(profile.marks().skip_while(|mark| *mark <= at).take_while(|mark| !self.is_entry(*mark)));
                self.space.read(frame.x[29] as usize + 8, 8, |bytes| targets.extend(bytes.first_chunk().map(|bytes| u64::from_le_bytes(*bytes))));
            }
            Some(_) => targets.extend(profile.marks()),
            None => {}
        }
        // Para parar aqui da próxima vez, primeiro é preciso sair daqui.
        let Some(word) = self.instruction(at).filter(|_| targets.contains(&at)) else { return targets };
        let next = step::next(at, word, &frame.x[..31], frame.spsr);
        alloc::vec![next.back.filter(|_| !self.walk.code.contains(&next.to)).unwrap_or(next.to)]
    }

    pub fn tell(&mut self, text: String) {
        self.walk.told = Some(text);
    }

    /// O programa já disse quanto valem as variáveis: volta a ficar como estava, e espera-se por
    /// uma ordem.
    fn go_on(&mut self, frame: &mut Frame) {
        scheduler::protect();
        let (told, kept) = (self.walk.told.take().unwrap_or_default(), self.walk.kept.take());
        let Some((kept, watch)) = kept.zip(self.watch.as_ref()) else { return scheduler::unprotect() };
        let profile = watch.profile.clone();
        *frame = kept.0.clone();
        set_stack_pointer(kept.1);
        let line = profile.line_at(frame.elr).unwrap_or(NOWHERE);
        let mut parts = told.lines();
        let function = String::from(parts.next().unwrap_or_default());
        let now: Vec<(String, String)> = parts.filter_map(|part| part.split_once('\t')).map(|(name, value)| (name.into(), value.into())).collect();
        let before = self.walk.before.take();
        // As variáveis de uma função aparecem ao entrar nela, e isso não é mudarem.
        let is_same = function == self.walk.function;
        let is_new = |(name, value): &(String, String)| {
            let old = before.as_ref().map(|(_, before)| before.iter().find(|(other, _)| other == name));
            old.is_some_and(|old| old.map_or(is_same, |(_, old)| old != value))
        };
        if let Some((from, _)) = &before {
            // Ao lado da linha de onde se veio, o que ela mudou.
            let changed: Vec<String> = now.iter().filter(|variable| is_new(variable)).map(|(name, value)| alloc::format!("{name} = {value}")).collect();
            if !changed.is_empty() {
                profile.set_value(*from, changed.join(", "));
            }
        }
        let show = |variable: &(String, String)| Register { name: variable.0.clone(), value: variable.1.clone(), meaning: String::new(), is_new: is_new(variable) };
        let registers = now.iter().map(show).collect();
        self.walk.function.clone_from(&function);
        profile.session.stop(Stopped { line, function, registers });
        debug::show(&profile, line);
        self.walk.before = Some((line, now));
        // Se acabarem com ele aqui, não tem nada em mãos.
        drop((told, kept));
        drop((before, profile));
        scheduler::unprotect();
        let order = self.watch.as_ref().map_or(Order::Continue, |watch| watch.profile.session.wait());
        scheduler::protect();
        self.obey(order, frame.elr);
        let targets = self.line_targets(frame);
        self.patch(&targets);
        scheduler::unprotect();
    }

    /// Fecha a janela, se tiver uma. Pode ter de esperar pelo ecrã, por isso só se
    /// pode fazer enquanto a tarefa está viva.
    pub fn close_window(&mut self) {
        drop(self.window.take().map(ManuallyDrop::into_inner));
    }
}

impl Drop for Program {
    /// O escalonador deita-o fora com as IRQs bloqueadas: não se pode esperar por
    /// ninguém. A janela fica para a tarefa do ecrã enterrar.
    fn drop(&mut self) {
        if let Some(window) = self.window.take() {
            ManuallyDrop::into_inner(window).abandon();
        }
    }
}

/// `brk #0`
const BREAK: u32 = 0xd420_0000;

fn stack_pointer() -> u64 {
    let value;
    unsafe { core::arch::asm!("mrs {}, sp_el0", out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

fn set_stack_pointer(value: u64) {
    unsafe { core::arch::asm!("msr sp_el0, {}", in(reg) value, options(nomem, nostack, preserves_flags)) };
}

/// Chamado por `irq.s` quando um programa faz um pedido ou uma asneira.
#[no_mangle]
extern "C" fn program_exception(esr: u64, far: u64, frame: &mut Frame) {
    const SVC: u64 = 0x15;
    let Some(program) = scheduler::program() else {
        // Nenhum programa corre nesta tarefa: foi o kernel que se enganou.
        crate::crash_dispatch(8, esr, frame.elr, far)
    };
    if esr >> 26 == SVC {
        // Um pedido não fica a meio: `kill` espera que acabe.
        scheduler::protect();
        let result = syscalls::answer(frame);
        frame.x[0] = result as u64;
        scheduler::unprotect();
        if program.walk.told.is_some() {
            return program.go_on(frame);
        }
        let has_news = program.watch.as_ref().is_some_and(|watch| watch.profile.session.has_news());
        // Um programa em .vibe pede tudo pelo lado de fora do código dele.
        if has_news && program.walk.kept.is_none() && (program.inspector != 0 || program.loaded.contains(&frame.elr)) {
            program.walk(frame);
        }
        return;
    }
    const BRK: u64 = 0x3c;
    if esr >> 26 == BRK && program.is_break(frame.elr) {
        return program.walk(frame);
    }
    if esr >> 26 == BRK && esr & 0xffff != 0 && program.loaded.contains(&frame.elr) {
        // Só para espreitar: mostra-se como isto está e segue-se.
        scheduler::protect();
        program.show_registers(frame);
        scheduler::unprotect();
        frame.elr += 4;
        return;
    }
    let mut reason: Text<120> = Text::EMPTY;
    let _ = match esr >> 26 & 0x3f {
        0x24 if (STACK_BOTTOM - (1 << 30)..STACK_BOTTOM).contains(&(far as usize)) => write!(reason, "a pilha encheu"),
        // A memória é dele e o que falhou foi a permissão: só pode ter sido escrever.
        0x24 if esr & 0x3c == 0x0c && PROGRAMS.contains(&(far as usize)) => write!(reason, "tentou escrever onde so se pode ler: {far:#x}"),
        0x24 => write!(reason, "mexeu em memoria que nao e sua: {far:#x}"),
        0x20 => write!(reason, "saltou para um sitio que nao e codigo: {far:#x}"),
        0x00 | 0x18 => write!(reason, "instrucao que nao existe ou que so o kernel pode usar"),
        0x22 | 0x26 => write!(reason, "o sp tem de ser sempre multiplo de 16, e o codigo de 4"),
        BRK => write!(reason, "parou-se a si proprio (brk)"),
        _ => write!(reason, "excecao ESR={esr:#x}"),
    };
    scheduler::protect();
    if !program.explain(&mut reason, esr >> 26, frame) {
        let _ = write!(reason, ", em {:#x}", frame.elr);
    }
    scheduler::unprotect();
    program.outcome.set(Ending::Failed(reason));
    program.close_window();
    scheduler::task_exit()
}
