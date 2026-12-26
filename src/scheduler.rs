//! Escalonador com preempção: o relógio interrompe a tarefa que está a correr e,
//! se outra tiver gasto menos CPU, é essa que continua. Uma tarefa presa num
//! ciclo infinito já não prende as outras. Há uma fila só para todos os CPUs, e uma
//! tarefa pode continuar num diferente daquele onde ia.

use alloc::boxed::Box;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::arch::{self, wait_for_interrupt, IrqGuard};
use crate::paging::Active;
use crate::program::{Frame, Program};
use crate::text::Text;
use crate::{clock, cpus, interrupts, paging, terminal};

const MAX_TASKS: usize = 64 + cpus::MAX;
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

#[derive(Clone, Copy)]
struct Cpu {
    online: bool,
    /// O lugar da tarefa que lá corre.
    current: usize,
    /// Quando ela começou este turno.
    since: u64,
    /// Já se avisou que há trabalho, e ainda não o foi buscar.
    poked: bool,
}

struct Scheduler {
    tasks: [Task; MAX_TASKS],
    cpus: [Cpu; cpus::MAX],
    next_id: Id,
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

/// Lugares fixos: o arranque (que se torna o terminal) e as tarefas que só dormem,
/// uma por CPU. As outras vêm a seguir.
const BOOT: usize = 0;
const IDLE: usize = 1;
const OTHERS: usize = IDLE + cpus::MAX;
const IDLE_NAME: &str = "ocioso";

static mut SCHEDULER: Scheduler = Scheduler {
    tasks: [NO_TASK; MAX_TASKS],
    cpus: [Cpu { online: false, current: BOOT, since: 0, poked: false }; cpus::MAX],
    next_id: 0,
    floor: 0,
    switches: 0,
};
static STARTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn init_kernel_context(context: *mut Context, stack_top: usize, entry: extern "C" fn(usize), argument: usize);
    fn switch_kernel_context(current: *mut Context, next: *mut Context);
}

/// Acesso exclusivo ao escalonador. `action` não pode trocar de tarefa nem voltar a chamar isto.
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
    /// O lugar da tarefa que corre neste CPU.
    fn current(&self) -> usize {
        self.cpus[arch::cpu()].current
    }

    /// A tarefa que corre neste CPU.
    fn task(&mut self) -> &mut Task {
        &mut self.tasks[self.current()]
    }

    /// O CPU onde esta tarefa está a correr agora.
    fn where_is(&self, slot: usize) -> Option<usize> {
        self.cpus.iter().position(|cpu| cpu.online && cpu.current == slot)
    }

    /// Há mais uma tarefa pronta: se algum CPU estiver a dormir, que venha buscá-la.
    fn call_for_help(&mut self) {
        let free = |number: usize| {
            let cpu = &self.cpus[number];
            cpu.online && !cpu.poked && cpu.current == IDLE + number
        };
        let me = arch::cpu();
        // Se for este, está numa IRQ, e no fim dela escolhe outra vez.
        if let Some(number) = Some(me).filter(|me| free(*me)).or_else(|| (0..cpus::MAX).find(|number| free(*number))) {
            self.cpus[number].poked = true;
            if number != me {
                interrupts::poke(number);
            }
        }
    }

    fn add(&mut self, slot: usize, name: &str) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        let stack = self.tasks[slot].stack;
        let terminal = self.task().terminal;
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
        self.call_for_help();
    }

    fn finish(&mut self, slot: usize) {
        let id = self.tasks[slot].id;
        self.tasks[slot].state = State::Free;
        let program = core::mem::replace(&mut self.tasks[slot].program, ptr::null_mut());
        if !program.is_null() {
            // As tabelas do programa vão desaparecer: não podem estar em uso.
            if slot == self.current() {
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

    /// Soma à tarefa que corre neste CPU o tempo que gastou desde a última vez.
    fn account(&mut self, cpu: usize) {
        let now = clock::counter();
        let cpu = &mut self.cpus[cpu];
        let spent = now.saturating_sub(cpu.since);
        cpu.since = now;
        let task = &mut self.tasks[cpu.current];
        task.runtime += spent;
        task.turn += spent;
    }

    /// A tarefa pronta que menos correu e que não está já noutro CPU; se não houver
    /// nenhuma, a que dorme neste.
    fn choose(&self, skip_current: bool) -> usize {
        let current = self.current();
        let ready = |slot: &usize| self.tasks[*slot].state == State::Ready && !(IDLE..OTHERS).contains(slot);
        (0..MAX_TASKS)
            .filter(|slot| ready(slot) && if *slot == current { !skip_current } else { self.where_is(*slot).is_none() })
            .min_by_key(|slot| self.tasks[*slot].turn)
            .or(Some(current).filter(ready))
            .unwrap_or(IDLE + arch::cpu())
    }
}

/// Transforma o código que está a correr na primeira tarefa e cria a que dorme.
pub fn init() -> bool {
    with(|scheduler| {
        scheduler.cpus[0] = Cpu { online: true, current: BOOT, since: clock::counter(), poked: false };
        scheduler.add(BOOT, "kernel");
    });
    let started = start(IDLE, IDLE_NAME, idle, 0).is_some();
    STARTED.store(started, Ordering::Relaxed);
    started
}

/// Prepara a tarefa que dorme noutro CPU, e devolve o topo da pilha dela.
pub fn prepare_cpu(number: usize) -> Option<usize> {
    start(IDLE + number, IDLE_NAME, idle, 0)?;
    with(|scheduler| Some(scheduler.tasks[IDLE + number].stack))
}

/// Este CPU acaba de chegar, já dentro da tarefa que dorme.
pub fn join_in() {
    with(|scheduler| {
        let number = arch::cpu();
        scheduler.cpus[number] = Cpu { online: true, current: IDLE + number, since: clock::counter(), poked: false };
    });
}

/// Cria uma tarefa que corre `entry(argument)` e acaba quando a função voltar.
pub fn spawn(name: &str, entry: extern "C" fn(usize), argument: usize) -> Option<Id> {
    let _guard = IrqGuard::new();
    let slot = with(|scheduler| (OTHERS..MAX_TASKS).find(|slot| scheduler.tasks[*slot].state == State::Free))?;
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
    unsafe { with(|scheduler| scheduler.task().program).as_mut() }
}

/// Toma nota de onde ia o programa que o relógio interrompeu neste CPU, se o seguirem.
pub fn watch(frame: &Frame) {
    let program = with(|scheduler| scheduler.task().program);
    // O kernel pode estar a meio de mexer no programa: só se olha para este campo, que
    // só muda com as IRQs bloqueadas.
    if program.is_null() {
        return;
    }
    let at = frame.interrupted_program();
    if let Some(watch) = unsafe { &(*program).watch } {
        watch.tick(at.unwrap_or(0));
    }
    // Daqui já não: era o programa que ia a correr, e não o kernel em nome dele.
    if let Some(at) = at {
        unsafe { (*program).nudge(at) };
    }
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
        scheduler.call_for_help();
        id
    }))
}

