//! Memória virtual. Cada endereço passa por tabelas que dizem se existe e o que
//! se pode fazer lá: código lê-se e executa-se, dados leem-se e escrevem-se, e
//! tudo o resto dá um crash logo, em vez de estragar memória em silêncio.
//!
//! O kernel vê a RAM nos endereços verdadeiros dela. As pilhas das tarefas são a
//! exceção: moram numa zona à parte, com espaço proibido por baixo de cada uma.

use core::arch::asm;
use core::sync::atomic::{AtomicUsize, Ordering};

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
const NO_KERNEL_EXEC: u64 = 1 << 53;
const NO_USER_EXEC: u64 = 1 << 54;
const ADDRESS: u64 = 0x0000_ffff_ffff_f000;

/// O que se pode fazer com uma página do kernel.
#[derive(Clone, Copy)]
pub enum Access {
    Code,
    ReadOnly,
    Data,
    Device,
}

impl Access {
    fn bits(self) -> u64 {
        // O índice em MAIR (bits 2 a 4): 0 para dispositivos, 1 para RAM com cache.
        const RAM: u64 = 1 << 2 | SHARED | ACCESSED | NO_USER_EXEC;
        match self {
            Access::Code => RAM | READ_ONLY,
            Access::ReadOnly => RAM | READ_ONLY | NO_KERNEL_EXEC,
            Access::Data => RAM | NO_KERNEL_EXEC,
            Access::Device => ACCESSED | NO_KERNEL_EXEC | NO_USER_EXEC,
        }
    }
}

/// Zona das pilhas: uma janela por tarefa, com a pilha encostada ao fim. O resto
/// da janela não existe, por isso uma pilha que cresça demais bate aí.
const STACKS: usize = 128 * GIB;
const STACK_WINDOW: usize = 1 << 20;
const MAX_STACKS: usize = 1024;

unsafe extern "C" {
    static __image_start: u8;
    static __rodata_start: u8;
    static __data_start: u8;
    static __stack_guard: u8;
    static __image_end: u8;
    fn enable_mmu(table: usize, mair: u64, tcr: u64, start: usize, end: usize);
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

/// A entrada que descreve `address`, no nível 2 (2 MiB) ou 3 (uma página). Cria
/// as tabelas que faltarem pelo caminho.
fn entry(address: usize, level: usize) -> Option<*mut u64> {
    let mut table = (&raw mut EARLY_TABLES).cast::<Table>();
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

fn map_page(address: usize, physical: usize, access: Access) -> Option<()> {
    let entry = entry(address, 3)?;
    unsafe { entry.write_volatile(physical as u64 | access.bits() | TABLE_OR_PAGE | VALID) };
    Some(())
}

fn map_block(address: usize, access: Access) -> Option<()> {
    let entry = entry(address, 2)?;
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
