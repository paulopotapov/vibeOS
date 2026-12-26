//! Dá e recebe de volta pedaços de memória. Não sabe nada do kernel, por isso
//! também corre nos testes do computador (`make test`).
//!
//! A memória é uma fila de blocos encostados. Cada um começa com o tamanho do
//! anterior e o seu, para os vizinhos se poderem juntar quando ficam livres. Os
//! livres estão também em listas, uma por ordem de grandeza.

use core::ptr::{self, NonNull};

/// O compilador sabe o que é pedir e devolver memória, e conta com que ninguém mexa fora do
/// que foi entregue. O cabeçalho de cada bloco está mesmo antes: sem isto, quando o
/// `dealloc` ficava metido dentro de outra função, lia-se um cabeçalho antigo.
#[inline(always)]
pub fn unknown(mut pointer: *mut u8) -> *mut u8 {
    unsafe { core::arch::asm!("/* {0} */", inout(reg) pointer, options(nostack, preserves_flags)) };
    pointer
}

const HEADER: usize = 16;
const MIN_BLOCK: usize = HEADER + 16;
const USED: usize = 1;
const LISTS: usize = 48;
/// Até este tamanho, o que se devolve fica de lado para o próximo pedido igual.
#[allow(dead_code)] // o kernel não a usa
pub const SMALL: usize = 512;
/// Entre quantos blocos livres se escolhe o mais justo.
const CHOICES: usize = 32;

#[repr(C, align(16))]
struct Block {
    /// Tamanho do bloco anterior; zero no primeiro.
    previous: usize,
    /// Tamanho deste, com o cabeçalho. O bit 0 diz se está ocupado.
    size: usize,
}

/// Num bloco livre, o espaço a seguir ao cabeçalho guarda os vizinhos na lista.
#[repr(C)]
struct Links {
    next: *mut Block,
    before: *mut Block,
}

impl Block {
    unsafe fn size(block: *mut Self) -> usize {
        unsafe { (*block).size & !USED }
    }

    unsafe fn is_used(block: *mut Self) -> bool {
        unsafe { (*block).size & USED != 0 }
    }

    unsafe fn after(block: *mut Self) -> *mut Self {
        unsafe { block.byte_add(Self::size(block)) }
    }

    unsafe fn links(block: *mut Self) -> *mut Links {
        unsafe { block.byte_add(HEADER).cast() }
    }
}

/// Os pedaços pequenos devolvidos, numa pilha por tamanho: dar e receber não custa
/// quase nada, que é o que um motor de JavaScript faz sem parar. Continuam
/// marcados como ocupados, até `flush`.
#[allow(dead_code)] // o kernel não a usa
pub struct Cache {
    bins: [*mut u8; SMALL / HEADER + 1],
}

#[allow(dead_code)] // o kernel não a usa
impl Cache {
    pub const fn new() -> Self {
        Self { bins: [ptr::null_mut(); SMALL / HEADER + 1] }
    }

    fn fits(size: usize, align: usize) -> bool {
        size <= SMALL && align <= HEADER
    }

    /// O que se pede mesmo ao heap: arredondado, para servir a todo o seu tamanho.
    fn rounded(size: usize) -> usize {
        size.max(1).next_multiple_of(HEADER)
    }

    pub fn allocate(&mut self, heap: &mut Heap, size: usize, align: usize) -> Option<NonNull<u8>> {
        if !Self::fits(size, align) {
            return heap.allocate(size, align);
        }
        let size = Self::rounded(size);
        let top = self.bins[size / HEADER];
        match NonNull::new(top) {
            Some(found) => {
                // Guardado por `free`: o início do pedaço aponta para o seguinte.
                self.bins[size / HEADER] = unsafe { top.cast::<*mut u8>().read() };
                Some(found)
            }
            None => heap.allocate(size, align),
        }
    }

    /// # Safety
    /// `pointer` tem de vir de `allocate` com este tamanho e alinhamento, ou de `resize`.
    pub unsafe fn free(&mut self, heap: &mut Heap, pointer: NonNull<u8>, size: usize, align: usize) {
        if !Self::fits(size, align) {
            return unsafe { heap.free(pointer) };
        }
        let bin = Self::rounded(size) / HEADER;
        unsafe { pointer.as_ptr().cast::<*mut u8>().write(self.bins[bin]) };
        self.bins[bin] = pointer.as_ptr();
    }

    /// Muda o tamanho sem copiar, se der.
    ///
    /// # Safety
    /// `pointer` tem de vir de `allocate` com `old` bytes.
    pub unsafe fn resize(&mut self, heap: &mut Heap, pointer: NonNull<u8>, old: usize, new: usize, align: usize) -> bool {
        match (Self::fits(old, align), Self::fits(new, align)) {
            (true, true) => Self::rounded(old) == Self::rounded(new),
            (false, false) => unsafe { heap.resize_in_place(pointer, new) },
            _ => false,
        }
    }

