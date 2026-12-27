//! O lado dos programas: pede coisas ao kernel e dá-lhes uma forma cómoda.
//! Um programa começa por `mod system;` e uma função `#[no_mangle] fn main()`.
#![allow(dead_code)]

extern crate alloc;

use core::sync::atomic::{AtomicUsize, Ordering};
use alloc::string::String;
use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, global_asm};
use core::fmt;
use core::ptr::{null_mut, NonNull};

#[path = "../src/abi.rs"]
pub mod abi;
#[path = "../src/heap.rs"]
mod heap;

use abi::*;

global_asm!(
    ".section .text.start, \"ax\"",
    ".global _start",
    "_start:",
    "bl {start}",
    start = sym start,
);

extern "C" fn start() -> ! {
    unsafe extern "Rust" {
        fn main();
    }
    unsafe { main() };
    exit(0)
}

pub fn call(number: u64, arguments: [u64; 6]) -> i64 {
    let result;
    let [a, b, c, d, e, f] = arguments;
    unsafe {
        asm!("svc #0", in("x8") number, inlateout("x0") a => result, in("x1") b, in("x2") c, in("x3") d, in("x4") e, in("x5") f, options(nostack))
    };
    result
}

fn check(result: i64) -> Result<u64, i64> {
    if result < 0 { Err(result) } else { Ok(result as u64) }
}

pub fn exit(code: i64) -> ! {
    call(EXIT, [code as u64, 0, 0, 0, 0, 0]);
    unreachable!()
}

pub fn write(text: &str) {
    // Aos bocados que o kernel aceita, sempre entre dois caracteres.
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(60_000);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        call(WRITE, [rest.as_ptr() as u64, end as u64, 0, 0, 0, 0]);
        rest = &rest[end..];
    }
}

struct Output;

impl fmt::Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write(text);
        Ok(())
    }
}

pub fn print(content: fmt::Arguments<'_>) {
    // Juntar primeiro, para a linha sair de uma vez.
    write(&alloc::fmt::format(content));
}

#[macro_export]
macro_rules! println {
    () => { $crate::system::write("\n") };
    ($($content:tt)*) => { $crate::system::print(format_args!("{}\n", format_args!($($content)*))) };
}

pub fn arguments() -> String {
    let mut data = Vec::new();
    // À segunda já se sabe o tamanho.
    for _ in 0..2 {
        let len = call(ARGUMENTS, [data.as_mut_ptr() as u64, data.len() as u64, 0, 0, 0, 0]).max(0) as usize;
        data.resize(len, 0);
    }
    String::from_utf8_lossy(&data).into_owned()
}

/// Deixa um recado a quem pôs este programa a correr.
pub fn report(text: &str) {
    call(REPORT, [text.as_ptr() as u64, text.len() as u64, 0, 0, 0, 0]);
}

/// Mostra `prompt` e espera por uma linha escrita no terminal, ou lê a seguinte do comando anterior. O
/// erro é `NOT_FOUND` se já não houver mais.
pub fn read_line(prompt: &str) -> Result<String, i64> {
    let mut data = alloc::vec![0; 1 << 16];
    let len = check(call(READ_LINE, [data.as_mut_ptr() as u64, data.len() as u64, prompt.as_ptr() as u64, prompt.len() as u64, 0, 0]))?;
    data.truncate(len as usize);
    Ok(String::from_utf8_lossy(&data).into_owned())
}

/// O que o comando anterior mostrou, se este estiver a seguir a um |.
pub fn given() -> Vec<u8> {
    let mut all = Vec::new();
    let mut part = alloc::vec![0; 1 << 16];
    while let Ok(count @ 1..) = check(call(GIVEN, [part.as_mut_ptr() as u64, part.len() as u64, 0, 0, 0, 0])) {
        all.extend_from_slice(&part[..count as usize]);
    }
    all
}

pub fn sleep(milliseconds: u64) {
    call(SLEEP, [milliseconds, 0, 0, 0, 0, 0]);
}

