//! O que o código compilado chama enquanto corre: textos, listas, ficheiros, a
//! janela, e deitar fora o que já ninguém usa.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::arch::global_asm;
use core::cmp::Ordering;
use core::fmt::{self, Write};
use core::mem::ManuallyDrop;
use core::ptr::null_mut;

use super::builtins::{self, all_builtins};
use super::autopsy::Scene;
use super::compiler::{self, Compiled, Notes, Place, Structure, Type};
use super::gui::{Gui, Hands};
use super::http::{self, Url};
use super::picture::Picture;
use super::parser::Program;
use super::reload;
use super::sources::Sources;
use super::sprites::Sprites;
use super::{maths, music, places};
use super::system::{self, abi, Connection, Window};

/// Um texto, uma lista ou uma estrutura. O código compilado conta com os dois
/// primeiros campos: onde estão os dados e quantos são.
#[repr(C)]
pub struct Object {
    data: *mut u8,
    len: usize,
    capacity: usize,
    kind: Kind,
    /// Os números lá dentro podem ser endereços de outros objetos.
    links: bool,
    marked: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Free,
    Text,
    Values,
}

/// Quantos objetos se arranjam de cada vez.
const SLAB: usize = 1000;
/// Só se limpa depois de gastar pelo menos isto.
const COLLECT_AFTER: usize = 2 << 20;
/// O que se guarda da pilha para o Rust, quando o programa já a encheu.
const STACK_RESERVE: usize = 48 << 10;
const NO_MEMORY: &str = "acabou-se a memória";
const MAX_KEYS: usize = 64;
/// De quanto em quanto tempo o Editor sabe das variáveis, de quantas, e que parte de cada.
const GLIMPSE_EVERY: u64 = 250;
const MAX_GLIMPSED: usize = 500;
const GLIMPSE: usize = 100;

#[derive(Default)]
struct Mouse {
    x: i32,
    y: i32,
    down: bool,
    clicked: bool,
    right: bool,
    wheel: i64,
}

/// Um programa que continua o que está a correr.
struct Next {
    names: Vec<String>,
    program: Program,
    compiled: Compiled,
    table: Vec<u64>,
}

struct Runtime {
    /// Os ficheiros do programa, para dizer onde estão os erros.
    names: Vec<String>,
    types: Vec<Type>,
    structures: Vec<Structure>,
    table: Vec<u64>,
    /// Onde ficou o código, e o que se sabe dele.
    code: core::ops::Range<usize>,
    notes: Notes,
    /// Já se está a explicar um erro.
    failing: bool,
    stack_base: usize,
    /// Por ordem de endereço.
    slabs: Vec<*mut Object>,
    free: *mut Object,
    /// Bytes gastos desde a última limpeza, e quanto falta para a próxima.
    spent: usize,
    limit: usize,
    window: Option<Window>,
    closed: bool,
    last_frame: u64,
    /// Quando se disse ao Editor quanto valem as variáveis.
    glimpsed: u64,
    /// O que se disse da última vez que se parou numa linha.
    told: String,
    /// O programa mudou no disco enquanto se andava nele linha a linha.
    is_old: bool,
    /// O que se está a correr, e o que vem a seguir se mudou entretanto.
    program: Program,
    next: Option<Next>,
    keys: Vec<String>,
    /// As que estão em baixo agora.
    held: Vec<String>,
    /// Os nomes do menu aberto, e o que lá se escolheu nesta imagem.
    menu: Vec<String>,
    chosen: String,
    mouse: Mouse,
    sprites: Sprites,
    gui: Gui,
    arguments: Vec<String>,
    /// A porta onde se atende, ou zero, e quem está à espera de resposta.
    port: i64,
    /// Escreve-se linha a linha: um erro volta à linha seguinte em vez de acabar tudo.
    live: bool,
    visitor: Option<Connection>,
}

static mut RUNTIME: Option<Runtime> = None;

/// Só há um fio de execução, e nada guarda isto de uma função para outra.
#[allow(static_mut_refs)]
fn runtime() -> &'static mut Runtime {
    unsafe { RUNTIME.as_mut() }.expect("o programa ainda não começou")
}

global_asm!(
    // enter_code(código, mesa, regresso): corre o código. Guarda em `regresso` o que é
    // preciso para `leave_code` voltar aqui a meio.
    ".global enter_code",
    "enter_code:",
    "stp x19, x20, [x2]",
    "stp x21, x22, [x2, #16]",
    "stp x23, x24, [x2, #32]",
    "stp x25, x26, [x2, #48]",
    "stp x27, x28, [x2, #64]",
    "stp x29, x30, [x2, #80]",
    "stp d8, d9, [x2, #96]",
    "stp d10, d11, [x2, #112]",
    "stp d12, d13, [x2, #128]",
    "stp d14, d15, [x2, #144]",
    "mov x9, sp",
    "str x9, [x2, #160]",
    "stp x29, x30, [sp, #-16]!",
    "str x2, [sp, #-16]!",
    "mov x9, x0",
    "mov x0, x1",
    "blr x9",
    "ldr x0, [sp]",
    // O programa usa os registos como quer. Segue para baixo, que os devolve.
    //
    // leave_code(regresso): como se `enter_code` tivesse acabado agora.
    ".global leave_code",
    "leave_code:",
    "ldp x19, x20, [x0]",
    "ldp x21, x22, [x0, #16]",
    "ldp x23, x24, [x0, #32]",
    "ldp x25, x26, [x0, #48]",
    "ldp x27, x28, [x0, #64]",
    "ldp x29, x30, [x0, #80]",
    "ldp d8, d9, [x0, #96]",
    "ldp d10, d11, [x0, #112]",
    "ldp d12, d13, [x0, #128]",
    "ldp d14, d15, [x0, #144]",
    "ldr x9, [x0, #160]",
    "mov sp, x9",
    "ret",
);

unsafe extern "C" {
    fn enter_code(code: usize, table: *mut u64, back: *mut u64);
    fn leave_code(back: *const u64) -> !;
}

static mut BACK: [u64; 21] = [0; 21];

/// Quantos números cabem na mesa quando se escreve linha a linha. Ela não pode mudar de
/// sítio, por isso reserva-se logo.
const LIVE_SLOTS: usize = 1 << 16;

/// Põe o programa a correr. `names` são os ficheiros de que é feito.
pub fn run(names: Vec<String>, program: Program, compiled: Compiled, arguments: Vec<String>) {
    prepare(arguments);
    let state = runtime();
    state.live = false;
    state.table = Vec::with_capacity(compiled.slots);
    state.program = program;
    run_part(names, compiled);
    while let Some(Next { names, program, compiled, table }) = runtime().next.take() {
        let state = runtime();
        // O kernel ainda olha para a mesa antiga, até saber desta.
        let old = core::mem::replace(&mut state.table, table);
        state.program = program;
        // Uma imagem também pode ter mudado.
        state.sprites = Sprites::default();
        run_part(names, compiled);
        drop(old);
    }
    finish();
}

/// O programa mudou no disco: se der, passa-se já para o novo. Se tiver um erro continua o
/// que está, que o Editor já mostra qual é.
fn reload(reached: u32) {
    let state = runtime();
    let name = state.names[0].clone();
    let mut sources = Sources::default();
    let Ok(source) = crate::read(&name) else { return };
    let Ok(program) = sources.gather(&name, &source, &mut crate::read) else { return };
    // Confere-se todo, mesmo a parte por onde já não se passa.
    if compiler::compile(&program).is_err() {
        return;
    }
    let again = |reason: &str| println!("{reason} Para esta mudança contar, fecha o programa e corre-o outra vez.");
    let Some((resumed, kept)) = reload::resume(&state.program, state.notes.line(reached), program.clone()) else {
        return again("Não encontrei onde continuar.");
    };
    let Ok(compiled) = compiler::compile(&resumed) else { return };
    let mut table = Vec::new();
    room(&mut table, compiled.slots);
    table.resize(compiled.slots, 0);
    let slot = |notes: &Notes, name: &str| {
        notes.variables.iter().find_map(|known| match known.place {
            Place::Table(slot, _) if known.name == name => Some((slot, known.kind)),
            _ => None,
        })
    };
    for name in &kept {
        let (Some((from, old)), Some((to, new))) = (slot(&state.notes, name), slot(&compiled.notes, name)) else { return };
        if !reload::same_type((&state.types[old], &state.structures), (&compiled.types[new], &compiled.structures)) {
            return again(&alloc::format!("{name} passou a ser de outro tipo."));
        }
        table[to] = state.table[from];
    }
    state.next = Some(Next { names: sources.names, program, compiled, table });
}

