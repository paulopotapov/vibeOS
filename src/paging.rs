//! Memória virtual. Cada endereço passa por tabelas que dizem se existe e o que
//! se pode fazer lá: código lê-se e executa-se, dados leem-se e escrevem-se, e
//! tudo o resto dá um crash logo, em vez de estragar memória em silêncio.
//!
//! O kernel vê a RAM nos endereços verdadeiros dela. As pilhas das tarefas são a
//! exceção: moram numa zona à parte, com espaço proibido por baixo de cada uma.

use alloc::vec::Vec;
use core::arch::asm;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::arch::IrqGuard;
use crate::memory;

pub const PAGE: usize = 4096;
const BLOCK: usize = 2 << 20; // 2 MiB, a maior peça que se mapeia de uma vez.
const GIB: usize = 1 << 30;
const ENTRIES: usize = 512;

#[repr(C, align(4096))]
struct Table([u64; ENTRIES]);

/// Tabelas para arrancar, antes de haver memória para pedir mais: a primeira,
/// uma por GiB e as da zona do kernel.
const EARLY: usize = 16;
static mut EARLY_TABLES: [Table; EARLY] = [const { Table([0; ENTRIES]) }; EARLY];
static EARLY_USED: AtomicUsize = AtomicUsize::new(1); // A primeira é a raiz.
/// A RAM que o kernel usa. O que passar disto é ignorado.
pub const MAX_MEMORY: usize = 8 * GIB;

const VALID: u64 = 1;
const TABLE_OR_PAGE: u64 = 1 << 1;
const READ_ONLY: u64 = 1 << 7;
const SHARED: u64 = 3 << 8;
const ACCESSED: u64 = 1 << 10;
/// A tradução só vale para o espaço onde foi feita.
const PER_SPACE: u64 = 1 << 11;
const USER: u64 = 1 << 6;
const NO_KERNEL_EXEC: u64 = 1 << 53;
const NO_USER_EXEC: u64 = 1 << 54;
const ADDRESS: u64 = 0x0000_ffff_ffff_f000;

/// O que se pode fazer com uma página. As três últimas são dos programas; as
/// outras só existem para o kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Code,
    ReadOnly,
    Data,
    Device,
    ProgramCode,
    ProgramReadOnly,
    ProgramData,
}

impl Access {
    fn bits(self) -> u64 {
        // O índice em MAIR (bits 2 a 4): 0 para dispositivos, 1 para RAM com cache.
        const RAM: u64 = 1 << 2 | SHARED | ACCESSED | NO_USER_EXEC;
        const PROGRAM: u64 = USER | PER_SPACE | NO_KERNEL_EXEC;
        match self {
            Access::Code => RAM | READ_ONLY,
            Access::ReadOnly => RAM | READ_ONLY | NO_KERNEL_EXEC,
            Access::Data => RAM | NO_KERNEL_EXEC,
            Access::Device => ACCESSED | NO_KERNEL_EXEC | NO_USER_EXEC,
            // O kernel nunca executa nada que seja de um programa.
            Access::ProgramCode => RAM & !NO_USER_EXEC | PROGRAM | READ_ONLY,
            Access::ProgramReadOnly => RAM | PROGRAM | READ_ONLY,
            Access::ProgramData => RAM | PROGRAM,
        }
    }
}

/// Zona das pilhas: uma janela por tarefa, com a pilha encostada ao fim. O resto
/// da janela não existe, por isso uma pilha que cresça demais bate aí.
const STACKS: usize = 128 * GIB;
const STACK_WINDOW: usize = 1 << 20;
const MAX_STACKS: usize = 1024;

/// A parte dos endereços que é de cada programa: a metade de cima. A de baixo é do
/// kernel e igual em todos os espaços.
pub const PROGRAMS: core::ops::Range<usize> = 256 * GIB..512 * GIB;