/// Milissegundos desde que se ligou.
pub fn time() -> u64 {
    call(TIME, [0; 6]) as u64
}

/// Segundos desde 1970.
pub fn date() -> u64 {
    call(DATE, [0; 6]) as u64
}

/// Os mesmos segundos, contados na hora daqui.
pub fn local(seconds: u64) -> u64 {
    call(DATE, [seconds, 0, 0, 0, 0, 0]) as u64
}

/// O endereço mais baixo da pilha deste programa.
pub fn stack_limit() -> usize {
    call(STACK_LIMIT, [0; 6]) as usize
}

pub fn random(limit: u64) -> u64 {
    call(RANDOM, [0; 6]) as u64 % limit.max(1)
}

#[allow(dead_code)]
pub fn file_revision(name: &str) -> Option<u64> {
    check(call(FILE_REVISION, [name.as_ptr() as u64, name.len() as u64, 0, 0, 0, 0])).ok()
}

pub fn read_file(name: &str) -> Result<Vec<u8>, i64> {
    let read = |data: &mut Vec<u8>| {
        check(call(FILE_READ, [name.as_ptr() as u64, name.len() as u64, data.as_mut_ptr() as u64, data.len() as u64, 0, 0]))
    };
    let mut data = Vec::new();
    // Primeiro só o tamanho. Pode crescer entretanto, por isso confirma-se.
    loop {
        let size = read(&mut data)? as usize;
        if size <= data.len() {
            data.truncate(size);
            return Ok(data);
        }
        data.resize(size, 0);
    }
}

pub fn read_file_at(name: &str, offset: usize, len: usize) -> Result<Vec<u8>, i64> {
    if len > 16 << 20 { return Err(abi::BAD_ARGUMENT); }
    let mut data = alloc::vec![0; len];
    let read = check(call(FILE_READ_AT, [name.as_ptr() as u64, name.len() as u64, offset as u64, len as u64, data.as_mut_ptr() as u64, data.len() as u64]))?;
    data.truncate(read as usize);
    Ok(data)
}

pub fn list_files(name: &str) -> Result<Vec<String>, i64> {
    let mut data = alloc::vec![0; 64 << 10];
    let read = check(call(FILE_LIST, [name.as_ptr() as u64, name.len() as u64, data.as_mut_ptr() as u64, data.len() as u64, 0, 0]))?;
    data.truncate(read as usize);
    Ok(String::from_utf8_lossy(&data).lines().map(String::from).collect())
}

pub fn append_file(name: &str, data: &[u8]) -> Result<(), i64> {
    if data.len() > 16 << 20 { return Err(abi::BAD_ARGUMENT); }
    check(call(FILE_APPEND, [name.as_ptr() as u64, name.len() as u64, data.as_ptr() as u64, data.len() as u64, 0, 0])).map(drop)
}

pub fn write_file(name: &str, data: &[u8]) -> Result<(), i64> {
    let arguments = [name.as_ptr() as u64, name.len() as u64, data.as_ptr() as u64, data.len() as u64, 0, 0];
    check(call(FILE_WRITE, arguments)).map(drop)
}

pub fn make_folder(name: &str) -> Result<(), i64> {
    check(call(FOLDER, [name.as_ptr() as u64, name.len() as u64, 0, 0, 0, 0])).map(drop)
}

/// O que a pessoa copiou. Só se consegue logo a seguir a ela carregar em Ctrl+V.
pub fn clipboard() -> String {
    let mut data = alloc::vec![0; 64 << 10];
    let len = call(PASTE, [data.as_mut_ptr() as u64, data.len() as u64, 0, 0, 0, 0]).max(0) as usize;
    data.truncate(len);
    String::from_utf8_lossy(&data).into_owned()
}

/// Deixa este texto copiado. Só funciona logo a seguir a um Ctrl+C ou a uma escolha num menu.
#[allow(dead_code)]
pub fn copy(text: &str) -> Result<(), i64> {
    check(call(COPY, [text.as_ptr() as u64, text.len() as u64, 0, 0, 0, 0])).map(drop)
}

