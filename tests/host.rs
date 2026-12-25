//! Testes das peças do kernel que não dependem da máquina. Correm no computador
//! com `make test`, sem VM.
#![allow(dead_code)]

#[path = "../src/dtb.rs"]
mod dtb;
#[path = "../src/bitmap.rs"]
mod bitmap;
#[path = "../src/editor.rs"]
mod editor;
#[path = "../src/elf.rs"]
mod elf;
#[path = "../src/heap.rs"]
mod heap;
/// O compilador da linguagem, sem a parte que só corre dentro do vibeOS.
mod vibe {
    #[path = "../../programs/vibe/arm.rs"]
    mod arm;
    #[path = "../../programs/vibe/builtins.rs"]
    mod builtins;
    #[path = "../../programs/vibe/compiler.rs"]
    pub mod compiler;
    #[path = "../../programs/vibe/lexer.rs"]
    pub mod lexer;
    #[path = "../../programs/vibe/parser.rs"]
    pub mod parser;

    pub fn compile(source: &str) -> Result<compiler::Compiled, lexer::Mistake> {
        compiler::compile(&parser::parse(&lexer::split(source)?)?)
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
fn vibe_compiles_or_explains() {
    let sources = [
        include_str!("vibe/contas.vibe"),
        include_str!("vibe/funcoes.vibe"),
        include_str!("vibe/listas.vibe"),
        include_str!("vibe/lixo.vibe"),
        include_str!("../programs/exemplos/ola.vibe"),
        include_str!("../programs/exemplos/adivinha.vibe"),
        include_str!("../programs/exemplos/bolas.vibe"),
        include_str!("../programs/exemplos/tijolos.vibe"),
        include_str!("../programs/exemplos/fractal.vibe"),
    ];
    let mut random = Random(11);
    let odd = ["(", ")", "{", "}", "[", "]", "\"", "\n", "=", "==", "-", "..", ".", ",", ":", " fn ", " let ", " if ", " in ", " 1.5 ", "é", "#", " return "];
    for source in sources {
        if let Err(mistake) = vibe::compile(source) {
            panic!("linha {}: {}", mistake.line, mistake.text);
        }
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
