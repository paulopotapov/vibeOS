//! Testes das peças do kernel que não dependem da máquina. Correm no computador
//! com `make test`, sem VM.
#![allow(dead_code)]

#[path = "../src/dtb.rs"]
mod dtb;
#[path = "../src/diff.rs"]
mod diff;
#[path = "../src/bitmap.rs"]
mod bitmap;
mod browser;
mod drawings;
#[path = "fields.rs"]
mod field_tests;
mod easels;
#[path = "../src/crypto/mod.rs"]
mod crypto;
#[path = "../programs/navegador/audio/mod.rs"]
#[allow(dead_code)]
mod audio;
#[path = "../programs/navegador/bend.rs"]
mod bend;
#[path = "../programs/navegador/boxes.rs"]
mod boxes;
#[path = "../programs/navegador/brush.rs"]
mod brush;
#[path = "../programs/navegador/easel.rs"]
mod easel;
#[path = "../programs/navegador/gradient.rs"]
mod gradient;
mod gradients;
#[path = "rounds.rs"]
mod round_tests;
#[path = "veils.rs"]
mod veil_tests;
#[path = "../programs/navegador/faces/mod.rs"]
mod faces;
#[path = "faces.rs"]
mod face_tests;
#[path = "../programs/navegador/css/mod.rs"]
mod css;
#[path = "../programs/navegador/scrolls.rs"]
mod scrolls;
#[path = "../programs/navegador/layout.rs"]
mod layout;
#[path = "../programs/navegador/folds.rs"]
mod folds;
#[path = "../programs/navegador/press.rs"]
mod press;
#[path = "../programs/pdf/mod.rs"]
mod pdf;
mod papers;
use crypto::hash;
#[path = "../programs/navegador/editable.rs"]
mod editable;
#[path = "../programs/navegador/dom.rs"]
mod dom;
#[path = "../programs/navegador/workers.rs"]
mod workers;
#[path = "../programs/navegador/framed.rs"]
mod framed;
#[path = "../src/editor.rs"]
mod editor;
#[path = "../src/elf.rs"]
mod elf;
#[path = "../src/heap.rs"]
mod heap;
#[path = "../programs/navegador/fields.rs"]
mod fields;
#[path = "../programs/navegador/html.rs"]
mod html;
#[path = "../src/http.rs"]
mod http;
#[path = "../src/picture/movie.rs"]
mod movie;
mod movies;
#[path = "../src/net/mod.rs"]
mod net;
#[path = "../programs/navegador/selector.rs"]
#[allow(dead_code)]
mod selector;
#[path = "../programs/navegador/page.rs"]
mod page;
#[path = "../programs/navegador/rounds.rs"]
mod rounds;
#[path = "../programs/navegador/shades.rs"]
mod shades;
#[path = "../programs/navegador/reader.rs"]
mod reader;
#[path = "../programs/navegador/saved.rs"]
mod saved;
#[path = "../programs/navegador/shapes.rs"]
mod shapes;
#[path = "../programs/navegador/cipher.rs"]
#[allow(dead_code)]
mod cipher;
#[path = "../programs/navegador/motion.rs"]
mod motion;
#[path = "../programs/navegador/studio.rs"]
mod studio;
#[path = "../programs/navegador/svg.rs"]
mod svg;
#[path = "../programs/navegador/veils.rs"]
mod veils;
/// O que os programas têm do sistema e aqui faz falta.
mod system {
    pub(crate) use super::abi;
}
#[path = "../programs/wav.rs"]
#[allow(dead_code)]
mod wav;
#[path = "../src/picture/mod.rs"]
mod picture;
mod moves;
mod reading;
#[path = "studio.rs"]
mod studio_tests;
mod styles;
mod scripts;
mod pictures;
#[path = "../src/calendar.rs"]
mod calendar;
#[path = "../programs/vibe/sprites.rs"]
mod sprites;
mod secure;
#[path = "../src/abi.rs"]
#[allow(dead_code)]
mod abi;
#[path = "../src/pipes.rs"]
mod pipes;
#[path = "../src/completion.rs"]
mod completion;
#[path = "../src/assembly/mod.rs"]
mod assembly;
#[path = "../src/share/ninep.rs"]
mod ninep;
#[path = "../src/search.rs"]
mod search;
#[path = "../src/picture/write.rs"]
mod picture_writer;
#[path = "../src/crc.rs"]
mod crc;
#[path = "../src/zip.rs"]
mod zip;
#[path = "../src/menu.rs"]
mod menu;
#[path = "../src/literal.rs"]
mod literal;
#[path = "../src/tidy.rs"]
mod tidy;
#[path = "../src/pins.rs"]
mod pins;
#[path = "../src/notes.rs"]
mod notes;
#[path = "../src/sheet.rs"]
mod sheet;
#[path = "../src/registers.rs"]
mod registers;
#[path = "../src/rights.rs"]
mod rights;
mod sound;
#[path = "../src/step.rs"]
mod step;
mod cifra;
#[path = "../src/tls/mod.rs"]
mod tls;
/// O assembler, sem a parte que põe o programa a correr.
#[path = "."]
mod asm {
    #[path = "../programs/asm/assembler.rs"]
    pub mod assembler;
    #[path = "../programs/asm/constants.rs"]
    pub mod constants;
    #[path = "../programs/asm/encode.rs"]
    mod encode;
    #[path = "../programs/asm/image.rs"]
    pub mod image;
    #[path = "../programs/asm/instructions.rs"]
    mod instructions;
    #[path = "../programs/asm/macros.rs"]
    mod macros;
    #[path = "../programs/vibe/places.rs"]
    pub mod places;
    #[path = "../programs/asm/syntax.rs"]
    mod syntax;
    #[path = "../programs/asm/vectors.rs"]
    mod vectors;
    use crate::abi;

    pub fn assemble(source: &str) -> Result<assembler::Assembled, assembler::Mistake> {
        let mut read = |name: &str| if name == "ajuda.s" { Ok(include_bytes!("../programs/exemplos/ajuda.s").to_vec()) } else { Err(format!("{name}?")) };
        assembler::assemble("a.s", source, constants::CONSTANTS, abi::LOADED, &mut Vec::new(), &mut read)
    }
}

/// O compilador da linguagem, sem a parte que só corre dentro do vibeOS.
mod vibe {
    #[path = "../../programs/vibe/arm.rs"]
    mod arm;
    #[path = "../../programs/vibe/builtins.rs"]
    pub mod builtins;
    #[path = "../../programs/vibe/compiler.rs"]
    pub mod compiler;
    #[path = "../../programs/vibe/lexer.rs"]
    pub mod lexer;
    #[path = "../../programs/vibe/parser.rs"]
    pub mod parser;
    #[path = "../../programs/vibe/places.rs"]
    pub mod places;
    #[path = "../../programs/vibe/registers.rs"]
    mod registers;
    #[path = "../../programs/vibe/reload.rs"]
    pub mod reload;
    #[path = "../../programs/vibe/sources.rs"]
    pub mod sources;
    use crate::abi;

    pub fn compile(source: &str) -> Result<compiler::Compiled, lexer::Mistake> {
        let mut read = |name: &str| Err(format!("{name}?"));
        compiler::compile(&sources::Sources::default().gather("a.vibe", source, &mut read)?)
    }
}

/// Números que parecem ao acaso mas são sempre os mesmos.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

#[test]
fn small_pieces_are_kept_and_given_back() {
    let mut memory = vec![0u128; 4096];
    let start = memory.as_mut_ptr() as usize;
    let (mut heap, mut cache) = (heap::Heap::new(), heap::Cache::new());
    unsafe { heap.add(start, start + 65536) };
    let first = cache.allocate(&mut heap, 40, 8).unwrap();
    unsafe {
        cache.free(&mut heap, first, 40, 8);
        assert_eq!(cache.allocate(&mut heap, 48, 8), Some(first));
        assert!(cache.resize(&mut heap, first, 48, 33, 8));
        assert!(!cache.resize(&mut heap, first, 33, 600, 8));
        cache.free(&mut heap, first, 33, 8);
    }
    cache.flush(&mut heap);
    assert_eq!((heap.used(), heap.blocks()), (0, 0));
    heap.check(start);
}

#[test]
fn heap_survives_random_use() {
    const SIZE: usize = 1 << 20;
    let mut memory = vec![0u128; SIZE / 16];
    let start = memory.as_mut_ptr() as usize;
    let mut heap = heap::Heap::new();
    unsafe { heap.add(start, start + SIZE) };
    let mut random = Random(42);
    // Cada pedaço fica cheio com um número só seu; se outro lhe tocar, vê-se.
    let mut pieces: Vec<(std::ptr::NonNull<u8>, usize, u8)> = Vec::new();
    let intact = |(pointer, size, mark): &(std::ptr::NonNull<u8>, usize, u8)| {
        unsafe { std::slice::from_raw_parts(pointer.as_ptr(), *size) }.iter().all(|byte| byte == mark)
    };
    for round in 0..40_000u32 {
        let mark = round as u8;
        match random.below(5) {
            0..=2 => {
                let limit = if random.below(20) == 0 { 60_000 } else { 600 };
                let size = random.below(limit);
                let align = 1 << random.below(13);
                if let Some(pointer) = heap.allocate(size, align) {
                    assert_eq!(pointer.as_ptr() as usize % align, 0);
                    unsafe { pointer.as_ptr().write_bytes(mark, size) };
                    pieces.push((pointer, size, mark));
                }
            }
            3 if !pieces.is_empty() => {
                let piece = pieces.swap_remove(random.below(pieces.len()));
                assert!(intact(&piece));
                unsafe { heap.free(piece.0) };
            }
            4 if !pieces.is_empty() => {
                let index = random.below(pieces.len());
                let new = random.below(1_500);
                let (pointer, size, mark) = pieces[index];
                if unsafe { heap.resize_in_place(pointer, new) } {
                    assert!(intact(&(pointer, size.min(new), mark)));
                    unsafe { pointer.as_ptr().write_bytes(mark, new) };
                    pieces[index].1 = new;
                }
            }
            _ => {}
        }
        if round % 97 == 0 {
            heap.check(start);
        }
    }
    assert!(heap.peak() > SIZE / 4);
    for piece in pieces {
        assert!(intact(&piece));
        unsafe { heap.free(piece.0) };
    }
    heap.check(start);
    assert_eq!((heap.used(), heap.blocks()), (0, 0));
    // Com tudo devolvido, volta a caber um pedaço do tamanho da memória toda.
    assert!(heap.allocate(heap.capacity() - 16, 16).is_some());
}

/// Uma imagem nova a cada instante, com coisas pequenas a nascer e a morrer pelo meio,
/// como num jogo. A memória entregue não pode crescer sem parar.
#[test]
fn heap_keeps_big_blocks_whole() {
    const SIZE: usize = 64 << 20;
    const BIG: usize = 1_152_000;
    let mut memory = vec![0u128; SIZE / 16];
    let start = memory.as_mut_ptr() as usize;
    let (mut heap, mut end) = (heap::Heap::new(), start);
    let mut random = Random(7);
    let mut small = std::collections::VecDeque::new();
    let mut shown = None;
    // Tal como os programas: quando não há, pede-se mais.
    let mut ask = |heap: &mut heap::Heap, size: usize| loop {
        if let Some(found) = heap.allocate(size, 8) {
            return found;
        }
        let more = (size + 4104).max(256 << 10).next_multiple_of(4096);
        assert!(end + more <= start + SIZE, "a memória acabou");
        unsafe { heap.add(end, end + more) };
        end += more;
    };
    for _ in 0..2_000 {
        let new = ask(&mut heap, BIG);
        if let Some(old) = shown.replace(new) {
            unsafe { heap.free(old) };
        }
        for _ in 0..200 {
            small.push_back(ask(&mut heap, 16 + random.below(200)));
        }
        while small.len() > 9_000 {
            let at = random.below(small.len());
            unsafe { heap.free(small.swap_remove_back(at).unwrap()) };
        }
    }
    heap.check(start);
    assert!(heap.capacity() < 8 << 20, "{} KiB", heap.capacity() >> 10);
}

#[test]
fn heap_refuses_what_does_not_fit() {
    let mut memory = vec![0u128; 64];
    let start = memory.as_mut_ptr() as usize;
    let mut heap = heap::Heap::new();
    assert!(heap.allocate(1, 1).is_none());
    unsafe { heap.add(start, start + 1024) };
    assert!(heap.allocate(1024, 1).is_none());
    assert!(heap.allocate(usize::MAX, 1).is_none());
    assert!(heap.allocate(usize::MAX - 40, 4096).is_none());
    assert!(heap.allocate(900, 1).is_some());
}

#[test]
#[should_panic(expected = "duas vezes")]
fn heap_notices_double_free() {
    let mut memory = vec![0u128; 64];
    let start = memory.as_mut_ptr() as usize;
    let mut heap = heap::Heap::new();
    unsafe {
        heap.add(start, start + 1024);
        let pointer = heap.allocate(100, 1).unwrap();
        heap.free(pointer);
        heap.free(pointer);
    }
}

/// Escreve uma árvore pequena, como a QEMU faz.
fn small_tree() -> Vec<u8> {
    let mut strings = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    let mut push = |value: u32| body.extend(value.to_be_bytes());
    let mut words = Vec::new();
    let mut property = |name: &str, value: &[u8], out: &mut Vec<u8>| {
        let at = strings.len() as u32;
        strings.extend(name.bytes().chain([0]));
        out.extend(3u32.to_be_bytes());
        out.extend((value.len() as u32).to_be_bytes());
        out.extend(at.to_be_bytes());
        out.extend(value);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    };
    push(1);
    push(0); // raiz, sem nome
    words.extend(1u32.to_be_bytes());
    words.extend(b"memory@40000000\0");
    property("device_type", b"memory\0", &mut words);
    property("reg", &[0, 0, 0, 0, 0x40, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0], &mut words);
    words.extend(2u32.to_be_bytes());
    words.extend(1u32.to_be_bytes());
    words.extend(b"virtio_mmio@a000000\0");
    property("compatible", b"virtio,mmio\0", &mut words);
    property("reg", &[0, 0, 0, 0, 0x0a, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0], &mut words);
    property("interrupts", &[0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 1], &mut words);
    words.extend(2u32.to_be_bytes());
    words.extend(1u32.to_be_bytes());
    words.extend(b"cpu@3\0\0\0");
    property("device_type", b"cpu\0", &mut words);
    property("reg", &[0, 0, 0, 3], &mut words);
    property("method", b"hvc\0", &mut words);
    words.extend(2u32.to_be_bytes());
    words.extend(2u32.to_be_bytes());
    words.extend(9u32.to_be_bytes());
    body.extend(words);
    let mut tree = Vec::new();
    let header = [
        0xd00dfeed, (40 + body.len() + strings.len()) as u32, 40, (40 + body.len()) as u32,
        0, 17, 16, 0, strings.len() as u32, body.len() as u32,
    ];
    header.iter().for_each(|word: &u32| tree.extend(word.to_be_bytes()));
    tree.extend(&body);
    tree.extend(&strings);
    tree
}

#[test]
fn dtb_finds_memory_and_devices() {
    let bytes = small_tree();
    let tree = dtb::Tree::new(&bytes).unwrap();
    assert_eq!(tree.memory(), Some((0x4000_0000, 0x1_0000_0000)));
    let mut devices = Vec::new();
    tree.each(|node| {
        if node.is("virtio,mmio") {
            devices.push((node.region(), node.irq()));
        }
    });
    let mut cpus = Vec::new();
    tree.each(|node| cpus.extend(node.cpu().map(|cpu| (cpu, node.method().map(String::from)))));
    assert_eq!(cpus, [(3, Some("hvc".into()))]);
    assert_eq!(devices, [(Some((0x0a00_0000, 0x200)), Some(48))]);
}

#[test]
fn dtb_never_panics_on_garbage() {
    let good = small_tree();
    let mut random = Random(7);
    for _ in 0..20_000 {
        let mut bytes = good.clone();
        for _ in 0..1 + random.below(4) {
            let at = 8 + random.below(bytes.len() - 8);
            bytes[at] = random.next() as u8;
        }
        bytes.truncate(random.below(bytes.len() + 1));
        if let Some(tree) = dtb::Tree::new(&bytes) {
            tree.memory();
        }
    }
}

#[path = "../src/calc.rs"]
mod calc;
#[path = "../src/maths.rs"]
mod maths;
#[path = "../programs/navegador/js/mod.rs"]
#[allow(dead_code)]
mod js;
extern crate alloc;

#[test]
fn maths_matches_the_computer() {
    let close = |name: &str, x: f64, ours: f64, theirs: f64| {
        let error = (ours - theirs).abs() / theirs.abs().max(1e-300);
        assert!(ours == theirs || error < 4e-15 || (ours - theirs).abs() < 1e-16, "{name}({x}) = {ours}, devia ser {theirs}");
    };
    let mut random = Random(99);
    for _ in 0..200_000 {
        let unit = random.next() as f64 / u64::MAX as f64;
        let wide = (unit - 0.5) * 200.0;
        let any = f64::from_bits(random.next() & !(1 << 63));
        if any.is_finite() {
            close("sqrt", any, maths::sqrt(any), any.sqrt());
            close("ln", any, maths::ln(any), any.ln());
        }
        close("exp", wide * 7.0, maths::exp(wide * 7.0), (wide * 7.0).exp());
        close("atan", wide, maths::atan(wide), wide.atan());
        assert!((maths::sin(wide) - wide.sin()).abs() < 1e-15);
        assert!((maths::cos(wide) - wide.cos()).abs() < 1e-15);
        assert_eq!(maths::floor(wide), wide.floor());
        assert_eq!(maths::round(wide), wide.round());
        let (ours, theirs) = (maths::pow(unit * 10.0, wide / 10.0), (unit * 10.0).powf(wide / 10.0));
        assert!((ours / theirs - 1.0).abs() < 5e-14, "pow({}, {}) = {ours}, devia ser {theirs}", unit * 10.0, wide / 10.0);
    }
}