/// Abre um endereço no navegador, ou um PDF no leitor. Só funciona logo a seguir a um clique.
#[allow(dead_code)]
pub fn open(place: &str) -> Result<(), i64> {
    check(call(OPEN, [place.as_ptr() as u64, place.len() as u64, 0, 0, 0, 0])).map(drop)
}

/// A ordem que escreveram no terminal para esta janela. Só o navegador as recebe.
#[allow(dead_code)]
pub fn order() -> Option<String> {
    let mut data = alloc::vec![0; 8 << 10];
    let len = check(call(ORDER, [data.as_mut_ptr() as u64, data.len() as u64, 0, 0, 0, 0])).ok()?;
    data.truncate(len as usize);
    Some(String::from_utf8_lossy(&data).into_owned())
}

/// O que aconteceu com a última ordem, ou porque é que falhou.
#[allow(dead_code)]
pub fn answer(result: Result<&str, &str>) {
    let (Ok(text) | Err(text)) = result;
    call(ANSWER, [result.is_ok().into(), text.as_ptr() as u64, text.len() as u64, 0, 0, 0]);
}

/// Toca estas notas, sem esperar que acabem.
pub fn play_tones(tones: &[abi::Tone]) -> Result<(), i64> {
    check(call(SOUND_TONES, [tones.as_ptr() as u64, tones.len() as u64, 0, 0, 0, 0])).map(drop)
}

/// Toca som gravado, pares de esquerda e direita. Espera até caber.
pub fn play_samples(samples: &[[i16; 2]]) -> Result<(), i64> {
    check(call(SOUND_SAMPLES, [samples.as_ptr() as u64, samples.len() as u64, 0, 0, 0, 0])).map(drop)
}

/// Milissegundos até acabar o que este programa está a tocar.
pub fn sound_left() -> u64 {
    call(SOUND_LEFT, [0; 6]).max(0) as u64
}

pub fn stop_sound() {
    call(SOUND_STOP, [0; 6]);
}

/// Espera que se ouça tudo: o que um programa toca acaba com ele.
pub fn finish_sound() {
    while sound_left() > 0 {
        sleep(sound_left().clamp(10, 100));
    }
}

/// Uma ligação a outro computador.
pub struct Connection {
    number: u64,
    impatience: u64,
}

impl Connection {
    /// A mesma ligação, com outra impaciência (ver `open_impatiently`).
    pub fn with_impatience(mut self, impatience: u64) -> Self {
        self.impatience = impatience;
        self
    }

    pub fn open(name: &str, port: u16, secure: bool) -> Result<Self, i64> {
        Self::open_impatiently(name, port, secure, 0)
    }

    /// Com 1, desiste se carregarem em Escape ou fecharem a janela; com 2, se acontecer
    /// alguma coisa na janela. O erro é `INTERRUPTED`.
    pub fn open_impatiently(name: &str, port: u16, secure: bool, impatience: u64) -> Result<Self, i64> {
        let arguments = [name.as_ptr() as u64, name.len() as u64, port.into(), secure.into(), impatience, 0];
        check(call(NET_OPEN, arguments)).map(|number| Self { number, impatience })
    }

    /// Começa a ligar e volta logo: várias fazem-se ao mesmo tempo. Até estar feita, `read_now`
    /// não traz nada e `write_now` não manda.
    pub fn start(name: &str, port: u16, secure: bool, impatience: u64) -> Result<Self, i64> {
        let arguments = [name.as_ptr() as u64, name.len() as u64, port.into(), u64::from(secure) | 2, impatience, 0];
        check(call(NET_OPEN, arguments)).map(|number| Self { number, impatience })
    }

    /// Falso se a ligação ainda não está feita: tenta-se mais tarde.
    pub fn write_now(&mut self, data: &[u8]) -> Result<bool, i64> {
        match self.write(data) {
            Err(NO_ANSWER) => Ok(false),
            done => done.map(|()| true),
        }
    }