/// O que é preciso antes de correr seja o que for.
pub fn prepare(arguments: Vec<String>) {
    let state = Runtime {
        names: Vec::new(),
        types: Vec::new(),
        structures: Vec::new(),
        table: Vec::with_capacity(LIVE_SLOTS),
        code: 0..0,
        notes: Notes::default(),
        failing: false,
        stack_base: 0,
        slabs: Vec::new(),
        free: null_mut(),
        spent: 0,
        limit: COLLECT_AFTER,
        window: None,
        closed: false,
        last_frame: 0,
        glimpsed: 0,
        told: String::new(),
        is_old: false,
        program: Program::default(),
        next: None,
        keys: Vec::new(),
        menu: Vec::new(),
        chosen: String::new(),
        held: Vec::new(),
        sprites: Sprites::default(),
        gui: Gui::new(),
        mouse: Mouse::default(),
        arguments,
        port: 0,
        live: true,
        visitor: None,
    };
    unsafe { RUNTIME = Some(state) };
}

/// Corre mais um bocado de programa, com o que já lá estava dos anteriores.
pub fn run_part(names: Vec<String>, program: Compiled) {
    let here = 0u8;
    let state = runtime();
    state.stack_base = &raw const here as usize;
    (state.names, state.types, state.structures) = (names, program.types, program.structures);
    let bytes: Vec<u8> = program.code.iter().flat_map(|code| code.to_le_bytes()).collect();
    let code = system::call(abi::CODE, [bytes.as_ptr() as u64, bytes.len() as u64, 0, 0, 0, 0]);
    if code < 0 || program.slots > state.table.capacity() {
        println!("O programa não cabe na memória.");
        system::exit(1);
    }
    let table = &mut state.table;
    // Quem continua outro já traz os valores que ficam.
    table.resize(program.slots, 0);
    table[builtins::STACK_LIMIT] = (system::stack_limit() + STACK_RESERVE) as u64;
    for (index, function) in FUNCTIONS.iter().enumerate() {
        table[builtins::FUNCTIONS + index] = function.0 as u64;
    }
    for (slot, offset) in program.functions.into_iter().filter(|(slot, _)| *slot > 0) {
        table[slot] = code as u64 + 4 * offset as u64;
    }
    for (slot, text) in program.texts {
        let object = new_text(text);
        runtime().table[slot] = object as u64;
    }
    if !runtime().live {
        let state = runtime();
        (state.code, state.notes) = (code as usize..code as usize + bytes.len(), program.notes);
        let (names, table, notes) = (state.names.join("\n"), &state.table, &state.notes);
        let line = &raw const table[builtins::LINE] as u64;
        system::call(abi::INSPECTOR, [inspect as *const () as u64, 0, 0, 0, 0, 0]);
        system::call(abi::WATCH, [names.as_ptr() as u64, names.len() as u64, notes.lines.as_ptr() as u64, notes.lines.len() as u64, code as u64, line]);
    }
    unsafe { enter_code(code as usize, runtime().table.as_mut_ptr(), &raw mut BACK as *mut u64) };
}

/// Ouve-se até ao fim o que ficou a tocar, a não ser que já tenham fechado a janela.
fn finish() {
    if !runtime().live {
        glimpse(u32::MAX);
    }
    if !runtime().closed {
        system::finish_sound();
    }
}

fn scene(state: &Runtime) -> Scene<'_> {
    Scene { names: &state.names, notes: &state.notes, code: state.code.clone(), stack: system::stack_limit()..state.stack_base, table: &state.table }
}

/// A moldura de quem chama isto.
#[inline(always)]
fn frame_pointer() -> usize {
    let frame: usize;
    unsafe { core::arch::asm!("mov {}, x29", out(reg) frame, options(nomem, nostack)) };
    frame
}

/// Diz ao Editor quanto valem as variáveis de fora de todas as funções, menos as que só se
/// fazem depois da instrução `reached`. Verdadeiro se o programa mudou no disco.
fn glimpse(reached: u32) -> bool {
    let state = runtime();
    let mut out = String::new();
    for known in state.notes.variables.iter().filter(|known| known.range.start <= reached).take(MAX_GLIMPSED) {
        let Place::Table(slot, _) = known.place else { continue };
        let value = state.table[slot] as i64;
        if value != 0 || !known.is_object {
            let _ = writeln!(out, "{} {}", state.notes.line(known.range.start), shown(value, &state.types[known.kind], GLIMPSE));
        }
    }
    system::call(abi::VALUES, [out.as_ptr() as u64, out.len() as u64, 0, 0, 0, 0]) == 1
}

/// Alguém quer o programa parado aqui, no princípio de uma linha: o kernel chama isto em vez de a
/// correr, e depois segue como se nada fosse. Não volta, por isso não pode ficar com nada.
extern "C" fn inspect(at: u32, frame: usize) -> ! {
    let state = runtime();
    {
        let scene = scene(state);
        let mut told = String::from(state.notes.function(at));
        // Ao lado de cada linha, as que se fizeram nela.
        let mut beside: Vec<(u32, String)> = Vec::new();
        for (known, value) in scene.variables(at, frame).into_iter().take(MAX_GLIMPSED) {
            let text = shown(value, &state.types[known.kind], GLIMPSE).replace(['\n', '\t'], " ");
            let _ = write!(told, "\n{}\t{text}", known.name);
            let line = state.notes.line(known.range.start);
            let text = if matches!(known.place, Place::Table(..)) { text } else { alloc::format!("{} = {text}", known.name) };
            match beside.last_mut().filter(|(other, _)| *other == line) {
                Some((_, texts)) => {
                    let _ = write!(texts, ", {text}");
                }
                None => beside.push((line, text)),
            }
        }
        let mut out = String::new();
        for (line, text) in &beside {
            let _ = writeln!(out, "{line} {text}");
        }
        state.is_old |= system::call(abi::VALUES, [out.as_ptr() as u64, out.len() as u64, 0, 0, 0, 0]) == 1;
        state.told = told;
    }
    let told = &runtime().told;
    system::call(abi::STOPPED, [told.as_ptr() as u64, told.len() as u64, 0, 0, 0, 0]);
    unreachable!()
}

/// O mesmo de vez em quando, quando o programa vai esperar por alguma coisa.
fn maybe_glimpse(now: u64) {
    let state = runtime();
    if state.live || now < state.glimpsed + GLIMPSE_EVERY {
        return;
    }
    state.glimpsed = now;
    let (calls, reached) = scene(state).reached(frame_pointer());
    // Só se pode trocar um programa que não esteja a meio de nenhuma função.
    let is_old = glimpse(reached) || core::mem::take(&mut state.is_old);
    if is_old && calls == 1 && state.window.is_some() {
        reload(reached);
    }
}

/// Diz o que correu mal e em que linha, e acaba.
fn fail(reason: &str) -> ! {
    fail_line(runtime().table[builtins::LINE], reason)
}

fn fail_line(line: u64, reason: &str) -> ! {
    println!("{}{reason}", places::whereabouts(&runtime().names, line as u32));
    if runtime().live {
        unsafe { leave_code(&raw const BACK as *const u64) };
    }
    let state = runtime();
    // Sem memória, ou se o erro já é daqui, não há mais nada a dizer.
    let mut values = String::new();
    if reason != NO_MEMORY && !core::mem::replace(&mut state.failing, true) {
        let (scene, frame) = (scene(state), frame_pointer());
        values = scene.show(frame, line as u32, &|value, kind| shown(value, &runtime().types[kind], 1_000));
        glimpse(scene.reached(frame).1);
    }
    // O Editor mostra-o na linha em que foi.
    let gap = if values.is_empty() { "" } else { "   " };
    system::report(&alloc::format!("{line}\n{reason}{gap}{values}"));
    system::exit(1)
}

extern "C" fn fail_at(reason: u32, line: u64, index: i64, len: i64) {
    match reason {
        builtins::FAIL_DIVISION => fail_line(line, "não se pode dividir por zero"),
        builtins::FAIL_INDEX if len == 0 => fail_line(line, "a lista está vazia"),
        builtins::FAIL_INDEX => {
            fail_line(line, &alloc::format!("não há lugar {index}; a lista tem {len}, do 0 ao {}", len - 1))
        }
        builtins::FAIL_STACK => fail_line(line, "a função chamou-se a si própria vezes a mais"),
        builtins::FAIL_NOT_NUMBER => fail_line(line, NOT_NUMBER),
        _ => fail_line(line, "esta variável ainda não tem valor"),
    }
}

// ---- Objetos ----

