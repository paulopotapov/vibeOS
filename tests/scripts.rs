//! Os programas das páginas, sem janela: o que cada página de `tests/paginas` diz tem de ser
//! igual ao que disse no Chromium (os `.txt` ao lado).

use std::cell::Cell;

use crate::dom::{self, Wish, World};
use crate::html::Document;
use crate::http::Url;
use crate::js::machine::Machine;
use crate::js::value::{Ref, Value};
use crate::styles::fetch_letters;

const START: f64 = 1_766_000_000_000.0;

thread_local! {
    /// O tempo só passa quando se espera por ele.
    static NOW: Cell<f64> = const { Cell::new(START) };
}

pub struct Page {
    pub machine: Machine,
    bridge: Ref,
    pub said: Vec<String>,
    /// Por onde os programas andaram, e em que sítio se vai.
    trail: Vec<String>,
    step: usize,
    /// Os programas ao lado.
    workers: Vec<(f64, Machine, Ref)>,
}

impl Page {
    /// `every` é de quantos em quantos objetos se deita o lixo fora.
    pub fn open(source: &str, every: usize) -> Self {
        Self::open_at(source, every, "http://site.test/a/b.html?q=1")
    }

    /// Como `open`, mas num endereço dado (um `https:` é contexto seguro, com `crypto.subtle`).
    pub fn open_at(source: &str, every: usize, address: &str) -> Self {
        let mut document = Document::parse(source);
        document.complete(0);
        let mut world = World::new(document);
        (world.width, world.height, world.size) = (1280, 720, 16);
        world.arrange();
        world.address = address.into();
        world.url = Url::parse(&world.address);
        world.random = Some(|| Some(NOW.get().to_bits().wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        let trail = vec![world.address.clone()];
        let here = 0u8;
        let (mut machine, bridge) = dom::start(&raw const here as usize - (6 << 20), || NOW.get(), |seconds| seconds, world);
        machine.heap.limit = every;
        let mut page = Page { machine, bridge, said: Vec::new(), trail, step: 0, workers: Vec::new() };
        let scripts = page.ask("scripts", &[]);
        for script in page.machine.items(&scripts).unwrap_or_default() {
            match dom::node_of(&page.machine, &script) {
                Some(node) => {
                    let text = dom::source(&dom::world(&mut page.machine).document, node);
                    page.ask("running", &[script]);
                    if let Err(thrown) = page.machine.eval("página", &text) {
                        page.ask("broken", &[thrown]);
                    }
                    page.settle();
                    page.ask("running", &[Value::Null]);
                }
                None => drop(page.ask("stage", &["interactive".into()])),
            }
        }
        page.ask("stage", &["ready".into()]);
        page.ask("stage", &["complete".into()]);
        page
    }

    fn ask(&mut self, name: &str, all: &[Value]) -> Value {
        dom::world(&mut self.machine).time = (NOW.get() - START) as u64;
        let answer = dom::ask(&mut self.machine, self.bridge, name, all);
        let answer = answer.unwrap_or_else(|thrown| {
            self.machine.complain(&thrown);
            Value::Undefined
        });
        self.settle();
        answer
    }

    fn settle(&mut self) {
        self.machine.run_jobs();
        for (_, machine, _) in &mut self.workers {
            machine.run_jobs();
            self.said.append(&mut machine.complaints);
        }
        self.said.append(&mut self.machine.complaints);
        let world = dom::world(&mut self.machine);
        if std::mem::take(&mut world.is_old) {
            world.arrange();
        }
    }

    /// Deixa passar este tempo, e faz de site.
    pub fn wait(&mut self, time: f64) {
        let end = NOW.get() + time;
        loop {
            for wish in std::mem::take(&mut dom::world(&mut self.machine).wishes) {
                self.grant(wish);
            }
            let Value::Number(left) = self.ask("left", &[]) else { panic!("sem relógio") };
            if self.work_beside() || !dom::world(&mut self.machine).wishes.is_empty() {
                continue;
            }
            // Se houver música, o tempo anda ao passo dela.
            let hall = dom::world(&mut self.machine).hall.clone();
            if hall.has_news() || hall.is_loud() && NOW.get() < end {
                if !hall.has_news() {
                    hall.next();
                    NOW.set(NOW.get() + 128.0 / 48.0);
                }
                self.ask("sounded", &[]);
                self.ask("tick", &[]);
                continue;
            }
            if left < 0.0 || NOW.get() + left > end {
                return NOW.set(end);
            }
            NOW.set(NOW.get() + left);
            fetch_letters(dom::world(&mut self.machine));
            self.ask("tick", &[]);
            self.tell();
        }
    }

    /// Como o `tell` do navegador: as caixas que deslizaram e quem anda a ver o que muda.
    fn tell(&mut self) {
        let told = std::mem::take(&mut dom::world(&mut self.machine).document.scrolls.told);
        let world = dom::world(&mut self.machine);
        let is_news = std::mem::take(&mut world.is_changed) || !told.is_empty();
        for node in told {
            let node = dom::wrap(&mut self.machine, node);
            self.ask("scrolledBox", &[node]);
        }
        if is_news && dom::world(&mut self.machine).is_watching {
            self.ask("observed", &[]);
        }
    }

    fn grant(&mut self, wish: Wish) {
        match wish {
            Wish::Push { address, is_new } => {
                if is_new {
                    self.step += 1;
                    self.trail.truncate(self.step);
                    self.trail.push(String::new());
                }
                self.trail[self.step] = address.clone();
                self.moved(address);
            }
            Wish::Travel(steps) => {
                let from = self.trail[self.step].clone();
                self.step = self.step.saturating_add_signed(steps as isize).min(self.trail.len() - 1);
                self.moved(self.trail[self.step].clone());
                self.ask("travelled", &[f64::from(steps).into(), from[..].into()]);
            }
            Wish::Ask(dom::Job { id, method, address, headers, body, .. }) => {
                let kind = headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("content-type")).map(|(_, value)| value.clone());
                let body = String::from_utf8(body.unwrap_or_default()).unwrap();
                let path = address.trim_start_matches("http://site.test").split('?').next().unwrap();
                let quote = |text: Option<String>| text.map_or("null".into(), |text| format!("\"{}\"", text.replace('"', "\\\"")));
                let (status, answer) = match path {
                    "/dados.json" => (200.0, "{\"x\":42}".to_string()),
                    "/eco" => (200.0, format!("[\"{method}\",{},{}]", quote(kind), quote(Some(body)))),
                    _ => (404.0, "nada".to_string()),
                };
                let pairs = [["content-type", "application/json"], ["x-seu", "sim"]].map(|pair| {
                    let pair = pair.map(Value::from).to_vec();
                    self.machine.list(pair).into()
                });
                let headers = self.machine.list(pairs.to_vec()).into();
                let body = self.machine.bytes(answer.into_bytes()).into();
                self.ask("answered", &[id.into(), status.into(), headers, address[..].into(), "basic".into()]);
                self.ask("arrived", &[id.into(), body]);
                self.ask("ended_answer", &[id.into(), Value::Null]);
            }
            Wish::Worker { id, address, name, source, .. } => {
                let mut world = World::new(Document::parse(""));
                (world.address, world.url) = (address.clone(), dom::world(&mut self.machine).url.clone());
                world.random = dom::world(&mut self.machine).random;
                let here = 0u8;
                let (mut machine, bridge) = crate::workers::start(&raw const here as usize - (2 << 20), || NOW.get(), |seconds| seconds, world, &name);
                if let Err(thrown) = machine.eval(&address, &source.unwrap_or_default()) {
                    let _ = dom::ask(&mut machine, bridge, "broken", &[thrown]);
                }
                self.workers.push((id, machine, bridge));
                self.settle();
            }
            Wish::Post { to, letter } => {
                if let Some((_, machine, bridge)) = self.workers.iter_mut().find(|(id, ..)| *id == to) {
                    if let Err(thrown) = crate::workers::deliver(machine, *bridge, 0.0, letter) {
                        machine.complain(&thrown);
                    }
                }
                self.settle();
            }
            Wish::Terminate(gone) => self.workers.retain(|(id, ..)| *id != gone),
            Wish::Picture(node) => {
                let world = dom::world(&mut self.machine);
                let data = crate::page::unpack(world.document.nodes[node].attribute("src").unwrap_or("")).unwrap_or_default();
                let picture = crate::picture::decode(&data, 1 << 20);
                if let Some(picture) = &picture {
                    world.sizes.insert(node, (picture.width as i32, picture.height as i32));
                    world.originals.insert(node, picture.clone().into());
                }
                let node = dom::wrap(&mut self.machine, node);
                self.ask("pictured", &[node, picture.is_some().into()]);
            }
            _ => {}
        }
    }

    /// Entrega o que os programas ao lado mandaram. Diz se havia alguma coisa.
    fn work_beside(&mut self) -> bool {
        let mut letters = Vec::new();
        let mut gone = Vec::new();
        for (id, machine, _) in &mut self.workers {
            for wish in std::mem::take(&mut dom::world(machine).wishes) {
                match wish {
                    Wish::Post { letter, .. } => letters.push((*id, letter)),
                    Wish::Terminate(_) => gone.push(*id),
                    _ => {}
                }
            }
        }
        self.workers.retain(|(id, ..)| !gone.contains(id));
        let had_any = !letters.is_empty();
        for (from, letter) in letters {
            if let Err(thrown) = crate::workers::deliver(&mut self.machine, self.bridge, from, letter) {
                self.machine.complain(&thrown);
            }
            self.settle();
        }
        had_any
    }

    fn moved(&mut self, address: String) {
        let world = dom::world(&mut self.machine);
        world.url = Url::parse(&address);
        world.address = address;
    }
}

/// Os programas das páginas gastam muita pilha, mais do que os testes costumam ter.
pub fn with_room(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(8 << 20).spawn(work).unwrap().join().unwrap();
}

#[test]
fn pages_say_what_they_say_in_chromium() {
    // Com o lixo a passar a toda a hora, nada do que faz falta pode desaparecer.
    let all = ["nos", "eventos", "formularios", "datas", "janela", "tela"].into_iter().flat_map(|name| [(name, 10), (name, 100_000)]);
    for (name, every) in all {
        with_room(move || {
            let read = |kind: &str| std::fs::read_to_string(format!("tests/paginas/{name}.{kind}")).unwrap();
            NOW.set(START);
            let mut page = Page::open(&read("html"), every);
            page.wait(900.0);
            let (said, expected) = (page.said.join("\n") + "\n", read("txt"));
            let mut lines = said.lines().chain([""]).zip(expected.lines().chain([""])).enumerate();
            if let Some((at, (ours, theirs))) = lines.find(|(_, (ours, theirs))| ours != theirs) {
                std::fs::write(format!("build/{name}.txt"), &said).unwrap();
                panic!("{name}, linha {}:\n  aqui: {ours}\n  devia: {theirs}", at + 1);
            }
        });
    }
}

/// O mesmo para as páginas de `tests/paginas/web`: basta pôr lá uma e o que ela disse no Chromium.
#[test]
fn web_pages_say_what_they_say_in_chromium() {
    let mut names: Vec<String> = std::fs::read_dir("tests/paginas/web").unwrap().filter_map(|file| file.ok()?.file_name().into_string().ok()?.strip_suffix(".html").map(String::from)).collect();
    names.sort();
    let mut wrong = Vec::new();
    for name in names {
        let read = |kind: &str| std::fs::read_to_string(format!("tests/paginas/web/{name}.{kind}")).unwrap();
        let (source, expected) = (read("html"), read("txt"));
        let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let heard = said.clone();
        with_room(move || {
            NOW.set(START);
            let mut page = Page::open(&source, 100_000);
            page.wait(900.0);
            *heard.lock().unwrap() = page.said.join("\n") + "\n";
        });
        let said = said.lock().unwrap();
        let mut lines = said.lines().chain([""]).zip(expected.lines().chain([""])).enumerate();
        if let Some((at, (ours, theirs))) = lines.find(|(_, (ours, theirs))| ours != theirs) {
            std::fs::write(format!("build/{name}.txt"), &*said).unwrap();
            wrong.push(format!("{name}, linha {}:\n  aqui: {ours}\n  devia: {theirs}", at + 1));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Sem ninguém carregar na página, nenhum leitor toca. Depois, conta o mesmo que no Chromium.
#[test]
fn players_say_what_they_say_in_chromium() {
    with_room(|| {
        NOW.set(START);
        let mut page = Page::open(include_str!("paginas/leitor.html"), 1000);
        page.wait(400.0);
        let target = page.machine.eval("teste", "p").unwrap_or(Value::Null);
        for name in ["down", "up"] {
            page.ask(name, &[target.clone(), 20.0.into(), 20.0.into()]);
        }
        page.wait(2200.0);
        assert_eq!(page.said.join("\n") + "\n", include_str!("paginas/leitor.txt"));
    });
}

/// O que a pessoa faz chega aos programas como num navegador a sério.
#[test]
fn pages_hear_what_the_person_does() {
    let source = r#"<input id=a><input id=c type=checkbox><button id=b>Vai</button><a id=l href="/x">x</a><textarea id=t></textarea><form id=f><input id=q name=q></form>
        <script>
        for (const type of ["pointerdown", "mousedown", "focus", "blur", "mouseup", "click", "keydown", "keyup", "beforeinput", "input", "change", "submit"])
          document.addEventListener(type, event => console.log(type, event.target.id || event.target.nodeName, event.key ?? event.data ?? "", event.isTrusted), true);
        a.onkeydown = event => event.key !== "z";
        l.onclick = event => event.preventDefault();
        f.onsubmit = () => false;
        </script>"#;
    with_room(move || {
        let mut page = Page::open(source, 1000);
        let mut act = |name: &str, id: &str, rest: &[Value]| {
            page.said.clear();
            let selector = crate::selector::Selector::parse(id).unwrap();
            let node = dom::world(&mut page.machine).document.select(0, &selector, true, Default::default())[0];
            let node = dom::wrap(&mut page.machine, node);
            let all: Vec<Value> = if matches!(name, "key" | "lift") { rest.to_vec() } else { [&[node], rest].concat() };
            // Um clique inteiro é carregar e largar no mesmo sítio.
            if name == "press" {
                page.ask("down", &all);
            }
            let answer = page.ask(if name == "press" { "up" } else { name }, &all).is_true();
            (page.said.join("; "), answer)
        };
        let at = [Value::from(5.0), Value::from(5.0)];
        assert_eq!(act("press", "#b", &at).0, "pointerdown b  true; mousedown b  true; focus b  true; mouseup b  true; click b  true");
        assert_eq!(act("press", "#a", &at).0, "pointerdown a  true; mousedown a  true; blur b  true; focus a  true; mouseup a  true; click a  true");
        assert_eq!(act("key", "#a", &["o".into(), false.into()]), ("keydown a o true".into(), true));
        assert_eq!(act("lift", "#a", &["o".into()]).0, "keyup a o true");
        assert_eq!(act("lift", "#a", &["o".into()]).0, "", "já estava em cima");
        assert_eq!(act("typed", "#a", &["o".into(), "o".into()]).0, "beforeinput a o true; input a o true");
        assert_eq!(act("key", "#a", &["z".into(), false.into()]).1, false, "a página não quer esta letra");
        assert_eq!(act("press", "#c", &at).0, "pointerdown c  true; mousedown c  true; change a  true; blur a  true; focus c  true; mouseup c  true; click c  true; input c  true; change c  true");
        assert_eq!(act("press", "#l", &at).1, false, "a ligação fica por seguir");
        act("down", "#l", &at);
        assert_eq!(act("up", "#t", &at).0, "mouseup t  true; click BODY  true", "largou-se noutro sítio");
        act("enter", "#q", &[]);
        act("typed", "#q", &["x".into(), "x".into()]);
        assert!(act("confirm", "#q", &[]).0.ends_with("submit f  true"));
        assert!(dom::world(&mut page.machine).wishes.is_empty(), "e não se foi a lado nenhum");
    });
}

/// Escrever num `contenteditable` com o teclado: o que a página ouve e o que fica lá.
#[test]
fn pages_can_be_written_in() {
    let source = r#"<div id=e contenteditable><p><br></p></div>
        <script>
        for (const type of ["keydown", "beforeinput", "input"])
          e.addEventListener(type, event => console.log(type, event.key ?? event.inputType, event.data ?? "", event.getTargetRanges?.().length ?? ""));
        e.addEventListener("paste", event => console.log("colar", event.clipboardData.getData("text/plain")));
        </script>"#;
    with_room(move || {
        let mut page = Page::open(source, 1000);
        let run = |page: &mut Page, code: &str| {
            assert!(page.machine.eval("t", code).is_ok(), "{code}");
            page.wait(50.0);
            std::mem::take(&mut page.said).join("\n")
        };
        let press = |page: &mut Page, key: &str, is_ctrl: bool, has_shift: bool| {
            page.ask("key", &[key.into(), is_ctrl.into(), has_shift.into()]);
            page.ask("lift", &[key.into()]);
            page.wait(50.0);
        };
        run(&mut page, "e.focus()");
        press(&mut page, "é", false, false);
        assert_eq!(std::mem::take(&mut page.said).join("\n"), "keydown é  \nbeforeinput insertText é 1\ninput insertText é 0");
        for key in [" ", "o", "l", "á"] {
            press(&mut page, key, false, false);
        }
        press(&mut page, "Enter", false, false);
        press(&mut page, "b", false, false);
        press(&mut page, "Enter", false, true);
        press(&mut page, "c", false, false);
        page.said.clear();
        assert_eq!(run(&mut page, "console.log(e.innerHTML)"), "<p>é olá</p><p>b<br>c</p>");
        press(&mut page, "Home", false, false);
        press(&mut page, "Backspace", false, false);
        press(&mut page, "Backspace", false, false);
        press(&mut page, "Backspace", false, false);
        press(&mut page, "ArrowLeft", false, true);
        press(&mut page, "Backspace", true, false);
        page.said.clear();
        assert_eq!(run(&mut page, "console.log(e.textContent, e.children.length)"), "é olc 1");
        press(&mut page, "a", true, false);
        page.ask("clip", &["paste".into(), "um\ndois".into()]);
        page.wait(50.0);
        assert!(std::mem::take(&mut page.said).join("\n").contains("colar um\ndois"));
        assert_eq!(run(&mut page, "console.log(e.innerHTML)"), "<p>um</p><p>dois</p>");
    });
}

/// O que uma página diz num endereço dado, com o mesmo tempo que os testes das páginas.
pub fn said_at(source: &str, address: &str) -> String {
    let (source, address) = (source.to_string(), address.to_string());
    let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let heard = said.clone();
    with_room(move || {
        NOW.set(START);
        let mut page = Page::open_at(&source, 100_000, &address);
        page.wait(900.0);
        *heard.lock().unwrap() = page.said.join("\n") + "\n";
    });
    let said = said.lock().unwrap().clone();
    said
}
#[test]
fn web_crypto_requires_entropy() {
    with_room(|| {
        let mut page = Page::open("", 10000);
        for code in ["crypto.getRandomValues(new Uint8Array(8))", "crypto.randomUUID()"] {
            assert!(page.machine.eval("com acaso", code).is_ok());
            let source = dom::world(&mut page.machine).random.take();
            assert!(page.machine.eval("sem acaso", code).is_err());
            dom::world(&mut page.machine).random = source;
        }
    });
}
