//! Escalonador com preempção: o relógio interrompe a tarefa que está a correr e,
//! se outra tiver gasto menos CPU, é essa que continua. Uma tarefa presa num
//! ciclo infinito já não prende as outras. Só o CPU 0 executa tarefas.

use alloc::boxed::Box;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::{wait_for_interrupt, IrqGuard};
use crate::paging::Active;
use crate::program::Program;
use crate::text::Text;
use crate::{clock, paging, terminal};

const MAX_TASKS: usize = 64;
const STACK_PAGES: usize = 16; // 64 KiB
/// Quantos milissegundos de avanço ganha uma tarefa que acaba de acordar, para
/// o terminal responder depressa mesmo com outras a ocupar o CPU.
const WAKE_BONUS_MS: u64 = 20;

/// Número de uma tarefa. Nunca se repete, mesmo que o lugar dela seja reutilizado.
pub type Id = u32;
pub type Name = Text<24>;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Context {
    _words: [u64; 24],
}

const _: () = assert!(core::mem::size_of::<Context>() == 192);
const _: () = assert!(core::mem::align_of::<Context>() == 16);

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Lugar livre. A pilha, se já teve uma, fica para a tarefa seguinte.
    Free,
    Ready,
    /// Até o contador chegar a este valor.
    Sleeping(u64),
    /// Até alguém chamar `wake` com este endereço, ou o contador chegar ao prazo.
    Waiting { on: usize, until: Option<u64> },
    /// Até esta tarefa acabar.
    Joining(Id),
}

#[derive(Clone, Copy)]
struct Task {
    context: Context,
    id: Id,
    name: Name,
    state: State,
    /// Quantas coisas tem na mão que não pode largar a meio.
    protected: u32,
    /// Alguém pediu para acabar com ela, mas ainda estava a correr.
    doomed: bool,
    /// Se rebentar, basta acabar com ela: o resto do sistema não depende dela.
    expendable: bool,
    /// Terminal onde escreve e de onde lê.
    terminal: terminal::Number,
    /// Ver `set_impatience`.
    impatience: Option<(u32, bool)>,
    /// CPU gasto, em unidades do contador.
    runtime: u64,
    /// Igual a `runtime`, mas acertado quando a tarefa acorda. Corre sempre a
    /// tarefa pronta com o valor mais baixo.
    turn: u64,
    /// Topo da pilha; zero se este lugar nunca teve uma.
    stack: usize,
    /// O programa que corre nesta tarefa, se não for uma do kernel. É dela.
    program: *mut Program,
}

struct Scheduler {
    tasks: [Task; MAX_TASKS],
    current: usize,
    next_id: Id,
    /// Quando a tarefa atual começou este turno.
    since: u64,
    /// O `turn` mais alto já escolhido: por onde vai a fila.
    floor: u64,
    switches: u64,
}

const NO_TASK: Task = Task {
    context: Context { _words: [0; 24] },
    id: 0,
    name: Name::EMPTY,
    state: State::Free,
    protected: 0,
    doomed: false,
    expendable: false,
    terminal: terminal::SERIAL,
    impatience: None,
    runtime: 0,
    turn: 0,
    stack: 0,
    program: ptr::null_mut(),
};

/// Lugares fixos: o arranque (que se torna o terminal) e a tarefa que só dorme.
const BOOT: usize = 0;
const IDLE: usize = 1;
pub const IDLE_NAME: &str = "ocioso";

static mut SCHEDULER: Scheduler = Scheduler {
    tasks: [NO_TASK; MAX_TASKS],
    current: BOOT,
    next_id: 0,
    since: 0,
    floor: 0,
    switches: 0,
};
static STARTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn init_kernel_context(context: *mut Context, stack_top: usize, entry: extern "C" fn(usize), argument: usize);
    fn switch_kernel_context(current: *mut Context, next: *mut Context);
}

/// Acesso exclusivo ao escalonador. Com as IRQs bloqueadas e um só CPU, mais
/// ninguém corre. `action` não pode trocar de tarefa nem voltar a chamar isto.
fn with<T>(action: impl FnOnce(&mut Scheduler) -> T) -> T {
    let _guard = IrqGuard::new();
    action(unsafe { &mut *(&raw mut SCHEDULER) })
}

impl Task {
    fn must_end(&self) -> bool {
        self.doomed && self.protected == 0
    }
}