fn new_object(kind: Kind, links: bool, data: *mut u8, len: usize, capacity: usize) -> *mut Object {
    let state = runtime();
    if state.free.is_null() {
        let mut slab: Vec<Object> = Vec::new();
        if slab.try_reserve_exact(SLAB).is_err() {
            fail(NO_MEMORY);
        }
        for _ in 0..SLAB {
            slab.push(Object { data: null_mut(), len: 0, capacity: 0, kind: Kind::Free, links: false, marked: false });
        }
        let start = ManuallyDrop::new(slab).as_mut_ptr();
        // Os livres formam uma fila, ligada pelo campo dos dados.
        for index in 0..SLAB {
            let object = unsafe { &mut *start.add(index) };
            object.data = state.free.cast();
            state.free = object;
        }
        let at = state.slabs.partition_point(|other| *other < start);
        state.slabs.insert(at, start);
    }
    let object = state.free;
    unsafe {
        state.free = (*object).data.cast();
        *object = Object { data, len, capacity, kind, links, marked: false };
    }
    spend(size_of::<Object>() + capacity * if kind == Kind::Text { 1 } else { 8 });
    object
}

fn spend(bytes: usize) {
    let state = runtime();
    state.spent += bytes;
    if state.spent > state.limit {
        state.table[builtins::COLLECT_SOON] = 1;
    }
}

fn new_text(text: String) -> *mut Object {
    let mut text = ManuallyDrop::new(text);
    new_object(Kind::Text, false, text.as_mut_ptr(), text.len(), text.capacity())
}

fn new_values(values: Vec<i64>, links: bool) -> *mut Object {
    let mut values = ManuallyDrop::new(values);
    new_object(Kind::Values, links, values.as_mut_ptr().cast(), values.len(), values.capacity())
}

fn new_texts(texts: impl Iterator<Item = String>) -> *mut Object {
    let mut values = Vec::new();
    for text in texts {
        room(&mut values, 1);
        values.push(new_text(text) as i64);
    }
    new_values(values, true)
}

/// Garante que cabem mais `count`, ou acaba com uma mensagem que se perceba.
fn room<T>(values: &mut Vec<T>, count: usize) {
    if values.try_reserve(count).is_err() {
        fail(NO_MEMORY);
    }
}

fn text_room(size: usize) -> String {
    let mut text = String::new();
    if text.try_reserve_exact(size).is_err() {
        fail(NO_MEMORY);
    }
    text
}

impl Object {
    fn text(&self) -> &str {
        unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(self.data, self.len)) }
    }

    fn values(&self) -> &[i64] {
        unsafe { core::slice::from_raw_parts(self.data.cast(), self.len) }
    }

    /// Mexe na lista como num `Vec`.
    fn change<T>(&mut self, action: impl FnOnce(&mut Vec<i64>) -> T) -> T {
        let mut values = ManuallyDrop::new(unsafe { Vec::from_raw_parts(self.data.cast::<i64>(), self.len, self.capacity) });
        let before = self.capacity;
        let result = action(&mut values);
        (self.data, self.len, self.capacity) = (values.as_mut_ptr().cast(), values.len(), values.capacity());
        spend(self.capacity.saturating_sub(before) * 8);
        result
    }

    fn bytes(&self) -> usize {
        size_of::<Self>() + self.capacity * if self.kind == Kind::Text { 1 } else { 8 }
    }
}

/// O objeto neste endereço, se lá houver algum.
fn object_at(slabs: &[*mut Object], address: usize) -> Option<*mut Object> {
    let index = slabs.partition_point(|slab| *slab as usize <= address).checked_sub(1)?;
    let offset = address - slabs[index] as usize;
    let object = address as *mut Object;
    let good = offset < SLAB * size_of::<Object>() && offset % size_of::<Object>() == 0;
    (good && unsafe { (*object).kind } != Kind::Free).then_some(object)
}

/// Deita fora tudo o que já não se alcança a partir da pilha nem da mesa. Um número
/// que por acaso pareça o endereço de um objeto só faz com que esse fique mais tempo.
extern "C" fn collect(stack: usize) {
    let state = runtime();
    let mut waiting: Vec<*mut Object> = Vec::new();
    let slabs = &state.slabs;
    let visit = |waiting: &mut Vec<*mut Object>, word: u64| {
        let Some(object) = object_at(slabs, word as usize) else { return };
        let object = unsafe { &mut *object };
        if !object.marked {
            object.marked = true;
            if object.links {
                waiting.push(object);
            }
        }
    };
    let words = (state.stack_base - stack) / 8;
    let stack = unsafe { core::slice::from_raw_parts(stack as *const u64, words) };
    stack.iter().chain(&state.table).for_each(|word| visit(&mut waiting, *word));
    while let Some(object) = waiting.pop() {
        unsafe { (*object).values() }.iter().for_each(|word| visit(&mut waiting, *word as u64));
    }
    let mut live = 0;
    for slab in &state.slabs {
        for index in 0..SLAB {
            let object = unsafe { &mut *slab.add(index) };
            if core::mem::take(&mut object.marked) {
                live += object.bytes();
                continue;
            }
            unsafe {
                match object.kind {
                    Kind::Free => continue,
                    Kind::Text => drop(Vec::from_raw_parts(object.data, object.len, object.capacity)),
                    Kind::Values => drop(Vec::from_raw_parts(object.data.cast::<i64>(), object.len, object.capacity)),
                }
            }
            object.kind = Kind::Free;
            object.data = state.free.cast();
            state.free = object;
        }
    }
    state.spent = 0;
    state.limit = COLLECT_AFTER.max(live / 2);
    state.table[builtins::COLLECT_SOON] = 0;
}

extern "C" fn make_list(links: bool) -> *mut Object {
    new_values(Vec::new(), links)
}

extern "C" fn make_record(count: usize, links: bool) -> *mut Object {
    let mut values = Vec::new();
    room(&mut values, count);
    values.resize(count, 0);
    new_values(values, links)
}

/// Os valores empilhados, do primeiro para o último. Ocupam 16 bytes cada.
fn stacked(top: *const i64, count: usize) -> impl Iterator<Item = i64> {
    (0..count).rev().map(move |index| unsafe { *top.add(2 * index) })
}

extern "C" fn append(list: &mut Object, top: *const i64, count: usize) {
    list.change(|values| {
        room(values, count);
        values.extend(stacked(top, count));
    });
}

// ---- Mostrar e comparar qualquer valor ----

/// Um texto que não passa deste tamanho: quem lhe escreve para a meio.
struct Short {
    text: String,
    most: usize,
}

impl Write for Short {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        let room = self.most - self.text.len();
        if part.len() <= room {
            self.text.push_str(part);
            return Ok(());
        }
        let end = (0..=room).rev().find(|end| part.is_char_boundary(*end)).unwrap_or(0);
        self.text.push_str(&part[..end]);
        Err(fmt::Error)
    }
}

fn describe(out: &mut Short, value: i64, kind: &Type, depth: usize) -> fmt::Result {
    // Uma coisa que se tem a si própria lá dentro não acabava nunca.
    if depth > 20 {
        return out.write_str("...");
    }
    let object = value as *const Object;
    match kind {
        Type::Nothing => Ok(()),
        Type::Int => write!(out, "{value}"),
        Type::Float => write!(out, "{:?}", f64::from_bits(value as u64)),
        Type::Bool => write!(out, "{}", value != 0),
        Type::Text => write!(out, "{:?}", unsafe { (*object).text() }),
        Type::List(inside) => {
            out.write_str("[")?;
            for (index, item) in unsafe { (*object).values() }.iter().enumerate() {
                if index > 0 {
                    out.write_str(", ")?;
                }
                describe(out, *item, inside, depth + 1)?;
            }
            out.write_str("]")
        }
        Type::Map(key, inside) => {
            let map = Map::of(value);
            for (index, (name, item)) in map.keys.values().iter().zip(map.values.values()).enumerate() {
                out.write_str(if index > 0 { ", " } else { "[" })?;
                describe(out, *name, key, depth + 1)?;
                out.write_str(": ")?;
                describe(out, *item, inside, depth + 1)?;
            }
            out.write_str(if map.keys.len == 0 { "[:]" } else { "]" })
        }
        Type::Structure(number) => {
            let Structure { name, fields } = &runtime().structures[*number];
            write!(out, "{name} {{")?;
            for (index, ((field, kind), item)) in fields.iter().zip(unsafe { (*object).values() }).enumerate() {
                write!(out, "{} {field}: ", if index > 0 { "," } else { "" })?;
                describe(out, *item, kind, depth + 1)?;
            }
            out.write_str(" }")
        }
    }
}

/// Um valor escrito como no programa, com reticências se passar de `most` bytes.
fn shown(value: i64, kind: &Type, most: usize) -> String {
    let mut out = Short { text: String::new(), most };
    if describe(&mut out, value, kind, 0).is_err() {
        out.text.push_str("...");
    }
    out.text
}