    /// Devolve tudo ao heap, para os vizinhos se juntarem.
    pub fn flush(&mut self, heap: &mut Heap) {
        for bin in &mut self.bins {
            while let Some(found) = NonNull::new(*bin) {
                // Só lá estão pedaços que `heap` deu e que `free` recebeu.
                unsafe {
                    *bin = found.as_ptr().cast::<*mut u8>().read();
                    heap.free(found);
                }
            }
        }
    }
}

pub struct Heap {
    lists: [*mut Block; LISTS],
    capacity: usize,
    used: usize,
    peak: usize,
    blocks: usize,
    /// Onde acaba a última memória que foi entregue.
    end: usize,
}

// Os apontadores são todos para dentro da memória que `add` entregou a este heap.
unsafe impl Send for Heap {}

fn list_of(size: usize) -> usize {
    (size.ilog2() as usize).min(LISTS - 1)
}

impl Heap {
    pub const fn new() -> Self {
        Self { lists: [ptr::null_mut(); LISTS], capacity: 0, used: 0, peak: 0, blocks: 0, end: 0 }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn used(&self) -> usize {
        self.used
    }

    /// O máximo que já esteve ocupado ao mesmo tempo.
    pub fn peak(&self) -> usize {
        self.peak
    }

    /// Quantos pedaços estão entregues.
    pub fn blocks(&self) -> usize {
        self.blocks
    }

    /// Entrega ao heap a memória de `start` a `end`. Se vier encostada à última que
    /// foi entregue, ficam as duas como uma só.
    ///
    /// # Safety
    /// Ninguém mais pode usar essa memória a partir daqui.
    pub unsafe fn add(&mut self, start: usize, end: usize) {
        let start = start.next_multiple_of(HEADER);
        let end = end & !(HEADER - 1);
        if end < start + MIN_BLOCK + HEADER {
            return;
        }
        if start == self.end {
            // O bloco vazio que marcava o fim passa a ser o cabeçalho da memória nova.
            let block = (start - HEADER) as *mut Block;
            unsafe {
                (*block).size = end - start;
                Block::after(block).write(Block { previous: end - start, size: HEADER | USED });
                self.release(block);
            }
            (self.capacity, self.end) = (self.capacity + end - start, end);
            return;
        }
        let size = end - start - HEADER;
        let block = start as *mut Block;
        unsafe {
            block.write(Block { previous: 0, size });
            // Um bloco vazio e sempre ocupado marca o fim.
            Block::after(block).write(Block { previous: size, size: HEADER | USED });
            self.insert(block);
        }
        (self.capacity, self.end) = (self.capacity + size, end);
    }

    unsafe fn insert(&mut self, block: *mut Block) {
        unsafe {
            let list = list_of(Block::size(block));
            let next = self.lists[list];
            Block::links(block).write(Links { next, before: ptr::null_mut() });
            if !next.is_null() {
                (*Block::links(next)).before = block;
            }
            self.lists[list] = block;
        }
    }

    unsafe fn remove(&mut self, block: *mut Block) {
        unsafe {
            let Links { next, before } = Block::links(block).read();
            if before.is_null() {
                self.lists[list_of(Block::size(block))] = next;
            } else {
                (*Block::links(before)).next = next;
            }
            if !next.is_null() {
                (*Block::links(next)).before = before;
            }
        }
    }

    unsafe fn resize(block: *mut Block, size: usize, used: usize) {
        unsafe {
            (*block).size = size | used;
            (*Block::after(block)).previous = size;
        }
    }

    /// Fica com os primeiros `size` bytes de `block`, que está fora das listas, e
    /// devolve às listas o que sobrar.
    unsafe fn trim(&mut self, block: *mut Block, size: usize) {
        unsafe {
            let total = Block::size(block);
            if total - size >= MIN_BLOCK {
                let rest = block.byte_add(size);
                rest.write(Block { previous: size, size: total - size });
                (*block).size = size | USED;
                (*Block::after(rest)).previous = total - size;
                self.release(rest);
            } else {
                (*block).size = total | USED;
            }
        }
    }

    /// Põe um bloco nas listas, junto com os vizinhos que também estejam livres.
    unsafe fn release(&mut self, mut block: *mut Block) {
        unsafe {
            let mut size = Block::size(block);
            let after = Block::after(block);
            if !Block::is_used(after) {
                self.remove(after);
                size += Block::size(after);
            }
            let previous = (*block).previous;
            if previous != 0 {
                let before = block.byte_sub(previous);
                if !Block::is_used(before) {
                    self.remove(before);
                    size += previous;
                    block = before;
                }
            }
            Self::resize(block, size, 0);
            self.insert(block);
        }
    }

    fn block_size(size: usize) -> Option<usize> {
        Some(size.checked_add(HEADER)?.checked_next_multiple_of(HEADER)?.max(MIN_BLOCK))
    }

    /// Distância entre o início do bloco e a parte dele que serve: a memória
    /// entregue tem de ficar alinhada, e o que sobrar antes tem de dar um bloco.
    fn padding(block: *mut Block, align: usize) -> usize {
        let start = block as usize + HEADER;
        let padding = start.next_multiple_of(align) - start;
        if padding == 0 || padding >= MIN_BLOCK {
            padding
        } else {
            (start + MIN_BLOCK).next_multiple_of(align) - start
        }
    }

    /// Fica com o bloco mais justo de entre os primeiros que servem. Se calhasse um
    /// qualquer, os pedaços pequenos iam partir os blocos grandes que acabaram de ficar
    /// livres, e um programa que pede e devolve uma imagem de cada vez nunca os
    /// encontrava inteiros.
    ///
    /// `align` tem de ser uma potência de dois.
    pub fn allocate(&mut self, size: usize, align: usize) -> Option<NonNull<u8>> {
        let need = Self::block_size(size)?;
        unsafe {
            for list in list_of(need)..LISTS {
                let mut block = self.lists[list];
                let mut best: Option<(*mut Block, usize)> = None;
                let mut choices = CHOICES;
                while !block.is_null() && choices > 0 {
                    let (size, padding) = (Block::size(block), Self::padding(block, align));
                    if size >= need.checked_add(padding)? {
                        choices -= 1;
                        if best.is_none_or(|(best, _)| size < Block::size(best)) {
                            best = Some((block, padding));
                        }
                        if size == need {
                            break;
                        }
                    }
                    block = (*Block::links(block)).next;
                }
                if let Some((block, padding)) = best {
                    self.remove(block);
                    return Some(self.take(block, padding, need));
                }
            }
        }
        None
    }

    unsafe fn take(&mut self, mut block: *mut Block, padding: usize, need: usize) -> NonNull<u8> {
        unsafe {
            if padding != 0 {
                let size = Block::size(block) - padding;
                let aligned = block.byte_add(padding);
                aligned.write(Block { previous: padding, size: size | USED });
                (*Block::after(aligned)).previous = size;
                (*block).size = padding;
                self.insert(block);
                block = aligned;
            }
            self.trim(block, need);
            self.used += Block::size(block);
            self.peak = self.peak.max(self.used);
            self.blocks += 1;
            NonNull::new_unchecked(block.byte_add(HEADER).cast())
        }
    }

    /// Recebe de volta o que `allocate` deu. Entra em pânico se o cabeçalho não
    /// bater certo: libertar duas vezes ou escrever fora do sítio aparece aqui.
    ///
    /// # Safety
    /// `pointer` tem de vir deste heap e ninguém o pode voltar a usar.
    pub unsafe fn free(&mut self, pointer: NonNull<u8>) {
        unsafe {
            let block = pointer.as_ptr().byte_sub(HEADER).cast::<Block>();
            Self::verify(block);
            self.used -= Block::size(block);
            self.blocks -= 1;
            self.release(block);
        }
    }

    unsafe fn verify(block: *mut Block) {
        unsafe {
            assert!(Block::is_used(block), "memoria libertada duas vezes");
            assert!((*Block::after(block)).previous == Block::size(block), "alguem escreveu para la da sua memoria");
        }
    }

    /// Muda o tamanho sem mudar de sítio, se houver espaço a seguir.
    ///
    /// # Safety
    /// `pointer` tem de vir deste heap.
    pub unsafe fn resize_in_place(&mut self, pointer: NonNull<u8>, size: usize) -> bool {
        let Some(need) = Self::block_size(size) else { return false };
        unsafe {
            let block = pointer.as_ptr().byte_sub(HEADER).cast::<Block>();
            Self::verify(block);
            let old = Block::size(block);
            if need > old {
                let after = Block::after(block);
                if Block::is_used(after) || old + Block::size(after) < need {
                    return false;
                }
                self.remove(after);
                Self::resize(block, old + Block::size(after), USED);
            }
            self.trim(block, need);
            self.used = self.used - old + Block::size(block);
            self.peak = self.peak.max(self.used);
            true
        }
    }

    /// Percorre os blocos e as listas e confirma que contam a mesma história.
    #[cfg(test)]
    pub fn check(&self, start: usize) {
        unsafe {
            let (mut free, mut used, mut blocks) = (0, 0, 0);
            let mut block = start.next_multiple_of(HEADER) as *mut Block;
            let mut previous = 0;
            let mut was_free = false;
            while Block::size(block) != HEADER {
                assert_eq!((*block).previous, previous);
                previous = Block::size(block);
                if Block::is_used(block) {
                    used += previous;
                    blocks += 1;
                    was_free = false;
                } else {
                    assert!(!was_free, "dois blocos livres seguidos");
                    free += 1;
                    was_free = true;
                }
                block = Block::after(block);
            }
            assert_eq!((used, blocks), (self.used, self.blocks));
            for (index, head) in self.lists.iter().enumerate() {
                let mut block = *head;
                while !block.is_null() {
                    assert!(!Block::is_used(block) && list_of(Block::size(block)) == index);
                    free -= 1;
                    block = (*Block::links(block)).next;
                }
            }
            assert_eq!(free, 0);
        }
    }
}