impl Scheduler {
    fn add(&mut self, slot: usize, name: &str) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        let stack = self.tasks[slot].stack;
        let terminal = self.tasks[self.current].terminal;
        self.tasks[slot] = Task {
            id,
            name: Name::new(format_args!("{name}")),
            state: State::Ready,
            turn: self.floor,
            stack,
            terminal,
            ..NO_TASK
        };
        id
    }

    fn find(&mut self, id: Id) -> Option<usize> {
        self.tasks.iter().position(|task| task.id == id && task.state != State::Free)
    }

    fn wake(&mut self, slot: usize) {
        let bonus = clock::from_milliseconds(WAKE_BONUS_MS);
        let task = &mut self.tasks[slot];
        task.state = State::Ready;
        task.turn = task.turn.max(self.floor.saturating_sub(bonus));
    }

    fn finish(&mut self, slot: usize) {
        let id = self.tasks[slot].id;
        self.tasks[slot].state = State::Free;
        let program = core::mem::replace(&mut self.tasks[slot].program, ptr::null_mut());
        if !program.is_null() {
            // As tabelas do programa vão desaparecer: não podem estar em uso.
            if slot == self.current {
                Active::kernel().enter();
            }
            drop(unsafe { Box::from_raw(program) });
        }
        for other in 0..MAX_TASKS {
            if self.tasks[other].state == State::Joining(id) {
                self.wake(other);
            }
        }
    }

    /// Soma à tarefa atual o CPU que ela gastou desde a última vez.
    fn account(&mut self) {
        let now = clock::counter();
        let spent = now.saturating_sub(self.since);
        self.since = now;
        let task = &mut self.tasks[self.current];
        task.runtime += spent;
        task.turn += spent;
    }

    /// A tarefa pronta que menos correu; se não houver nenhuma, a que dorme.
    fn choose(&self, skip_current: bool) -> usize {
        let ready = |slot: &usize| self.tasks[*slot].state == State::Ready && *slot != IDLE;
        (0..MAX_TASKS)
            .filter(|slot| ready(slot) && !(skip_current && *slot == self.current))
            .min_by_key(|slot| self.tasks[*slot].turn)
            .or(Some(self.current).filter(ready))
            .unwrap_or(IDLE)
    }
}

/// Transforma o código que está a correr na primeira tarefa e cria a que dorme.
pub fn init() -> bool {
    with(|scheduler| {
        scheduler.add(BOOT, "kernel");
        scheduler.since = clock::counter();
    });
    let started = start(IDLE, IDLE_NAME, idle, 0).is_some();
    STARTED.store(started, Ordering::Relaxed);
    started
}

/// Cria uma tarefa que corre `entry(argument)` e acaba quando a função voltar.
pub fn spawn(name: &str, entry: extern "C" fn(usize), argument: usize) -> Option<Id> {
    let _guard = IrqGuard::new();
    let slot = with(|scheduler| scheduler.tasks.iter().position(|task| task.state == State::Free))?;
    start(slot, name, entry, argument)
}

/// Cria uma tarefa que é dona de um programa. A memória dele volta quando ela acabar,
/// seja como for.
pub fn spawn_program(name: &str, entry: extern "C" fn(usize), program: Box<Program>) -> Option<Id> {
    let _guard = IrqGuard::new();
    let id = spawn(name, entry, 0)?;
    with(|scheduler| {
        if let Some(slot) = scheduler.find(id) {
            scheduler.tasks[slot].program = Box::into_raw(program);
        }
    });
    Some(id)
}

/// O programa da tarefa atual. Só a própria tarefa lhe pode mexer.
pub fn program() -> Option<&'static mut Program> {
    unsafe { with(|scheduler| scheduler.tasks[scheduler.current].program).as_mut() }
}

fn start(slot: usize, name: &str, entry: extern "C" fn(usize), argument: usize) -> Option<Id> {
    let _guard = IrqGuard::new();
    if with(|scheduler| scheduler.tasks[slot].stack) == 0 {
        let stack = paging::create_stack(slot, STACK_PAGES)?;
        with(|scheduler| scheduler.tasks[slot].stack = stack);
    }
    Some(with(|scheduler| {
        let id = scheduler.add(slot, name);
        let task = &mut scheduler.tasks[slot];
        unsafe { init_kernel_context(&mut task.context, task.stack, entry, argument) };
        id
    }))
}

extern "C" fn idle(_: usize) {
    loop {
        wait_for_interrupt();
    }
}