/// O que já é um texto não passa por aqui.
extern "C" fn to_text(value: i64, kind: usize) -> *mut Object {
    new_text(shown(value, &runtime().types[kind], 1 << 20))
}

fn same(left: i64, right: i64, kind: &Type, depth: usize) -> bool {
    if kind.is_object() && left == right {
        return true;
    }
    if depth > 100 {
        fail("estas coisas têm coisas dentro de coisas a mais para comparar");
    }
    let (a, b) = (left as *const Object, right as *const Object);
    match kind {
        Type::Float => f64::from_bits(left as u64) == f64::from_bits(right as u64),
        Type::Text => unsafe { (*a).text() == (*b).text() },
        Type::List(inside) => {
            let (a, b) = unsafe { ((*a).values(), (*b).values()) };
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(*a, *b, inside, depth + 1))
        }
        // A ordem por que as chaves entraram não conta.
        Type::Map(key, inside) => {
            let (a, b) = (Map::of(left), Map::of(right));
            let equal = |(name, item): (&i64, &i64)| b.find(*name, key).is_some_and(|at| same(*item, b.values.values()[at], inside, depth + 1));
            a.keys.len == b.keys.len && a.keys.values().iter().zip(a.values.values()).all(equal)
        }
        Type::Structure(number) => {
            let fields = &runtime().structures[*number].fields;
            let (a, b) = unsafe { ((*a).values(), (*b).values()) };
            fields.iter().zip(a.iter().zip(b)).all(|((_, kind), (a, b))| same(*a, *b, kind, depth + 1))
        }
        _ => left == right,
    }
}

extern "C" fn equal(left: i64, right: i64, kind: usize) -> bool {
    same(left, right, &runtime().types[kind], 0)
}

// ---- Textos ----

extern "C" fn join_pieces(top: *const i64, count: usize, between: &Object) -> *mut Object {
    let pieces = || stacked(top, count).map(|piece| unsafe { (*(piece as *const Object)).text() });
    let mut out = text_room(pieces().map(str::len).sum::<usize>() + between.len * count);
    for (index, piece) in pieces().enumerate() {
        if index > 0 {
            out.push_str(between.text());
        }
        out.push_str(piece);
    }
    new_text(out)
}

extern "C" fn concat(left: &Object, right: &Object) -> *mut Object {
    let mut out = text_room(left.len + right.len);
    out.push_str(left.text());
    out.push_str(right.text());
    new_text(out)
}

extern "C" fn compare(left: &Object, right: &Object) -> i64 {
    left.text().cmp(right.text()) as i64
}

/// Onde começa a letra número `index`, em bytes. Uma a seguir ao fim também serve.
fn place(text: &str, index: usize) -> Option<usize> {
    if text.is_ascii() {
        return (index <= text.len()).then_some(index);
    }
    text.char_indices().map(|(at, _)| at).chain([text.len()]).nth(index)
}

extern "C" fn letter(text: &Object, index: usize) -> *mut Object {
    let text = text.text();
    match place(text, index).and_then(|at| text[at..].chars().next()) {
        Some(letter) => new_text(letter.to_string()),
        None => fail(&alloc::format!("não há letra {}; o texto tem {}", index as i64, text.chars().count())),
    }
}

extern "C" fn letters(text: &Object) -> *mut Object {
    new_texts(text.text().chars().map(|letter| letter.to_string()))
}

extern "C" fn len_text(text: &Object) -> i64 {
    text.text().chars().count() as i64
}

extern "C" fn upper(text: &Object) -> *mut Object {
    new_text(text.text().to_uppercase())
}

extern "C" fn lower(text: &Object) -> *mut Object {
    new_text(text.text().to_lowercase())
}

extern "C" fn trim(text: &Object) -> *mut Object {
    new_text(text.text().trim().to_string())
}

extern "C" fn split(text: &Object, by: &Object) -> *mut Object {
    if by.len == 0 {
        return letters(text);
    }
    new_texts(text.text().split(by.text()).map(String::from))
}

extern "C" fn join(texts: &Object, between: &Object) -> *mut Object {
    let pieces = || texts.values().iter().map(|piece| unsafe { (*(*piece as *const Object)).text() });
    let mut out = text_room(pieces().map(|piece| piece.len() + between.len).sum());
    for (index, piece) in pieces().enumerate() {
        if index > 0 {
            out.push_str(between.text());
        }
        out.push_str(piece);
    }
    new_text(out)
}

extern "C" fn replace(text: &Object, old: &Object, new: &Object) -> *mut Object {
    if old.len == 0 {
        fail("falta dizer o que se troca");
    }
    new_text(text.text().replace(old.text(), new.text()))
}

extern "C" fn starts_with(text: &Object, start: &Object) -> bool {
    text.text().starts_with(start.text())
}

extern "C" fn ends_with(text: &Object, end: &Object) -> bool {
    text.text().ends_with(end.text())
}

extern "C" fn repeat(text: &Object, count: i64) -> *mut Object {
    let count = count.max(0) as usize;
    let mut out = text_room(text.len.checked_mul(count).unwrap_or(usize::MAX));
    // Um texto vazio repetido muitas vezes não precisa de volta nenhuma.
    (0..if text.len == 0 { 0 } else { count }).for_each(|_| out.push_str(text.text()));
    new_text(out)
}

extern "C" fn contains_text(text: &Object, wanted: &Object) -> bool {
    text.text().contains(wanted.text())
}

extern "C" fn find_text(text: &Object, wanted: &Object) -> i64 {
    let text = text.text();
    text.find(wanted.text()).map_or(-1, |at| text[..at].chars().count() as i64)
}

/// Um bocado que saia dos limites fica pelo que houver.
fn range(from: i64, to: i64, len: usize) -> (usize, usize) {
    let to = to.clamp(0, len as i64);
    (from.clamp(0, to) as usize, to as usize)
}

extern "C" fn slice_text(text: &Object, from: i64, to: i64) -> *mut Object {
    let text = text.text();
    let (from, to) = range(from, to, text.chars().count());
    let part = place(text, from).zip(place(text, to)).map_or("", |(from, to)| &text[from..to]);
    new_text(part.to_string())
}

extern "C" fn text_same(text: *mut Object) -> *mut Object {
    text
}

fn parse<T: core::str::FromStr>(text: &Object, what: &str) -> T {
    let text = text.text().trim();
    text.parse().unwrap_or_else(|_| fail(&alloc::format!("\"{text}\" não é um número{what}")))
}

extern "C" fn int_from_text(text: &Object) -> i64 {
    parse(text, " inteiro")
}

extern "C" fn float_from_text(text: &Object) -> u64 {
    parse::<f64>(text, "").to_bits()
}

extern "C" fn is_number(text: &Object) -> bool {
    text.text().trim().parse::<f64>().is_ok_and(f64::is_finite)
}

extern "C" fn char_from_code(code: i64) -> *mut Object {
    match u32::try_from(code).ok().and_then(char::from_u32) {
        Some(letter) => new_text(letter.to_string()),
        None => fail(&alloc::format!("nenhuma letra tem o código {code}")),
    }
}

extern "C" fn code_of_char(text: &Object) -> i64 {
    text.text().chars().next().map_or_else(|| fail("o texto está vazio"), |letter| u32::from(letter).into())
}

extern "C" fn fixed(value: u64, places: i64) -> *mut Object {
    new_text(alloc::format!("{:.*}", places.clamp(0, 30) as usize, f64::from_bits(value)))
}

// ---- Números ----

extern "C" fn int_same(value: i64) -> i64 {
    value
}

extern "C" fn float_same(value: u64) -> u64 {
    value
}

const NOT_NUMBER: &str = "isto não é um número que se possa passar a int";

fn whole(value: f64) -> i64 {
    if value.is_nan() {
        fail(NOT_NUMBER);
    }
    value as i64
}

extern "C" fn int_from_float(value: u64) -> i64 {
    whole(f64::from_bits(value))
}

extern "C" fn floor(value: u64) -> i64 {
    whole(maths::floor(f64::from_bits(value)))
}

extern "C" fn round(value: u64) -> i64 {
    whole(maths::round(f64::from_bits(value)))
}

extern "C" fn abs_int(value: i64) -> i64 {
    value.wrapping_abs()
}

extern "C" fn min_int(a: i64, b: i64) -> i64 {
    a.min(b)
}

extern "C" fn max_int(a: i64, b: i64) -> i64 {
    a.max(b)
}

/// Funções de números com vírgula, que passam nos registos normais.
macro_rules! float_functions {
    ($($name:ident($($value:ident),+) = $result:expr;)*) => {
        $(extern "C" fn $name($($value: u64),+) -> u64 {
            $(let $value = f64::from_bits($value);)+
            let result: f64 = $result;
            result.to_bits()
        })*
    };
}