#[test]
fn calculator_gets_sums_right() {
    let mut calculator = calc::Calculator::default();
    for (sum, expected) in [
        ("1+1", "2"), ("2+3*4", "14"), ("(2+3)*4", "20"), ("-2^2", "-4"), ("2^-1", "0.5"), ("2^3^2", "512"),
        ("0.1+0.2", "0.3"), ("7/2", "3.5"), ("6/2", "3"), ("1/3", "0.333333333333333"), ("10%3", "1"), ("--3", "3"),
        ("0xff + 0b101", "260"), ("2^100", "1267650600228229401496703205376"), ("2^200", "1.60693804425899e60"),
        ("1e3", "1000"), ("1.5e-3", "0.0015"), ("sqrt(2)^2", "2"), ("sqrt(16)", "4"), ("sin(pi)", "0"), ("cos(0)", "1"),
        ("log(1000)", "3"), ("ln(e)", "1"), ("round(2.5)", "3"), ("floor(-2.5)", "-3"), ("abs(-7)", "7"),
        ("x = 3*2", "6"), ("x+1", "7"), ("ans*2", "14"), (" 3 - 5 ", "-2"), ("1000000*1000000", "1000000000000"),
        ("2 - 1.5", "0.5"), ("1e-9", "1e-9"), ("0.5+0.5", "1"),
    ] {
        assert_eq!(calculator.evaluate(sum).map(|number| number.to_string()), Ok(expected.to_string()), "{sum}");
    }
    let deep = "(".repeat(5_000);
    for bad in ["", "1+", "1/0", "2 3", "(1", "sqrt(-1)", "ola", "pi = 3", "3 = 4", "1..2", "0xzz", "10^400", "sin 3", "1/(2-2)", "ln(0)", &deep, "é"] {
        assert!(calculator.evaluate(bad).is_err(), "{bad} devia dar erro");
    }
}

#[test]
fn calculator_never_panics() {
    let mut random = Random(3);
    let pieces = ["1", "0", "9.5", "+", "-", "*", "/", "%", "^", "(", ")", "sqrt(", "ln(", "x", "=", "e", "1e", "99999999999999999999", " ", "ç"];
    let mut calculator = calc::Calculator::default();
    for _ in 0..200_000 {
        let sum: String = (0..random.below(9)).map(|_| pieces[random.below(pieces.len())]).collect();
        let _ = calculator.evaluate(&sum);
    }
}

#[path = "../src/keys.rs"]
mod keys;
#[path = "../src/line.rs"]
mod line;

fn decode(bytes: &[u8]) -> Vec<keys::Key> {
    let mut decoder = keys::Decoder::default();
    let mut found: Vec<_> = bytes.iter().filter_map(|byte| decoder.push(*byte)).collect();
    found.extend(decoder.give_up());
    found
}

#[test]
fn keys_are_decoded() {
    use keys::Key::*;
    assert_eq!(decode(b"a\x1b[A\x1bOB\x1b[3~\r\n\n\x03\x7f"), [Char('a'), Up, Down, Delete, Enter, Enter, Ctrl('c'), Backspace]);
    assert_eq!(decode("é€😀".as_bytes()), [Char('é'), Char('€'), Char('😀')]);
    assert_eq!(decode(b"\x1b"), [Escape]);
    assert_eq!(decode(b"\x1b[1;5Cx"), [Right, Char('x')]);
    assert_eq!(decode(b"\xffb"), [Char(keys::UNREADABLE), Char('b')]);
    let mut random = Random(5);
    let mut decoder = keys::Decoder::default();
    (0..200_000).for_each(|_| { let _ = decoder.push(random.next() as u8); });
}

#[test]
fn line_editing_and_history() {
    let mut history = line::History::default();
    let mut write = |bytes: &[u8]| {
        let mut line = line::Line::new(&history);
        for key in decode(bytes) {
            if line.press(key) == line::Change::Done {
                break;
            }
        }
        let text = line.finish();
        history.add(&text);
        text
    };
    assert_eq!(write("ola\x1b[D\x1b[Dé\r".as_bytes()), "oéla");
    assert_eq!(write("aé\x7fb\r".as_bytes()), "ab");
    assert_eq!(write(b"\x1b[A\x1b[A\r"), "oéla");
    assert_eq!(write(b"rascunho\x1b[A\x1b[B\x1b[B!\r"), "rascunho!");
    assert_eq!(write(b"um dois  \x17tres\r"), "um tres");
    assert_eq!(write(b"abc\x01x\x05y\x01\x04\r"), "abcy");
    assert_eq!(write(b"\x7f\x1b[3~\x1b[D\x1b[C\r"), "");
}

#[path = "../src/fs.rs"]
mod fs;

use fs::{Disk, Error, Fs, Kind};
use std::collections::BTreeMap;

/// Um disco em memória ao qual se pode cortar a luz. O que não passou por um
/// `flush` pode ter ficado gravado, não ter ficado, ou ter ficado só metade.
#[derive(Clone)]
struct FakeDisk {
    stable: Vec<fs::Block>,
    pending: Vec<(u32, fs::Block)>,
    writes_left: Option<usize>,
}

impl FakeDisk {
    fn new(blocks: usize) -> Self {
        Self { stable: vec![[0xaa; fs::BLOCK]; blocks], pending: Vec::new(), writes_left: None }
    }

    fn power_cut(mut self, random: &mut Random) -> Self {
        for (block, data) in std::mem::take(&mut self.pending) {
            match random.below(3) {
                0 => self.stable[block as usize] = data,
                1 => {
                    let half = random.below(fs::BLOCK);
                    self.stable[block as usize][..half].copy_from_slice(&data[..half]);
                }
                _ => {}
            }
        }
        self.writes_left = None;
        self
    }

    fn alive(&mut self) -> bool {
        match &mut self.writes_left {
            Some(0) => false,
            Some(left) => {
                *left -= 1;
                true
            }
            None => true,
        }
    }
}

impl Disk for FakeDisk {
    fn blocks(&self) -> u32 {
        self.stable.len() as u32
    }

    fn read(&mut self, block: u32, data: &mut fs::Block) -> bool {
        let recent = self.pending.iter().rev().find(|(other, _)| *other == block);
        *data = recent.map_or(self.stable[block as usize], |(_, data)| *data);
        true
    }

    fn write(&mut self, block: u32, data: &fs::Block) -> bool {
        let alive = self.alive();
        if alive {
            self.pending.push((block, *data));
        }
        alive
    }

    fn flush(&mut self) -> bool {
        let alive = self.alive();
        if alive {
            for (block, data) in std::mem::take(&mut self.pending) {
                self.stable[block as usize] = data;
            }
        }
        alive
    }
}

fn now() -> u64 {
    1_700_000_000
}

fn mount(disk: FakeDisk) -> Fs<FakeDisk> {
    Fs::mount(disk, now).map_err(|(_, error)| error).unwrap()
}

/// Tudo o que há no disco: caminho -> conteúdo (`None` para pastas).
fn contents(fs: &mut Fs<FakeDisk>, path: &str, all: &mut BTreeMap<String, Option<Vec<u8>>>) {
    for entry in fs.list(path).unwrap() {
        let path = format!("{path}/{}", entry.name);
        if entry.node.kind == Kind::Directory {
            contents(fs, &path, all);
            all.insert(path, None);
        } else {
            let data = fs.read(&path).unwrap();
            assert_eq!(data.len() as u64, entry.node.size);
            all.insert(path, Some(data));
        }
    }
}

fn snapshot(fs: &mut Fs<FakeDisk>) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut all = BTreeMap::new();
    contents(fs, "", &mut all);
    all
}

#[test]
fn fs_basic_use() {
    let mut fs = Fs::format(FakeDisk::new(4096), now).unwrap();
    assert_eq!(fs.list("/"), Ok(vec![]));
    fs.write("/ola.txt", b"ola").unwrap();
    fs.make_directory("/pasta").unwrap();
    // Zero, um bloco certo, dois níveis e três níveis de apontadores.
    for (name, size) in [("vazio", 0), ("um", 4096), ("dois", 4097), ("grande", 5_000_000)] {
        let data: Vec<u8> = (0..size).map(|n| (n * 7 / 3) as u8).collect();
        fs.write(&format!("pasta/{name}"), &data).unwrap();
        assert_eq!(fs.read(&format!("/pasta/../pasta/./{name}")), Ok(data));
    }
    let names: Vec<_> = fs.list("pasta").unwrap().into_iter().map(|entry| entry.name).collect();
    assert_eq!(names, ["dois", "grande", "um", "vazio"]);
    fs.check();

    assert_eq!(fs.read("/nada"), Err(Error::NotFound));
    assert_eq!(fs.read("/pasta"), Err(Error::IsDirectory));
    assert_eq!(fs.write("/pasta", b""), Err(Error::IsDirectory));
    assert_eq!(fs.write("/nada/x", b""), Err(Error::NotFound));
    assert_eq!(fs.write("/ola.txt/x", b""), Err(Error::NotDirectory));
    assert_eq!(fs.write("/a\nb", b""), Err(Error::BadName));
    assert_eq!(fs.make_directory("/pasta"), Err(Error::AlreadyExists));
    assert_eq!(fs.remove("/pasta", false), Err(Error::NotEmpty));
    assert_eq!(fs.rename("/pasta", "/pasta/dentro"), Err(Error::InsideItself));
    assert_eq!(fs.rename("/ola.txt", "/pasta/um"), Err(Error::AlreadyExists));
    assert_eq!(fs.write(&"/a".repeat(40), b""), Err(Error::TooDeep));
    fs.rename("/pasta/um", "/primeiro").unwrap();
    fs.rename("/pasta", "/outra").unwrap();
    fs.check();

    let before = snapshot(&mut fs);
    let mut fs = mount(fs.into_disk());
    assert_eq!(snapshot(&mut fs), before);
    fs.remove("/outra", true).unwrap();
    fs.remove("/primeiro", false).unwrap();
    fs.remove("/ola.txt", false).unwrap();
    fs.check();
    assert!(fs.usage().0 < 10 * 4096);
}

#[test]
fn fs_read_at_and_append() {
    let mut fs = Fs::format(FakeDisk::new(4096), now).unwrap();
    fs.write("/intervalo", b"0123456789").unwrap();
    assert_eq!(fs.read_at("/intervalo", 0, 4), Ok(b"0123".to_vec()));
    assert_eq!(fs.read_at("/intervalo", 4, 3), Ok(b"456".to_vec()));
    assert_eq!(fs.read_at("/intervalo", 7, 20), Ok(b"789".to_vec()));
    assert_eq!(fs.read_at("/intervalo", 10, 20), Ok(Vec::new()));
    assert_eq!(fs.read_at("/intervalo", 99, 20), Ok(Vec::new()));

    let data: Vec<u8> = (0..12_345).map(|n| (n % 251) as u8).collect();
    fs.write("/multibloco", &data).unwrap();
    assert_eq!(fs.read_at("/multibloco", 0, 20), Ok(data[..20].to_vec()));
    assert_eq!(fs.read_at("/multibloco", 4090, 20), Ok(data[4090..4110].to_vec()));
    assert_eq!(fs.read_at("/multibloco", 8192, 100), Ok(data[8192..8292].to_vec()));
    assert_eq!(fs.read_at("/multibloco", 12_300, 100), Ok(data[12_300..].to_vec()));

    fs.append("/novo", b"abc").unwrap();
    fs.append("/novo", b"def").unwrap();
    assert_eq!(fs.read("/novo"), Ok(b"abcdef".to_vec()));
    fs.append("/intervalo", b"!@").unwrap();
    assert_eq!(fs.read("/intervalo"), Ok(b"0123456789!@".to_vec()));
    assert_eq!(fs.append("/ausente/x", b"x"), Err(Error::NotFound));
    fs.make_directory("/pasta").unwrap();
    assert_eq!(fs.append("/pasta", b"x"), Err(Error::IsDirectory));
    fs.check();
}

#[test]
fn fs_versions_go_back() {
    let mut fs = Fs::format(FakeDisk::new(512), now).unwrap();
    fs.write("/codigo", b"funciona").unwrap();
    fs.save_version("funciona").unwrap();
    let good = snapshot(&mut fs);
    fs.write("/codigo", b"partido").unwrap();
    fs.write("/lixo", &[1; 90_000]).unwrap();
    fs.check();
    let bad = snapshot(&mut fs);
    let generation = fs.versions().next().unwrap().generation;
    fs.restore(generation).unwrap();
    assert_eq!(snapshot(&mut fs), good);
    fs.check();
    let labels: Vec<_> = fs.versions().map(|version| version.label.clone()).collect();
    assert_eq!(labels, ["funciona", "antes de voltar atras"]);
    let undo = fs.versions().last().unwrap().generation;
    let mut fs = mount(fs.into_disk());
    fs.restore(undo).unwrap();
    assert_eq!(snapshot(&mut fs), bad);
    assert_eq!(fs.restore(9999), Err(Error::NotFound));

    // Muitas versões: as antigas saem e o espaço delas volta.
    for n in 0..100u32 {
        fs.write("/contador", &n.to_le_bytes().repeat(3000)).unwrap();
        fs.save_version(&format!("v{n}")).unwrap();
        fs.check();
    }
    assert!(fs.versions().count() <= fs::MAX_VERSIONS);
}

#[test]
fn fs_full_disk() {
    let mut fs = Fs::format(FakeDisk::new(256), now).unwrap();
    let mut count = 0;
    let error = loop {
        // As versões guardadas não podem impedir de usar o disco.
        fs.save_version("x").unwrap();
        match fs.write(&format!("/f{count}"), &[count as u8; 8000]) {
            Ok(()) => count += 1,
            Err(error) => break error,
        }
    };
    assert_eq!(error, Error::Full);
    assert!(count > 70, "so couberam {count}");
    for n in 0..count {
        assert_eq!(fs.read(&format!("/f{n}")), Ok(vec![n as u8; 8000]));
    }
    fs.check();
    // Mesmo cheio, dá para apagar.
    for n in 0..count {
        fs.remove(&format!("/f{n}"), false).unwrap();
    }
    fs.write("/final", &[9; 300_000]).unwrap();
}

#[test]
fn fs_notices_damage() {
    let mut fs = Fs::format(FakeDisk::new(256), now).unwrap();
    fs.write("/dados", &[5; 20_000]).unwrap();
    assert_eq!(fs.verify(), Ok(7)); // 5 de dados, 1 de apontadores e a raiz.
    let mut disk = fs.into_disk();
    let victim = disk.stable.iter().position(|block| block[..] == [5; fs::BLOCK]).unwrap();
    disk.stable[victim][100] ^= 1;
    let mut fs = mount(disk);
    assert_eq!(fs.read("/dados"), Err(Error::Damaged));
    assert_eq!(fs.verify(), Err(Error::Damaged));
    assert!(matches!(Fs::mount(FakeDisk::new(64), now), Err((_, Error::Unformatted))));
}

type FsResult = Result<(), Error>;

/// Uma mudança ao acaso, que se pode repetir igual noutra cópia do disco.
fn random_change(random: &mut Random, round: u32) -> impl Fn(&mut Fs<FakeDisk>) -> FsResult {
    let names = ["/a", "/b", "/p", "/p/a", "/p/b", "/p/q", "/p/q/c", "/z"];
    let (one, two) = (names[random.below(names.len())], names[random.below(names.len())]);
    let data = vec![round as u8; random.below(30_000)];
    let (action, detail) = (random.below(8), random.below(1000));
    move |fs| match action {
        0..=2 => fs.write(one, &data),
        3 => fs.make_directory(one),
        4 => fs.remove(one, detail % 2 == 0),
        5 => fs.rename(one, two),
        6 if detail % 3 == 0 => fs.save_version("versao"),
        6 => fs.ensure_version("versao"),
        _ => {
            let versions: Vec<_> = fs.versions().map(|version| version.generation).collect();
            if versions.is_empty() { Ok(()) } else { fs.restore(versions[detail % versions.len()]) }
        }
    }
}

#[test]
fn fs_survives_power_cuts() {
    let mut random = Random(2026);
    let mut disk = Fs::format(FakeDisk::new(400), now).unwrap().into_disk();
    let (mut old, mut new) = (0, 0);
    for round in 0..3_000 {
        let change = random_change(&mut random, round);
        let mut complete = mount(disk.clone());
        let before = snapshot(&mut complete);
        let result = change(&mut complete);
        complete.check();
        complete.verify().unwrap();
        let expected = snapshot(&mut complete);
        assert!(result.is_ok() || before == expected);

        disk.writes_left = Some(random.below(16));
        let mut cut = mount(disk);
        let result = change(&mut cut);
        disk = cut.into_disk();
        if result == Err(Error::Disk) {
            // Faltou a luz: ou ficou tudo como antes, ou a mudança completa.
            disk = disk.power_cut(&mut random);
            let mut fs = mount(disk);
            let after = snapshot(&mut fs);
            assert!(after == before || after == expected, "volta {round}: ficou a meio");
            *(if after == before { &mut old } else { &mut new }) += 1;
            fs.check();
            fs.verify().unwrap();
            disk = fs.into_disk();
        }
        disk.writes_left = None;
    }
    assert!(old > 200 && new > 20, "poucos cortes: {old} antes, {new} depois");
}

#[path = "../src/canvas.rs"]
mod canvas;
#[path = "../src/font.rs"]
mod font;
#[path = "../src/keyboard.rs"]
mod keyboard;
#[path = "../src/screen.rs"]
mod screen;

/// Carrega nas teclas pela ordem; uma negativa é largar.
fn type_keys(layout: keyboard::Layout, codes: &[i16]) -> String {
    let mut keyboard = keyboard::Keyboard::new(layout);
    let mut text = String::new();
    for code in codes {
        for key in keyboard.press(code.unsigned_abs(), *code > 0).into_iter().flatten() {
            match key {
                keys::Key::Char(letter) => text.push(letter),
                other => text += &format!("<{other:?}>"),
            }
        }
    }
    text
}

#[test]
fn keyboard_layouts() {
    use keyboard::Layout::{American, Portuguese};
    // "Olá não é ç" com as teclas de um teclado português.
    let ola = [42, 24, -42, 38, 27, 30, 57, 49, 43, 30, 24, 57, 27, 18, 57, 39];
    assert_eq!(type_keys(Portuguese, &ola), "Olá não é ç");
    assert_eq!(type_keys(Portuguese, &[100, 3, 8, 11, -100, 27, 57, 27, 16, 42, 43, -42, 24]), "@{}´´qô");
    assert_eq!(type_keys(American, &[42, 3, 26, -42, 27, 53, 39]), "@{]/;");
    assert_eq!(type_keys(Portuguese, &[58, 30, 2, -58, 29, 46, -29, 28, 103]), "A1<Ctrl('c')><Enter><Up>");
    assert_eq!(type_keys(American, &[71, 77, 81, 82, 58, 42, 30]), "7630a");
}

fn rows(screen: &screen::Screen, back: usize) -> Vec<String> {
    (0..screen.rows)
        .map(|row| screen.line(row, back).iter().map(|cell| cell.letter).collect::<String>().trim_end().to_string())
        .collect()
}

