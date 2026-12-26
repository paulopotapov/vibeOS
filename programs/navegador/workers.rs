//! Os programas que correm ao lado dos de uma página (`Worker`): cada um é outra máquina,
//! sem página, que só fala com ela por recados. Correm no mesmo fio, à vez com o resto.

use alloc::string::String;
use alloc::vec::Vec;

use super::dom::{self, text, world, Wish, World};
use super::js::library::Methods;
use super::js::machine::{Call, Machine};
use super::js::value::*;

/// Um valor a caminho de outra máquina: como o `dom/workers.js` o escreveu, e os bytes à parte.
/// A origem é o navegador que a põe; o destino é o que pediu quem o mandou.
#[derive(Debug, Default, PartialEq)]
pub struct Letter {
    pub text: String,
    pub buffers: Vec<Vec<u8>>,
    pub origin: String,
    pub target: String,
}

fn number(machine: &mut Machine, call: &Call, at: usize) -> Answer<f64> {
    let value = machine.argument(call, at);
    machine.to_number(&value)
}

pub const BRIDGE: Methods<'static> = &[
    ("worker", 5, |machine, call| {
        let (id, address, is_module, name) = (number(machine, call, 0)?, text(machine, call, 1)?, machine.argument(call, 2).is_true(), text(machine, call, 3)?);
        let source = machine.argument(call, 4);
        let source = if source.is_nothing() { None } else { Some(machine.to_text(&source)?.show()) };
        world(machine).wishes.push(Wish::Worker { id, address, is_module, name, source });
        Ok(Value::Undefined)
    }),
    ("post", 4, |machine, call| {
        let (to, text, list) = (number(machine, call, 0)?, text(machine, call, 1)?, machine.argument(call, 2));
        let mut buffers = Vec::new();
        for bytes in machine.items(&list)? {
            buffers.push(machine.read_bytes(&bytes).unwrap_or_default());
        }
        let target = super::dom::text(machine, call, 3)?;
        world(machine).wishes.push(Wish::Post { to, letter: Letter { text, buffers, origin: String::new(), target } });
        Ok(Value::Undefined)
    }),
    ("terminate", 1, |machine, call| {
        let id = number(machine, call, 0)?;
        world(machine).wishes.push(Wish::Terminate(id));
        Ok(Value::Undefined)
    }),
    // O texto de um `importScripts`; se não cá está, fica o pedido e responde `null`.
    ("imported", 1, |machine, call| {
        let address = text(machine, call, 0)?;
        if let Some(known) = world(machine).lent.get(&address) {
            let known = Value::from(&known[..]);
            return Ok(known);
        }
        world(machine).wishes.push(Wish::Missing(address));
        Ok(Value::Null)
    }),
];

/// Uma máquina sem página. `world` já traz o endereço dela.
pub fn start(floor: usize, clock: fn() -> f64, zone: fn(u64) -> u64, world: World, name: &str) -> (Machine, Ref) {
    let (mut machine, bridge) = dom::start(floor, clock, zone, world);
    #[cfg(not(test))]
    machine.watch_memory(crate::system::memory_free);
    if let Err(thrown) = dom::ask(&mut machine, bridge, "asWorker", &[name.into()]) {
        machine.complain(&thrown);
    }
    machine.temps.clear();
    (machine, bridge)
}

/// Entrega um recado. `from` é 0 para quem está ao lado, ou o número dele.
pub fn deliver(machine: &mut Machine, bridge: Ref, from: f64, letter: Letter) -> Answer {
    let all: Vec<Value> = letter.buffers.into_iter().map(|bytes| machine.bytes(bytes).into()).collect();
    let all = machine.list(all).into();
    dom::ask(machine, bridge, "heard", &[from.into(), letter.text[..].into(), all, letter.origin[..].into()])
}

/// O recado que diz a quem criou que o programa nem arrancou.
pub fn failure(reason: &str) -> Letter {
    let safe: String = reason.chars().filter(|letter| !matches!(letter, '"' | '\\') && !letter.is_control()).collect();
    Letter { text: alloc::format!("[\"e\",\"\",[\"{safe}\",[],[]]]"), ..Letter::default() }
}

#[cfg(not(test))]
pub use browser::{Beside, Crew};

#[cfg(not(test))]
mod browser {
    use alloc::boxed::Box;
    use alloc::collections::{BTreeMap, VecDeque};

    use super::super::scripts::{place_of, Script, Task};
    use super::super::html::Document;
    use super::super::*;
    use super::*;

    /// Cada máquina leva a sua memória: mais do que estas não se abrem.
    const MOST: usize = 12;
    /// Quantas vezes se recomeça um programa para lhe dar o que o `importScripts` pede.
    const MOST_IMPORTS: usize = 24;

    #[derive(Default)]
    pub struct Crew {
        hands: Vec<(f64, Box<Script>)>,
    }

    impl Crew {
        pub fn is_busy(&self) -> bool {
            self.hands.iter().any(|(_, script)| !script.tasks.is_empty() || script.hub.is_busy())
        }

        pub fn due(&self) -> Option<u64> {
            self.hands.iter().filter_map(|(_, script)| script.due).min()
        }
    }

    /// O que só tem uma máquina que corre ao lado.
    pub struct Beside {
        pub address: String,
        name: String,
        /// Os recados para a página, que saem quando ela volta ao seu lugar.
        out: Vec<Letter>,
        /// O que os `importScripts` já trouxeram, e o que falta.
        imports: BTreeMap<String, String>,
        missing: Option<String>,
        is_over: bool,
    }

