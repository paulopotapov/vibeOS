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

use crate::arch::IrqGuard;
use crate::desktop::Window;
use crate::elf;
use crate::line::History;
use crate::network::{Line, Server};
use crate::paging::{Access, Pages, Space, PAGE, PROGRAMS};
use crate::profile::Watch;
use crate::rights::Rights;
use crate::scheduler::{self, Id};
use crate::text::Text;
use crate::{memory, syscalls};

const STACK_PAGES: usize = 128; // 512 KiB
const STACK_TOP: usize = PROGRAMS.end - PAGE;
pub const STACK_BOTTOM: usize = STACK_TOP - STACK_PAGES * PAGE;
/// Onde começa a memória que um programa pede enquanto corre.
const HEAP: usize = PROGRAMS.start + (64 << 30);
/// Onde fica o código que ele próprio escreve.
const CODE: usize = PROGRAMS.start + (32 << 30);

/// O estado de um programa interrompido, tal como `irq.s` o guarda.
#[repr(C)]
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
    pub connections: [Option<ManuallyDrop<Line>>; 8],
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
    /// Os nomes do último menu que abriu.
    pub menu: Vec<String>,
    /// Para saber onde gasta o tempo.
    pub watch: Option<Watch>,
    entry: usize,
    heap_end: usize,
    code_end: usize,
    outcome: Arc<Outcome>,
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
    for segment in &program.segments {
        let before = segment.address % PAGE;
        let (start, count) = (segment.address - before, (before + segment.size).div_ceil(PAGE));
        // Uma parte que se escreve e se executa ao mesmo tempo não se aceita.
        let access = match (segment.writable, segment.executable) {
            (true, true) => return Err(Refusal::NotProgram),
            (true, false) => Access::ProgramData,
            (false, true) => Access::ProgramCode,
            (false, false) => Access::ProgramReadOnly,
        };
        if count > limit() {
            return Err(Refusal::NoRoom);
        }
        let mut pages = Pages::new(count).ok_or(Refusal::NoRoom)?;
        pages.bytes()[before..before + segment.data.len()].copy_from_slice(segment.data);
        space.map(start, pages, access).ok_or(Refusal::NotProgram)?;
    }
    let stack = Pages::new(STACK_PAGES).ok_or(Refusal::NoRoom)?;
    space.map(STACK_BOTTOM, stack, Access::ProgramData).ok_or(Refusal::NotProgram)?;
    let outcome = Arc::new(Outcome { ending: Cell::new(Ending::Killed), report: Cell::new(None) });
    let program = Box::new(Program {
        space,
        arguments: String::from(arguments),
        directory: String::from(directory),
        window: None,
        connections: [const { None }; 8],
        server: None,
        rights,
        history: History::EMPTY,
        can_paste: false,
        can_copy: false,
        can_ask: false,
        menu: Vec::new(),
        watch: None,
        entry: program.entry,
        heap_end: HEAP,
        code_end: CODE,
        outcome: outcome.clone(),
    });
    let id = scheduler::spawn_program(name, run, program).ok_or(Refusal::NoRoom)?;
    Ok((id, outcome))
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

    /// O código que começa em `start` e que o programa escreveu.
    pub fn code_from(&self, start: u64) -> Option<Range<u64>> {
        (CODE as u64..self.code_end as u64).contains(&start).then_some(start..self.code_end as u64)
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
        return;
    }
    let mut reason: Text<120> = Text::EMPTY;
    let _ = match esr >> 26 & 0x3f {
        0x24 if (STACK_BOTTOM - (1 << 30)..STACK_BOTTOM).contains(&(far as usize)) => write!(reason, "a pilha encheu"),
        0x24 => write!(reason, "mexeu em memoria que nao e sua: {far:#x}"),
        0x20 => write!(reason, "saltou para um sitio que nao e codigo: {far:#x}"),
        0x00 | 0x18 => write!(reason, "instrucao que nao existe ou que so o kernel pode usar"),
        0x3c => write!(reason, "parou-se a si proprio (brk)"),
        _ => write!(reason, "excecao ESR={esr:#x}"),
    };
    let _ = write!(reason, ", em {:#x}", frame.elr);
    program.outcome.set(Ending::Failed(reason));
    program.close_window();
    scheduler::task_exit()
}
