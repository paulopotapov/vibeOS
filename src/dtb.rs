//! Lê a árvore de dispositivos (DTB) que a máquina deixa na RAM: diz quanta
//! memória há e que dispositivos existem. Não sabe nada do kernel, por isso
//! também corre nos testes do computador.

const MAGIC: u32 = 0xd00d_feed;
const BEGIN_NODE: u32 = 1;
const END_NODE: u32 = 2;
const PROPERTY: u32 = 3;
const NOTHING: u32 = 4;

#[derive(Clone, Copy)]
pub struct Tree<'a> {
    structure: &'a [u8],
    strings: &'a [u8],
}

/// Um dispositivo: o que diz ser e onde está.
#[derive(Clone, Copy, Default)]
pub struct Node<'a> {
    /// Lista de nomes separados por zeros, do mais específico para o mais geral.
    compatible: &'a [u8],
    device_type: &'a [u8],
    reg: &'a [u8],
    interrupts: &'a [u8],
    method: &'a [u8],
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn text(bytes: &[u8], at: usize) -> Option<&str> {
    let rest = bytes.get(at..)?;
    let end = rest.iter().position(|byte| *byte == 0)?;
    core::str::from_utf8(&rest[..end]).ok()
}

impl<'a> Tree<'a> {
    /// Tamanho total anunciado no cabeçalho, para saber quanto ler.
    pub fn size(header: &[u8]) -> Option<usize> {
        (word(header, 0)? == MAGIC).then_some(word(header, 4)? as usize)
    }

    pub fn new(blob: &'a [u8]) -> Option<Self> {
        let blob = blob.get(..Self::size(blob)?)?;
        let section = |start: usize, size: usize| {
            let start = word(blob, start)? as usize;
            blob.get(start..start.checked_add(word(blob, size)? as usize)?)
        };
        Some(Self { structure: section(8, 36)?, strings: section(12, 32)? })
    }

    /// Chama `visit` para cada nó. Uma árvore estragada acaba mais cedo.
    pub fn each(&self, mut visit: impl FnMut(&Node<'a>)) {
        let _ = self.walk(&mut visit);
    }

    fn walk(&self, visit: &mut impl FnMut(&Node<'a>)) -> Option<()> {
        let mut at = 0;
        let mut node = Node::default();
        // As propriedades vêm antes dos filhos: um nó está completo quando
        // começa outro ou quando acaba.
        let mut open = false;
        loop {
            let token = word(self.structure, at)?;
            at += 4;
            match token {
                BEGIN_NODE => {
                    if open {
                        visit(&node);
                    }
                    let name = text(self.structure, at)?;
                    node = Node::default();
                    open = true;
                    at = (at + name.len() + 1).next_multiple_of(4);
                }
                END_NODE => {
                    if open {
                        visit(&node);
                    }
                    open = false;
                }
                PROPERTY => {
                    let size = word(self.structure, at)? as usize;
                    let name = text(self.strings, word(self.structure, at + 4)? as usize)?;
                    let value = self.structure.get(at + 8..(at + 8).checked_add(size)?)?;
                    match name {
                        "compatible" => node.compatible = value,
                        "device_type" => node.device_type = value,
                        "reg" => node.reg = value,
                        "method" => node.method = value,
                        "interrupts" => node.interrupts = value,
                        _ => {}
                    }
                    at = (at + 8 + size).next_multiple_of(4);
                }
                NOTHING => {}
                _ => return Some(()),
            }
        }
    }

    /// A primeira zona de RAM: onde começa e quantos bytes tem.
    pub fn memory(&self) -> Option<(usize, usize)> {
        let mut found = None;
        self.each(|node| {
            if node.device_type == b"memory\0" && found.is_none() {
                found = node.region();
            }
        });
        found
    }
}

impl Node<'_> {
    pub fn is(&self, name: &str) -> bool {
        self.compatible.split(|byte| *byte == 0).any(|other| other == name.as_bytes())
    }

    /// Endereço e tamanho, ambos em 64 bits, como na máquina virt.
    pub fn region(&self) -> Option<(usize, usize)> {
        let long = |at| Some((word(self.reg, at)? as usize) << 32 | word(self.reg, at + 4)? as usize);
        Some((long(0)?, long(8)?))
    }

    /// O número deste CPU, se for um.
    pub fn cpu(&self) -> Option<usize> {
        (self.device_type == b"cpu\0").then(|| word(self.reg, 0))?.map(|number| number as usize)
    }

    /// Como se fazem pedidos ao firmware: "hvc" ou "smc".
    pub fn method(&self) -> Option<&str> {
        text(self.method, 0)
    }

    /// Número da primeira IRQ, como o GIC a conhece.
    pub fn irq(&self) -> Option<u32> {
        let first = if word(self.interrupts, 0)? == 0 { 32 } else { 16 };
        Some(first + word(self.interrupts, 4)?)
    }
}
