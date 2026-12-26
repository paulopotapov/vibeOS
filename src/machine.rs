//! O que a máquina disse ter, na árvore de dispositivos que deixou na RAM.

use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::dtb::Tree;

static DTB: AtomicUsize = AtomicUsize::new(0);

pub fn init(dtb: usize) {
    DTB.store(dtb, Ordering::Relaxed);
}

/// A árvore fica onde estava: o kernel nunca usa essa memória para mais nada.
pub fn tree() -> Option<Tree<'static>> {
    let start = DTB.load(Ordering::Relaxed);
    if start == 0 {
        return None;
    }
    let bytes = |len| unsafe { core::slice::from_raw_parts(ptr::with_exposed_provenance::<u8>(start), len) };
    Tree::new(bytes(Tree::size(bytes(8))?))
}

/// Chama `visit` com o endereço e a IRQ de cada dispositivo deste tipo.
pub fn each_device(kind: &str, mut visit: impl FnMut(usize, u32)) {
    let Some(tree) = tree() else { return };
    tree.each(|node| {
        if let (true, Some((base, _)), Some(irq)) = (node.is(kind), node.region(), node.irq()) {
            visit(base, irq);
        }
    });
}
