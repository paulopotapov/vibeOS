//! Testes das peças do kernel que não dependem da máquina. Correm no computador
//! com `make test`, sem VM.
#![allow(dead_code)]

#[path = "../src/dtb.rs"]
mod dtb;
#[path = "../src/heap.rs"]
mod heap;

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