    /// Espera no máximo este tempo por alguém que ligue para a porta de `listen`.
    pub fn accept(milliseconds: u64) -> Option<Self> {
        check(call(NET_ACCEPT, [milliseconds, 0, 0, 0, 0, 0])).ok().map(|number| Self { number, impatience: 0 })
    }

    /// Zero é o fim.
    pub fn read(&mut self, data: &mut [u8]) -> Result<usize, i64> {
        check(call(NET_READ, [self.number, data.as_mut_ptr() as u64, data.len() as u64, self.impatience, 0, 0])).map(|count| count as usize)
    }

    /// Lê só o que já cá está: nada, se ainda não chegou.
    pub fn read_now(&mut self, data: &mut [u8]) -> Result<Option<usize>, i64> {
        match check(call(NET_READ, [self.number, data.as_mut_ptr() as u64, data.len() as u64, self.impatience | 4, 0, 0])) {
            Err(NO_ANSWER) => Ok(None),
            count => count.map(|count| Some(count as usize)),
        }
    }

    pub fn write(&mut self, data: &[u8]) -> Result<(), i64> {
        data.chunks(60_000).try_for_each(|part| {
            check(call(NET_WRITE, [self.number, part.as_ptr() as u64, part.len() as u64, 0, 0, 0])).map(drop)
        })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        call(NET_CLOSE, [self.number, 0, 0, 0, 0, 0]);
    }
}

/// Passa a atender quem ligar para esta porta.
pub fn listen(port: u16) -> Result<(), i64> {
    check(call(NET_LISTEN, [port.into(), 0, 0, 0, 0, 0])).map(drop)
}

/// A janela do programa. Só pode haver uma.
pub struct Window {
    pub width: i32,
    pub height: i32,
}

/// (tipo, a, b), como em `abi::split_event`.
pub type Event = (u64, i32, i32);

fn pair(a: i32, b: i32) -> u64 {
    a as u32 as u64 | (b as u32 as u64) << 32
}

/// O próximo acontecimento da janela, para quem não a tem à mão. Quem o tirar daqui tem de
/// o mostrar a `Window::notice`.
pub fn next_event(milliseconds: u64) -> Option<Event> {
    let event = split_event(call(WINDOW_EVENT, [milliseconds, 0, 0, 0, 0, 0]).max(0) as u64);
    (event.0 != 0).then_some(event)
}

impl Window {
    pub fn open(title: &str, width: i32, height: i32) -> Result<Self, i64> {
        check(call(WINDOW_OPEN, [title.as_ptr() as u64, title.len() as u64, width as u64, height as u64, 0, 0]))?;
        Ok(Self { width, height })
    }

    /// Espera pelo próximo acontecimento, no máximo este tempo.
    pub fn wait(&mut self, milliseconds: u64) -> Option<Event> {
        let event = next_event(milliseconds)?;
        self.notice(event);
        Some(event)
    }

    /// A janela pode ter mudado de tamanho.
    pub fn notice(&mut self, event: Event) {
        if event.0 == EVENT_RESIZED {
            (self.width, self.height) = (event.1, event.2);
        }
    }

    pub fn set_title(&self, title: &str) {
        call(WINDOW_TITLE, [title.as_ptr() as u64, title.len() as u64, 0, 0, 0, 0]);
    }

    /// Abre um menu neste sítio. A resposta é um `EVENT_CHOSEN` com o número da linha.
    #[allow(dead_code)]
    pub fn menu(&self, x: i32, y: i32, names: &[&str]) {
        let names = names.join("\n");
        call(WINDOW_MENU, [i64::from(x) as u64, i64::from(y) as u64, names.as_ptr() as u64, names.len() as u64, 0, 0]);
    }

    pub fn show(&self) {
        call(WINDOW_SHOW, [0; 6]);
    }

    /// Só este bocado: poupa muito quando o resto está na mesma.
    #[allow(dead_code)]
    pub fn show_part(&self, x: i32, y: i32, width: i32, height: i32) {
        call(WINDOW_SHOW_PART, [pair(x, y), pair(width, height), 0, 0, 0, 0]);
    }