unsafe extern "C" {
    static __image_start: u8;
    static __rodata_start: u8;
    static __data_start: u8;
    static __stack_guard: u8;
    static __image_end: u8;
    fn enable_mmu(table: usize, mair: u64, tcr: u64, start: usize, end: usize);
    fn use_table(ttbr0: u64);
    fn forget_space(asid: u64);
    fn publish_code(start: usize, end: usize);
}

/// Primeiro endereço livre a seguir ao kernel.
pub fn image_end() -> usize {
    &raw const __image_end as usize
}

fn new_table() -> Option<*mut Table> {
    let used = EARLY_USED.load(Ordering::Relaxed);
    if used < EARLY {
        EARLY_USED.store(used + 1, Ordering::Relaxed);
        return Some(unsafe { (&raw mut EARLY_TABLES).cast::<Table>().add(used) });
    }
    Some(memory::zeroed_pages(1)?.as_ptr().cast())
}

fn barrier() {
    // A tabela tem de estar escrita antes de o CPU a voltar a consultar.
    unsafe { asm!("dsb ishst", "isb", options(nostack, preserves_flags)) };
}

/// A entrada que descreve `address` a partir desta tabela, no nível 2 (2 MiB) ou 3
/// (uma página). Cria com `new_table` as tabelas que faltarem pelo caminho.
fn entry_in(root: *mut Table, address: usize, level: usize, mut new_table: impl FnMut() -> Option<*mut Table>) -> Option<*mut u64> {
    let mut table = root;
    for current in 1..=level {
        let index = address >> (39 - 9 * current) & (ENTRIES - 1);
        let entry = unsafe { (&raw mut (*table).0).cast::<u64>().add(index) };
        if current == level {
            return Some(entry);
        }
        let value = unsafe { entry.read_volatile() };
        table = if value & VALID == 0 {
            let next = new_table()?;
            unsafe { entry.write_volatile(next as u64 | TABLE_OR_PAGE | VALID) };
            next
        } else {
            assert!(value & TABLE_OR_PAGE != 0, "um bloco inteiro nao se divide em paginas");
            (value & ADDRESS) as *mut Table
        };
    }
    None
}

fn kernel_root() -> *mut Table {
    (&raw mut EARLY_TABLES).cast()
}

fn map_page(address: usize, physical: usize, access: Access) -> Option<()> {
    let entry = entry_in(kernel_root(), address, 3, new_table)?;
    unsafe { entry.write_volatile(physical as u64 | access.bits() | TABLE_OR_PAGE | VALID) };
    Some(())
}

fn map_block(address: usize, access: Access) -> Option<()> {
    let entry = entry_in(kernel_root(), address, 2, new_table)?;
    unsafe { entry.write_volatile(address as u64 | access.bits() | VALID) };
    Some(())
}

/// Mapeia a RAM e os dispositivos e liga a MMU. A RAM vai de `start` a `end`.
pub fn init(start: usize, end: usize) -> Option<()> {
    let image = &raw const __image_start as usize;
    let rodata = &raw const __rodata_start as usize;
    let data = &raw const __data_start as usize;
    let guard = &raw const __stack_guard as usize;
    let image_end = image_end();

    // GIC, UART e virtio. O endereço zero fica por mapear de propósito.
    for device in [0x0800_0000, 0x0900_0000, 0x0a00_0000] {
        map_block(device, Access::Device)?;
    }
    // Onde está o kernel, página a página, cada parte com as suas permissões.
    let detailed_end = image_end.next_multiple_of(BLOCK);
    let end = end & !(BLOCK - 1);
    for page in (start..detailed_end).step_by(PAGE) {
        let access = match page {
            _ if page == guard => continue,
            _ if page < image => Access::ReadOnly, // DTB
            _ if page < rodata => Access::Code,
            _ if page < data => Access::ReadOnly,
            _ => Access::Data,
        };
        map_page(page, page, access)?;
    }
    for block in (detailed_end..end).step_by(BLOCK) {
        map_block(block, Access::Data)?;
    }

    // Os espaços dos programas copiam a primeira tabela, por isso as entradas dela
    // têm de estar todas feitas desde já. Só falta a da zona das pilhas.
    entry_in(kernel_root(), STACKS, 2, new_table)?;

    let features: u64;
    unsafe { asm!("mrs {value}, id_aa64mmfr0_el1", value = out(reg) features, options(nomem, nostack, preserves_flags)) };
    let physical_size = (features & 0xf).min(5);
    // Endereços de 39 bits em páginas de 4 KiB, tabelas em memória com cache, e
    // nada na metade de cima (TTBR1).
    let tcr = 25 | 1 << 8 | 1 << 10 | 3 << 12 | 1 << 23 | physical_size << 32;
    // Tipo 0: dispositivo, sem juntar nem reordenar acessos. Tipo 1: RAM com cache.
    let mair = 0xff << 8;
    unsafe {
        asm!("dsb sy", options(nostack, preserves_flags));
        enable_mmu(&raw const EARLY_TABLES as usize, mair, tcr, data, image_end);
    }
    Some(())
}