/// Passa o CPU à tarefa escolhida. Volta quando esta for escolhida outra vez.
fn switch(skip_current: bool) {
    let _guard = IrqGuard::new();
    let contexts = with(|scheduler| {
        scheduler.account();
        let next = scheduler.choose(skip_current);
        let current = scheduler.current;
        if next == current {
            return None;
        }
        if next != IDLE {
            scheduler.floor = scheduler.floor.max(scheduler.tasks[next].turn);
        }
        let space = |slot: usize| {
            let program = unsafe { scheduler.tasks[slot].program.as_ref() };
            program.map_or(Active::kernel(), |program| program.space.active())
        };
        if space(next) != space(current) {
            space(next).enter();
        }
        scheduler.current = next;
        scheduler.switches += 1;
        Some((&raw mut scheduler.tasks[current].context, &raw mut scheduler.tasks[next].context))
    });
    if let Some((current, next)) = contexts {
        unsafe { switch_kernel_context(current, next) };
    }
}

/// Muda o estado da tarefa atual e passa a vez. Volta quando a acordarem.
fn wait(state: State) {
    let _guard = IrqGuard::new();
    with(|scheduler| {
        let current = scheduler.current;
        scheduler.tasks[current].state = state;
    });
    switch(true);
}

/// Dá a vez a outra tarefa pronta, se houver.
pub fn yield_now() {
    switch(true);
}

/// Chamado no fim de cada IRQ, ainda com as IRQs bloqueadas.
pub fn preempt() {
    if STARTED.load(Ordering::Relaxed) {
        if with(|scheduler| scheduler.tasks[scheduler.current].must_end()) {
            task_exit();
        }
        switch(false);
    }
}

/// Acorda quem já dormiu o que pediu. Chamado a cada tick do relógio.
pub fn wake_sleepers() {
    let now = clock::counter();
    with(|scheduler| {
        for slot in 0..MAX_TASKS {
            if matches!(scheduler.tasks[slot].state, State::Sleeping(until) | State::Waiting { until: Some(until), .. } if now >= until) {
                scheduler.wake(slot);
            }
        }
    });
}

/// O valor que o contador vai ter daqui a este tempo.
pub fn deadline(milliseconds: u64) -> u64 {
    clock::counter() + clock::from_milliseconds(milliseconds)
}

pub fn sleep_ms(milliseconds: u64) {
    wait(State::Sleeping(deadline(milliseconds)));
}

/// Dorme até este valor do contador, ou até alguém a querer acabar. Devolve falso se
/// ele já passou.
pub fn wait_until(deadline: u64) -> bool {
    let _guard = IrqGuard::new();
    if clock::counter() >= deadline {
        return false;
    }
    wait(State::Sleeping(deadline));
    true
}

/// O sistema sobrevive se a tarefa atual acabar a meio do que está a fazer.
pub fn set_expendable() {
    with(|scheduler| scheduler.tasks[scheduler.current].expendable = true);
}

/// Pode acabar-se já com a tarefa atual? Só se não tiver nada em mãos.
pub fn can_lose_current() -> bool {
    STARTED.load(Ordering::Relaxed)
        && with(|scheduler| {
            let task = &scheduler.tasks[scheduler.current];
            task.expendable && task.protected == 0
        })
}

/// Alguém pediu para acabar com a tarefa atual, que tem algo em mãos. Quem estiver à
/// espera em nome de um programa deve desistir.
pub fn is_doomed() -> bool {
    with(|scheduler| scheduler.tasks[scheduler.current].doomed)
}

/// Até se dizer o contrário, a tarefa atual desiste de esperar pela rede quando a
/// janela com este número tiver algo para ela: tudo, ou só um Escape ou o fechar.
pub fn set_impatience(impatience: Option<(u32, bool)>) {
    with(|scheduler| scheduler.tasks[scheduler.current].impatience = impatience);
}

pub fn impatience() -> Option<(u32, bool)> {
    with(|scheduler| scheduler.tasks[scheduler.current].impatience)
}

pub fn current_id() -> Id {
    with(|scheduler| scheduler.tasks[scheduler.current].id)
}

/// O terminal da tarefa atual.
pub fn terminal() -> terminal::Number {
    with(|scheduler| scheduler.tasks[scheduler.current].terminal)
}

/// Espera até outra tarefa, ou uma IRQ, chamar `wake` com o mesmo endereço, ou
/// até ao prazo. Devolve falso se o prazo já passou. O endereço serve só de nome
/// para aquilo que se espera.
///
/// Quem chama verifica primeiro, com as IRQs bloqueadas, que ainda tem de
/// esperar; senão o aviso podia chegar antes de haver quem o ouvisse. Depois
/// deve verificar outra vez: pode acordar sem razão.
pub fn wait_on(address: usize, deadline: Option<u64>) -> bool {
    if deadline.is_some_and(|deadline| clock::counter() >= deadline) {
        return false;
    }
    wait(State::Waiting { on: address, until: deadline });
    true
}