float_functions! {
    abs_float(a) = f64::from_bits(a.to_bits() & !(1 << 63));
    min_float(a, b) = a.min(b);
    max_float(a, b) = a.max(b);
    remainder(a, b) = a % b;
    sqrt(a) = maths::sqrt(a);
    sin(a) = maths::sin(a);
    cos(a) = maths::cos(a);
    tan(a) = maths::tan(a);
    atan(a) = maths::atan(a);
    exp(a) = maths::exp(a);
    ln(a) = maths::ln(a);
    pow(a, b) = maths::pow(a, b);
}

extern "C" fn random(limit: i64) -> i64 {
    if limit <= 0 {
        fail("random precisa de um número maior que zero");
    }
    system::random(limit as u64) as i64
}

// ---- Listas ----

extern "C" fn len_list(list: &Object) -> i64 {
    list.len as i64
}

fn position(list: &Object, item: i64, kind: usize) -> Option<usize> {
    let kind = &runtime().types[kind];
    list.values().iter().position(|other| same(*other, item, kind, 0))
}

extern "C" fn contains_item(list: &Object, item: i64, kind: usize) -> bool {
    position(list, item, kind).is_some()
}

extern "C" fn find_item(list: &Object, item: i64, kind: usize) -> i64 {
    position(list, item, kind).map_or(-1, |index| index as i64)
}

extern "C" fn slice_list(list: &Object, from: i64, to: i64) -> *mut Object {
    let (from, to) = range(from, to, list.len);
    let mut values = Vec::new();
    room(&mut values, to - from);
    values.extend_from_slice(&list.values()[from..to]);
    new_values(values, list.links)
}

extern "C" fn copy(list: &Object) -> *mut Object {
    slice_list(list, 0, i64::MAX)
}

extern "C" fn push(list: &mut Object, item: i64) {
    list.change(|values| {
        room(values, 1);
        values.push(item);
    });
}

extern "C" fn pop(list: &mut Object) -> i64 {
    list.change(Vec::pop).unwrap_or_else(|| fail("a lista está vazia"))
}

fn check_place(index: i64, count: usize) -> usize {
    if index < 0 || index as usize >= count {
        fail(&alloc::format!("não há lugar {index} nesta lista"));
    }
    index as usize
}

extern "C" fn insert(list: &mut Object, index: i64, item: i64) {
    let index = check_place(index, list.len + 1);
    list.change(|values| {
        room(values, 1);
        values.insert(index, item);
    });
}

extern "C" fn remove(list: &mut Object, index: i64) -> i64 {
    let index = check_place(index, list.len);
    list.change(|values| values.remove(index))
}

extern "C" fn clear_list(list: &mut Object) {
    list.len = 0;
}

extern "C" fn reverse(list: &mut Object) {
    list.change(|values| values.reverse());
}

/// Qual de dois valores vem primeiro.
fn order(kind: &Type) -> fn(&i64, &i64) -> Ordering {
    match kind {
        Type::Float => |a, b| f64::from_bits(*a as u64).total_cmp(&f64::from_bits(*b as u64)),
        Type::Text => |a, b| unsafe { (*(*a as *const Object)).text().cmp((*(*b as *const Object)).text()) },
        Type::Int | Type::Bool => Ord::cmp,
        _ => fail("só se ordenam listas de números e de textos; numa de estruturas diz por quê, como em sort(pessoas, p => p.idade)"),
    }
}

extern "C" fn sort(list: &mut Object, kind: usize) {
    let order = order(&runtime().types[kind]);
    list.change(|values| values.sort_by(order));
}

/// Ordena a lista pelo que há no mesmo lugar de `keys`. Os iguais ficam como estavam.
extern "C" fn sort_by(list: &mut Object, keys: &Object, kind: usize) {
    let order = order(&runtime().types[kind]);
    let keys = keys.values();
    if keys.len() != list.len {
        fail("a lista mudou enquanto se ordenava");
    }
    list.change(|values| {
        let mut pairs = Vec::new();
        room(&mut pairs, values.len());
        pairs.extend(keys.iter().copied().zip(values.iter().copied()));
        pairs.sort_by(|(a, _), (b, _)| order(a, b));
        for (value, (_, new)) in values.iter_mut().zip(pairs) {
            *value = new;
        }
    });
}

/// Uma cópia que não partilha nada com o original.
fn duplicate(value: i64, kind: &Type, depth: usize) -> i64 {
    if depth > 100 {
        fail("isto tem coisas dentro de coisas a mais para copiar");
    }
    let object = value as *const Object;
    let copied: Vec<i64> = match kind {
        Type::List(inside) => unsafe { (*object).values() }.iter().map(|item| duplicate(*item, inside, depth + 1)).collect(),
        Type::Map(key, inside) => {
            let Map { keys, values, index } = Map::of(value);
            let keys = duplicate(&raw const *keys as i64, &Type::List(key.clone()), depth + 1);
            let values = duplicate(&raw const *values as i64, &Type::List(inside.clone()), depth + 1);
            Vec::from([keys, values, copy(index) as i64])
        }
        Type::Structure(number) => {
            let fields = &runtime().structures[*number].fields;
            fields.iter().zip(unsafe { (*object).values() }).map(|((_, kind), item)| duplicate(*item, kind, depth + 1)).collect()
        }
        _ => return value,
    };
    new_values(copied, unsafe { (*object).links }) as i64
}

extern "C" fn fill(count: i64, item: i64, kind: usize) -> *mut Object {
    let count = count.max(0) as usize;
    let mut values = Vec::new();
    room(&mut values, count);
    let kind = &runtime().types[kind];
    if kind.is_object() && *kind != Type::Text {
        values.extend((0..count).map(|_| duplicate(item, kind, 0)));
    } else {
        values.resize(count, item);
    }
    new_values(values, kind.is_object())
}

extern "C" fn get_item(list: &Object, index: i64, otherwise: i64) -> i64 {
    usize::try_from(index).ok().and_then(|index| list.values().get(index).copied()).unwrap_or(otherwise)
}

extern "C" fn sum(list: &Object, kind: usize) -> i64 {
    match runtime().types[kind] {
        Type::Int => list.values().iter().fold(0, |sum, value| sum.wrapping_add(*value)),
        Type::Float => list.values().iter().fold(0.0, |sum, value| sum + f64::from_bits(*value as u64)).to_bits() as i64,
        _ => fail("só se somam listas de números"),
    }
}

/// O primeiro ou o último da lista, se ela estivesse por ordem.
fn extreme(list: &Object, kind: usize, last: bool) -> i64 {
    if list.len == 0 {
        fail("a lista está vazia");
    }
    let sorted = unsafe { &mut *copy(list) };
    sort(sorted, kind);
    sorted.values()[if last { list.len - 1 } else { 0 }]
}

extern "C" fn min_item(list: &Object, kind: usize) -> i64 {
    extreme(list, kind, false)
}

extern "C" fn max_item(list: &Object, kind: usize) -> i64 {
    extreme(list, kind, true)
}

// ---- Dicionários ----

/// Um dicionário é um objeto com três listas: as chaves e os valores, pela ordem em
/// que entraram, e um índice. O índice diz em que lugar está cada chave, mais um; o
/// sítio onde se começa a procurar sai de uma conta feita com a chave.
struct Map {
    keys: &'static mut Object,
    values: &'static mut Object,
    index: &'static mut Object,
}

/// Até aqui, procurar uma a uma é mais rápido do que fazer contas.
const FEW_KEYS: usize = 8;

fn hash(key: i64, kind: &Type) -> usize {
    let mix = |hash: u64, part: u64| (hash ^ part).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23);
    let hash = match kind {
        Type::Text => unsafe { (*(key as *const Object)).text() }.bytes().fold(7, |hash, byte| mix(hash, byte.into())),
        _ => mix(7, key as u64),
    };
    (hash ^ hash >> 32) as usize
}

impl Map {
    fn of(value: i64) -> Self {
        let parts = unsafe { (*(value as *const Object)).values() };
        let part = |index: usize| unsafe { &mut *(parts[index] as *mut Object) };
        Self { keys: part(0), values: part(1), index: part(2) }
    }

    /// Os sítios do índice onde esta chave pode estar, por ordem.
    fn trail(&self, key: i64, kind: &Type) -> impl Iterator<Item = usize> {
        let (start, len) = (hash(key, kind), self.index.len);
        // O tamanho é uma potência de dois, e há sempre lugares vazios.
        (0..len).map(move |step| start.wrapping_add(step) & (len - 1))
    }