#[test]
fn screen_obeys_escape_codes() {
    let mut screen = screen::Screen::new(10, 3);
    screen.write("um\ndois\x1b[2Dxx\rD\x1b[K!");
    assert_eq!(rows(&screen, 0), ["um", "D!", ""]);
    screen.write("\x1b[2J\x1b[Habcdefghij");
    assert_eq!((rows(&screen, 0), screen.cursor()), (vec!["abcdefghij".into(), "".into(), "".into()], (9, 0)));
    screen.write("k\nl\nm");
    assert_eq!(rows(&screen, 0), ["k", "l", "m"]);
    assert_eq!((rows(&screen, 1), screen.past()), (vec!["abcdefghij".into(), "k".into(), "l".into()], 1));
    screen.write("\x1b[1;31;44mV\x1b[0mn");
    let cells = &screen.line(2, 0)[1..3];
    assert_eq!((cells[0].ink, cells[0].paper, cells[0].bold), (Some(1), Some(4), true));
    assert_eq!((cells[1].ink, cells[1].bold), (None, false));
    screen.resize(5, 4);
    assert_eq!(rows(&screen, 0), ["abcde", "k", "l", "mVn"]);
    screen.resize(8, 2);
    assert_eq!(rows(&screen, 0), ["l", "mVn"]);
    // Um programa de ecrã inteiro devolve o que lá estava, mesmo noutro tamanho.
    screen.write("\x1b[?1049h\x1b[Heditor");
    assert_eq!(rows(&screen, 0), ["editor", ""]);
    screen.resize(4, 3);
    screen.write("\x1b[?1049l");
    assert_eq!(rows(&screen, 0)[1..], ["l", "mVn"]);

    let mut random = Random(11);
    let pieces = ["\x1b[", "\x1b", "99999", ";", "A", "B", "C", "D", "H", "J", "K", "m", "?25l", "?1049h", "?1049l", "\n", "\r", "\t", "\u{8}", "é", "xyz"];
    for _ in 0..200_000 {
        screen.write(pieces[random.below(pieces.len())]);
        if random.below(500) == 0 {
            screen.resize(random.below(40), random.below(20));
        }
        let (column, row) = screen.cursor();
        assert!(column < screen.columns && row < screen.rows);
    }
}

#[test]
fn canvas_never_paints_outside() {
    let mut random = Random(8);
    let mut glyphs = canvas::Glyphs::new();
    let mut canvas = canvas::Canvas::new(120, 80);
    let area = canvas::Rect::new(20, 10, 60, 50);
    let mut picture = canvas::Canvas::new(40, 30);
    picture.fill(picture.bounds(), 7);
    canvas.set_clip(area);
    let mut number = |limit: i32| random.below(limit as usize) as i32 - limit / 3;
    for _ in 0..3_000 {
        let rect = canvas::Rect::new(number(150), number(150), number(150), number(150));
        canvas.fill(rect, 1);
        canvas.copy(&picture, rect.x, rect.y);
        canvas.copy_part(&picture, rect.w, rect.h, rect);
        canvas.rounded_gradient(rect, 9, 5, 0xffffff);
        canvas.paint(rect, |x, y| (x ^ y) as u32 | 1);
        canvas.rounded(rect, number(30).max(0), 0xff, 128);
        canvas.shadow(rect, 12, 200);
        canvas.line((rect.x, rect.y), (rect.w, rect.h), 0xff00);
        canvas.text(&mut glyphs, rect.x, rect.y, "Olá 漢", canvas::Style::new(16, 0xffffff));
    }
    for (index, pixel) in canvas.pixels().iter().enumerate() {
        assert!(*pixel == 0 || area.contains(index as i32 % 120, index as i32 / 120));
    }
    assert_eq!(canvas::blend(0x123456, 0xabcdef, 255), 0xabcdef);
    assert_eq!(canvas::blend(0x123456, 0xabcdef, 0), 0x123456);
}

mod editor_tests {
    use super::editor::{inks, Editor, Ink, Place};
    use super::keys::Key;

    fn press(editor: &mut Editor, clipboard: &mut String, keys: &[(Key, bool)]) {
        for (key, shift) in keys {
            editor.press(*key, *shift, 10, clipboard);
        }
    }

    fn write(editor: &mut Editor, text: &str) {
        for letter in text.chars() {
            let key = if letter == '\n' { Key::Enter } else { Key::Char(letter) };
            editor.press(key, false, 10, &mut String::new());
        }
    }

    #[test]
    fn typing_and_undo() {
        let mut editor = Editor::new("");
        write(&mut editor, "olá mundo\nfim");
        assert_eq!(editor.text(), "olá mundo\nfim");
        assert_eq!(editor.cursor(), Place { line: 1, column: 3 });
        assert!(editor.is_changed());
        let undo = [(Key::Ctrl('z'), false)];
        let texts = ["olá mundo\n", "olá mundo", "olá", ""];
        for expected in texts {
            press(&mut editor, &mut String::new(), &undo);
            assert_eq!(editor.text(), expected);
        }
        assert!(!editor.is_changed());
        press(&mut editor, &mut String::new(), &[(Key::Ctrl('y'), false); 9]);
        assert_eq!(editor.text(), "olá mundo\nfim");
    }

    #[test]
    fn saved_state_survives_undo() {
        let mut editor = Editor::new("a");
        write(&mut editor, "x");
        editor.mark_saved();
        assert!(!editor.is_changed());
        write(&mut editor, "y");
        assert!(editor.is_changed());
        press(&mut editor, &mut String::new(), &[(Key::Ctrl('z'), false)]);
        assert!(!editor.is_changed());
        press(&mut editor, &mut String::new(), &[(Key::Ctrl('z'), false)]);
        assert!(editor.is_changed());
        // Outro caminho: já não se consegue voltar ao que foi guardado.
        write(&mut editor, "z");
        assert_eq!(editor.text(), "za");
        assert!(editor.is_changed());
    }

    #[test]
    fn selection_and_clipboard() {
        let mut editor = Editor::new("um dois\ntrês quatro\ncinco");
        let mut clipboard = String::new();
        editor.point(0, 3, false);
        editor.point(1, 4, true);
        assert_eq!(editor.selected().unwrap(), "dois\ntrês");
        press(&mut editor, &mut clipboard, &[(Key::Ctrl('x'), false)]);
        assert_eq!(editor.text(), "um  quatro\ncinco");
        press(&mut editor, &mut clipboard, &[(Key::End, false), (Key::Ctrl('v'), false)]);
        assert_eq!(editor.text(), "um  quatrodois\ntrês\ncinco");
        press(&mut editor, &mut clipboard, &[(Key::Ctrl('a'), false), (Key::Char('x'), false)]);
        assert_eq!(editor.text(), "x");
        press(&mut editor, &mut clipboard, &[(Key::Ctrl('z'), false)]);
        assert_eq!(editor.text(), "um  quatrodois\ntrês\ncinco");
        editor.point(1, 2, false);
        editor.select_word();
        assert_eq!(editor.selected().unwrap(), "três");
    }

    #[test]
    fn programs_are_indented() {
        let mut editor = Editor::new("");
        write(&mut editor, "fn a() {\nb();");
        assert_eq!(editor.text(), "fn a() {\n    b();");
        let mut clipboard = String::new();
        press(&mut editor, &mut clipboard, &[(Key::Enter, false), (Key::Backspace, false), (Key::Char('}'), false)]);
        assert_eq!(editor.text(), "fn a() {\n    b();\n}");
        press(&mut editor, &mut clipboard, &[(Key::Ctrl('a'), false), (Key::Tab, false)]);
        assert_eq!(editor.text(), "    fn a() {\n        b();\n    }");
        press(&mut editor, &mut clipboard, &[(Key::Tab, true)]);
        assert_eq!(editor.text(), "fn a() {\n    b();\n}");
    }

    #[test]
    fn find_wraps_around() {
        let mut editor = Editor::new("Casa casa\ncasaco");
        let places = [(0, 4), (0, 9), (1, 4), (0, 4)];
        for (line, column) in places {
            assert!(editor.find("casa"));
            assert_eq!(editor.cursor(), Place { line, column });
        }
        assert!(!editor.find("carro"));
        assert!(!editor.find(""));
    }

    /// Mil mexidas ao acaso: desfazer tudo tem de dar o texto do princípio.
    #[test]
    fn undo_returns_to_the_start() {
        let mut random = super::Random(7);
        let start = "primeira linha\n    segunda, com ç e ã\n\nquarta {\n}";
        for _ in 0..50 {
            let mut editor = Editor::new(start);
            let mut clipboard = String::from("colado\nem duas");
            for _ in 0..200 {
                let keys = [
                    Key::Char('á'), Key::Char('b'), Key::Char(' '), Key::Enter, Key::Tab, Key::Backspace, Key::Delete, Key::Left,
                    Key::Right, Key::Up, Key::Down, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Ctrl('x'),
                    Key::Ctrl('c'), Key::Ctrl('v'), Key::Ctrl('k'), Key::Ctrl('z'), Key::Ctrl('y'),
                ];
                let key = keys[random.below(keys.len())];
                editor.press(key, random.below(3) == 0, 5, &mut clipboard);
                editor.follow(20, 5);
                clipboard.truncate(clipboard.char_indices().nth(40).map_or(clipboard.len(), |(at, _)| at));
            }
            let end = editor.text();
            press(&mut editor, &mut clipboard, &[(Key::Ctrl('z'), false); 250]);
            assert_eq!(editor.text(), start);
            assert!(!editor.is_changed());
            let _ = end;
        }
    }

    #[test]
    fn colors() {
        let line = r#"let x = "a // b"; // fim 12"#;
        let inks = inks("a.rs", line);
        assert_eq!(inks.len(), line.chars().count());
        assert_eq!((inks[0], inks[4], inks[10], inks[16], inks[18]), (Ink::Word, Ink::Plain, Ink::Text, Ink::Plain, Ink::Comment));
        assert_eq!(super::editor::inks("a.s", "mov x0, #42")[9], Ink::Number);
        // Em Assembly, a primeira palavra depois do nome do sítio.
        let which: String = super::editor::inks("a.s", "um: b.eq um; .text; a .req x1").iter().map(|ink| if *ink == Ink::Word { '*' } else { '-' }).collect();
        assert_eq!(which, "----****-----*****----****---");
        super::editor::inks("a.vibe", "\"aberta \\");
        assert_eq!(super::editor::inks("a.vibe", "a #b")[2], Ink::Comment);
    }
}

#[test]
fn bitmaps_are_read_and_written() {
    let mut random = Random(5);
    for width in 1..9 {
        let image = bitmap::Bitmap { width, height: 5, pixels: (0..width * 5).map(|_| random.next() as u32 & 0xff_ffff).collect() };
        let data = bitmap::encode(&image);
        let again = bitmap::decode(&data).unwrap();
        assert_eq!((again.width, again.height, &again.pixels), (width, 5, &image.pixels));
        for end in 0..data.len() {
            assert!(bitmap::decode(&data[..end]).is_none());
        }
        // Lixo no cabeçalho pode ser recusado, mas não rebentar.
        for _ in 0..2_000 {
            let mut bad = data.clone();
            bad[random.below(54)] = random.next() as u8;
            bitmap::decode(&bad);
        }
    }
}

