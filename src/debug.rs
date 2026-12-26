//! Andar num programa linha a linha. Quem o quer parar troca a instrução onde ele deve parar por
//! um `brk` e, quando ele lá chega, põe outra vez a que lá estava.
//!
//! De um lado está o programa (`program.rs`), que ao parar deixa aqui como está e fica à
//! espera de uma ordem. Do outro está o Editor, que o mostra e a dá.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::arch::IrqGuard;
use crate::desktop::{self, WindowId};
use crate::profile::Profile;
use crate::scheduler::{self, Id};

/// O que o programa faz a seguir.
#[derive(Clone, Copy, PartialEq)]
pub enum Order {
    /// Até à linha seguinte.
    Step,
    /// Igual, mas as funções que ela chamar correm de uma vez.
    Over,
    /// Até chegar a esta linha.
    Until(u32),
    Continue,
}

/// Um registo ou, num programa em .vibe, uma variável.
pub struct Register {
    pub name: String,
    pub value: String,
    /// O que está na memória para onde ele aponta, ou o que ele quer dizer.
    pub meaning: String,
    /// Mudou desde a última paragem.
    pub is_new: bool,
}

/// Como estava o programa quando parou.
pub struct Stopped {
    pub line: u32,
    /// A função em que ia, se se sabe.
    pub function: String,
    pub registers: Vec<Register>,
}

/// O que o programa e o Editor dizem um ao outro.
pub struct Session {
    /// A tarefa do programa.
    pub task: Id,
    stopped: RefCell<Option<Arc<Stopped>>>,
    order: RefCell<Option<Order>>,
    /// Quantas vezes parou ou seguiu.
    changes: AtomicU32,
    /// Pediram-lhe que parasse onde estiver.
    pause: AtomicBool,
    /// Há algo que o programa tem de ver: isso, ou outras linhas onde parar.
    news: AtomicBool,
    /// Já parou alguma vez.
    used: AtomicBool,
    /// Vai a meio de uma linha.
    stepping: AtomicBool,
}

impl Session {
    pub fn new() -> Self {
        Self {
            task: scheduler::current_id(),
            stopped: RefCell::new(None),
            order: RefCell::new(None),
            changes: AtomicU32::new(0),
            pause: AtomicBool::new(false),
            news: AtomicBool::new(false),
            used: AtomicBool::new(false),
            stepping: AtomicBool::new(false),
        }
    }

    fn address(&self) -> usize {
        self as *const Self as usize
    }

    pub fn stopped(&self) -> Option<Arc<Stopped>> {
        let _guard = IrqGuard::new();
        self.stopped.borrow().clone()
    }

    pub fn changes(&self) -> u32 {
        self.changes.load(Ordering::Relaxed)
    }

    pub fn is_used(&self) -> bool {
        self.used.load(Ordering::Relaxed)
    }

    /// Só vale se estiver parado.
    pub fn order(&self, order: Order) {
        let old = {
            let _guard = IrqGuard::new();
            let old = self.stopped.borrow_mut().take();
            if old.is_some() {
                *self.order.borrow_mut() = Some(order);
                self.stepping.store(matches!(order, Order::Step | Order::Over), Ordering::Relaxed);
                self.changes.fetch_add(1, Ordering::Relaxed);
                scheduler::wake(self.address());
            }
            old
        };
        drop(old);
    }

    pub fn pause(&self) {
        self.pause.store(true, Ordering::Relaxed);
        self.news.store(true, Ordering::Relaxed);
    }

    pub fn is_stepping(&self) -> bool {
        self.stepping.load(Ordering::Relaxed)
    }

    pub fn has_news(&self) -> bool {
        self.news.load(Ordering::Relaxed)
    }

    /// O programa viu o que havia. Verdade se lhe pediram para parar.
    pub fn take_news(&self) -> bool {
        self.news.store(false, Ordering::Relaxed);
        self.pause.swap(false, Ordering::Relaxed)
    }

    pub fn stop(&self, stopped: Stopped) {
        let stopped = Arc::new(stopped);
        let _guard = IrqGuard::new();
        *self.stopped.borrow_mut() = Some(stopped);
        self.changes.fetch_add(1, Ordering::Relaxed);
        self.used.store(true, Ordering::Relaxed);
    }

    /// Dorme até haver uma ordem. Pode nunca voltar: quem parar aqui o programa não pode ter
    /// nada em mãos.
    pub fn wait(&self) -> Order {
        let _guard = IrqGuard::new();
        loop {
            if let Some(order) = self.order.borrow_mut().take() {
                return order;
            }
            scheduler::wait_on(self.address(), None);
        }
    }
}

/// Um ficheiro aberto no Editor, com as linhas em que se quer parar.
struct Open {
    window: WindowId,
    path: String,
    /// A contar do zero.
    lines: Vec<usize>,
    /// Da próxima vez que o programa começar, para logo no princípio.
    hold: bool,
}

struct Editors(RefCell<Vec<Open>>);
// Só se usa com as IRQs bloqueadas.
unsafe impl Sync for Editors {}
static EDITORS: Editors = Editors(RefCell::new(Vec::new()));

/// O Editor desta janela quer que os programas com este ficheiro parem nestas linhas.
pub fn follow(window: WindowId, path: &str, lines: &[usize], hold: bool) {
    let new = Open { window, path: path.into(), lines: lines.into(), hold };
    let old = {
        let _guard = IrqGuard::new();
        let mut editors = EDITORS.0.borrow_mut();
        match editors.iter_mut().find(|open| open.window == window) {
            Some(open) => Some(core::mem::replace(open, new)),
            None => {
                editors.push(new);
                None
            }
        }
    };
    drop(old);
    if let Some(profile) = crate::profile::of(path) {
        profile.session.news.store(true, Ordering::Relaxed);
    }
}

pub fn forget(window: WindowId) {
    let old = {
        let _guard = IrqGuard::new();
        let mut editors = EDITORS.0.borrow_mut();
        editors.iter().position(|open| open.window == window).map(|index| editors.remove(index))
    };
    drop(old);
}

/// Onde começam as linhas em que este programa deve parar.
pub fn stops(profile: &Profile) -> Vec<u64> {
    let _guard = IrqGuard::new();
    let editors = EDITORS.0.borrow();
    editors.iter().flat_map(|open| open.lines.iter().flat_map(|line| profile.starts(&open.path, *line))).collect()
}

/// Este programa deve parar mal comece? Só responde que sim uma vez.
pub fn take_hold(path: &str) -> bool {
    let _guard = IrqGuard::new();
    EDITORS.0.borrow_mut().iter_mut().any(|open| open.path == path && core::mem::take(&mut open.hold))
}

/// O programa parou: a janela onde ele está escrito passa para a frente. A que tem a linha
/// onde parou ou, se não houver, outra que tenha um ficheiro dele.
pub fn show(profile: &Profile, line: u32) {
    let window = {
        let _guard = IrqGuard::new();
        let editors = EDITORS.0.borrow();
        let here = profile.place(line).map(|(path, _)| path);
        let own = editors.iter().find(|open| Some(open.path.as_str()) == here);
        own.or_else(|| editors.iter().find(|open| profile.has(&open.path))).map(|open| open.window)
    };
    if let Some(window) = window {
        desktop::bring_forward(window);
        desktop::wake_window(window);
    }
}