    fn find(&self, key: i64, kind: &Type) -> Option<usize> {
        let is_it = |at: &usize| same(self.keys.values()[*at], key, kind, 0);
        if self.index.len == 0 {
            return (0..self.keys.len).find(is_it);
        }
        let places = self.trail(key, kind).map(|slot| self.index.values()[slot] as usize);
        places.take_while(|place| *place != 0).map(|place| place - 1).find(is_it)
    }

    /// Toma nota no índice da chave que está neste lugar.
    fn note(&mut self, at: usize, kind: &Type) {
        let slot = self.trail(self.keys.values()[at], kind).find(|slot| self.index.values()[*slot] == 0);
        if let Some(slot) = slot {
            self.index.change(|index| index[slot] = at as i64 + 1);
        }
    }

    fn build_index(&mut self, kind: &Type) {
        let count = self.keys.len;
        let size = if count > FEW_KEYS { (count * 4).next_power_of_two() } else { 0 };
        self.index.change(|index| {
            index.clear();
            room(index, size);
            index.resize(size, 0);
        });
        (0..if size > 0 { count } else { 0 }).for_each(|at| self.note(at, kind));
    }
}

/// De que são as chaves do dicionário com este tipo.
fn key_kind(kind: usize) -> &'static Type {
    match &runtime().types[kind] {
        Type::Map(key, _) => key,
        _ => &Type::Nothing,
    }
}

extern "C" fn make_map(key_links: bool, value_links: bool) -> *mut Object {
    let parts = [key_links, value_links, false].map(|links| make_list(links) as i64);
    new_values(Vec::from(parts), true)
}

extern "C" fn put(map: i64, key: i64, value: i64, kind: usize) {
    let (mut map, kind) = (Map::of(map), key_kind(kind));
    if let Some(at) = map.find(key, kind) {
        return map.values.change(|values| values[at] = value);
    }
    push(map.keys, key);
    push(map.values, value);
    let count = map.keys.len;
    if count > FEW_KEYS && count * 2 > map.index.len {
        map.build_index(kind);
    } else if map.index.len > 0 {
        map.note(count - 1, kind);
    }
}

fn missing(key: i64, kind: &Type) -> ! {
    let name = shown(key, kind, 1_000);
    fail(&alloc::format!("não há {name} neste dicionário; get(dicionário, chave, valor) dá outro valor quando falta"))
}

extern "C" fn look(map: i64, key: i64, kind: usize) -> i64 {
    let (map, kind) = (Map::of(map), key_kind(kind));
    match map.find(key, kind) {
        Some(at) => map.values.values()[at],
        None => missing(key, kind),
    }
}

extern "C" fn get_key(map: i64, key: i64, otherwise: i64, kind: usize) -> i64 {
    let map = Map::of(map);
    map.find(key, key_kind(kind)).map_or(otherwise, |at| map.values.values()[at])
}

extern "C" fn contains_key(map: i64, key: i64, kind: usize) -> bool {
    Map::of(map).find(key, key_kind(kind)).is_some()
}

extern "C" fn remove_key(map: i64, key: i64, kind: usize) -> i64 {
    let (mut map, kind) = (Map::of(map), key_kind(kind));
    let Some(at) = map.find(key, kind) else { missing(key, kind) };
    map.keys.change(|keys| keys.remove(at));
    let value = map.values.change(|values| values.remove(at));
    // Os lugares das chaves seguintes mudaram todos.
    if map.index.len > 0 {
        map.build_index(kind);
    }
    value
}

extern "C" fn len_map(map: i64) -> i64 {
    Map::of(map).keys.len as i64
}

extern "C" fn clear_map(map: i64) {
    let map = Map::of(map);
    [map.keys, map.values, map.index].into_iter().for_each(|part| clear_list(part));
}

extern "C" fn copy_map(map: i64) -> *mut Object {
    let map = Map::of(map);
    new_values(Vec::from([copy(map.keys) as i64, copy(map.values) as i64, copy(map.index) as i64]), true)
}

extern "C" fn keys(map: i64) -> *mut Object {
    copy(Map::of(map).keys)
}

extern "C" fn values(map: i64) -> *mut Object {
    copy(Map::of(map).values)
}

// ---- O resto do mundo ----

extern "C" fn print(text: &Object) {
    system::write(text.text());
}

extern "C" fn input(question: &Object) -> *mut Object {
    // A última linha da pergunta vai com o pedido, para não se apagar ao corrigir.
    let (before, last) = question.text().rsplit_once('\n').unwrap_or(("", question.text()));
    if !before.is_empty() {
        println!("{before}");
    }
    read_answer(last)
}

extern "C" fn input_plain() -> *mut Object {
    read_answer("")
}

fn read_answer(question: &str) -> *mut Object {
    maybe_glimpse(system::time());
    match system::read_line(question) {
        Ok(line) => new_text(line),
        // Leu-se tudo o que o comando anterior tinha mostrado.
        Err(abi::NOT_FOUND) => system::exit(0),
        Err(_) => system::exit(130),
    }
}

extern "C" fn given_lines() -> *mut Object {
    new_texts(String::from_utf8_lossy(&system::given()).lines().map(String::from))
}

extern "C" fn arguments() -> *mut Object {
    new_texts(runtime().arguments.iter().cloned())
}

extern "C" fn exit() {
    finish();
    system::exit(0)
}

extern "C" fn sleep(milliseconds: i64) {
    maybe_glimpse(system::time());
    system::sleep(milliseconds.max(0) as u64);
}

/// Um computador sem som corre os programas na mesma, só que calados.
fn play_tones(tones: &[abi::Tone]) {
    if tones.len() > abi::MAX_TONES || system::play_tones(tones) == Err(abi::NO_ROOM) {
        fail("são notas a mais ao mesmo tempo");
    }
}

extern "C" fn sound(frequency: u64, milliseconds: i64) {
    let frequency = (f64::from_bits(frequency) * 1_000.0) as u32;
    let duration = milliseconds.clamp(0, 60_000) as u32;
    play_tones(&[abi::Tone { wave: abi::WAVE_SQUARE, volume: 60, frequency, delay: 0, duration }]);
}

extern "C" fn play(text: &Object) {
    play_at(text, 120);
}

extern "C" fn play_at(text: &Object, speed: i64) {
    match music::read(text.text(), speed.clamp(10, 1_000) as u32) {
        Ok(tones) => play_tones(&tones),
        Err(reason) => fail(&reason),
    }
}

extern "C" fn playing() -> bool {
    system::sound_left() > 0
}

extern "C" fn silence() {
    system::stop_sound();
}

extern "C" fn time() -> i64 {
    system::time() as i64
}

extern "C" fn date() -> i64 {
    system::date() as i64
}

extern "C" fn read(name: &Object) -> *mut Object {
    let name = name.text();
    let explain = |reason: &str| -> ! { fail(&alloc::format!("não consegui ler {name}: {reason}")) };
    match system::read_file(name).map(String::from_utf8) {
        Ok(Ok(text)) => new_text(text),
        Ok(Err(_)) => explain("não é texto"),
        Err(abi::NOT_FOUND) => explain("não existe"),
        Err(abi::NO_ROOM) => explain("é grande demais"),
        Err(abi::DENIED) => explain("não deste autorização"),
        Err(_) => explain("não é um ficheiro"),
    }
}

extern "C" fn save(name: &Object, text: &Object) {
    if let Err(error) = system::write_file(name.text(), text.text().as_bytes()) {
        let reason = match error {
            abi::NO_ROOM => "não cabe no disco",
            abi::DENIED => "não deste autorização",
            _ => "o nome não serve",
        };
        fail(&alloc::format!("não consegui guardar {}: {reason}", name.text()));
    }
}

extern "C" fn exists(name: &Object) -> bool {
    system::read_file(name.text()).is_ok()
}

// ---- A rede ----

impl http::Stream for Connection {
    fn now_ms() -> u64 { system::time() }

    type Error = i64;

    fn read(&mut self, data: &mut [u8]) -> Result<usize, i64> {
        Connection::read(self, data)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), i64> {
        Connection::write(self, data)
    }
}

fn get(url: &str) -> Result<String, String> {
    let open = |url: &Url| Connection::open(&url.host, url.port, url.secure);
    let reason = match http::get(url, open) {
        Ok((_, response)) if response.status == 200 => return Ok(response.text()),
        Ok((_, response)) => return Err(alloc::format!("o servidor respondeu {}", response.status)),
        Err(http::Error::BadUrl) => "o endereço não está bem escrito",
        Err(http::Error::BadAnswer) => "o servidor respondeu algo que não se percebe",
        Err(http::Error::Timeout) => "O servidor demorou demasiado.",
        Err(http::Error::UnsafeRedirect) => "O redirecionamento foi bloqueado por segurança.",
        Err(http::Error::TooBig) => "a página é grande demais",
        Err(http::Error::Lost) => "a página anda às voltas de um sítio para outro",
        Err(http::Error::Network(error)) => explain_network(error),
    };
    Err(reason.to_string())
}