/// Um ELF com duas partes, feito à mão.
fn small_elf() -> Vec<u8> {
    let mut data = b"\x7fELF\x02\x01\x01".to_vec();
    data.resize(16, 0);
    data.extend([2, 0, 183, 0, 1, 0, 0, 0]);
    for value in [0x4000_1000u64, 64, 0] {
        data.extend(value.to_le_bytes());
    }
    data.extend([0; 6]);
    data.extend([56, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
    for (flags, address, in_file, size) in [(5u32, 0x4000_1000u64, 8u64, 8u64), (6, 0x4000_2000, 4, 100)] {
        data.extend(1u32.to_le_bytes());
        data.extend(flags.to_le_bytes());
        for value in [176, address, address, in_file, size, 4096] {
            data.extend(value.to_le_bytes());
        }
    }
    data.extend(b"abcdefgh");
    data
}

#[test]
fn elf_is_never_trusted() {
    let good = small_elf();
    let program = elf::parse(&good).unwrap();
    assert_eq!((program.entry, program.segments.len()), (0x4000_1000, 2));
    assert_eq!((program.segments[0].data, program.segments[0].executable), (&b"abcdefgh"[..], true));
    assert_eq!((program.segments[1].size, program.segments[1].writable), (100, true));
    let mut random = Random(3);
    for end in 0..good.len() {
        assert!(elf::parse(&good[..end]).is_none());
    }
    for _ in 0..200_000 {
        let mut bad = good.clone();
        for _ in 0..1 + random.below(4) {
            let at = random.below(bad.len());
            bad[at] = if random.below(3) == 0 { 0xff } else { random.next() as u8 };
        }
        if let Some(program) = elf::parse(&bad) {
            for segment in program.segments {
                assert!(segment.data.len() <= segment.size && segment.address.checked_add(segment.size).is_some());
            }
        }
    }
}

#[test]
fn pipes_split_and_filter() {
    let split = |line| pipes::split(line).map(|pipeline| (pipeline.commands, pipeline.file));
    assert_eq!(split("ls /a | find \"b | c\" |count"), Some((vec!["ls /a", "find \"b | c\"", "count"], None)));
    assert_eq!(split("date > a b"), Some((vec!["date"], Some(("a b", false)))));
    assert_eq!(split("ls | sort >> x.txt"), Some((vec!["ls", "sort"], Some(("x.txt", true)))));
    // Escrever um programa não é juntar comandos.
    assert_eq!(split("write a.vibe fn f() -> int { return 1 | 2 }"), Some((vec!["write a.vibe fn f() -> int { return 1 | 2 }"], None)));
    assert_eq!(split("cat a | play do | mi"), Some((vec!["cat a", "play do | mi"], None)));
    for wrong in ["", "|", "ls |", "| ls", "ls || ls", "ls >", "> a", "ls >>> a", "ls > a | sort", "ls > a > b"] {
        assert_eq!(split(wrong), None, "{wrong}");
    }
    assert_eq!(pipes::find("Olá\nmundo\nOLÁ!", "olá").collect::<Vec<_>>(), [(1, "Olá"), (3, "OLÁ!")]);
    assert_eq!(pipes::sort("10 a\n9 b\n-1.5"), ["-1.5", "9 b", "10 a"]);
    assert_eq!(pipes::sort("b\nA\nc\n10"), ["10", "A", "b", "c"]);
    assert_eq!(pipes::count("um dois\ntrês"), (2, 3, 12));
}

#[test]
fn scripts_parse_and_expand() {
    use pipes::{arithmetic, arithmetic_with, expand_arithmetic, expand_arithmetic_with, expand_commands, parse_script, Node, ScriptError};
    let nodes = parse_script(
        "echo um\n# comentario\nif test -f a; then\n  echo sim\nelse\n  echo nao\nfi\nfor x in a $(echo b); do\n  echo $((x + 1))\ndone",
    )
    .unwrap();
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[0], Node::Command { line: 1, text: String::from("echo um") });
    match &nodes[1] {
        Node::If { line, condition, then_body, else_body } => {
            assert_eq!(line, &3);
            assert_eq!(condition, "test -f a");
            assert_eq!(then_body, &[Node::Command { line: 4, text: String::from("echo sim") }]);
            assert_eq!(else_body, &[Node::Command { line: 6, text: String::from("echo nao") }]);
        }
        other => panic!("{other:?}"),
    }
    match &nodes[2] {
        Node::For { line, variable, list, body } => {
            assert_eq!(line, &8);
            assert_eq!(variable, "x");
            assert_eq!(list, "a $(echo b)");
            assert_eq!(body, &[Node::Command { line: 9, text: String::from("echo $((x + 1))") }]);
        }
        other => panic!("{other:?}"),
    }

    let inline = parse_script("if test \"a\" = \"b\"; then echo sim; else echo nao; fi").unwrap();
    assert_eq!(
        inline,
        vec![Node::If {
            line: 1,
            condition: String::from("test \"a\" = \"b\""),
            then_body: vec![Node::Command { line: 1, text: String::from("echo sim") }],
            else_body: vec![Node::Command { line: 1, text: String::from("echo nao") }],
        }]
    );
    let nested = parse_script("for x in a b\ndo\n  if test -d $x; then\n    echo $x\n  fi\ndone").unwrap();
    assert!(matches!(&nested[..], [Node::For { body, .. }] if matches!(&body[..], [Node::If { .. }])));
    assert_eq!(parse_script("if test -f a; then echo a"), Err(ScriptError { line: 1, reason: "if sem fi" }));
    assert_eq!(parse_script("done"), Err(ScriptError { line: 1, reason: "palavra reservada fora do sitio" }));
    assert!(parse_script("for 1 in a; do echo x; done").is_err());
    assert!(parse_script("for x in a; echo x; done").is_err());

    assert_eq!(arithmetic("2 + 3 * 4"), Ok(14));
    assert_eq!(arithmetic("(10 - 4) / 2"), Ok(3));
    assert_eq!(arithmetic("-3 + +5"), Ok(2));
    assert_eq!(arithmetic("10 / 0"), Err("nao se divide por zero"));
    assert_eq!(arithmetic(""), Err("conta vazia"));
    assert_eq!(arithmetic("1 +"), Err("nome invalido na conta"));
    let mut lookup = |name: &str| match name {
        "a" => Some(3),
        "b" => Some(4),
        _ => None,
    };
    assert_eq!(arithmetic_with("a + 2 * b", &mut lookup), Ok(11));
    assert_eq!(expand_arithmetic("total $((2 + 3 * 4)); fim $(( (7 - 2) * 2 ))").as_deref(), Ok("total 14; fim 10"));
    assert_eq!(expand_arithmetic_with("$((x * 3))", |name| (name == "x").then_some(4)).as_deref(), Ok("12"));
    assert_eq!(expand_arithmetic("'$((2+2))'").as_deref(), Ok("'$((2+2))'"));
    assert!(expand_arithmetic("$((1 + ))").is_err());

    let mut seen = Vec::new();
    let expanded = expand_commands("echo \"Hoje: $(uptime)\" e $(x y) '$(no)' \\$(no)", |inner| {
        seen.push(inner.to_string());
        format!("<{inner}>")
    })
    .unwrap();
    assert_eq!(expanded, "echo \"Hoje: <uptime>\" e <x y> '$(no)' \\$(no)");
    assert_eq!(seen, ["uptime", "x y"]);
    assert_eq!(expand_commands("$(echo \"a)b\")", |inner| format!("[{inner}]")).unwrap(), "[echo \"a)b\"]");
    assert_eq!(expand_commands("$(echo", |_| String::new()), Err("falta fechar $( com )"));
    assert_eq!(expand_commands("$((1+2))", |_| panic!("nao devia correr")).unwrap(), "$((1+2))");
}

#[test]
fn scripts_parse_while_functions_and_control() {
    use pipes::{parse_script, Node, ScriptError};
    let source = "i=0\nwhile test $i -lt 5; do\n  i=$((i + 1))\n  if test $i -eq 2; then continue; fi\n  if test $i -eq 4; then break; fi\n  echo $i\ndone\nsoma() {\n  echo $(( $1 + $2 ))\n  return 0\n}\nfn ola {\n  echo \"ola $1 $@\"\n}\nola mundo\n";
    let nodes = parse_script(source).unwrap();
    assert_eq!(nodes.len(), 5);
    assert!(matches!(&nodes[1], Node::While { condition, body, .. } if condition == "test $i -lt 5" && body.len() == 4));
    match &nodes[1] {
        Node::While { body, .. } => {
            assert!(matches!(&body[1], Node::If { then_body, .. } if matches!(&then_body[..], [Node::Continue { .. }])));
            assert!(matches!(&body[2], Node::If { then_body, .. } if matches!(&then_body[..], [Node::Break { .. }])));
        }
        other => panic!("{other:?}"),
    }
    match &nodes[2] {
        Node::Function { name, body, .. } => {
            assert_eq!(name, "soma");
            assert!(matches!(&body[..], [Node::Command { .. }, Node::Return { value: Some(value), .. }] if value == "0"));
        }
        other => panic!("{other:?}"),
    }
    match &nodes[3] {
        Node::Function { name, body, .. } => {
            assert_eq!(name, "ola");
            assert!(matches!(&body[..], [Node::Command { text, .. }] if text.contains("$1") && text.contains("$@")));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(nodes[4], Node::Command { line: 15, text: String::from("ola mundo") });
    assert_eq!(parse_script("while test 1 -eq 1; do echo x"), Err(ScriptError { line: 1, reason: "while sem done" }));
    assert_eq!(parse_script("while test 1 -eq 1; echo x; done"), Err(ScriptError { line: 1, reason: "while sem do" }));
    assert_eq!(parse_script("f() { echo x"), Err(ScriptError { line: 1, reason: "funcao sem }" }));
    assert_eq!(parse_script("f() ; echo x"), Err(ScriptError { line: 1, reason: "funcao sem {" }));
    assert_eq!(parse_script("fn f() { return 3; }").unwrap(), vec![Node::Function {
        line: 1,
        name: String::from("f"),
        body: vec![Node::Return { line: 1, value: Some(String::from("3")) }],
    }]);
    assert_eq!(parse_script("break").unwrap(), vec![Node::Break { line: 1 }]);
    assert_eq!(parse_script("continue").unwrap(), vec![Node::Continue { line: 1 }]);
    assert_eq!(parse_script("return").unwrap(), vec![Node::Return { line: 1, value: None }]);
}

#[test]
fn vibe_joins_files() {
    use vibe::places::place;
    use vibe::sources::Sources;
    let run = |files: &[(&str, &str)]| {
        let mut sources = Sources::default();
        let mut asked = Vec::new();
        let mut read = |name: &str| {
            asked.push(name.to_string());
            files.iter().find(|(other, _)| *other == name).map(|(_, text)| text.to_string()).ok_or("não existe".to_string())
        };
        let result = sources.gather(files[0].0, files[0].1, &mut read).and_then(|program| vibe::compiler::compile(&program));
        let mistake = result.err().map(|mistake| {
            let (name, line) = place(&sources.names, mistake.line);
            format!("{name}:{line}: {}", mistake.text)
        });
        (mistake, asked)
    };
    // Cada ficheiro lê-se uma vez, mesmo com voltas e com nomes diferentes.
    let good = [
        ("/jogo/a.vibe", "use \"b.vibe\"\nuse \"sons/c.vibe\"\nprint(dobro(tres))"),
        ("/jogo/b.vibe", "use \"./a.vibe\"\nfn dobro(n: int) -> int { return n * 2 }\nuse \"sons/../sons/c.vibe\""),
        ("/jogo/sons/c.vibe", "use \"../b.vibe\"\nlet tres = 3"),
    ];
    assert_eq!(run(&good), (None, vec!["/jogo/b.vibe".to_string(), "/jogo/sons/c.vibe".to_string()]));
    assert_eq!(run(&[("a", "use \"b\""), ("b", "\n\nprint(x)")]).0.unwrap(), "b:3: não conheço x");
    assert_eq!(run(&[("a", "\nuse \"b\"")]).0.unwrap(), "a:2: não consegui ler b: não existe");
    assert_eq!(run(&[("a", "use \"b\"\nfn f() {}"), ("b", "fn f() {}")]).0.unwrap(), "b:1: já há uma função chamada f");
    assert_eq!(run(&[("a", "if true { use \"b\" }")]).0.unwrap(), "a:1: use não pode estar dentro de outra coisa");
    assert!(run(&[("a", "use b")]).0.is_some() && run(&[("a", "use \"{1}\"")]).0.is_some());
}

#[test]
fn vibe_compiles_or_explains() {
    let sources = [
        include_str!("vibe/contas.vibe"),
        include_str!("vibe/funcoes.vibe"),
        include_str!("vibe/listas.vibe"),
        include_str!("vibe/dicionarios.vibe"),
        include_str!("vibe/lixo.vibe"),
        include_str!("../programs/exemplos/ola.vibe"),
        include_str!("../programs/exemplos/adivinha.vibe"),
        include_str!("../programs/exemplos/bolas.vibe"),
        include_str!("../programs/exemplos/tijolos.vibe"),
        include_str!("../programs/exemplos/fractal.vibe"),
        include_str!("../programs/exemplos/servidor.vibe"),
        include_str!("../programs/exemplos/despesas.vibe"),
        include_str!("../programs/exemplos/minas.vibe"),
        include_str!("../programs/exemplos/invasores.vibe"),
        include_str!("../programs/exemplos/labirinto.vibe"),
        include_str!("../programs/exemplos/musica.vibe"),
        include_str!("../programs/exemplos/palavras.vibe"),
        include_str!("../programs/exemplos/piano.vibe"),
    ];
    let mut random = Random(11);
    let odd = ["(", ")", "{", "}", "[", "]", "\"", "\n", "=", "==", "-", "..", ".", ",", ":", " fn ", " let ", " if ", " in ", " 1.5 ", "é", "#", " return "];
    for source in sources {
        if let Err(mistake) = vibe::compile(source) {
            panic!("linha {}: {}", mistake.line, mistake.text);
        }
        // Os que têm janela podem trocar-se por si próprios a meio.
        for (index, _) in source.lines().enumerate().filter(|(_, line)| line.starts_with("while frame(")) {
            let parse = || vibe::sources::Sources::default().gather("a.vibe", source, &mut |_| Err(String::new())).ok().unwrap();
            let (program, _) = vibe::reload::resume(&parse(), index as u32 + 1, parse()).unwrap();
            assert!(vibe::compiler::compile(&program).is_ok());
        }
        // Arrumado, o programa é o mesmo, e já não há mais nada para arrumar.
        let tidied = tidy::tidy(source).unwrap();
        let tokens = |source: &str| vibe::lexer::split_from(source, 1).unwrap().into_iter().map(|placed| placed.token).collect::<Vec<_>>();
        assert_eq!(tokens(&tidied), tokens(source));
        assert_eq!(tidy::tidy(&tidied).unwrap(), tidied);
        let squeezed: String = source.lines().map(|line| line.trim_start().replace(", ", ",") + "\n").collect();
        assert_eq!(tokens(&tidy::tidy(&squeezed).unwrap()), tokens(&squeezed));
        // Estragados ao calhas, têm de dar um erro ou compilar, nunca rebentar.
        let lines: Vec<&str> = source.lines().collect();
        for _ in 0..1500 {
            let mut broken: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
            for _ in 0..1 + random.below(3) {
                let at = random.below(broken.len());
                let mut letters: Vec<char> = broken[at].chars().collect();
                let place = random.below(letters.len() + 1);
                match random.below(5) {
                    0 => letters.truncate(place),
                    1 => drop(letters.drain(..place)),
                    2 => broken[at] = lines[random.below(lines.len())].to_string(),
                    3 => {
                        letters.splice(place..place, odd[random.below(odd.len())].chars());
                    }
                    _ => drop(broken.remove(at)),
                }
                if at < broken.len() && letters.len() != broken[at].chars().count() {
                    broken[at] = letters.into_iter().collect();
                }
            }
            if let Err(mistake) = vibe::compile(&broken.join("\n")) {
                assert!(mistake.line >= 1 && mistake.line as usize <= broken.len() + 1 && !mistake.text.is_empty());
            }
        }
    }
    // Muito fundo ou muito comprido também não.
    for (start, middle, end) in [("(", "1", ")"), ("[", "1", "]"), ("-", "1", ""), ("not ", "true", ""), ("\"{", "1", "}\""), ("if true {", "", "}"), ("", "1", "+1"), ("", "a", ".b"), ("", "a", "[0]")] {
        let source = format!("{}{middle}{}", start.repeat(20_000), end.repeat(20_000));
        assert!(vibe::compile(&source).is_err());
    }
}

mod network {
    use super::net::wire::{self, Arp, Packet, Segment};
    use super::net::{parse_ip, Address, Error, Net};
    use super::Random;

    const A: [u8; 4] = [10, 0, 0, 1];
    const B: [u8; 4] = [10, 0, 0, 2];
    const ROUTER: [u8; 4] = [10, 0, 0, 254];

    fn computer(ip: [u8; 4]) -> Net {
        let mut net = Net::new([2, 0, 0, 0, 0, ip[3]], 77 + u64::from(ip[3]), 0);
        net.address = Some(Address { ip, mask: [255, 255, 255, 0], gateway: Some(ROUTER), dns: Some((ROUTER, 53)) });
        net
    }

    /// Dois computadores ligados por um cabo que pode perder, repetir, estragar e
    /// trocar pacotes. O tempo só anda quando se quer.
    struct Cable {
        ends: [Net; 2],
        /// Quando chega, a quem, e o quê.
        travelling: Vec<(u64, usize, Vec<u8>)>,
        now: u64,
        random: Random,
        /// Em cada mil pacotes, quantos correm mal.
        trouble: usize,
    }

    impl Cable {
        fn new(trouble: usize, seed: u64) -> Self {
            Self { ends: [computer(A), computer(B)], travelling: Vec::new(), now: 0, random: Random(seed), trouble }
        }

        fn step(&mut self) {
            for from in 0..2 {
                while let Some(mut frame) = self.ends[from].take() {
                    let mut late = 5 + self.random.below(3) as u64;
                    if self.random.below(1000) < self.trouble {
                        match self.random.below(4) {
                            0 => continue,
                            1 => self.travelling.push((self.now + 40, 1 - from, frame.clone())),
                            2 => late += self.random.below(300) as u64,
                            _ => {
                                let at = 14 + self.random.below(frame.len() - 14);
                                frame[at] ^= 1 << self.random.below(8);
                            }
                        }
                    }
                    self.travelling.push((self.now + late, 1 - from, frame));
                }
            }
            let next = self.ends.iter_mut().map(|end| end.tick(self.now)).chain(self.travelling.iter().map(|(at, ..)| *at)).min().unwrap();
            self.now = self.now.max(next);
            let now = self.now;
            self.travelling.sort_by_key(|(at, ..)| *at);
            for (_, to, frame) in self.travelling.extract_if(.., |(at, ..)| *at <= now) {
                self.ends[to].receive(&frame, now);
            }
        }

        fn until(&mut self, what: &str, mut ready: impl FnMut(&mut [Net; 2], u64) -> bool) {
            for _ in 0..200_000 {
                if ready(&mut self.ends, self.now) {
                    return;
                }
                self.step();
            }
            panic!("nunca aconteceu: {what}, ao fim de {} ms", self.now);
        }
    }

    #[test]
    fn tcp_delivers_everything_in_order() {
        for (trouble, size, seed) in [(0, 500_000, 1), (20, 300_000, 2), (100, 200_000, 3), (300, 60_000, 4), (300, 60_000, 5), (0, 0, 6), (200, 1, 7)] {
            let mut cable = Cable::new(trouble, seed);
            assert!(cable.ends[1].listen(80) && !cable.ends[1].listen(80));
            let client = cable.ends[0].connect(B, 80, 0).unwrap();
            let mut server = None;
            cable.until("ligar", |ends, _| {
                server = server.or(ends[1].accept(80));
                server.is_some() && ends[0].connection(client).unwrap().is_connected()
            });
            let server = server.unwrap();
            let mut random = Random(9);
            let sent: Vec<u8> = (0..size).map(|_| random.next() as u8).collect();
            let back: Vec<u8> = (0..size / 3).map(|_| random.next() as u8).collect();
            let (mut got, mut got_back) = (Vec::<u8>::new(), Vec::<u8>::new());
            let (mut at, mut at_back) = (0, 0);
            // Ao mesmo tempo nos dois sentidos, e quem recebe às vezes é lento.
            let mut turns = 0;
            cable.until("passar tudo", |ends, now| {
                turns += 1;
                let mut buffer = [0; 3000];
                let tcp = ends[0].connection(client).unwrap();
                assert_eq!(tcp.error, None);
                at += tcp.write(&sent[at..]);
                if at == size {
                    tcp.close();
                }
                let count = tcp.read(&mut buffer);
                got_back.extend(&buffer[..count]);
                let done = tcp.is_finished();
                let tcp = ends[1].connection(server).unwrap();
                assert_eq!(tcp.error, None);
                at_back += tcp.write(&back[at_back..]);
                if at_back == back.len() {
                    tcp.close();
                }
                if turns / 500 % 2 == 0 {
                    let count = tcp.read(&mut buffer);
                    got.extend(&buffer[..count]);
                }
                let done = done && tcp.is_finished();
                ends.iter_mut().for_each(|end| end.flush(now));
                done
            });
            assert!(got == sent && got_back == back);
            // No fim não fica nada pendurado.
            let now = cable.now;
            cable.ends[0].drop_connection(client, now);
            cable.ends[1].drop_connection(server, now);
            cable.until("fechar", |ends, _| ends[0].connection(client).is_none() && ends[1].connection(server).is_none());
            if trouble == 0 {
                assert!(cable.now - now < 10_000 && cable.now < 30_000, "demorou {} ms", cable.now);
            }
        }
    }

    #[test]
    fn tcp_says_what_went_wrong() {
        let mut cable = Cable::new(0, 1);
        let id = cable.ends[0].connect(B, 81, 0).unwrap();
        let failure = |ends: &mut [Net; 2]| ends[0].connection(id).unwrap().error;
        cable.until("recusar", |ends, _| failure(ends).is_some());
        assert_eq!(Error::from(failure(&mut cable.ends).unwrap()), Error::Refused);
        // Ninguém com este endereço.
        let now = cable.now;
        let id = cable.ends[0].connect([10, 0, 0, 9], 80, now).unwrap();
        cable.until("desistir", |ends, _| ends[0].connection(id).unwrap().error.is_some());
        assert_eq!(Error::from(cable.ends[0].connection(id).unwrap().error.unwrap()), Error::NoAnswer);
        // Quem deixa algo por ler corta a ligação, e o outro lado fica a saber.
        cable.ends[1].listen(80);
        let now = cable.now;
        let client = cable.ends[0].connect(B, 80, now).unwrap();
        let mut server = None;
        cable.until("ligar", |ends, _| {
            server = server.or(ends[1].accept(80));
            server.is_some()
        });
        cable.ends[0].connection(client).unwrap().write(b"ola");
        cable.until("chegar", |ends, now| {
            ends[0].flush(now);
            ends[1].connection(server.unwrap()).unwrap().has_data()
        });
        let now = cable.now;
        cable.ends[1].drop_connection(server.unwrap(), now);
        cable.until("cortar", |ends, _| ends[0].connection(client).unwrap().error.is_some());
        // O que já estava escrito quando se larga a ligação chega na mesma.
        let now = cable.now;
        cable.ends[0].drop_connection(client, now);
        let client = cable.ends[0].connect(B, 80, now).unwrap();
        cable.until("ligar", |ends, _| ends[0].connection(client).unwrap().is_connected());
        cable.ends[0].connection(client).unwrap().write(b"adeus");
        let now = cable.now;
        cable.ends[0].drop_connection(client, now);
        let mut server = None;
        cable.until("receber", |ends, _| {
            server = server.or(ends[1].accept(80));
            server.is_some_and(|server| ends[1].connection(server).unwrap().has_data())
        });
        // Todos os lugares ocupados.
        let now = cable.now;
        let mut count = 0;
        while cable.ends[0].connect(B, 80, now).is_ok() {
            count += 1;
        }
        assert!(count > 20);
    }

    #[test]
    fn ping_between_neighbours() {
        let mut cable = Cable::new(0, 1);
        let id = cable.ends[0].ping(B, 1_000, 0).unwrap();
        let mut answer = None;
        cable.until("ping", |ends, _| {
            answer = ends[0].pinged(id);
            answer.is_some()
        });
        assert!((10..40).contains(&answer.unwrap().unwrap()));
        let now = cable.now;
        let id = cable.ends[0].ping([10, 0, 0, 77], 1_000, now).unwrap();
        cable.until("falta", |ends, _| {
            answer = ends[0].pinged(id);
            answer.is_some()
        });
        assert_eq!(answer, Some(Err(Error::NoAnswer)));
    }

    /// Responde como um router: dá endereços e sabe um nome.
    fn router(frame: &[u8]) -> Option<Vec<u8>> {
        const MAC: [u8; 6] = [2, 0, 0, 0, 0, 254];
        let (from, _, kind, content) = wire::ethernet(frame)?;
        if kind == wire::ARP {
            let arp = Arp::read(content)?;
            let reply = Arp { is_reply: true, from: (MAC, arp.to.1), to: arp.from };
            return (arp.to.1 == ROUTER).then(|| wire::make_ethernet(MAC, from, wire::ARP, &reply.write()));
        }
        let packet = Packet::read(content)?;
        let (from_port, to_port, data) = wire::read_udp(&packet)?;
        let reply = if to_port == 67 {
            let mut reply = data[..240].to_vec();
            reply[0] = 2;
            reply[16..20].copy_from_slice(&A);
            let kind = if data[242] == 1 { 2 } else { 5 };
            reply.extend([53, 1, kind, 54, 4]);
            reply.extend(ROUTER);
            reply.extend([1, 4, 255, 255, 255, 0, 3, 4]);
            reply.extend(ROUTER);
            reply.extend([6, 4]);
            reply.extend(ROUTER);
            reply.extend([51, 4, 0, 0, 0, 120, 255]);
            wire::make_udp((ROUTER, 67), ([255; 4], 68), &reply)
        } else {
            let mut reply = data.to_vec();
            reply[2] = 0x81;
            if data[12..].starts_with(b"\x06vibeos\x02pt\0") {
                // Primeiro um nome alternativo, depois o endereço.
                reply[7] = 2;
                reply.extend([0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xc0, 12]);
                reply.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 1, 2, 3, 4]);
            } else {
                reply[3] = 3;
            }
            wire::make_udp((ROUTER, 53), (packet.from, from_port), &reply)
        };
        Some(wire::make_ethernet(MAC, from, wire::IPV4, &reply))
    }

    #[test]
    fn address_and_names_come_from_the_router() {
        let mut net = Net::new([2, 0, 0, 0, 0, 1], 5, 0);
        assert!(net.connect(B, 80, 0).is_err());
        let mut now = 0;
        let mut drop_one = true;
        let mut run = |net: &mut Net, now: &mut u64, time: u64, ears: bool| {
            let end = *now + time;
            while *now < end {
                *now = net.tick(*now).min(end);
                while let Some(frame) = net.take() {
                    // O primeiro pacote perde-se, para obrigar a repetir.
                    if let Some(reply) = router(&frame).filter(|_| ears && !std::mem::take(&mut drop_one)) {
                        net.receive(&reply, *now);
                        // Repetido ou estragado, não muda nada nem rebenta.
                        net.receive(&reply, *now);
                        for end in 0..reply.len() {
                            net.receive(&reply[..end], *now);
                        }
                    }
                }
            }
        };
        run(&mut net, &mut now, 3_000, true);
        assert_eq!(net.address, Some(Address { ip: A, mask: [255, 255, 255, 0], gateway: Some(ROUTER), dns: Some((ROUTER, 53)) }));
        for (name, answer) in [("vibeOS.pt", Ok([1, 2, 3, 4])), ("nada.pt", Err(Error::NoSuchName)), ("a..b", Err(Error::NoSuchName)), ("9.8.7.6", Ok([9, 8, 7, 6]))] {
            let id = net.resolve(name, now);
            run(&mut net, &mut now, 100, true);
            assert_eq!(net.resolved(id), Some(answer), "{name}");
        }
        // Guardado: já não precisa de perguntar.
        let id = net.resolve("vibeos.pt", now);
        assert_eq!(net.resolved(id), Some(Ok([1, 2, 3, 4])));
        let id = net.resolve("outro.pt", now);
        run(&mut net, &mut now, 20_000, false);
        assert_eq!(net.resolved(id), Some(Err(Error::NoAnswer)));
        // O endereço renova-se a tempo, e perde-se se ninguém o renovar.
        run(&mut net, &mut now, 300_000, true);
        assert!(net.address.is_some());
        run(&mut net, &mut now, 121_000, false);
        assert!(net.address.is_none());
        run(&mut net, &mut now, 40_000, true);
        assert!(net.address.is_some());
    }

    #[test]
    fn garbage_from_the_network_is_harmless() {
        let mut random = Random(21);
        let mut net = computer(A);
        net.listen(80);
        let id = net.connect(B, 80, 0).unwrap();
        let mut seen = Vec::new();
        for now in 0..60_000 {
            net.tick(now);
            while let Some(frame) = net.take() {
                seen.push(frame);
            }
            if seen.len() > 200 {
                seen.drain(..100);
            }
            // Pacotes nossos virados ao contrário, com números trocados mas a soma
            // certa, para chegarem mesmo ao fundo.
            let segment = Segment {
                from: 80,
                to: if random.below(2) == 0 { net.connection(id).unwrap().local } else { 80 },
                sequence: if random.below(3) == 0 { random.next() as u32 } else { random.below(70_000) as u32 },
                acknowledge: random.next() as u32,
                flags: random.next() as u8 & 31,
                window: random.next() as u16,
                max_segment: (random.below(2) == 0).then_some(random.next() as u16),
                data: vec![7; random.below(1400)],
            };
            let mut frame = wire::make_ethernet([2, 0, 0, 0, 0, 2], net.mac(), wire::IPV4, &segment.write(B, A));
            if random.below(4) == 0 {
                let at = random.below(frame.len());
                frame[at] = random.next() as u8;
            }
            net.receive(&frame, now);
            if let Some(mut frame) = seen.get(random.below(200)).cloned() {
                frame[..6].copy_from_slice(&net.mac());
                let at = 14 + random.below(frame.len() - 14);
                frame[at] = random.next() as u8;
                net.receive(&frame, now);
            }
            if net.accept(80).is_some() || net.connection(id).unwrap().error.is_some() {
                net = computer(A);
                net.listen(80);
                net.connect(B, 80, now).unwrap();
            }
        }
        assert_eq!((parse_ip("1.2.3.4"), parse_ip("1.2.3"), parse_ip("1.2.3.256"), parse_ip("1.2.3.+4")), (Some([1, 2, 3, 4]), None, None, None));
    }
}

mod pages {
    use super::http::{self, Error, Stream, Url};
    use super::Random;

    /// Um servidor que entrega o que está escrito, aos bocados deste tamanho.
    struct Script(Vec<u8>, usize);

    impl Stream for Script {
        type Error = ();

        fn read(&mut self, data: &mut [u8]) -> Result<usize, ()> {
            let count = self.1.min(self.0.len()).min(data.len());
            data[..count].copy_from_slice(&self.0[..count]);
            self.0.drain(..count);
            Ok(count)
        }

        fn write(&mut self, _: &[u8]) -> Result<(), ()> {
            Ok(())
        }
    }

    #[test]
    fn urls() {
        let url = Url::parse("HTTP://Casa.pt:81/a/b c?x=/é#fim").unwrap();
        assert_eq!((url.host.as_str(), url.port, url.path.as_str()), ("casa.pt", 81, "/a/b%20c?x=/%C3%A9"));
        for (link, wanted) in [
            ("d", "http://casa.pt:81/a/d"), ("../d/./e/..", "http://casa.pt:81/d/"), ("/", "http://casa.pt:81/"), ("?y", "http://casa.pt:81/a/b%20c?y"),
            ("//b.pt/x", "http://b.pt/x"), ("https://c.pt", "https://c.pt/"), ("../../../z", "http://casa.pt:81/z"), ("#s", "http://casa.pt:81/a/b%20c?x=/%C3%A9"),
        ] {
            assert_eq!(url.join(link).map(|url| url.show()).as_deref(), Some(wanted), "{link}");
        }
        assert!(url.join("mailto:a@b.pt").is_none() && url.join("javascript:x()").is_none());
        for bad in ["", "ftp://a", "http://", "http://a b/", "a:99999", "http://é!.pt"] {
            assert!(Url::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn keys_stay_with_their_site() {
        let asked = std::cell::RefCell::new(Vec::new());
        struct Site<'a>(&'a std::cell::RefCell<Vec<String>>, Vec<u8>);
        impl Stream for Site<'_> {
            type Error = ();
            fn read(&mut self, data: &mut [u8]) -> Result<usize, ()> {
                let count = self.1.len().min(data.len());
                data[..count].copy_from_slice(&self.1[..count]);
                self.1.drain(..count);
                Ok(count)
            }
            fn write(&mut self, data: &[u8]) -> Result<(), ()> {
                self.0.borrow_mut().push(String::from_utf8(data.to_vec()).unwrap());
                Ok(())
            }
        }
        impl From<Site<'_>> for () {
            fn from(_: Site<'_>) {}
        }
        let mut session = http::Session::<()>::new(0);
        for site in ["http://a.pt/", "http://b.pt/"] {
            session.cookies.learn(&Url::parse(site).unwrap(), "quem=eu", true);
        }
        let headers = vec![("Authorization".to_string(), "chave".to_string()), ("X-Outra".to_string(), "1".to_string())];
        let request = http::Request { headers, cookies: http::Share::Home, ..Default::default() };
        let open = |url: &Url, _| {
            let answer = if url.host == "a.pt" { "HTTP/1.1 302 X\r\nLocation: http://b.pt/x\r\nContent-Length: 0\r\n\r\n" } else { "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n" };
            Ok::<_, ()>(Site(&asked, answer.as_bytes().to_vec()))
        };
        assert!(request.send(Url::parse("http://a.pt/").unwrap(), &mut session, open).is_ok());
        let asked = asked.into_inner();
        assert!(asked[0].contains("Authorization: chave") && asked[0].contains("quem=eu") && asked[0].contains("X-Outra"));
        assert!(!asked[1].contains("Authorization") && !asked[1].contains("quem=eu") && asked[1].contains("X-Outra"), "{}", asked[1]);
    }

    #[test]
    fn names_with_accents() {
        for (name, plain) in [("é.pt", "xn--9ca.pt"), ("olá.pt", "xn--ol-nia.pt"), ("loja.são-joão.com", "loja.xn--so-joo-3tae.com"), ("日本語.jp", "xn--wgv71a119e.jp"), ("ĀéÇ.pt", "xn--7cad5e.pt")] {
            assert_eq!(Url::parse(name).unwrap().host, plain);
        }
    }

    /// Um servidor que manda sempre a mesma lista de respostas e guarda o que lhe pedem.
    struct Site<'a> {
        answer: Script,
        asked: &'a std::cell::RefCell<Vec<String>>,
    }

    impl Stream for Site<'_> {
        type Error = ();

        fn read(&mut self, data: &mut [u8]) -> Result<usize, ()> {
            self.answer.read(data)
        }

        fn write(&mut self, data: &[u8]) -> Result<(), ()> {
            self.asked.borrow_mut().push(String::from_utf8(data.to_vec()).unwrap());
            Ok(())
        }
    }

    #[test]
    fn unsafe_redirects_stop_before_opening_a_second_connection() {
        for (code, destination) in [(302, "http://a.pt/"), (307, "https://b.pt/"), (308, "https://a.pt:444/")] {
            let asked = std::cell::RefCell::new(Vec::new());
            let mut session = http::Session::<Site>::new(0);
            let open = |_: &Url, _| Ok(Site {
                answer: Script(format!("HTTP/1.1 {code} X\r\nLocation: {destination}\r\n\r\n").into(), 100),
                asked: &asked,
            });
            let result = http::send(Url::parse("https://a.pt/").unwrap(), Some("secret"), &mut session, open);
            assert_eq!(result, Err(Error::UnsafeRedirect));
            assert_eq!(asked.borrow().len(), 1);
        }
    }

    #[test]
    fn secure_cookies_resist_http_and_public_suffixes() {
        let mut jar = http::Cookies::default();
        let site = Url::parse("https://a.co.uk/").unwrap();
        let plain = Url::parse("http://a.co.uk/").unwrap();
        jar.learn(&site, "s=original; Secure", true);
        jar.learn(&plain, "s=falso", true);
        jar.learn(&plain, "s=; Max-Age=0", true);
        jar.learn(&site, "x=bad; Domain=co.uk", true);
        assert_eq!(jar.shown(&site), "s=original");
        assert_eq!(jar.shown(&plain), "");
        assert_eq!(jar.shown(&Url::parse("https://b.co.uk/").unwrap()), "");
    }

    #[test]
    fn informational_responses_are_bounded() {
        let raw = "HTTP/1.1 103 Early Hints\r\n\r\n".repeat(17) + "HTTP/1.1 200 OK\r\n\r\n";
        assert_eq!(http::read_response(&mut Script(raw.into(), 100)), Err(Error::BadAnswer));
    }

    #[test]
    fn cross_origin_navigation_omits_strict_cookies() {
        let asked = std::cell::RefCell::new(Vec::new());
        let mut session = http::Session::<Site>::new(0);
        let target = Url::parse("https://b.pt/").unwrap();
        session.cookies.learn(&target, "a=private; Secure; SameSite=Strict", true);
        session.cookies.learn(&target, "b=lax; Secure", true);
        let open = |url: &Url, _| {
            let reply = if url.host == "a.pt" { "303 X\r\nLocation: https://b.pt/" } else { "200 OK" };
            Ok(Site { answer: Script(format!("HTTP/1.1 {reply}\r\n\r\n").into(), 100), asked: &asked })
        };
        http::send(Url::parse("https://a.pt/").unwrap(), None, &mut session, open).unwrap();
        assert!(asked.borrow()[1].contains("Cookie: b=lax\r\n"));
        assert!(!asked.borrow()[1].contains("private"));
    }

    #[test]
    fn a_slow_response_expires_even_when_data_arrives() {
        struct Slow;
        impl Stream for Slow {
            type Error = ();
            fn now_ms() -> u64 {
                static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                CLOCK.fetch_add(61_000, std::sync::atomic::Ordering::Relaxed)
            }
            fn read(&mut self, data: &mut [u8]) -> Result<usize, ()> {
                let message = b"HTTP/1.1 204 X\r\n\r\n";
                data[..message.len()].copy_from_slice(message);
                Ok(message.len())
            }
            fn write(&mut self, _: &[u8]) -> Result<(), ()> { Ok(()) }
        }
        assert_eq!(http::read_response(&mut Slow), Err(Error::Timeout));
    }

    #[test]
    fn forms_and_cookies() {
        let asked = std::cell::RefCell::new(Vec::new());
        let mut session = http::Session::<Site>::new(0);
        let mut ask = |url: &str, form: Option<&str>, answers: &[&str]| {
            asked.borrow_mut().clear();
            let mut answers = answers.iter();
            let open = |_: &Url, _| Ok(Site { answer: Script(format!("HTTP/1.1 {}\r\n\r\n", answers.next().unwrap()).into(), 100), asked: &asked });
            http::send(Url::parse(url).unwrap(), form, &mut session, open).unwrap();
            asked.borrow().clone()
        };
        // Depois de mandar um formulário, a página para onde se vai pede-se sem ele.
        let sent = ask("http://a.pt/x/entrar", Some("nome=rui"), &["302 Vai\r\nLocation: /x/dentro\r\nSet-Cookie: s=1; HttpOnly", "200 OK"]);
        assert!(sent[0].starts_with("POST /x/entrar ") && sent[0].ends_with("Content-Length: 8\r\n\r\nnome=rui"));
        assert!(sent[1].starts_with("GET /x/dentro ") && sent[1].contains("\r\nCookie: s=1\r\n") && sent[1].ends_with("\r\n\r\n"));
        let sent = ask("http://a.pt/", Some("a=b"), &["307 Vai\r\nLocation: /y", "200 OK"]);
        assert!(sent[1].starts_with("POST /y ") && sent[1].ends_with("a=b"));
        // Cada site só recebe o que é dele, e só na pasta certa.
        assert!(!ask("http://a.pt/xy", None, &["200 OK"])[0].contains("Cookie"));
        assert!(!ask("http://b.a.pt/x/", None, &["200 OK"])[0].contains("Cookie"));
        ask("https://b.a.pt/", None, &["200 OK\r\nSet-Cookie: d=2; Domain=.a.pt; Path=/; Secure\r\nSet-Cookie: mau=3; Domain=c.pt\r\nSet-Cookie: pt=4; Domain=pt"]);
        assert!(ask("https://a.pt/x/y", None, &["200 OK"])[0].contains("Cookie: s=1\r\n"));
        assert!(!ask("http://a.pt/", None, &["200 OK"])[0].contains("Cookie"));
        assert!(!ask("https://xa.pt/", None, &["200 OK"])[0].contains("Cookie"));
        ask("http://a.pt/x/sair", None, &["200 OK\r\nSet-Cookie: s=; Max-Age=0"]);
        assert!(!ask("http://a.pt/x/y", None, &["200 OK"])[0].contains("Cookie"));
    }

    #[test]
    fn connections_are_used_again() {
        let mut session = http::Session::<Script>::new(2);
        let mut opened = 0;
        // Cada ligação nova traz estas respostas, umas a seguir às outras.
        let mut ask = |session: &mut http::Session<Script>, url: &str, form: Option<&str>, answers: &str| {
            let before = opened;
            let open = |_: &Url, old: Option<Script>| {
                Ok(old.unwrap_or_else(|| {
                    opened += 1;
                    Script(answers.into(), 5)
                }))
            };
            let text = http::send(Url::parse(url).unwrap(), form, session, open).map(|(_, response)| response.text());
            (text, opened - before)
        };
        let page = |text: &str| format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{text}", text.len());
        let ok = |text: &str, opened: usize| (Ok(text.to_string()), opened);
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n0\r\nX: y\r\n\r\n";

        // O que chega já depois da resposta não é de confiança: outra ligação para a segunda.
        assert_eq!(ask(&mut session, "a.pt/1", None, &(page("um") + "x")), ok("um", 1));
        assert_eq!(ask(&mut session, "a.pt/2", None, &page("dois")), ok("dois", 1));
        // A ligação ficou, mas o servidor já não diz nada por lá: pede-se outra vez.
        assert_eq!(ask(&mut session, "a.pt/3", None, chunked), ok("ab", 1));
        // Sem tamanho, o fim da resposta é o fim da ligação.
        assert_eq!(ask(&mut session, "b.pt", None, "HTTP/1.1 200 OK\r\n\r\nfim"), ok("fim", 1));
        let closes = page("a").replace("OK", "OK\r\nConnection: Close");
        assert_eq!(ask(&mut session, "b.pt", None, &closes), ok("a", 1));

        // Uma ligação que ainda tem respostas para dar.
        struct Many(std::collections::VecDeque<String>, Script);
        impl Stream for Many {
            type Error = ();
            fn read(&mut self, data: &mut [u8]) -> Result<usize, ()> {
                self.1.read(data)
            }
            fn write(&mut self, _: &[u8]) -> Result<(), ()> {
                self.1 = Script(self.0.pop_front().unwrap_or_default().into(), 9);
                Ok(())
            }
        }
        let mut session = http::Session::<Many>::new(1);
        let mut opened = Vec::new();
        for (url, form, now) in [("a.pt/1", None, 0), ("a.pt/2", None, 9_000), ("https://a.pt/", None, 9_000), ("a.pt/3", None, 9_000), ("a.pt/4", Some("x=1"), 9_000), ("a.pt/5", None, 9_000), ("a.pt/6", None, 60_000)] {
            session.now = now;
            let open = |url: &Url, old: Option<Many>| {
                Ok(old.unwrap_or_else(|| {
                    opened.push(url.show());
                    Many((0..9).map(|number| page(&number.to_string())).collect(), Script(Vec::new(), 1))
                }))
            };
            http::send(Url::parse(url).unwrap(), form, &mut session, open).unwrap();
        }
        // Só cabe uma de cada vez, um formulário nunca aproveita e um minuto é de mais.
        assert_eq!(opened, ["http://a.pt/1", "https://a.pt/", "http://a.pt/3", "http://a.pt/4", "http://a.pt/6"]);
    }

    #[test]
    fn responses() {
        let answers: [(&str, Result<(u16, &str), Error<()>>); 9] = [
            ("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nola e mais", Ok((200, "ola"))),
            ("HTTP/1.0 404 Nao\n\nate ao fim", Ok((404, "ate ao fim"))),
            ("HTTP/1.1 100 Vai\r\n\r\nHTTP/1.1 200\r\nTransfer-Encoding: Chunked\r\n\r\n3;x=1\r\nola\r\nA\r\n0123456789\r\n0\r\n\r\n", Ok((200, "ola0123456789"))),
            ("HTTP/1.1 204 Nada\r\n\r\n", Ok((204, ""))),
            ("HTTP/1.1 200 OK\r\nContent-Length: 30\r\n\r\nola", Err(Error::BadAnswer)),
            ("HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\nola", Err(Error::TooBig)),
            ("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nola", Err(Error::BadAnswer)),
            ("SSH-2.0\r\n\r\n", Err(Error::BadAnswer)),
            ("", Err(Error::BadAnswer)),
        ];
        let mut random = Random(4);
        for (text, wanted) in answers {
            for size in [1, 2, 7, 5000] {
                let got = http::read_response(&mut Script(text.into(), size)).map(|response| (response.status, response.text()));
                assert_eq!(got, wanted.as_ref().map(|(status, text)| (*status, text.to_string())).map_err(|error| match error {
                    Error::TooBig => Error::TooBig,
                    _ => Error::BadAnswer,
                }));
            }
            for _ in 0..3000 {
                let mut bad = text.as_bytes().to_vec();
                if !bad.is_empty() {
                    let at = random.below(bad.len());
                    bad[at] = random.next() as u8;
                }
                let _ = http::read_response(&mut Script(bad, 1 + random.below(20)));
            }
        }
        // Mandar de um sítio para outro acaba sempre por parar.
        let moved = "HTTP/1.1 301 X\r\nLocation: /b\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(http::get("a.pt", |_| Ok(Script(moved.into(), 9))), Err(Error::Lost));
    }

    #[test]
    fn answers_arrive_in_pieces() {
        // Três linhas, com um `flush` depois de cada uma, como manda um servidor que responde aos poucos.
        let deflate = [74, 73, 44, 73, 180, 82, 40, 72, 204, 73, 44, 43, 74, 52, 80, 200, 207, 73, 132, 97, 46, 46, 0, 0, 0, 0, 255, 255, 74, 65, 150, 51, 68, 149, 3, 0, 0, 0, 255, 255, 66, 145, 51, 66, 149, 3, 0, 0, 0, 255, 255, 3, 0];
        let brotli = [139, 13, 128, 100, 97, 116, 97, 58, 32, 112, 97, 108, 97, 118, 114, 97, 48, 32, 111, 108, 97, 32, 111, 108, 97, 32, 111, 108, 97, 10, 10, 216, 0, 128, 95, 42, 134, 172, 148, 72, 38, 86, 40, 24, 216, 0, 128, 95, 66, 166, 130, 80, 34, 0, 48, 3];
        let whole: String = (0..3).map(|at| format!("data: palavra{at} ola ola ola\n\n")).collect();
        let mut inflater = super::picture::inflate::Inflater::default();
        let mut unpacker = super::faces::brotli::Unpacker::default();
        let (mut one, mut two) = (Vec::new(), Vec::new());
        for byte in deflate {
            inflater.push(&[byte]);
            inflater.pull(&mut one, 1 << 20).unwrap();
        }
        for byte in brotli {
            unpacker.push(&[byte]);
            unpacker.pull(&mut two, 1 << 20).unwrap();
        }
        assert_eq!((String::from_utf8(one).unwrap(), String::from_utf8(two).unwrap()), (whole.clone(), whole));
        assert!(inflater.is_done && unpacker.is_done);
        let text = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nola\r\n2;x\r\n!!\r\n0\r\n\r\n";
        for size in [1, 7, text.len()] {
            let (mut answer, mut body) = (http::Incoming::new(false), Vec::new());
            text.chunks(size).for_each(|part| answer.push(part, &mut body).unwrap());
            assert_eq!((answer.response.status, &body[..], answer.is_done, answer.is_reusable), (200, &b"ola!!"[..], true, true));
        }
    }

    #[test]
    fn cookies_keep_to_their_rules() {
        let url = Url::parse("https://a.exemplo.pt/x/y").unwrap();
        let mut jar = http::Cookies::default();
        jar.date = 1_800_000_000;
        for line in ["a=1; Path=/", "b=2; Path=/; SameSite=None; Secure", "c=3; SameSite=None", "d=4; Expires=Wed, 21 Oct 2015 07:28:00 GMT", "__Host-e=5; Path=/; Secure; Domain=exemplo.pt", "f=6; Max-Age=0"] {
            jar.learn(&url, line, true);
        }
        let mut session = http::Session::<()>::new(0);
        session.cookies = jar;
        let sent = |cross_site| String::from_utf8(http::Request { cross_site, ..Default::default() }.write(&url, &session)).unwrap();
        assert!(sent(false).contains("Cookie: a=1; b=2\r\n"), "{}", sent(false));
        assert!(sent(true).contains("Cookie: b=2\r\n"), "{}", sent(true));
    }
}