/// Cria a pilha número `slot`, com `pages` páginas, e devolve o topo dela.
pub fn create_stack(slot: usize, pages: usize) -> Option<usize> {
    assert!(slot < MAX_STACKS && pages * PAGE < STACK_WINDOW);
    let _guard = IrqGuard::new();
    let memory = memory::zeroed_pages(pages)?;
    let top = STACKS + (slot + 1) * STACK_WINDOW;
    let bottom = top - pages * PAGE;
    for page in 0..pages {
        map_page(bottom + page * PAGE, memory.as_ptr() as usize + page * PAGE, Access::Data)?;
    }
    barrier();
    Some(top)
}

/// Se um acesso falhou aqui, foi uma pilha que não chegou?
pub fn is_stack_guard(address: usize) -> bool {
    let guard = &raw const __stack_guard as usize;
    (guard..guard + PAGE).contains(&address) || (STACKS..STACKS + MAX_STACKS * STACK_WINDOW).contains(&address)
}

/// Páginas que são só de quem as pediu, e que se devolvem sozinhas.
pub struct Pages {
    start: NonNull<u8>,
    count: usize,
}

unsafe impl Send for Pages {}

impl Pages {
    /// Vêm a zeros. Nada se isso deixasse o kernel sem memória para ele.
    pub fn new(count: usize) -> Option<Self> {
        if !memory::has_room(count.checked_mul(PAGE)?) {
            return None;
        }
        Some(Self { start: memory::zeroed_pages(count)?, count })
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn address(&self) -> usize {
        self.start.as_ptr() as usize
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self.start.as_ptr(), self.count * PAGE) }
    }

    /// Vai ser executado: a cache de instruções tem de ver o que se escreveu.
    pub fn publish_code(&self) {
        unsafe { publish_code(self.address(), self.address() + self.count * PAGE) };
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        unsafe { memory::free_pages(self.start) };
    }
}

/// O que o CPU está a usar para traduzir endereços: a tabela e o número do espaço.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Active(u64);

impl Active {
    /// Só o kernel, sem nenhum programa.
    pub fn kernel() -> Self {
        Self(kernel_root() as u64)
    }

    /// O kernel está igual em todos os espaços, por isso pode mudar a qualquer hora.
    pub fn enter(self) {
        unsafe { use_table(self.0) };
    }
}

/// Que números de espaço estão a ser usados.
static ASIDS: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

/// Os endereços de um programa: o que lá está e o que se pode fazer com isso.
pub struct Space {
    asid: u64,
    /// A primeira tabela e todas as que ela alcança, fora as do kernel.
    tables: Vec<Pages>,
    regions: Vec<Region>,
}

struct Region {
    start: usize,
    pages: Pages,
    access: Access,
}

impl Space {
    pub fn new() -> Option<Self> {
        // O zero é o do kernel. Cada número só está num espaço de cada vez.
        let number = (1..ASIDS.len()).find(|number| !ASIDS[*number].swap(true, Ordering::Relaxed))?;
        let mut space = Self { asid: number as u64, tables: Vec::new(), regions: Vec::new() };
        let root = Pages::new(1)?;
        let half = ENTRIES / 2 * size_of::<u64>();
        unsafe { core::ptr::copy_nonoverlapping(kernel_root().cast::<u8>(), root.address() as *mut u8, half) };
        space.tables.push(root);
        Some(space)
    }