fn explain_network(error: i64) -> &'static str {
    match error {
        abi::DENIED => "não deste autorização",
        abi::NO_NETWORK => "não há rede",
        abi::NO_SUCH_NAME => "esse nome não existe",
        abi::NO_ANSWER => "não respondeu",
        abi::NOBODY_THERE => "ninguém atende",
        abi::CUT => "a ligação foi cortada",
        abi::NOT_SECURE => "não foi possível fazer uma ligação segura",
        abi::DAMAGED => "algo estragou a ligação segura",
        abi::UNTRUSTED => "ninguém de confiança garante que o site é mesmo esse",
        abi::WRONG_NAME => "quem respondeu foi outro site",
        abi::EXPIRED => "o certificado do site está fora do prazo",
        abi::NO_ROOM => "há ligações a mais, ou a porta já está a uso",
        _ => "a porta tem de ser de 1 a 65535",
    }
}

extern "C" fn fetch(url: &Object) -> *mut Object {
    match get(url.text()) {
        Ok(text) => new_text(text),
        Err(reason) => fail(&alloc::format!("não consegui ir buscar {}: {reason}", url.text())),
    }
}

/// Se correr mal, fica com o outro texto em vez de parar.
extern "C" fn fetch_or(url: &Object, otherwise: *mut Object) -> *mut Object {
    get(url.text()).map_or(otherwise, new_text)
}

/// Espera que alguém peça uma página a esta porta. Devolve o que pediu, como "/ola".
extern "C" fn request(port: i64) -> *mut Object {
    let state = runtime();
    // Quem pediu antes e ficou sem resposta não fica à espera para sempre.
    if state.visitor.is_some() {
        answer("404 Not Found", "");
    }
    if state.port != port {
        if state.port != 0 {
            fail("um programa só atende numa porta");
        }
        if let Err(error) = u16::try_from(port).map_err(|_| abi::BAD_ARGUMENT).and_then(system::listen) {
            fail(&alloc::format!("não consigo atender na porta {port}: {}", explain_network(error)));
        }
        state.port = port;
    }
    loop {
        let Some(mut visitor) = Connection::accept(60_000) else { continue };
        let mut data = Vec::new();
        let mut buffer = [0; 1024];
        while !data.windows(4).any(|end| end == b"\r\n\r\n") && data.len() < 16 << 10 {
            match visitor.read(&mut buffer) {
                Ok(count) if count > 0 => data.extend_from_slice(&buffer[..count]),
                _ => break,
            }
        }
        let text = String::from_utf8_lossy(&data);
        let mut words = text.lines().next().unwrap_or("").split(' ');
        if let (Some("GET"), Some(path)) = (words.next(), words.next()) {
            state.visitor = Some(visitor);
            return new_text(path.to_string());
        }
    }
}

fn answer(status: &str, text: &str) {
    if let Some(mut visitor) = runtime().visitor.take() {
        let kind = if text.trim_start().starts_with('<') { "html" } else { "plain" };
        let head = alloc::format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/{kind}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            text.len(),
        );
        // Se já se foi embora, não faz mal.
        let _ = visitor.write(head.as_bytes()).and_then(|()| visitor.write(text.as_bytes()));
    }
}

extern "C" fn reply(text: &Object) {
    if runtime().visitor.is_none() {
        fail("ninguém está à espera de resposta; usa request primeiro");
    }
    answer("200 OK", text.text());
}

// ---- A janela ----

fn the_window() -> &'static mut Window {
    runtime().window.as_mut().unwrap_or_else(|| fail("ainda não há janela; abre uma com window(\"nome\", 400, 300)"))
}

extern "C" fn window(title: &Object, width: i64, height: i64) {
    if runtime().window.is_some() {
        fail("um programa só pode ter uma janela");
    }
    if !(40..=2000).contains(&width) || !(40..=2000).contains(&height) {
        fail("a janela tem de ter entre 40 e 2000 de lado");
    }
    match Window::open(title.text(), width as i32, height as i32) {
        Ok(window) => runtime().window = Some(window),
        Err(_) => fail("só há janelas no ambiente de trabalho"),
    }
    runtime().last_frame = system::time();
}

/// O nome de uma tecla: a própria letra, ou uma palavra.
fn key_name(code: u32) -> Option<String> {
    let name = match code {
        abi::KEY_ENTER => "enter",
        abi::KEY_TAB => "tab",
        abi::KEY_BACKSPACE => "backspace",
        abi::KEY_DELETE => "delete",
        abi::KEY_ESCAPE => "escape",
        abi::KEY_UP => "up",
        abi::KEY_DOWN => "down",
        abi::KEY_LEFT => "left",
        abi::KEY_RIGHT => "right",
        abi::KEY_HOME => "home",
        abi::KEY_END => "end",
        abi::KEY_PAGE_UP => "pageup",
        abi::KEY_PAGE_DOWN => "pagedown",
        _ if code > abi::KEY_CTRL => return Some(alloc::format!("ctrl+{}", char::from_u32(code - abi::KEY_CTRL)?)),
        _ => return char::from_u32(code).map(String::from),
    };
    Some(name.to_string())
}

/// Mostra o que se desenhou e espera até passarem estes milissegundos desde a última
/// vez. Falso quando a pessoa fechou a janela.
extern "C" fn frame(milliseconds: i64) -> bool {
    maybe_glimpse(system::time());
    if runtime().next.is_some() {
        // O programa novo começa por voltar aqui.
        unsafe { leave_code(&raw const BACK as *const u64) };
    }
    the_window().show();
    let state = runtime();
    state.gui.new_frame(state.mouse.down, &mut state.keys);
    state.mouse.clicked = false;
    state.mouse.wheel = 0;
    state.mouse.right = false;
    state.chosen.clear();
    let now = system::time();
    let end = (state.last_frame + milliseconds.clamp(0, 60_000) as u64).max(now);
    state.last_frame = end;
    loop {
        let left = end.saturating_sub(system::time());
        let Some((kind, a, b)) = the_window().wait(left) else {
            if left == 0 {
                break;
            }
            continue;
        };
        let mouse = &mut state.mouse;
        match kind {
            abi::EVENT_KEY => {
                let Some(name) = key_name(a as u32) else { continue };
                if !state.held.contains(&name) {
                    state.held.push(name.clone());
                }
                if state.keys.len() < MAX_KEYS {
                    state.keys.push(name);
                }
            }
            abi::EVENT_LIFT => {
                let name = key_name(a as u32);
                state.held.retain(|other| Some(other) != name.as_ref());
            }
            abi::EVENT_PRESS => {
                (mouse.x, mouse.y, mouse.down, mouse.clicked) = (a, b, true, true);
                // O que vier depois já é para o sítio onde se carregou: fica para a próxima.
                break;
            }
            abi::EVENT_MENU => {
                (mouse.x, mouse.y, mouse.right) = (a, b, true);
                break;
            }
            abi::EVENT_CHOSEN => state.chosen = state.menu.get(a as usize).cloned().unwrap_or_default(),
            abi::EVENT_DRAG => (mouse.x, mouse.y) = (a, b),
            abi::EVENT_RELEASE => (mouse.x, mouse.y, mouse.down) = (a, b, false),
            abi::EVENT_WHEEL => mouse.wheel += i64::from(a),
            abi::EVENT_CLOSE => {
                state.closed = true;
                break;
            }
            _ => {}
        }
    }
    !state.closed
}

extern "C" fn width() -> i64 {
    the_window().width.into()
}

extern "C" fn height() -> i64 {
    the_window().height.into()
}

extern "C" fn key() -> *mut Object {
    let keys = &mut runtime().keys;
    new_text(if keys.is_empty() { String::new() } else { keys.remove(0) })
}

/// A tecla está em baixo? Uma letra conta com e sem shift.
extern "C" fn held(name: &Object) -> bool {
    let name = name.text().to_lowercase();
    runtime().held.iter().any(|key| key.to_lowercase() == name)
}

extern "C" fn clicked() -> bool {
    runtime().mouse.clicked
}

extern "C" fn mouse_down() -> bool {
    runtime().mouse.down
}

/// Se carregaram no botão direito desde a última imagem.
extern "C" fn right_clicked() -> bool {
    runtime().mouse.right
}

