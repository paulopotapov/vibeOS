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