extern "C" fn idle(_: usize) {
    rest()
}

/// Não faz nada até uma IRQ trazer trabalho.
pub fn rest() -> ! {
    // Pode ter chegado algum antes de este CPU contar.
    yield_now();
    loop {
        wait_for_interrupt();
    }
}

/// O começo de uma tarefa nova (`context_switch.s`): larga o cadeado que vinha da
/// tarefa anterior.
#[no_mangle]
extern "C" fn task_begin() {
    arch::unlock();
}

/// Passa o CPU à tarefa escolhida. Volta quando esta for escolhida outra vez.
fn switch(skip_current: bool) {
    let _guard = IrqGuard::new();
    let contexts = with(|scheduler| {
        let cpu = arch::cpu();
        scheduler.account(cpu);
        scheduler.cpus[cpu].poked = false;
        let next = scheduler.choose(skip_current);
        let current = scheduler.current();
        let idle = IDLE + cpu;
        // O CPU 0 marca o tempo para todos e nunca para o relógio dele.
        if cpu != 0 && next == idle {
            interrupts::stop_timer();
        } else if cpu != 0 && current == idle {
            interrupts::arm_timer();
        }
        if next == current {
            return None;
        }
        if next != idle {
            scheduler.floor = scheduler.floor.max(scheduler.tasks[next].turn);
        }
        let space = |slot: usize| {
            let program = unsafe { scheduler.tasks[slot].program.as_ref() };
            program.map_or(Active::kernel(), |program| program.space.active())
        };
        if space(next) != space(current) {
            space(next).enter();
        }
        scheduler.cpus[cpu].current = next;
        scheduler.switches += 1;
        if scheduler.tasks[current].state == State::Ready && current != idle {
            scheduler.call_for_help();
        }
        Some((&raw mut scheduler.tasks[current].context, &raw mut scheduler.tasks[next].context))
    });
    if let Some((current, next)) = contexts {
        // O cadeado fica fechado até a outra tarefa o largar. Quando esta voltar, pode
        // ser noutro CPU.
        let depth = arch::depth();
        unsafe { switch_kernel_context(current, next) };
        arch::set_depth(depth);
    }
}

/// Muda o estado da tarefa atual e passa a vez. Volta quando a acordarem.
fn wait(state: State) {
    let _guard = IrqGuard::new();
    // Outro CPU pode ter acabado com ela mesmo agora. A dormir, já não reparava.
    if with(|scheduler| scheduler.task().must_end()) {
        task_exit();
    }
    with(|scheduler| scheduler.task().state = state);
    switch(true);
}