/// Acorda todas as tarefas à espera neste endereço.
pub fn wake(address: usize) {
    with(|scheduler| {
        for slot in 0..MAX_TASKS {
            if matches!(scheduler.tasks[slot].state, State::Waiting { on, .. } if on == address) {
                scheduler.wake(slot);
            }
        }
    });
}

/// A tarefa atual tem em mãos algo que não pode ficar a meio: enquanto não
/// chamar `unprotect` o mesmo número de vezes, `kill` fica à espera.
pub fn protect() {
    with(|scheduler| scheduler.tasks[scheduler.current].protected += 1);
}

pub fn unprotect() {
    let end = with(|scheduler| {
        let task = &mut scheduler.tasks[scheduler.current];
        task.protected -= 1;
        task.must_end()
    });
    if end {
        task_exit();
    }
}

/// Espera que a tarefa acabe. Se já acabou, volta logo.
pub fn join(id: Id) {
    let _guard = IrqGuard::new();
    if with(|scheduler| scheduler.find(id).is_some()) {
        wait(State::Joining(id));
    }
}

/// Acaba com uma tarefa onde quer que ela vá. Devolve falso se não existir ou
/// se for uma das duas de que o kernel precisa. Pode ser chamado numa IRQ. A
/// memória de um programa volta toda; a que uma tarefa do kernel tinha pedido não,
/// porque ninguém sabe qual era.
pub fn kill(id: Id) -> bool {
    let _guard = IrqGuard::new();
    match with(|scheduler| scheduler.find(id)) {
        None | Some(BOOT | IDLE) => false,
        // Está a correr agora, e acaba no fim desta IRQ ou na próxima, ou tem algo
        // em mãos, e acaba quando o largar.
        Some(slot) if with(|scheduler| scheduler.current == slot || scheduler.tasks[slot].protected > 0) => {
            with(|scheduler| {
                let task = &mut scheduler.tasks[slot];
                task.doomed = true;
                // Um programa à espera de algo pode desistir. Quem espera volta sempre
                // a ver se já pode continuar, por isso acordar a mais não faz mal.
                if !task.program.is_null() && matches!(task.state, State::Sleeping(_) | State::Waiting { .. }) {
                    scheduler.wake(slot);
                }
            });
            true
        }
        Some(slot) => {
            with(|scheduler| scheduler.finish(slot));
            true
        }
    }
}

/// A função da tarefa voltou (`context_switch.s`) ou a tarefa matou-se a si
/// própria. A pilha só é reutilizada depois de o CPU já ter saído dela.
#[no_mangle]
pub extern "C" fn task_exit() -> ! {
    let _guard = IrqGuard::new();
    with(|scheduler| scheduler.finish(scheduler.current));
    switch(true);
    unreachable!("uma tarefa acabada voltou a correr");
}

/// Esta tarefa ainda não acabou?
pub fn is_alive(id: Id) -> bool {
    with(|scheduler| scheduler.find(id).is_some())
}

/// Passa a usar outro terminal, e com ele as tarefas que criar daqui em diante.
pub fn set_terminal(number: terminal::Number) {
    with(|scheduler| scheduler.tasks[scheduler.current].terminal = number);
}

/// Quem está a executar, para o registo de erros. Num crash o próprio
/// escalonador pode estar a meio de uma mudança; ler o nome não o estraga.
pub fn current_name() -> Name {
    with(|scheduler| scheduler.tasks[scheduler.current].name)
}

#[derive(Clone, Copy)]
pub struct Info {
    pub id: Id,
    pub name: Name,
    pub state: &'static str,
    pub milliseconds: u64,
}

/// As tarefas que existem agora, uma a uma, sem parar o kernel para as mostrar.
pub fn list() -> impl Iterator<Item = Info> {
    (0..MAX_TASKS).filter_map(|slot| {
        with(|scheduler| {
            scheduler.account();
            let task = &scheduler.tasks[slot];
            let state = match task.state {
                State::Free => return None,
                _ if slot == scheduler.current => "a correr",
                State::Ready => "pronta",
                State::Sleeping(_) => "a dormir",
                State::Waiting { .. } | State::Joining(_) => "a espera",
            };
            Some(Info { id: task.id, name: task.name, state, milliseconds: clock::to_milliseconds(task.runtime) })
        })
    })
}

pub fn switches() -> u64 {
    with(|scheduler| scheduler.switches)
}