    /// Como se vê o rato por cima da janela, uma de `POINTER_`. A partir daqui chegam os
    /// `EVENT_POINT`.
    #[allow(dead_code)]
    pub fn point(&self, shape: u64) {
        call(POINTER, [shape, 0, 0, 0, 0, 0]);
    }

    fn draw(&self, shape: u64, from: (i32, i32), to: (i32, i32), color: u32) {
        call(DRAW, [shape, pair(from.0, from.1), pair(to.0, to.1), color.into(), 0, 0]);
    }

    pub fn fill(&self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.draw(FILL, (x, y), (width, height), color);
    }

    pub fn rounded(&self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.draw(ROUNDED, (x, y), (width, height), color);
    }

    /// Um retângulo com cantos redondos (menos os de `square`) e transparência; com `edge` é só o contorno. A cor é
    /// 0xAARRGGBB, e com `fade` torna-se noutra, talvez da esquerda para a direita.
    #[allow(dead_code)]
    pub fn panel(&self, (x, y): (i32, i32), (width, height): (i32, i32), (radius, square): (i32, u8), edge: i32, color: u32, fade: Option<(u32, bool)>) {
        let fade = fade.map_or(0, |(to, is_across)| PANEL_FADES | if is_across { PANEL_ACROSS } else { 0 } | u64::from(to & 0xff_ffff));
        call(DRAW, [PANEL, pair(x, y), pair(width, height), color.into(), panel_shape(color >> 24, radius.max(0) as u32, square, edge.max(0) as u32), fade]);
    }

    /// Daqui para a frente só se pinta dentro desta área.
    #[allow(dead_code)]
    pub fn clip(&self, x: i32, y: i32, width: i32, height: i32) {
        self.draw(CLIP, (x, y), (width, height), 0);
    }

    /// Pinta o que `draw` pintar numa folha à parte, que começa toda desta cor, e devolve-a. O
    /// canto dela fica neste sítio da janela.
    #[allow(dead_code)]
    pub fn layer(&self, (x, y): (i32, i32), (width, height): (i32, i32), color: u32, draw: impl FnOnce()) -> Option<Vec<u32>> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact((width.max(0) * height.max(0)) as usize).ok()?;
        pixels.resize((width.max(0) * height.max(0)) as usize, color);
        check(call(DRAW, [LAYER, pair(x, y), pair(width, height), color.into(), 0, 0])).ok()?;
        draw();
        check(call(DRAW, [LAYER_TAKE, 0, 0, 0, pixels.as_mut_ptr() as u64, pixels.len() as u64])).ok()?;
        Some(pixels)
    }

    /// O que já está pintado neste sítio da janela, ou da folha à parte onde se está a pintar.
    #[allow(dead_code)]
    pub fn peek(&self, (x, y): (i32, i32), (width, height): (i32, i32)) -> Option<Vec<u32>> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact((width.max(0) * height.max(0)) as usize).ok()?;
        pixels.resize((width.max(0) * height.max(0)) as usize, 0);
        check(call(DRAW, [PEEK, pair(x, y), pair(width, height), 0, pixels.as_mut_ptr() as u64, pixels.len() as u64])).ok()?;
        Some(pixels)
    }

    pub fn circle(&self, x: i32, y: i32, radius: i32, color: u32) {
        self.draw(CIRCLE, (x, y), (radius, 0), color);
    }

    pub fn line(&self, from: (i32, i32), to: (i32, i32), color: u32) {
        self.draw(LINE, from, to, color);
    }

    /// Cada letra tem metade da altura de largura.
    pub fn text(&self, x: i32, y: i32, height: i32, color: u32, text: &str) {
        self.styled(x, y, height, color, false, text);
    }

    pub fn styled(&self, x: i32, y: i32, height: i32, color: u32, bold: bool, text: &str) {
        call(DRAW, [TEXT, pair(x, y), pair(bold.into(), height), color.into(), text.as_ptr() as u64, text.len() as u64]);
    }

    /// Uma imagem inteira de uma vez, um número 0xRRGGBB por ponto.
    pub fn pixels(&self, x: i32, y: i32, width: i32, pixels: &[u32]) {
        let height = pixels.len() as i32 / width.max(1);
        let len = (width * height) as u64;
        call(DRAW, [PIXELS, pair(x, y), pair(width, height), 0, pixels.as_ptr() as u64, len]);
    }

    /// Igual, mas cada ponto é 0xAARRGGBB e pode deixar ver o que está por baixo.
    pub fn sprite(&self, x: i32, y: i32, width: i32, pixels: &[u32]) {
        let height = pixels.len() as i32 / width.max(1);
        let len = (width * height) as u64;
        call(DRAW, [SPRITE, pair(x, y), pair(width, height), 0, pixels.as_ptr() as u64, len]);
    }
}