/// Dá a vez a outra tarefa pronta, se houver.
pub fn yield_now() {
    switch(true);
}

/// Chamado no fim de cada IRQ, ainda com as IRQs bloqueadas.
pub fn preempt() {
    if STARTED.load(Ordering::Relaxed) {
        if with(|scheduler| scheduler.task().must_end()) {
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
    with(|scheduler| scheduler.task().expendable = true);
}

/// Pode acabar-se já com a tarefa atual? Só se não tiver nada em mãos.
pub fn can_lose_current() -> bool {
    STARTED.load(Ordering::Relaxed)
        && with(|scheduler| {
            let task = scheduler.task();
            task.expendable && task.protected == 0
        })
}

/// Alguém pediu para acabar com a tarefa atual, que tem algo em mãos. Quem estiver à
/// espera em nome de um programa deve desistir.
pub fn is_doomed() -> bool {
    with(|scheduler| scheduler.task().doomed)
}

/// Até se dizer o contrário, a tarefa atual desiste de esperar pela rede quando a
/// janela com este número tiver algo para ela: tudo, ou só um Escape ou o fechar.
pub fn set_impatience(impatience: Option<(u32, bool)>) {
    with(|scheduler| scheduler.task().impatience = impatience);
}

pub fn impatience() -> Option<(u32, bool)> {
    with(|scheduler| scheduler.task().impatience)
}

pub fn current_id() -> Id {
    with(|scheduler| scheduler.task().id)
}

/// O terminal da tarefa atual.
pub fn terminal() -> terminal::Number {
    with(|scheduler| scheduler.task().terminal)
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
    with(|scheduler| scheduler.task().protected += 1);
}

pub fn unprotect() {
    let end = with(|scheduler| {
        let task = scheduler.task();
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
/// se for uma das de que o kernel precisa. Pode ser chamado numa IRQ. A
/// memória de um programa volta toda; a que uma tarefa do kernel tinha pedido não,
/// porque ninguém sabe qual era.
pub fn kill(id: Id) -> bool {
    let _guard = IrqGuard::new();
    match with(|scheduler| scheduler.find(id)) {
        None | Some(BOOT..OTHERS) => false,
        // Está a correr agora, e acaba no fim desta IRQ ou na próxima, ou tem algo
        // em mãos, e acaba quando o largar.
        Some(slot) if with(|scheduler| scheduler.where_is(slot).is_some() || scheduler.tasks[slot].protected > 0) => {
            with(|scheduler| {
                let task = &mut scheduler.tasks[slot];
                task.doomed = true;
                let cpu = scheduler.where_is(slot);
                if let Some(cpu) = cpu.filter(|cpu| *cpu != arch::cpu()) {
                    interrupts::poke(cpu);
                }
                let task = &mut scheduler.tasks[slot];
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
    with(|scheduler| scheduler.finish(scheduler.current()));
    switch(true);
    unreachable!("uma tarefa acabada voltou a correr");
}

/// Esta tarefa ainda não acabou?
pub fn is_alive(id: Id) -> bool {
    with(|scheduler| scheduler.find(id).is_some())
}

/// Passa a usar outro terminal, e com ele as tarefas que criar daqui em diante.
pub fn set_terminal(number: terminal::Number) {
    with(|scheduler| scheduler.task().terminal = number);
}

/// Quem está a executar, para o registo de erros. Num crash o próprio
/// escalonador pode estar a meio de uma mudança; ler o nome não o estraga.
pub fn current_name() -> Name {
    with(|scheduler| scheduler.task().name)
}

#[derive(Clone, Copy)]
pub struct Info {
    pub id: Id,
    pub name: Name,
    pub state: &'static str,
    pub milliseconds: u64,
    /// É a que corre quando não há mais nada para fazer.
    pub is_idle: bool,
}

/// As tarefas que existem agora, uma a uma, sem parar o kernel para as mostrar.
pub fn list() -> impl Iterator<Item = Info> {
    (0..MAX_TASKS).filter_map(|slot| {
        with(|scheduler| {
            let cpu = scheduler.where_is(slot);
            if let Some(cpu) = cpu {
                scheduler.account(cpu);
            }
            let task = &scheduler.tasks[slot];
            let state = match task.state {
                State::Free => return None,
                _ if cpu.is_some() => "a correr",
                State::Ready => "pronta",
                State::Sleeping(_) => "a dormir",
                State::Waiting { .. } | State::Joining(_) => "a espera",
            };
            let is_idle = (IDLE..OTHERS).contains(&slot);
            Some(Info { id: task.id, name: task.name, state, milliseconds: clock::to_milliseconds(task.runtime), is_idle })
        })
    })
}

pub fn switches() -> u64 {
    with(|scheduler| scheduler.switches)
}