#[test]
fn programs_ask_before_leaving_home() {
    use rights::{Rights, Verdict::*, Wish::*};
    let none = String::new;
    let named = vec!["/fotos/a.png".to_string()];
    let mut game = Rights::built_in("vibe", "\"jogo.vibe\" /fotos/a.png", false, named.clone());
    // O primeiro ficheiro que o compilador lê é o próprio programa.
    assert_eq!(game.judge(Read("/jogos/jogo.vibe"), none), Yes);
    assert_eq!(game.who(), "/jogos/jogo.vibe");
    assert_eq!(game.judge(Read("/outra/coisas.vibe"), none), Yes);
    assert_eq!(game.judge(Read("/outra/segredo.txt"), none), Ask);
    game.stop_compiling();
    assert_eq!(game.judge(Read("/outra/coisas.vibe"), none), Ask);

    // Na pasta dele faz o que quiser, menos mudar programas.
    assert_eq!(game.judge(Write("/jogos/pontos.txt"), none), Yes);
    assert_eq!(game.judge(Write("/jogos/mapas/1.txt"), none), Yes);
    assert_eq!(game.judge(Write("/jogos/jogo.vibe"), none), Ask);
    assert_eq!(game.judge(Read("/jogos2/x"), none), Ask);
    // O que lhe deram, e só isso.
    assert_eq!(game.judge(Read("/fotos/a.png"), none), Yes);
    assert_eq!(game.judge(Read("/fotos/b.png"), none), Ask);

    // Uma resposta serve para a pasta, mas ler não é mudar.
    game.remember(Read("/fotos/b.png"), true);
    assert_eq!(game.judge(Read("/fotos/c.png"), none), Yes);
    assert_eq!(game.judge(Write("/fotos/c.png"), none), Ask);
    assert_eq!(game.judge(Read("/fotos/dentro/c.png"), none), Ask);

    // As respostas guardadas são de cada programa.
    let saved = |line: &'static str| move || line.to_string();
    assert_eq!(game.judge(Connect("a.pt"), saved("/jogos/jogo.vibe = ligar a.pt")), Yes);
    assert_eq!(game.judge(Connect("b.pt"), saved("/jogos/jogo.vibe = ligar a.pt")), Ask);
    assert_eq!(game.judge(Connect("a.pt"), saved("/jogos/outro.vibe = ligar a.pt")), Ask);
    assert_eq!(game.judge(Listen(80), saved("/jogos/jogo.vibe = tudo")), Yes);
    // Nem com tudo se mexe naquilo que guarda as respostas.
    for path in ["/permissoes.txt", "/certificados/meu.pem", "/definicoes.txt"] {
        assert_eq!(game.judge(Write(path), saved("/jogos/jogo.vibe = tudo")), No);
    }

    // Quem insiste depois de três negas já nem pergunta.
    game.remember(Connect("a.pt"), false);
    assert_eq!(game.judge(Connect("a.pt"), none), No);
    assert_eq!(game.judge(Connect("b.pt"), none), Ask);
    game.remember(Connect("b.pt"), false);
    game.remember(Connect("c.pt"), false);
    assert_eq!(game.judge(Connect("d.pt"), none), No);

    // Na raiz, só os ficheiros soltos são da pasta dele.
    let mut loose = Rights::stranger("/solto", Vec::new());
    assert_eq!(loose.judge(Write("/notas.txt"), none), Yes);
    assert_eq!(loose.judge(Read("/fotos/a.png"), none), Ask);
    assert_eq!(loose.judge(Read("/permissoes.txt"), none), Ask);
    assert_eq!(loose.judge(Write("/permissoes.txt"), none), No);
    // O que os sites guardam também é só do navegador.
    assert_eq!(loose.judge(Read("/sites/https+a.pt.txt"), none), Ask);
    assert_eq!(loose.judge(Write("/sites/https+a.pt.txt"), none), No);
    assert_eq!(loose.line(Listen(80)).unwrap(), "/solto = atender 80");
    assert_eq!(Rights::stranger("/a = tudo", Vec::new()).line(Listen(80)), None);
    assert_eq!(loose.line(Connect("a\n/x = tudo")), None);

    // Os que vêm com o sistema só fazem o que lhes compete.
    let mut browser = Rights::built_in("navegador", "", false, Vec::new());
    assert_eq!(browser.judge(Write("/transferencias/a.zip"), none), Yes);
    assert_eq!(browser.judge(Write("/transferencias2/a.zip"), none), No);
    assert_eq!(browser.judge(Write("/sites/https+a.pt.txt"), none), Yes);
    assert_eq!(browser.judge(Write("/jogos/jogo.vibe"), none), No);
    let mut checker = Rights::built_in("vibe", "x", true, Vec::new());
    assert_eq!(checker.judge(Connect("a.pt"), none), No);
    assert_eq!(Rights::built_in("vibe", "", false, Vec::new()).judge(Connect("a.pt"), none), Yes);
}