    pub fn active(&self) -> Active {
        Active(self.tables[0].address() as u64 | self.asid << 48)
    }

    /// Põe estas páginas no espaço a partir de `start`. Falha se já lá houver algo
    /// ou se a zona não for dos programas.
    pub fn map(&mut self, start: usize, pages: Pages, access: Access) -> Option<()> {
        let end = start.checked_add(pages.count() * PAGE)?;
        let free = |region: &Region| end <= region.start || region.start + region.pages.count() * PAGE <= start;
        if start % PAGE != 0 || start < PROGRAMS.start || end > PROGRAMS.end || !self.regions.iter().all(free) {
            return None;
        }
        if access == Access::ProgramCode {
            pages.publish_code();
        }
        let root = self.tables[0].address() as *mut Table;
        for page in 0..pages.count() {
            let tables = &mut self.tables;
            let entry = entry_in(root, start + page * PAGE, 3, || {
                let table = Pages::new(1)?;
                let address = table.address();
                tables.push(table);
                Some(address as *mut Table)
            })?;
            let physical = pages.address() + page * PAGE;
            unsafe { entry.write_volatile(physical as u64 | access.bits() | TABLE_OR_PAGE | VALID) };
        }
        barrier();
        self.regions.push(Region { start, pages, access });
        Some(())
    }

    /// Passa por esta memória do programa, um pedaço seguido de cada vez. `None` se
    /// alguma parte não for dele ou, para `write`, se ele lá não puder escrever.
    fn walk(&self, address: usize, len: usize, write: bool, mut action: impl FnMut(*mut u8, usize)) -> Option<()> {
        let end = address.checked_add(len)?;
        let mut at = address;
        while at < end {
            let region = self.regions.iter().find(|region| (region.start..region.start + region.pages.count() * PAGE).contains(&at))?;
            if write && region.access != Access::ProgramData {
                return None;
            }
            let size = (region.start + region.pages.count() * PAGE).min(end) - at;
            action((region.pages.address() + at - region.start) as *mut u8, size);
            at += size;
        }
        Some(())
    }

    /// Lê memória do programa. Se falhar, `action` pode já ter visto uma parte.
    pub fn read(&self, address: usize, len: usize, mut action: impl FnMut(&[u8])) -> Option<()> {
        self.walk(address, len, false, |start, size| action(unsafe { core::slice::from_raw_parts(start, size) }))
    }

    pub fn write(&mut self, address: usize, data: &[u8]) -> Option<()> {
        let mut rest = data;
        self.walk(address, data.len(), true, |start, size| {
            let (now, later) = rest.split_at(size);
            unsafe { core::ptr::copy_nonoverlapping(now.as_ptr(), start, size) };
            rest = later;
        })
    }

    /// Troca uma instrução do código do programa. Devolve a que lá estava. Não pede memória:
    /// pode ser numa IRQ.
    pub fn patch(&mut self, address: usize, instruction: u32) -> Option<u32> {
        let holds = |region: &&Region| (region.start..region.start + region.pages.count() * PAGE).contains(&address);
        let region = self.regions.iter().find(holds).filter(|region| region.access == Access::ProgramCode && address % 4 == 0)?;
        let place = (region.pages.address() + address - region.start) as *mut u32;
        unsafe {
            let old = place.read_volatile();
            place.write_volatile(instruction);
            publish_code(place as usize, place as usize + 4);
            Some(old)
        }
    }

    /// Bytes que este espaço ocupa.
    pub fn size(&self) -> usize {
        self.regions.iter().map(|region| region.pages.count() * PAGE).sum()
    }
}

impl Drop for Space {
    fn drop(&mut self) {
        unsafe { forget_space(self.asid) };
        ASIDS[self.asid as usize].store(false, Ordering::Relaxed);
    }
}