/// Abre um menu ao pé do rato. O que se escolher aparece em `chosen`.
extern "C" fn menu(names: &Object) {
    // Uma mudança de linha dentro de um nome seria outro nome.
    let names: Vec<String> = names.values().iter().map(|name| unsafe { (*(*name as *const Object)).text() }.replace('\n', " ")).collect();
    if names.is_empty() {
        return;
    }
    let state = runtime();
    let shown: Vec<&str> = names.iter().map(String::as_str).collect();
    the_window().menu(state.mouse.x, state.mouse.y, &shown);
    state.menu = names;
}

extern "C" fn chosen() -> *mut Object {
    new_text(runtime().chosen.clone())
}

extern "C" fn mouse_x() -> i64 {
    runtime().mouse.x.into()
}

extern "C" fn mouse_y() -> i64 {
    runtime().mouse.y.into()
}

extern "C" fn wheel() -> i64 {
    runtime().mouse.wheel
}

/// Uma medida para o ecrã. O que ficar muito longe também não se via.
fn dots(value: u64) -> i32 {
    maths::round(f64::from_bits(value)).clamp(-30_000.0, 30_000.0) as i32
}

/// A janela, para o programa lá pintar por ele.
fn sheet() -> &'static mut Window {
    runtime().gui.touched = true;
    the_window()
}

extern "C" fn clear_window(color: i64) {
    let window = sheet();
    window.fill(0, 0, window.width, window.height, color as u32);
    runtime().gui.paper = color as u32;
}

extern "C" fn rect(x: u64, y: u64, width: u64, height: u64, color: i64) {
    sheet().fill(dots(x), dots(y), dots(width), dots(height), color as u32);
}

extern "C" fn rounded(x: u64, y: u64, width: u64, height: u64, color: i64) {
    sheet().rounded(dots(x), dots(y), dots(width), dots(height), color as u32);
}

extern "C" fn circle(x: u64, y: u64, radius: u64, color: i64) {
    sheet().circle(dots(x), dots(y), dots(radius), color as u32);
}

extern "C" fn line(x: u64, y: u64, to_x: u64, to_y: u64, color: i64) {
    sheet().line((dots(x), dots(y)), (dots(to_x), dots(to_y)), color as u32);
}

extern "C" fn label(x: u64, y: u64, text: &Object, size: i64, color: i64) {
    sheet().text(dots(x), dots(y), size.clamp(6, 200) as i32, color as u32, text.text());
}

extern "C" fn image(x: u64, y: u64, width: i64, dots_list: &Object, kind: usize) {
    if runtime().types[kind] != Type::Int {
        fail("uma imagem é uma lista de cores, [int]");
    }
    if width <= 0 || width > 4096 || dots_list.len % width as usize != 0 {
        fail("a lista tem de ter as linhas todas com esta largura");
    }
    let mut pixels = Vec::new();
    room(&mut pixels, dots_list.len);
    pixels.extend(dots_list.values().iter().map(|color| *color as u32));
    sheet().pixels(dots(x), dots(y), width as i32, &pixels);
}

/// Uma imagem do disco, lida só da primeira vez.
fn picture(name: &str) -> &'static Picture {
    let read = || {
        // Primeiro ao pé do programa, porque as imagens costumam vir com ele.
        let near = runtime().names.first().map_or(name.into(), |program| places::beside(program, name));
        system::read_file(&near).or_else(|error| if error == abi::NOT_FOUND { system::read_file(name) } else { Err(error) }).map_err(|error| match error {
            abi::NOT_FOUND => "não existe",
            abi::DENIED => "não deste autorização",
            _ => "não é um ficheiro",
        })
    };
    runtime().sprites.original(name, system::time(), read).unwrap_or_else(|reason| fail(&alloc::format!("não consegui abrir a imagem {name}: {reason}")))
}

fn draw_at(name: &str, x: i32, y: i32, width: i32, height: i32) {
    let window = sheet();
    let is_outside = x >= window.width || y >= window.height || x + width.abs() <= 0 || y + height.abs() <= 0;
    if width == 0 || height == 0 || is_outside {
        return;
    }
    if width.abs() > 4096 || height.abs() > 4096 {
        fail("uma imagem não pode ter mais de 4096 pontos de lado");
    }
    let sprite = runtime().sprites.sized(name, width, height);
    let draw = if sprite.is_solid { Window::pixels } else { Window::sprite };
    draw(window, x, y, sprite.width as i32, &sprite.pixels);
}

extern "C" fn draw(name: &Object, x: u64, y: u64) {
    let picture = picture(name.text());
    draw_at(name.text(), dots(x), dots(y), picture.width as i32, picture.height as i32);
}

/// Com uma medida negativa, a imagem fica virada ao contrário.
extern "C" fn draw_sized(name: &Object, x: u64, y: u64, width: u64, height: u64) {
    picture(name.text());
    draw_at(name.text(), dots(x), dots(y), dots(width), dots(height));
}

extern "C" fn picture_width(name: &Object) -> i64 {
    picture(name.text()).width as i64
}

extern "C" fn picture_height(name: &Object) -> i64 {
    picture(name.text()).height as i64
}

extern "C" fn rgb(red: i64, green: i64, blue: i64) -> i64 {
    [red, green, blue].iter().fold(0, |color, part| color << 8 | (*part).clamp(0, 255))
}

/// A janela, o que há para lá pôr, e o rato e o teclado.
fn with_gui<T>(action: impl FnOnce(&mut Gui, &Window, &mut Hands) -> T) -> T {
    let window = the_window();
    let Runtime { gui, mouse, keys, .. } = runtime();
    action(gui, window, &mut hands(mouse, keys))
}

fn hands<'a>(mouse: &Mouse, keys: &'a mut Vec<String>) -> Hands<'a> {
    Hands { x: mouse.x, y: mouse.y, down: mouse.down, clicked: mouse.clicked, wheel: mouse.wheel, keys }
}

extern "C" fn title(text: &Object) {
    with_gui(|gui, window, hands| gui.title(window, hands, text.text()));
}

extern "C" fn say(text: &Object) {
    with_gui(|gui, window, hands| gui.say(window, hands, text.text()));
}

extern "C" fn button(text: &Object) -> bool {
    with_gui(|gui, window, hands| gui.button(window, hands, text.text()))
}

extern "C" fn button_at(x: u64, y: u64, width: u64, height: u64, text: &Object) -> bool {
    runtime().gui.touched = true;
    with_gui(|gui, window, hands| gui.button_at(window, hands, (dots(x), dots(y), dots(width), dots(height)), text.text()))
}

extern "C" fn check(text: &Object, on: bool) -> bool {
    with_gui(|gui, window, hands| gui.check(window, hands, text.text(), on))
}

extern "C" fn slider(text: &Object, value: i64, from: i64, to: i64) -> i64 {
    let whole = |value: f64| maths::round(value) as i64;
    let range = (from as f64, to as f64);
    whole(with_gui(|gui, window, hands| gui.slider(window, hands, text.text(), value as f64, range, 1.0, |value| whole(value).to_string())))
}

extern "C" fn slider_float(text: &Object, value: u64, from: u64, to: u64) -> u64 {
    let [value, from, to] = [value, from, to].map(f64::from_bits);
    with_gui(|gui, window, hands| gui.slider(window, hands, text.text(), value, (from, to), (to - from) / 100.0, |value| alloc::format!("{value:.2}"))).to_bits()
}

extern "C" fn field(name: &Object, value: *mut Object) -> *mut Object {
    let new = with_gui(|gui, window, hands| gui.field(window, hands, name.text(), unsafe { &*value }.text()));
    new.map_or(value, new_text)
}

fn all_texts(list: &Object) -> Vec<&str> {
    list.values().iter().map(|item| unsafe { &*(*item as *const Object) }.text()).collect()
}

extern "C" fn choose(options: &Object, chosen: i64) -> i64 {
    with_gui(|gui, window, hands| gui.choose(window, hands, &all_texts(options), chosen))
}

extern "C" fn list(items: &Object, chosen: i64, rows: i64) -> i64 {
    with_gui(|gui, window, hands| gui.list(window, hands, &all_texts(items), chosen, rows.max(1) as usize))
}

extern "C" fn row(count: i64) {
    if !(1..=20).contains(&count) {
        fail("uma linha leva entre 1 e 20 coisas");
    }
    runtime().gui.row(count as usize);
}

extern "C" fn gap(height: i64) {
    runtime().gui.gap(height.clamp(0, 1_000) as i32);
}

/// O endereço de uma função, para pôr na mesa.
struct Address(*const ());
unsafe impl Sync for Address {}

macro_rules! addresses {
    ($($name:literal = $function:ident($($parameter:ident),*) -> $result:ident;)*) => {
        static FUNCTIONS: [Address; builtins::BUILTINS.len()] = [$(Address($function as *const ())),*];
    };
}
all_builtins!(addresses);