#[test]
fn the_hour_follows_the_country() {
    let show = |zone: usize, seconds: u64| calendar::Date(calendar::ZONES[zone].local(seconds)).to_string();
    // A hora de verão de 2026 vai de 29 de março a 25 de outubro, à uma de UTC.
    assert_eq!(show(0, 1_774_745_999), "29/03/2026 00:59:59");
    assert_eq!(show(0, 1_774_746_000), "29/03/2026 02:00:00");
    assert_eq!(show(0, 1_792_889_999), "25/10/2026 01:59:59");
    assert_eq!(show(0, 1_792_890_000), "25/10/2026 01:00:00");
    assert_eq!(show(2, 1_782_864_000), "01/07/2026 02:00:00");
    assert_eq!(show(6, 1_782_864_000), "30/06/2026 21:00:00");
    // 2024: o mês acaba num domingo, 31 de março.
    assert_eq!(show(0, 1_711_846_799), "31/03/2024 00:59:59");
    assert_eq!(show(0, 1_711_846_800), "31/03/2024 02:00:00");
}

#[test]
fn names_lead_to_where_they_were_written() {
    let text = "use \"sons.vibe\"\nstruct Bola { x: int }\nlet n = 1\nfn anda(b: Bola, n: int) -> int {\n    let m = n\n    for i, x in lista { m += i }\n    return m + total\n}\nlet total = anda(b, n)\nif n == 1 { let dentro = 2 }\nprint(dentro, len(b), toca)";
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let find = |line: usize, column: usize| match completion::definition(&lines, line, column) {
        Some(completion::Definition::Here(line, column)) => format!("{line}:{column}"),
        Some(completion::Definition::Elsewhere(name, files)) => format!("{name} {files:?}"),
        None => "nada".to_string(),
    };
    assert_eq!(find(4, 12), "3:17"); // O n que a função recebe esconde o de fora.
    assert_eq!(find(5, 24), "4:8");
    assert_eq!(find(5, 29), "5:8");
    assert_eq!(find(6, 17), "8:4");
    assert_eq!(find(8, 14), "3:3");
    assert_eq!(find(8, 20), "2:4");
    assert_eq!(find(3, 12), "1:7");
    assert_eq!(find(10, 8), "9:16");
    assert_eq!(find(10, 24), "toca [\"sons.vibe\"]");
    assert_eq!(find(1, 12), "nada");
}

/// O código que está dentro das notas que vêm com o sistema, para carregar em Correr.
#[test]
fn notes_have_programs_that_work() {
    let mut count = 0;
    for note in [include_str!("../programs/exemplos/bem-vindo.md"), include_str!("../programs/exemplos/aprender.md")] {
        for code in note.split("```vibe\n").skip(1) {
            let (code, _) = code.split_once("```").unwrap();
            if let Err(mistake) = vibe::compile(code) {
                panic!("linha {}: {}\n{code}", mistake.line, mistake.text);
            }
            count += 1;
        }
    }
    assert_eq!(count, 9);
    let note = include_str!("../programs/exemplos/aprender-assembly.md");
    let codes: Vec<_> = note.split("```asm\n").skip(1).map(|code| code.split_once("```").unwrap().0).collect();
    assert_eq!(codes.len(), 5);
    for code in codes.into_iter().chain([include_str!("../programs/exemplos/ola.s"), include_str!("../programs/exemplos/bola.s"), include_str!("../programs/exemplos/raquete.s"), include_str!("../programs/exemplos/fogo.s")]) {
        if let Err(mistake) = asm::assemble(code) {
            panic!("linha {}: {}\n{code}", mistake.line, mistake.text);
        }
    }
}

#[test]
fn assembler_places_everything() {
    let made = asm::assemble(
        "// nada\n.equ TAM, 4*3\n.data\nnome: .asciz \"Zé\"\n.balign 8\ntabela: .quad nome, fim - nome, espaco\nfim:\n.bss\nespaco: .space 100\n\
         .text\nnop\nmain: ldr x0, =nome; ldr x1, =TAM\n1: b.ne 1b\nldr x2, =0x123456789\nmov x8, #WRITE\nret",
    )
    .unwrap();
    let data = abi::LOADED + 4096;
    assert_eq!((made.entry, made.data_address(), made.places.len()), (abi::LOADED + 4, data, 7));
    assert_eq!(made.places[1..4], [(1, 12), (2, 12), (3, 13)]);
    assert_eq!(&made.data[..8], b"Z\xc3\xa9\0\0\0\0\0");
    let long = |bytes: &[u8], at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    // Os zeros vêm a seguir aos dados, num múltiplo de 16.
    assert_eq!([long(&made.data, 8), long(&made.data, 16), long(&made.data, 24)], [data, 32, data + 32]);
    assert_eq!(made.empty, 100);
    // As constantes grandes ficam a seguir ao código, uma vez cada.
    assert_eq!([long(&made.text, 32), long(&made.text, 40), made.text.len() as u64], [data, 0x1_2345_6789, 48]);

    let file = asm::image::build(&made);
    let program = elf::parse(&file).unwrap();
    let [code, rest] = &program.segments[..] else { panic!("{program:?}") };
    assert_eq!((code.address as u64, code.writable, code.executable, code.data.starts_with(&made.text)), (abi::LOADED, false, true, true));
    assert_eq!((rest.address as u64, rest.writable, rest.executable, rest.data, rest.size), (data, true, false, &made.data[..], 132));
    // A entrada é o que chama o programa, e o bl dela vai dar a main.
    let at = program.entry - abi::LOADED as usize + 4;
    let call = u32::from_le_bytes(code.data[at..at + 4].try_into().unwrap());
    let distance = i64::from((call << 6) as i32 >> 6) * 4;
    assert_eq!((call >> 26, (abi::LOADED as i64 + at as i64 + distance) as u64), (0x25, made.entry));
}

#[test]
fn assembler_joins_files() {
    let mut names = Vec::new();
    let mut read = |name: &str| match name {
        "/jogos/uteis/som.s" => Ok(b".include \"nada.s\"\n.macro toca\nsoma x0\n.endm\n".to_vec()),
        "/jogos/uteis/nada.s" => Ok(b"nop\nnop".to_vec()),
        "/jogos/uteis/cores.bin" => Ok(vec![1, 2, 3, 4, 5]),
        _ => Err(String::from("não existe")),
    };
    let mut assemble = |source: &str| {
        names.clear();
        let made = asm::assembler::assemble("/jogos/a.s", source, &[], 0, &mut names, &mut read);
        made.map_err(|mistake| asm::places::whereabouts(&names, mistake.line) + &mistake.text)
    };
    let made = assemble("nop\n.include \"uteis/som.s\"\nnop\n.data\n.incbin \"uteis/cores.bin\", 1, 3").unwrap();
    // Cada linha sabe de que ficheiro é.
    assert_eq!(made.places, [(0, 1), (1, 2 << 20 | 1), (2, 2 << 20 | 2), (3, 3)]);
    assert_eq!(made.data, [2, 3, 4]);
    let wrong = assemble(".include \"uteis/som.s\"\n\ntoca").unwrap_err();
    assert_eq!(wrong, "/jogos/a.s, linha 3: não conheço a instrução soma (/jogos/uteis/som.s, linha 3, dentro de toca)");
}

#[test]
fn assembler_explains_mistakes() {
    let wrong = |source: &str| {
        let mistake = asm::assemble(source).err().unwrap_or_else(|| panic!("aceitou {source}"));
        (mistake.line, mistake.text)
    };
    for (source, line, part) in [
        ("nop\nadicionar x0, x1", 2, "não conheço a instrução adicionar"),
        ("moov x0, #1", 1, "Querias mov?"),
        ("ldr x0, =nada", 1, "não encontro nada"),
        ("mov x31, #1", 1, "não há registo x31"),
        ("add x0, w1, #1", 1, "mesmo tamanho"),
        ("a: nop\na: nop", 2, "já há outro a"),
        ("x3: nop", 1, "é um registo"),
        (".data\nmov x0, #1", 2, "falta .text"),
        (".bss\n.quad 1", 2, "zeros"),
        ("nop\nb 1f", 2, "daqui para baixo"),
        (".byte 300", 1, "não cabe"),
        (".quad 1 / 0", 1, "dividir por zero"),
        (".ascii \"olá", 1, "aspas"),
        ("/* nunca acaba\nnop", 1, "*/"),
        (".space -1", 1, "negativo"),
        (".space 1 << 40", 1, "grande demais"),
        (".macro a", 1, "falta o .endm"),
        (".macro a x:req\nnop\n.endm\na", 4, "falta dizer x a a"),
        (".macro a x\nnop\n.endm\na 1, 2", 4, "só leva um valor"),
        // O erro está na linha onde se usou a macro, e diz de onde vem.
        (".macro a x\nnop\nmov x0, \\x\n.endm\nnop\na #99999999", 6, "(linha 3, dentro de a)"),
        (".macro a\nb outro\n.endm\na", 4, "não encontro outro (linha 2, dentro de a)"),
        (".macro a\nfim: nop\n.endm\na\na", 5, "já há outro fim. Numa macro usa 1:"),
        (".macro a\na\n.endm\nnop\na", 5, "nunca mais acaba"),
        (".rept 1 << 40\n.endr", 1, "repetições a mais"),
        (".if 1\nnop", 1, "falta o .endif"),
        ("nop\n.endif", 2, "está a mais"),
        ("a = 1\na: nop", 2, "já há outro a"),
        ("nop\n.include \"b.s\"", 2, "não consegui ler b.s: b.s?"),
    ] {
        let (at, text) = wrong(source);
        assert!(at == line && text.contains(part), "{source:?}: linha {at}: {text}");
    }
}