    impl Browser {
        /// A máquina de um programa ao lado, ainda sem ele.
        fn helper(&mut self, mut beside: Box<Beside>) -> Box<Script> {
            let mut world = World::new(Document::parse(""));
            world.address.clone_from(&beside.address);
            world.url = match place_of(&beside.address) {
                Some(Place::Web(url)) => Some(url),
                _ => if let Place::Web(url) = &self.page.place { Some(url.clone()) } else { None },
            };
            world.random = Some(|| u64::try_from(system::call(abi::SECURE_RANDOM, [0; 6])).ok());
            world.time = system::time();
            world.lent = core::mem::take(&mut beside.imports);
            let (mut machine, bridge) = super::start(system::stack_limit() + (96 << 10), scripts::clock, system::local, world, &beside.name);
            beside.imports = dom::world(&mut machine).lent.clone();
            machine.watch = Some(scripts::is_enough);
            Box::new(Script::beside(machine, bridge, beside))
        }

        /// Os pedidos sobre programas ao lado.
        pub fn tend(&mut self, wish: Wish) {
            let Some(script) = &mut self.page.script else { return };
            if let Some(beside) = &mut script.beside {
                match wish {
                    Wish::Post { letter, .. } => beside.out.push(letter),
                    Wish::Terminate(_) => beside.is_over = true,
                    Wish::Missing(address) => beside.missing = Some(address),
                    _ => {}
                }
                return;
            }
            match wish {
                Wish::Worker { id, address, is_module, name, source } => {
                    if script.crew.hands.len() >= MOST {
                        script.tasks.push_back(Task::Letter { from: id, letter: failure("Too many workers") });
                        return;
                    }
                    let beside = Beside { address, name, out: Vec::new(), imports: BTreeMap::new(), missing: None, is_over: false };
                    let mut helper = self.helper(Box::new(beside));
                    helper.tasks.push_back(Task::Boot { is_module, source });
                    if let Some(script) = &mut self.page.script {
                        script.crew.hands.push((id, helper));
                    }
                }
                Wish::Post { to, letter } => {
                    if let Some((_, helper)) = script.crew.hands.iter_mut().find(|(id, _)| *id == to) {
                        helper.tasks.push_back(Task::Letter { from: 0.0, letter });
                    }
                }
                Wish::Terminate(gone) => script.crew.hands.retain(|(id, _)| *id != gone),
                _ => {}
            }
        }

        /// Um bocadinho de um dos programas ao lado: enquanto corre, a máquina dele toma o
        /// lugar da da página, e assim serve-lhe tudo o que serve à dela.
        pub fn work_beside(&mut self) -> bool {
            let Some(boss) = &mut self.page.script else { return false };
            let now = system::time();
            let ready = |script: &Script| !script.tasks.is_empty() || script.hub.is_busy() || script.due.is_some_and(|due| due <= now);
            let Some(at) = boss.crew.hands.iter().position(|(_, script)| ready(script)) else { return false };
            let (id, helper) = boss.crew.hands.remove(at);
            let boss = self.page.script.replace(helper);
            self.work_own();
            let helper = core::mem::replace(&mut self.page.script, boss);
            // Sem ela, foi porque a pessoa a mandou parar.
            let (Some(mut helper), Some(boss)) = (helper, &mut self.page.script) else { return true };
            let Some(beside) = &mut helper.beside else { return true };
            boss.tasks.extend(beside.out.drain(..).map(|letter| Task::Letter { from: id, letter }));
            if !beside.is_over {
                // Vai para o fim da fila, para os outros terem a sua vez.
                boss.crew.hands.push((id, helper));
            }
            true
        }

        /// Arranca o programa da máquina que está em `page.script`.
        pub fn boot(&mut self, is_module: bool, source: Option<String>) {
            let Some(address) = self.page.script.as_ref().and_then(|script| script.beside.as_ref()).map(|beside| beside.address.clone()) else { return };
            let source = match source {
                Some(source) => Ok(source),
                None => self.fetch_program(&address),
            };
            let source = match source {
                Ok(source) => source,
                Err(reason) => return self.give_up(&reason),
            };
            for _ in 0..MOST_IMPORTS {
                if is_module {
                    match self.add_module(&address, &source).and_then(|module| self.link(module).map(|()| module)) {
                        Ok(module) => drop(self.script(|machine, _| Ok(machine.run_module(module)))),
                        Err(reason) => self.give_up(&reason),
                    }
                    return;
                }
                self.script(|machine, _| machine.eval(&address, &source));
                let Some(beside) = self.page.script.as_mut().and_then(|script| script.beside.as_mut()) else { return };
                let Some(missing) = beside.missing.take() else { return };
                // Pediu um ficheiro a meio: vai-se buscar e começa-se de novo, do zero.
                let Ok(text) = self.fetch_program(&missing) else { return };
                let Some(mut old) = self.page.script.take() else { return };
                let Some(mut beside) = old.beside.take() else { return };
                beside.imports.insert(missing, text);
                beside.out.clear();
                beside.is_over = false;
                // Sem ela em `page.script`, o `helper` ainda vê a página de fora.
                let mut fresh = self.helper(beside);
                fresh.tasks = core::mem::take(&mut old.tasks).into_iter().filter(|task| matches!(task, Task::Letter { .. })).collect::<VecDeque<_>>();
                self.page.script = Some(fresh);
            }
        }

        fn give_up(&mut self, reason: &str) {
            if let Some(beside) = self.page.script.as_mut().and_then(|script| script.beside.as_mut()) {
                beside.out.push(failure(reason));
                beside.is_over = true;
            }
        }
    }
}