/// A memória do programa: pede ao kernel aos bocados e reparte-a aqui. Só há um fio
/// de execução, por isso não é preciso fechar nada.
struct Allocator;

static mut HEAP: heap::Heap = heap::Heap::new();
static mut CACHE: heap::Cache = heap::Cache::new();
const CHUNK: usize = 256 << 10;
/// O que o kernel ainda dava da última vez que se lhe pediu: só muda quando se pede.
static LEFT: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Quantos bytes este programa ainda pode pedir, contando o que já tem e não usa.
pub fn memory_free() -> usize {
    let mut left = LEFT.load(Ordering::Relaxed);
    if left == usize::MAX {
        left = call(MEMORY, [0; 6]).max(0) as usize;
        LEFT.store(left, Ordering::Relaxed);
    }
    let heap = unsafe { &*(&raw const HEAP) };
    left + (heap.capacity() - heap.used())
}

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

unsafe impl GlobalAlloc for Allocator {
    #[inline(never)]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let (heap, cache) = unsafe { (&mut *(&raw mut HEAP), &mut *(&raw mut CACHE)) };
        if let Some(found) = cache.allocate(heap, layout.size(), layout.align()) {
            return heap::unknown(found.as_ptr());
        }
        // Antes de pedir mais ao kernel, juntar o que está guardado de lado.
        if layout.size() > heap::SMALL {
            cache.flush(heap);
            if let Some(found) = heap.allocate(layout.size(), layout.align()) {
                return heap::unknown(found.as_ptr());
            }
        }
        let size = (layout.size() + layout.align() + 4096).max(CHUNK).next_multiple_of(4096);
        let start = call(MEMORY, [size as u64, 0, 0, 0, 0, 0]);
        if start < 0 {
            cache.flush(heap);
            return heap::unknown(cache.allocate(heap, layout.size(), layout.align()).map_or(null_mut(), NonNull::as_ptr));
        }
        unsafe { heap.add(start as usize, start as usize + size) };
        LEFT.store(usize::MAX, Ordering::Relaxed);
        heap::unknown(cache.allocate(heap, layout.size(), layout.align()).map_or(null_mut(), NonNull::as_ptr))
    }

    #[inline(never)]
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        let pointer = heap::unknown(pointer);
        unsafe { (*(&raw mut CACHE)).free(&mut *(&raw mut HEAP), NonNull::new_unchecked(pointer), layout.size(), layout.align()) };
    }

    #[inline(never)]
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        let pointer = heap::unknown(pointer);
        unsafe {
            let found = NonNull::new_unchecked(pointer);
            if (*(&raw mut CACHE)).resize(&mut *(&raw mut HEAP), found, layout.size(), new, layout.align()) {
                return pointer;
            }
            let fresh = self.alloc(Layout::from_size_align_unchecked(new, layout.align()));
            if !fresh.is_null() {
                core::ptr::copy_nonoverlapping(pointer, fresh, layout.size().min(new));
                self.dealloc(pointer, layout);
            }
            fresh
        }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    // Sem pedir memória: pode ser por falta dela que se está aqui.
    let _ = fmt::Write::write_fmt(&mut Output, format_args!("O programa parou: {info}\n"));
    exit(101)
}