/// O que lá estiver escrito nunca o faz rebentar.
#[test]
fn assembler_survives_garbage() {
    let source = concat!(include_str!("../programs/exemplos/bola.s"), include_str!("asm/dados.s"), include_str!("asm/macros.s"));
    let pieces = ["x0", "x31", "[", "]", "!", "#", "-", "~", "(", ")", "=", ",", ":", "1f", "0b", ".", "9999999999999999999999", "0x", "'", "'\\", "\"", "\\", "lsl", "sp", ".quad", ".balign", ".space", ".equ", "<<", "/", "%", "/*", "é", ";", "\n", "\0", "1:", "v0", "d0", "1e999", ".double", ".macro", ".endm", ".rept", ".endr", ".if", ".else", ".endif", ".irp", "\\@", "\\x", ".req", ".set"];
    let mut dice = Random(7);
    for _ in 0..20_000 {
        let mut letters: Vec<char> = source.lines().nth(dice.below(source.lines().count())).unwrap().chars().collect();
        for _ in 0..1 + dice.below(3) {
            let at = dice.below(letters.len() + 1);
            match dice.below(3) {
                0 => letters.truncate(at),
                1 if at < letters.len() => drop(letters.remove(at)),
                _ => drop(letters.splice(at..at, format!(" {} ", pieces[dice.below(pieces.len())]).chars())),
            }
        }
        let _ = asm::assemble(&letters.into_iter().collect::<String>());
        // E um programa inteiro com uma linha estragada.
        if dice.below(20) == 0 {
            let mut lines: Vec<&str> = source.lines().collect();
            let (from, to) = (dice.below(lines.len()), dice.below(lines.len()));
            lines.swap(from, to);
            lines.truncate(dice.below(lines.len()));
            let _ = asm::assemble(&lines.join("\n"));
        }
    }
    // Uma conta com parênteses a mais não pode encher a pilha.
    let deep = format!(".quad {}1{}", "(".repeat(100_000), ")".repeat(100_000));
    assert!(asm::assemble(&deep).is_err());
    assert!(asm::assemble(&format!(".quad {}1", "-".repeat(100_000))).is_err());
}

/// As instruções de um programa que começa em zero.
fn words(source: &str) -> Vec<u32> {
    let made = asm::assembler::assemble("a.s", source, &[], 0, &mut Vec::new(), &mut |_| Err(String::new())).unwrap();
    made.text.as_chunks::<4>().0.iter().map(|bytes| u32::from_le_bytes(*bytes)).collect()
}

#[test]
fn a_step_goes_where_the_instruction_goes() {
    const Z: u64 = 1 << 30;
    const N: u64 = 1 << 31;
    const C: u64 = 1 << 29;
    let x: Vec<u64> = (0..31).map(|index| index * 0x100).collect();
    // Sempre a partir da terceira instrução; `cima` fica em 0 e `baixo` em 16.
    let to = |line: &str, spsr: u64| {
        let word = words(&format!("cima: nop\nnop\n{line}\nnop\nbaixo: nop"))[2];
        let next = step::next(8, word, &x, spsr);
        (next.to, next.back)
    };
    for (line, spsr, wanted) in [
        ("add x0, x1, x2", 0, 12),
        ("svc #0", 0, 12),
        ("ldr x0, [x1]", 0, 12),
        ("b cima", 0, 0),
        ("b baixo", 0, 16),
        ("br x3", 0, 0x300),
        ("ret", 0, 0x1e00),
        ("ret x2", 0, 0x200),
        ("b.eq cima", Z, 0),
        ("b.eq cima", 0, 12),
        ("b.ne baixo", 0, 16),
        ("b.lt baixo", N, 16),
        ("b.ge baixo", N, 12),
        ("b.gt baixo", Z, 12),
        ("b.le cima", Z, 0),
        ("b.hi baixo", C, 16),
        ("b.hi baixo", C | Z, 12),
        ("b.lo baixo", C, 12),
        ("cbz x0, cima", 0, 0),
        ("cbz x1, cima", 0, 12),
        ("cbz xzr, cima", 0, 0),
        ("cbnz w1, baixo", 0, 16),
        ("cbnz x0, baixo", 0, 12),
        ("tbz x1, #8, baixo", 0, 12),
        ("tbz x1, #40, baixo", 0, 16),
        ("tbnz x1, #8, cima", 0, 0),
    ] {
        assert_eq!(to(line, spsr), (wanted, None), "{line}");
    }
    assert_eq!(to("bl cima", 0), (0, Some(12)));
    assert_eq!(to("blr x4", 0), (0x400, Some(12)));
    let high = words("cbz w0, fim\ncbz x0, fim\nfim: nop");
    assert_eq!(step::next(0, high[0], &[1 << 32], 0).to, 8);
    assert_eq!(step::next(4, high[1], &[1 << 32], 0).to, 8);
}

#[test]
fn a_step_does_not_break_an_exclusive_pair() {
    let code = words("tenta: ldxr x1, [x0]\ncmp x1, x2\nb.ne sai\ncbz x1, tenta\nstxr w3, x2, [x0]\ncbnz w3, tenta\nsai: ret");
    let read = |at: u64| code.get(at as usize / 4).copied();
    let mut exits = step::past_exclusive(0, read).unwrap();
    exits.sort_unstable();
    assert_eq!(exits, [20, 24]);
    assert_eq!(step::past_exclusive(4, read), None);
    // Sem um `stxr` à vista não há nada a proteger.
    assert_eq!(step::past_exclusive(0, |at| read(at).filter(|_| at < 16)), None);
}

#[test]
fn what_registers_mean() {
    assert_eq!(registers::pointed("Olá, mundo\n\0".as_bytes()), "“Olá, mundo”");
    assert_eq!(registers::pointed(&[42, 0, 0, 0, 0, 0, 0, 0, 9]), "→ 42");
    assert_eq!(registers::pointed(&[b'a', 0xff]), "");
    let mut vectors = [0u128; 32];
    (vectors[0], vectors[9]) = (u128::from(1.5f64.to_bits()), u128::from(0.25f32.to_bits()));
    assert_eq!(registers::fractions(&vectors), [("d0".into(), "1.5".into()), ("s9".into(), "0.25".into())]);
    // Os vetores mostram-se com a forma em que fazem mais sentido.
    let shown = |bytes: &[u8]| {
        let mut vector = [0; 16];
        vector[..bytes.len()].copy_from_slice(bytes);
        registers::fractions(&[u128::from_le_bytes(vector)]).into_iter().map(|(name, value)| name + " " + &value).collect::<String>()
    };
    let bytes = |words: &[u32]| words.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>();
    let floats = |values: &[f32]| bytes(&values.iter().map(|value| value.to_bits()).collect::<Vec<_>>());
    assert_eq!(shown(&floats(&[1.5, -2.0, 0.0, 100.25])), "v0.4s 1.5 -2 0 100.25");
    assert_eq!(shown(&floats(&[0.5; 4])), "v0.4s 4 × 0.5");
    assert_eq!(shown(&floats(&[0.5, 3.0])), "v0.2s 0.5 3");
    assert_eq!(shown(&bytes(&[1, 2, u32::MAX, 0])), "v0.4s 1 2 -1 0");
    assert_eq!(shown(&bytes(&[u32::MAX; 4])), "v0.4s 4 × -1");
    assert_eq!(shown(&bytes(&[10])), "s0 10");
    assert_eq!(shown(&[2.5f64.to_le_bytes(), (-1.0f64).to_le_bytes()].concat()), "v0.2d 2.5 -1");
    assert_eq!(shown(&[1i16, 2, 3, 4, 5, 6, 7, -8].iter().flat_map(|lane| lane.to_le_bytes()).collect::<Vec<_>>()), "v0.8h 1 2 3 4 5 6 7 -8");
    assert_eq!(shown(&bytes(&[0xff10_131c; 4])), "v0.4s 4 × ff10131c");
    let lines = ["bola .req x19  // a bola", "pontos .req x25// quantos", "mov bola, #1", ""].map(String::from);
    assert_eq!(registers::aliases(&lines), [("x19", "bola"), ("x25", "pontos")]);
    assert_eq!(step::compared(0b0110 << 28), ("ZC", "igual"));
    assert_eq!(step::compared(0b1000 << 28), ("N", "menor"));
    assert_eq!(step::compared(0b1001 << 28), ("NV", "maior"));
}

#[test]
fn registers_are_easy_to_read() {
    let mut x = [0; 32];
    (x[0], x[3], x[19], x[30], x[31]) = (5, u64::MAX, 0x44_0000_1000, 0x44_0000_0008, 9);
    let list = registers::list(&x, 0x7f_ffff_e000);
    assert_eq!(registers::line(&list), "x0 5  x3 -1  x19 0x4400001000");
    assert_eq!(registers::table(&list), "  x0  5               x3  -1              x19 0x4400001000\n  x30 0x4400000008    sp  0x7fffffe000\n");
    assert_eq!(registers::line(&registers::list(&[0; 32], 16)), "tudo a zeros");
}

#[test]
fn programs_go_on_after_a_change() {
    use vibe::parser::{Program, StatementKind};
    let parse = |source: &str| vibe::sources::Sources::default().gather("a.vibe", source, &mut |_| Err(String::new())).ok().unwrap();
    // O que se faz antes do ciclo: `+` é outra vez, `=` fica como estava.
    let shape = |program: &Program| {
        let one = |statement: &vibe::parser::Statement| match &statement.kind {
            StatementKind::Let(name, ..) => format!("+{name} "),
            StatementKind::Kept(inside) => match &inside.kind {
                StatementKind::Let(name, ..) => format!("={name} "),
                _ => "?".into(),
            },
            StatementKind::While(..) | StatementKind::Loop(_) => "ciclo ".into(),
            _ => "faz ".into(),
        };
        program.main.iter().map(one).collect::<String>()
    };
    let old = "let LADO = 20\nlet meio = LADO / 2\nlet vidas = 3\nlet bolas: [int] = []\nlet passo = 1\nlet agora = time()\nwindow(\"a\", 90, 90)\nfor i in 0..3 { bolas.push(i) }\nwhile frame(16) {\nvidas -= passo\n}\nprint(vidas)";
    let go = |new: &str| {
        let (program, kept) = vibe::reload::resume(&parse(old), 9, parse(new))?;
        if let Err(mistake) = vibe::compiler::compile(&program) {
            panic!("linha {}: {}", mistake.line, mistake.text);
        }
        Some((shape(&program), kept.join(" ")))
    };
    assert_eq!(go(old).unwrap(), ("+LADO +meio =vidas =bolas +passo =agora ciclo faz ".into(), "vidas bolas agora".into()));
    // Uma constante muda as que dependem dela; o que já ia a meio não volta ao princípio.
    let new = old.replace("LADO = 20", "LADO = 30").replace("let vidas = 3", "\n\nlet nova = 1.5\nlet vidas  =  3");
    assert_eq!(go(&new).unwrap().0, "+LADO +meio +nova =vidas =bolas +passo =agora ciclo faz ");
    assert_eq!(go(&old.replace("vidas = 3", "vidas = 9")).unwrap().0, "+LADO +meio +vidas =bolas +passo =agora ciclo faz ");
    // Sem o ciclo não há por onde continuar, e a meio de outra coisa também não.
    assert!(go(&old.replace("frame(16)", "true")).is_none());
    assert!(vibe::reload::resume(&parse(old), 8, parse(old)).is_none());
}

#[test]
fn the_editor_guesses() {
    // Todas as funções da linguagem têm uma explicação, e não há explicações a mais.
    let mut known: Vec<&str> = vibe::builtins::BUILTINS.iter().map(|function| function.name).filter(|name| !name.starts_with('@')).collect();
    known.extend(["print", "write"]);
    known.extend(vibe::parser::ARROW_CALLS);
    known.sort();
    known.dedup();
    assert_eq!(completion::FUNCTIONS.iter().map(|(name, _)| *name).collect::<Vec<_>>(), known);

    let program = |text: &str| text.lines().map(String::from).collect::<Vec<_>>();
    let words = |text: &str, line: usize, column: usize| {
        completion::suggest(&program(text), line, column).into_iter().map(|found| found.word + &found.usage).collect::<Vec<_>>()
    };
    let text = "let pontos = 1\nlet pontaria = 2 # pontes\nfn ponta(a: int) -> int { return \"ponto\" }\npon";
    // Primeiro os mais perto, sem comentários nem textos.
    assert_eq!(words(text, 3, 3), ["ponta(a: int) -> int", "pontaria", "pontos"]);
    assert_eq!(words("wi", 0, 2), ["width()", "window(título, largura, altura)"]);
    assert_eq!(words("w", 0, 1), [""; 0]);
    assert_eq!(words("ret", 0, 3), ["return"]);
    assert_eq!(words("print(\"wi", 0, 9), [""; 0]);
    assert_eq!(words("# wi", 0, 4), [""; 0]);
    assert_eq!(words("frame", 0, 5), [""; 0]);
    // A meio de uma linha com acentos.
    assert_eq!(words("é wi é", 0, 4).len(), 2);

    let inside = |text: &str| completion::enclosing(&program(text), 0, text.chars().count());
    assert_eq!(inside("rect(1, ").unwrap(), "rect(x, y, largura, altura, cor)");
    assert_eq!(inside("rect(1, (2 + ").unwrap(), "rect(x, y, largura, altura, cor)");
    assert_eq!(inside("rect(1, abs(").unwrap(), "abs(número)");
    assert_eq!(inside("rect(1, abs(3), \"a)").unwrap(), "rect(x, y, largura, altura, cor)");
    assert_eq!(inside("rect(1, 2)"), None);
    assert_eq!(inside("nada("), None);
}

/// O que o Editor diz da última linha deste programa.
fn explained(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let included: Vec<String> = include_str!("../programs/exemplos/ajuda.s").lines().map(String::from).collect();
    assembly::explain(assembly::Program { lines: &lines, included: &included }, lines.len() - 1).unwrap_or_default()
}

#[test]
fn the_editor_explains_assembly() {
    // Todas as instruções têm uma explicação, e nenhuma fica com buracos.
    for (name, example, _) in assembly::instructions::INSTRUCTIONS {
        let text = explained(&format!("{name} {example}"));
        assert!(!text.is_empty() && !text.contains(['{', '}', '#', '[']), "{name} {example}: {text}");
    }
    // E as dos vetores, que também se montam todas como está no exemplo.
    for (name, example, _) in assembly::instructions::VECTORS {
        let text = explained(&format!("{name} {example}"));
        assert!(!text.is_empty() && !["{", "}", "#", ".4s", ".16b"].iter().any(|part| text.contains(part)), "{name} {example}: {text}");
        assert!(asm::assemble(&format!("main: {name} {example}\n")).is_ok(), "{name} {example}");
    }
    // Os exemplos das ordens também se montam, e cada nome está cá uma vez.
    for (names, example, _) in assembly::DIRECTIVES {
        for name in names.split(' ') {
            let text = explained(&format!("{name} {example}"));
            assert!(!text.is_empty() && !text.contains(['{', '}']), "{name} {example}: {text}");
        }
    }
    let known = |name: &str| assembly::DIRECTIVES.iter().any(|(names, ..)| names.split(' ').any(|other| other == name));
    for (before, name, after) in [("", ".text", ""), ("", ".data", ".byte 1"), (".macro m", ".endm", ""), (".rept 2", ".endr", ""), (".if 1", ".endif", "")] {
        assert!(known(name));
        assert!(asm::assemble(&format!("main: ret\n{before}\n{name}\n{after}\n")).is_ok(), "{name}");
    }

    for (program, wanted) in [
        ("conta: add x19, x19, #1  // soma", "x19 = x19 + 1"),
        ("cmp x19, #5\nb.le conta", "se x19 <= 5, salta para conta"),
        ("cmp x19, x2, lsl #3\nmov x0, #1\nblo 1f", "se x19 < x2 × 8 (sem sinal), salta para o 1 mais abaixo"),
        // O registo já não tem o que se comparou, ou pode ter-se chegado aqui por outro lado.
        ("cmp x0, #5\nmov w0, #1\nb.eq 1b", "se eram iguais, salta para o 1 mais acima"),
        ("cmp x0, #5\n1: b.eq fim", "se eram iguais, salta para fim"),
        ("cmp x0, #5\nbl outra\nb.eq fim", "se eram iguais, salta para fim"),
        ("cmp x0, #5\nb.eq a\nb.gt fim", "se x0 > 5, salta para fim"),
        ("subs x1, x1, #1\nb.ne volta", "se x1 != 0, salta para volta"),
        ("adds x1, x1, x2\nb.cs volta", "se a soma não coube em x1, salta para volta"),
        ("tst x1, #4\nb.ne fim", "se x1 e 4 tiverem bits em comum, salta para fim"),
        ("fcmp d0, #0.0\ncset w0, ls", "w0 = 1 se d0 <= 0.0; senão, 0"),
        ("cmp x0, #EVENT_LIFT\ncsel mexe, xzr, mexe, eq", "mexe = xzr se x0 == EVENT_LIFT; senão, mexe"),
        ("mov x0, sp", "x0 = sp"),
        ("mov x0, #(LARGURA - 80) / 2", "x0 = (LARGURA - 80) / 2"),
        ("movk x0, #0x12, lsl #16", "muda só 16 bits de x0, a partir do bit 16, para 0x12"),
        ("sub x0, x1, #LARGURA - 80", "x0 = x1 - (LARGURA - 80)"),
        ("add x0, x1, w2, sxtw #2", "x0 = x1 + (w2 × 4)"),
        ("and x0, x0, #0xff", "x0 = o byte de baixo de x0"),
        ("lsl x0, x1, #3", "x0 = x1 × 8"),
        ("udiv x5, x0, x4\nmsub x6, x5, x4, x0", "x6 = o resto de x0 ÷ x4"),
        ("msub x6, x5, x4, x0", "x6 = x0 - x5 × x4"),
        ("ldr x0, =mensagem\nmensagem: .ascii \"a\"\nldr x0, =mensagem", "x0 = o sítio onde está mensagem"),
        ("ldr x0, =0xffffff", "x0 = 0xffffff"),
        ("ldrb w0, [x1], #1", "w0 = o que está em x1 (1 byte), e depois soma 1 a x1"),
        ("strb w6, [x2, #-1]!", "guarda w6 em x2 - 1 (1 byte), e x2 passa a ser esse sítio"),
        ("ldr x0, [x1, x2, lsl #3]", "x0 = o que está em x1 + x2 × 8 (8 bytes)"),
        ("cor .req w3\nstr cor, [sp, #16]", "guarda cor em sp + 16 (4 bytes)"),
        ("stp x29, x30, [sp, #-16]!", "põe x29 e x30 na pilha"),
        ("ldp x29, x30, [sp], #16", "tira x29 e x30 da pilha"),
        ("mov x8, #SLEEP\nmov x0, #5\nsvc #0", "pede ao vibeOS sleep(milissegundos)"),
        ("svc #0", "pede ao vibeOS a coisa que tem o número que está em x8"),
        ("// Põe a bola no meio. Não mexe\n// em mais nada.\nmeio: ret\nbl meio", "chama meio: Põe a bola no meio"),
        ("bl longe", "chama longe, que volta para aqui no fim"),
        ("espera 16", "espera: fica parado estes milésimos de segundo"),
        ("bola_x .req x19", "bola_x passa a ser outro nome para x19"),
        (".equ tamanho, . - mensagem", "tamanho = quantos bytes vão de mensagem até aqui"),
        (".equ CHAO, ALTURA - 40", "CHAO passa a querer dizer ALTURA - 40"),
        (".include \"ajuda.s\"", "junta aqui o ficheiro ajuda.s"),
        ("// add x0, x0, #1", ""),
        ("add v0.4s, v1.4s, v2.4s", "4 de uma vez: v0 = v1 + v2"),
        ("cores .req v3\nfmla cores.2d, v1.2d, v2.d[1]", "2 de uma vez: cores = cores + v1 × v2[1]"),
        ("smull2 v0.4s, v1.8h, v2.8h", "4 de uma vez: v0 = v1 × v2, com o dobro do tamanho, com sinal, com a metade de cima do registo"),
        ("addv s0, v1.4s", "s0 = a soma de todos os números de v1"),
        ("ld4 {v0.16b-v3.16b}, [x1], #64", "separa por v0 a v3 o que está em x1, um número para cada registo à vez, e depois soma 64 a x1"),
        ("st1 {v0.s}[2], [x1]", "guarda v0, lugar 2 em x1"),
        ("ldr q0, [x1, #16]", "q0 = o que está em x1 + 16 (16 bytes)"),
        ("mov v0.s[1], w3", "v0[1] = w3"),
        // A meio de escrever não se inventa nada.
        ("add x0, ", ""),
        ("ldr", ""),
        ("nada x0", ""),
    ] {
        assert_eq!(explained(program), wanted, "{program}");
    }
    // Nos programas que vêm com o vibeOS explica-se tudo.
    let ola = include_str!("../programs/exemplos/ola.s");
    let raquete = include_str!("../programs/exemplos/raquete.s");
    for text in [ola, raquete, include_str!("../programs/exemplos/bola.s"), include_str!("../programs/exemplos/fogo.s")] {
        let lines: Vec<String> = text.lines().map(String::from).collect();
        let included: Vec<String> = include_str!("../programs/exemplos/ajuda.s").lines().map(String::from).collect();
        for (at, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap().trim();
            let is_silent = assembly::explain(assembly::Program { lines: &lines, included: &included }, at).is_none();
            assert_eq!(is_silent, code.is_empty() || code.ends_with(':') && !code.contains(' '), "{line}");
        }
    }
}

