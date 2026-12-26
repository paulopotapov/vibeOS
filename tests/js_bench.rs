//! Banco de ensaio do motor, no computador: quanto demora e quanta memória gasta um programa grande.
//! `rustc --edition=2021 -C opt-level=2 -o build/jsbench tests/js_bench.rs && build/jsbench programa.js...`
#![allow(dead_code)]

extern crate alloc;

#[path = "../src/maths.rs"]
mod maths;
#[path = "../programs/navegador/js/mod.rs"]
mod js;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn count(size: usize) {
    // O monte do sistema gasta uns 16 bytes por pedido.
    let now = NOW.fetch_add(size + 16, Relaxed) + size + 16;
    PEAK.fetch_max(now, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size() + 16, Relaxed);
        System.dealloc(pointer, layout)
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

static LONGEST_PAUSE: AtomicUsize = AtomicUsize::new(0);

fn watch() -> bool {
    use std::cell::Cell;
    thread_local!(static LAST: Cell<Option<Instant>> = const { Cell::new(None) });
    let now = Instant::now();
    if let Some(last) = LAST.replace(Some(now)) {
        LONGEST_PAUSE.fetch_max(now.duration_since(last).as_micros() as usize, Relaxed);
    }
    false
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / 1048576.0
}

fn run(path: &str) {
    let source = std::fs::read_to_string(path).unwrap();
    let here = 0u8;
    let mut machine = js::library::new(&raw const here as usize - std::env::var("STACK_KB").ok().and_then(|kb| kb.parse::<usize>().ok()).map_or(24 << 20, |kb| (kb - 96) << 10));
    machine.watch = Some(watch);
    machine.clock = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |t| t.as_millis() as f64);
    let global = machine.global;
    machine.set_methods(global, &[("print", 1, |machine, call| {
        let mut words = Vec::new();
        for value in machine.arguments(call) {
            words.push(machine.to_text(&value)?.show());
        }
        println!("  | {}", words.join(" "));
        Ok(js::value::Value::Undefined)
    })]);
    // O que os pacotes pedem à página ao arrancar.
    let shim = "var MessageChannel=function(){this.port1={};this.port2={postMessage(){}}},AbortController=function(){this.signal={addEventListener(){}};this.abort=function(){}}";
    assert!(machine.eval("shim", shim).is_ok());
    let base = NOW.load(Relaxed);
    PEAK.store(base, Relaxed);

    let start = Instant::now();
    let program = match js::parser::parse(&source, &mut machine.names, false) {
        Ok(program) => program,
        Err(mistake) => return println!("{path}: SyntaxError linha {}: {}", mistake.line, mistake.text),
    };
    let parsed = start.elapsed();
    let tree = NOW.load(Relaxed) - base;
    let start = Instant::now();
    let code = js::compiler::compile(&program, js::code::Source { name: path.into(), text: source.as_str().into() }, &mut machine.names, false);
    let code = match code {
        Ok(code) => code,
        Err(text) => return println!("{path}: {text}"),
    };
    let compiled = start.elapsed();
    drop(program);
    let kept = NOW.load(Relaxed) - base;
    let start = Instant::now();
    let function = machine.closure(code);
    let this = machine.global.into();
    if let Err(thrown) = machine.call(&function.into(), &this, &[]) {
        machine.complain(&thrown);
    }
    machine.run_jobs();
    let ran = start.elapsed();
    let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0;
    println!(
        "{path}: {:.1} KB | ler {:.0} ms | compilar {:.0} ms | correr {:.0} ms | árvore {:.1} MB | código {:.1} MB | pico {:.1} MB | no fim {:.1} MB | maior intervalo {:.0} ms",
        source.len() as f64 / 1024.0,
        ms(parsed),
        ms(compiled),
        ms(ran),
        mb(tree),
        mb(kept),
        mb(PEAK.load(Relaxed) - base),
        mb(NOW.load(Relaxed) - base),
        LONGEST_PAUSE.load(Relaxed) as f64 / 1000.0
    );
    for complaint in machine.complaints.iter().take(3) {
        println!("  queixa: {}", complaint.chars().take(300).collect::<String>());
    }
}

fn main() {
    for path in std::env::args().skip(1) {
        LONGEST_PAUSE.store(0, Relaxed);
        std::thread::Builder::new().stack_size(std::env::var("STACK_KB").ok().and_then(|kb| kb.parse::<usize>().ok()).map_or(32 << 20, |kb| kb << 10)).spawn(move || run(&path)).unwrap().join().unwrap();
    }
}