#[test]
fn the_editor_guesses_assembly() {
    let included: Vec<String> = include_str!("../programs/exemplos/ajuda.s").lines().map(String::from).collect();
    let words = |text: &str| {
        let lines: Vec<String> = text.lines().map(String::from).collect();
        let (at, column) = (lines.len() - 1, lines[lines.len() - 1].chars().count());
        let found = assembly::suggest(assembly::Program { lines: &lines, included: &included }, at, column);
        found.into_iter().map(|found| found.word + &found.usage).collect::<Vec<_>>()
    };
    let names = |text: &str| words(text).iter().map(|word| word.split("  ").next().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(words("volta: cb"), ["cbz  x0, nome   se x0 for 0, salta para nome", "cbnz  x0, nome   se x0 não for 0, salta para nome"]);
    // As mais usadas primeiro.
    assert_eq!(names("ld")[..3], ["ldr", "ldp", "ldrb"]);
    assert_eq!(names("b.l"), ["b.lt", "b.le", "b.lo", "b.ls"]);
    assert_eq!(names("cset x0, l"), ["lt", "le", "lo", "ls"]);
    assert_eq!(words(".asc"), [".ascii  \"Olá\"   põe este texto na memória", ".asciz  \"Olá\"   põe este texto na memória, com um zero no fim"]);
    assert_eq!(words("esp"), ["espera  fica parado estes milésimos de segundo"]);
    assert_eq!(words("mov x8, #SLE"), ["SLEEP  sleep(milissegundos)"]);
    let program = "bola_x .req x19\n.equ bola_r, 9\n// Mexe a bola.\nbola_anda: ret\n";
    assert_eq!(words(&format!("{program}add x0, bo")), ["bola_anda  Mexe a bola", "bola_r  = 9", "bola_x  = x19"]);
    // Para saltar, só servem sítios.
    assert_eq!(names(&format!("{program}bl bo")), ["bola_anda"]);
    // Nada em comentários, em textos, em números nem no que já está inteiro.
    for quiet in ["// ld", ".ascii \"ld", "mov x0, #0b", "mov", "x", "add x0, x", ""] {
        assert_eq!(names(&format!("\n{quiet}")), [""; 0], "{quiet}");
    }

    let find = |text: &str, line: usize, column: usize| {
        let lines: Vec<String> = text.lines().map(String::from).collect();
        match assembly::definition(&lines, line, column) {
            Some(completion::Definition::Here(line, column)) => format!("{line}:{column}"),
            Some(completion::Definition::Elsewhere(name, files)) => format!("{name} {files:?}"),
            None => String::new(),
        }
    };
    let text = ".include \"ajuda.s\"\npontos .req x25\n .equ TOPO, 4\n1: add pontos, pontos, #TOPO\nb 1b\nb fim\nb 1f\n1: espera 16\nfim: ret";
    assert_eq!(find(text, 3, 10), "1:0");
    assert_eq!(find(text, 3, 26), "2:6");
    assert_eq!(find(text, 4, 3), "3:0");
    assert_eq!(find(text, 6, 3), "7:0");
    assert_eq!(find(text, 5, 4), "8:0");
    assert_eq!(find(text, 7, 5), "espera [\"ajuda.s\"]");
    assert_eq!(assembly::built_in("SLEEP").unwrap(), "SLEEP já vem feito: sleep(milissegundos)");
    assert_eq!(assembly::built_in("add").unwrap(), "add x0, x1, #4: x0 = x1 + 4");
    assert_eq!(assembly::built_in("nada"), None);
}

/// Corre um programa em JavaScript. `every` é de quantos em quantos objetos se deita o lixo fora.
fn javascript(name: &str, every: usize) -> String {
    thread_local!(static SAID: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    let source = std::fs::read_to_string(format!("tests/js/{name}.js")).unwrap();
    let run = move |name: String| {
        let here = 0u8;
        let mut machine = js::library::new(&raw const here as usize - (24 << 20));
        assert!(machine.complaints.is_empty(), "{:?}", machine.complaints);
        machine.heap.limit = every;
        let global = machine.global;
        machine.set_methods(global, &[("print", 1, |machine, call| {
            let mut words = Vec::new();
            for value in machine.arguments(call) {
                words.push(match value {
                    js::value::Value::Symbol(_) => machine.preview(&value),
                    _ => machine.to_text(&value)?.show(),
                });
            }
            SAID.with_borrow_mut(|said| *said += &(words.join(" ") + "\n"));
            Ok(js::value::Value::Undefined)
        })]);
        if let Err(thrown) = machine.eval(&name, &source) {
            machine.complain(&thrown);
        }
        machine.run_jobs();
        assert!(machine.complaints.is_empty(), "{:?}", machine.complaints);
        SAID.take()
    };
    let name = name.to_string();
    std::thread::Builder::new().stack_size(32 << 20).spawn(move || run(name)).unwrap().join().unwrap()
}

/// Os `.txt` são o que o Node respondeu aos mesmos programas.
#[test]
fn javascript_answers_like_node() {
    for name in ["linguagem", "biblioteca", "esperas", "adiadas", "privados"] {
        let right = std::fs::read_to_string(format!("tests/js/{name}.txt")).unwrap();
        // Com o lixo a passar a toda a hora, nada do que faz falta pode desaparecer.
        for every in [10, 100_000] {
            let said = javascript(name, every);
            for (line, (said, right)) in said.lines().zip(right.lines()).enumerate() {
                assert_eq!(said, right, "{name}, linha {} da resposta", line + 1);
            }
            assert_eq!(said, right);
        }
    }
}

/// Liga e corre o primeiro destes módulos, e responde o que eles disseram.
fn modules(files: &[(&str, &str)], every: usize) -> String {
    thread_local!(static SAID: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    let files: Vec<(String, String)> = files.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect();
    let run = move || {
        let here = 0u8;
        let mut machine = js::library::new(&raw const here as usize - (24 << 20));
        machine.heap.limit = every;
        let global = machine.global;
        machine.set_methods(global, &[("print", 1, |machine, call| {
            let words: Vec<String> = machine.arguments(call).iter().map(|value| Ok(machine.to_text(value)?.show())).collect::<Result<_, js::value::Value>>()?;
            SAID.with_borrow_mut(|said| *said += &(words.join(" ") + "\n"));
            Ok(js::value::Value::Undefined)
        })]);
        for (name, text) in &files {
            assert!(machine.add_module(name, text).is_ok(), "{name}");
        }
        for index in 0..files.len() {
            let needs: Vec<_> = machine.modules[index].wants().iter().map(|name| machine.find_module(name)).collect();
            machine.modules[index].needs = needs;
        }
        machine.run_module(0);
        machine.run_jobs();
        let complaints = std::mem::take(&mut machine.complaints);
        SAID.take() + &complaints.join("\n")
    };
    std::thread::Builder::new().stack_size(32 << 20).spawn(run).unwrap().join().unwrap()
}

#[test]
fn modules_link_before_they_run() {
    // Em círculo, o segundo corre primeiro e já chama as funções do primeiro; e o que se
    // importa e volta a dar é a mesma variável, não uma nova.
    let files: &[(&str, &str)] = &[
        ("main", "import { early } from 'b'; import f, { again, all, live, bump } from 'a'; print(early, f(), again(), all.late, live); bump(); print(live, all.live);"),
        ("a", "import { early } from 'b'; export default function () { return 'sem nome' } export function hoisted() { return 'içada' }
            export { late as again2, late as again } from 'c'; import { late } from 'c'; import * as all from 'c'; export { all, live, bump }; import { live, bump } from 'c';"),
        ("b", "import f, { hoisted } from 'a'; export const early = hoisted() + ' ' + f() + ' ' + f.name;"),
        ("c", "export function late() { return 'c' } export let live = 1; export function bump() { live++ }"),
    ];
    for every in [10, 100_000] {
        let said = modules(files, every);
        assert!(said.starts_with("içada sem nome default sem nome c function late"), "{said}");
        assert!(said.ends_with("1\n2 2\n"), "{said}");
    }
    // Um `await` no topo faz esperar quem o pede.
    let files: &[(&str, &str)] = &[
        ("main", "import { x } from 'a'; import 'b'; print('main', x);"),
        ("a", "export let x = 0; await null; x = 1; print('a');"),
        ("b", "print('b');"),
    ];
    assert_eq!(modules(files, 10), "b\na\nmain 1\n");
    let said = modules(&[("main", "import { nada } from 'a'; print('não');"), ("a", "print('a');")], 10);
    assert!(said.contains("does not provide an export named 'nada'"), "{said}");
}

/// O que o seletor apanha, pelos ids.
#[test]
fn selectors_find_what_browsers_find() {
    let source = "<div id=a class='x y'><p id=b lang=pt-PT>1<p id=c class=y data-k='A b'>2<ul id=d><li id=e><li id=f class='md:flex'><li id=g></ul>\
        <a id=h href='/x.png'>l</a><a id=i>m</a><!-- nada --></div><form id=j><input id=k type=checkbox checked><input id=l disabled></form><span id=m></span>";
    let document = html::Document::parse(source);
    let all = |text: &str| -> String {
        let selector = selector::Selector::parse(text).unwrap_or_else(|| panic!("{text}"));
        document.select(0, &selector, false, selector::Now::default()).iter().map(|node| document.nodes[*node].attribute("id").unwrap()).collect::<Vec<_>>().join("")
    };
    for (text, right) in [
        ("p", "bc"), ("#a .y", "c"), (".x.y", "a"), ("div > p", "bc"), ("p + p", "c"), ("p ~ ul", "d"), ("ul li", "efg"), ("a[href]", "h"),
        ("[href$='.png']", "h"), ("[lang|=pt]", "b"), ("[data-k~=b]", "c"), ("[data-k=\"a B\" i]", "c"), ("li:first-child", "e"), ("li:last-child", "g"),
        ("li:nth-child(odd)", "eg"), ("li:nth-child(2n)", "f"), ("li:nth-child(n+2)", "fg"), ("li:nth-last-child(-n + 2)", "fg"), ("li:not(:first-child, .z)", "fg"),
        ("div:has(> ul) > a", "hi"), ("form:has(ul)", ""), (":is(p, ul):not(#b)", "cd"), (".md\\:flex", "f"), ("input:checked", "k"), ("input:disabled, span", "lm"),
        ("a:only-child", ""), ("p:first-of-type", "b"), ("a:last-of-type", "i"), ("span:empty", "m"), ("*", "abcdefghijklm"), ("P , UL", "bcd"), (":not(*)", ""),
        ("li:hover", ""), ("#a li:nth-of-type(3)", "g"),
    ] {
        assert_eq!(all(text), right, "{text}");
    }
    for wrong in ["", " ", ">", "p >", "p,", "[", "[a", "p:nada", "..x", "#", ":not(", ":nth-child(x)", "p)", "a[b=c", "{}"] {
        assert_eq!(selector::Selector::parse(wrong), None, "{wrong}");
    }
}



/// Uma página que pede de mais leva um `RangeError` ou é parada, e o programa continua.
#[test]
fn greedy_javascript_is_refused_or_stopped() {
    std::thread::Builder::new().stack_size(32 << 20).spawn(|| {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SPARE: AtomicUsize = AtomicUsize::new(100 << 20);
        let here = 0u8;
        let mut machine = js::library::new(&raw const here as usize - (24 << 20));
        machine.watch_memory(|| SPARE.load(Ordering::Relaxed));
        let mut ask = |source: &str| {
            let value = machine.eval("t", source);
            let value = value.unwrap_or_else(|thrown| thrown);
            (machine.to_text(&value).map(|text| text.show()).unwrap_or_default(), machine.is_stopped)
        };
        let refused = "var say = f => { try { f(); return 'ok' } catch (e) { return e.name } };\
            var deep = JSON.parse.bind(null, '['.repeat(100000) + ']'.repeat(100000));\
            var endless = { [Symbol.iterator]() { return this }, next() { return { done: false, value: 1 } } };\
            [say(() => new ArrayBuffer(90 << 20)), say(() => 'x'.repeat(3e7)), say(() => ''.padEnd(3e7)), say(() => new Uint8Array(1e8)),\
             say(() => Array.from(endless, () => { throw new TypeError })), say(() => [...endless]), say(() => Array.from(endless)),\
             say(function again() { again() }), say(deep), say(() => new RegExp('('.repeat(100000) + ')'.repeat(100000)).test('')),\
             say(() => eval('['.repeat(100000) + ']'.repeat(100000)))].join()";
        let (said, is_stopped) = ask(refused);
        assert_eq!(said, "RangeError,RangeError,RangeError,RangeError,TypeError,RangeError,RangeError,RangeError,RangeError,SyntaxError,SyntaxError");
        assert!(!is_stopped);
        SPARE.store(1 << 20, Ordering::Relaxed);
        assert!(ask("var all = []; for (;;) all.push({});").1);
    }).unwrap().join().unwrap();
}

#[test]
fn browser_reads_html_in_pieces() {
    let source = "<!DOCTYPE html><html lang=pt><head><meta charset=utf-8><title>Olá &amp; adeus</title><style>a>b{}</style></head>\
        <body><!-- um > comentário --><p data-x=\"a>b\" y='<p>'>ção € 😀<p>2 < 3 <<b>x</b></br></p>\
        <table><td>c</table><form><input value=&quot;></form><template><li>t</template><svg><path d=m /></svg>\
        <ul><li>um<li>dois</ul><textarea>\n<i></textarea><script>if (a </b) s = '</scriptx';</SCRIPT ><!x><?y>fim <div a=\"</div>";
    let shape = |document: &html::Document| {
        let nodes = document.inside(0).into_iter().chain(document.contents.values().flat_map(|content| document.inside(*content)));
        nodes.map(|at| &document.nodes[at]).map(|node| format!("{}|{}|{:?}|{}\n", node.name, node.text, node.attributes, node.children.len())).collect::<String>()
    };
    let whole = shape(&html::Document::parse(source));
    let read = |pieces: &[&[u8]]| {
        let mut document = html::Document::default();
        document.create("", "");
        let mut parser = html::Parser::new(0);
        pieces.iter().for_each(|piece| parser.push_bytes(&mut document, piece));
        parser.finish(&mut document);
        shape(&document)
    };
    let bytes = source.as_bytes();
    for at in 0..=bytes.len() {
        assert_eq!(read(&[&bytes[..at], &bytes[at..]]), whole, "cortado em {at}");
    }
    assert_eq!(read(&bytes.chunks(1).collect::<Vec<_>>()), whole);

    // Um programa só aparece inteiro, e sem nada do que vem depois dele.
    let mut document = html::Document::default();
    document.create("", "");
    let mut parser = html::Parser::new(0);
    parser.push(&mut document, "<p>a</p><script>x = 1;");
    assert!(document.find("p").is_some() && document.find("script").is_none());
    parser.push(&mut document, "</script><p id=depois");
    assert_eq!(document.text(document.find("script").unwrap()), "x = 1;");
    assert_eq!(document.nodes[0].children.len(), 2);
}
