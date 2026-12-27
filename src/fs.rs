//! O sistema de ficheiros do vibeOS. Não sabe nada do kernel nem do disco
//! verdadeiro, por isso também corre nos testes do computador.
//!
//! Nunca escreve por cima do que está em uso: uma mudança vai toda para blocos
//! livres e só no fim, com uma única escrita, passa a ser a versão atual. Se a
//! luz faltar a meio, fica a versão anterior inteira. É também o que permite
//! guardar versões e voltar atrás quase de graça: basta não reciclar os blocos
//! antigos. Cada apontador leva a soma de verificação do bloco para onde aponta,
//! e assim um disco estragado nota-se em vez de devolver lixo.
//!
//! Disco: blocos 0 e 1 têm o cabeçalho, escrito num e noutro à vez; os
//! restantes têm ficheiros, pastas (ficheiros com uma lista de nomes) e blocos de
//! apontadores.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub const BLOCK: usize = 4096;
const POINTER: usize = 16;
const FAN: usize = BLOCK / POINTER;
const MAGIC: &[u8; 8] = b"vibeFS01";
const HEADERS: u32 = 2;
const MAX_NAME: usize = 255;
const MAX_DEPTH: usize = 32;
/// Blocos guardados em memória. Quando enche, começa de novo.
const CACHE: usize = 2048;
/// Versões guardadas; a mais antiga sai quando entra uma nova.
pub const MAX_VERSIONS: usize = 30;

pub type Block = [u8; BLOCK];

/// Um disco que lê e escreve blocos inteiros.
pub trait Disk {
    fn blocks(&self) -> u32;
    fn read(&mut self, block: u32, data: &mut Block) -> bool;
    fn write(&mut self, block: u32, data: &Block) -> bool;
    /// Só volta quando tudo o que foi escrito já sobrevive a uma falha de luz.
    fn flush(&mut self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound,
    AlreadyExists,
    NotDirectory,
    IsDirectory,
    NotEmpty,
    BadName,
    /// Mover uma pasta para dentro dela própria.
    InsideItself,
    Full,
    TooBig,
    /// Pastas dentro de pastas a mais.
    TooDeep,
    /// O bloco lido não é o que lá foi escrito.
    Damaged,
    /// Não há um sistema de ficheiros neste disco.
    Unformatted,
    Disk,
}

type Result<T> = core::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Directory,
}

/// Onde está um bloco, em que versão foi escrito e o que lá deve estar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pointer {
    block: u32,
    born: u32,
    sum: u64,
}

/// Um ficheiro ou uma pasta. O conteúdo é uma árvore: com altura zero, `top`
/// aponta para o único bloco de dados; com altura um, para um bloco de
/// apontadores; e assim por diante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    pub size: u64,
    pub modified: u64,
    height: u8,
    top: Pointer,
}

impl Node {
    /// Quando se escreveu a árvore do conteúdo. Numa pasta inclui as subpastas.
    pub fn revision(&self) -> u32 {
        self.top.born
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub node: Node,
}

/// O disco inteiro como estava num certo momento.
#[derive(Clone, Debug)]
pub struct Version {
    pub generation: u32,
    pub time: u64,
    pub label: String,
    root: Node,
}

fn checksum(data: &[u8]) -> u64 {
    let mut sum = 0x5662_6546_535f_3031u64 ^ data.len() as u64;
    for chunk in data.chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        sum = (sum ^ u64::from_le_bytes(word)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        sum ^= sum >> 29;
    }
    sum
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        if count > self.0.len() {
            return Err(Error::Damaged);
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().map_err(|_| Error::Damaged)?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().map_err(|_| Error::Damaged)?))
    }

    fn name(&mut self) -> Result<String> {
        let len = self.u8()?;
        let bytes = self.bytes(len.into())?;
        Ok(core::str::from_utf8(bytes).map_err(|_| Error::Damaged)?.to_string())
    }

    fn pointer(&mut self) -> Result<Pointer> {
        Ok(Pointer { block: self.u32()?, born: self.u32()?, sum: self.u64()? })
    }

    fn node(&mut self) -> Result<Node> {
        let kind = match self.u8()? {
            0 => Kind::File,
            1 => Kind::Directory,
            _ => return Err(Error::Damaged),
        };
        let height = self.u8()?;
        if height > 4 {
            return Err(Error::Damaged);
        }
        Ok(Node { kind, height, size: self.u64()?, modified: self.u64()?, top: self.pointer()? })
    }
}

fn put_name(out: &mut Vec<u8>, name: &str) {
    out.push(name.len() as u8);
    out.extend(name.as_bytes());
}

fn put_pointer(out: &mut Vec<u8>, pointer: Pointer) {
    out.extend(pointer.block.to_le_bytes());
    out.extend(pointer.born.to_le_bytes());
    out.extend(pointer.sum.to_le_bytes());
}

fn put_node(out: &mut Vec<u8>, node: &Node) {
    out.push(match node.kind {
        Kind::File => 0,
        Kind::Directory => 1,
    });
    out.push(node.height);
    out.extend(node.size.to_le_bytes());
    out.extend(node.modified.to_le_bytes());
    put_pointer(out, node.top);
}

/// Um bit por bloco: ocupado ou livre.
struct Map {
    bits: Vec<u64>,
    total: u32,
    used: u32,
    /// Onde começar a procurar, para não reler sempre o início.
    next: u32,
}

impl Map {
    fn new(total: u32) -> Self {
        let mut map = Self { bits: vec![0; (total as usize).div_ceil(64)], total, used: 0, next: HEADERS };
        for block in 0..HEADERS {
            map.take(block);
        }
        map
    }

    /// Marca um bloco como ocupado. Falso se já estava.
    fn take(&mut self, block: u32) -> bool {
        let word = &mut self.bits[block as usize / 64];
        let free = *word & 1 << (block % 64) == 0;
        *word |= 1 << (block % 64);
        self.used += u32::from(free);
        free
    }

    fn release(&mut self, block: u32) {
        let word = &mut self.bits[block as usize / 64];
        self.used -= (*word >> (block % 64) & 1) as u32;
        *word &= !(1 << (block % 64));
    }

    fn find(&mut self) -> Option<u32> {
        if self.used >= self.total {
            return None;
        }
        let mut block = self.next;
        for _ in 0..self.total {
            if block >= self.total {
                block = HEADERS;
            }
            if self.take(block) {
                self.next = block + 1;
                return Some(block);
            }
            block += 1;
        }
        None
    }
}

pub struct Fs<D: Disk> {
    disk: D,
    /// Sobe um a cada mudança gravada.
    generation: u32,
    root: Node,
    versions: Vec<Version>,
    versions_at: Node,
    map: Map,
    cache: BTreeMap<u32, Box<Block>>,
    /// Blocos escritos pela mudança em curso, e os que ela deixa de usar.
    fresh: Vec<u32>,
    stale: Vec<Pointer>,
    /// Apagar também precisa de blocos livres. Os últimos ficam só para isso.
    freeing: bool,
    /// Horas, em segundos desde 1970.
    clock: fn() -> u64,
}

const NOWHERE: Pointer = Pointer { block: 0, born: 0, sum: 0 };

fn empty(kind: Kind) -> Node {
    Node { kind, size: 0, modified: 0, height: 0, top: NOWHERE }
}

/// Separa um caminho nas suas partes, já sem `.` nem `..`.
pub fn split(path: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            name => parts.push(name),
        }
    }
    parts
}

/// O mesmo caminho escrito da maneira mais curta, sempre a começar por `/`.
pub fn clean(path: &str) -> String {
    alloc::format!("/{}", split(path).join("/"))
}

impl<D: Disk> Fs<D> {
    /// Cria um sistema de ficheiros vazio. Apaga tudo o que houver no disco.
    pub fn format(disk: D, clock: fn() -> u64) -> Result<Self> {
        let total = disk.blocks();
        if total < 16 {
            return Err(Error::Full);
        }
        let mut fs = Self {
            map: Map::new(total),
            disk,
            generation: 0,
            root: Node { modified: clock(), ..empty(Kind::Directory) },
            versions: Vec::new(),
            versions_at: empty(Kind::File),
            cache: BTreeMap::new(),
            fresh: Vec::new(),
            stale: Vec::new(),
            freeing: false,
            clock,
        };
        // Os dois cabeçalhos: um antigo não pode voltar a aparecer.
        fs.commit(fs.root)?;
        fs.commit(fs.root)?;
        Ok(fs)
    }

    /// Abre o que já está no disco, na versão mais recente que ficou inteira.
    pub fn mount(disk: D, clock: fn() -> u64) -> core::result::Result<Self, (D, Error)> {
        let mut fs = Self {
            map: Map::new(disk.blocks()),
            disk,
            generation: 0,
            root: empty(Kind::Directory),
            versions: Vec::new(),
            versions_at: empty(Kind::File),
            cache: BTreeMap::new(),
            fresh: Vec::new(),
            stale: Vec::new(),
            freeing: false,
            clock,
        };
        match fs.load() {
            Ok(()) => Ok(fs),
            Err(error) => Err((fs.disk, error)),
        }
    }

    fn load(&mut self) -> Result<()> {
        let mut best: Result<(u32, Node, Node)> = Err(Error::Unformatted);
        for slot in 0..HEADERS {
            match self.read_header(slot) {
                Ok(header) if !best.as_ref().is_ok_and(|(generation, ..)| *generation > header.0) => best = Ok(header),
                Err(Error::Disk) => return Err(Error::Disk),
                _ => {}
            }
        }
        (self.generation, self.root, self.versions_at) = best?;
        let list = self.read_all(&self.versions_at.clone())?;
        let mut reader = Reader(&list);
        while !reader.0.is_empty() {
            self.versions.push(Version {
                generation: reader.u32()?,
                time: reader.u64()?,
                label: reader.name()?,
                root: reader.node()?,
            });
        }
        self.recount()
    }

    fn read_header(&mut self, slot: u32) -> Result<(u32, Node, Node)> {
        let mut data = [0; BLOCK];
        if !self.disk.read(slot, &mut data) {
            return Err(Error::Disk);
        }
        let mut reader = Reader(&data);
        if reader.bytes(8)? != MAGIC || reader.u64()? != checksum(&data[16..]) {
            return Err(Error::Unformatted);
        }
        let generation = reader.u32()?;
        // Um disco que encolheu perdeu dados.
        if reader.u32()? > self.disk.blocks() {
            return Err(Error::Damaged);
        }
        Ok((generation, reader.node()?, reader.node()?))
    }

    /// Descobre que blocos estão em uso, a partir de tudo a que se consegue
    /// chegar. Não fica escrito no disco, por isso nunca está desatualizado.
    fn recount(&mut self) -> Result<()> {
        let mut map = Map::new(self.map.total);
        self.mark(&mut map, &self.versions_at.clone())?;
        self.mark(&mut map, &self.root.clone())?;
        for index in 0..self.versions.len() {
            let root = self.versions[index].root;
            self.mark(&mut map, &root)?;
        }
        map.next = self.map.next;
        self.map = map;
        Ok(())
    }

    fn mark(&mut self, map: &mut Map, node: &Node) -> Result<()> {
        // Se este bloco já foi contado, tudo o que está por baixo também foi.
        if node.top == NOWHERE || !self.mark_pointer(map, node.top, node.height)? {
            return Ok(());
        }
        if node.kind == Kind::Directory {
            for entry in self.entries(node)? {
                self.mark(map, &entry.node)?;
            }
        }
        Ok(())
    }

    fn mark_pointer(&mut self, map: &mut Map, pointer: Pointer, height: u8) -> Result<bool> {
        if pointer.block < HEADERS || pointer.block >= map.total {
            return Err(Error::Damaged);
        }
        if !map.take(pointer.block) {
            return Ok(false);
        }
        if height > 0 {
            for child in self.pointers(pointer)? {
                self.mark_pointer(map, child, height - 1)?;
            }
        }
        Ok(true)
    }

    fn load_block(&mut self, pointer: Pointer) -> Result<&Block> {
        if !self.cache.contains_key(&pointer.block) {
            if self.cache.len() >= CACHE {
                self.cache.clear();
            }
            let mut data = Box::new([0; BLOCK]);
            if pointer.block >= self.map.total || !self.disk.read(pointer.block, &mut data) {
                return Err(Error::Disk);
            }
            if checksum(&data[..]) != pointer.sum {
                return Err(Error::Damaged);
            }
            self.cache.insert(pointer.block, data);
        }
        Ok(&self.cache[&pointer.block])
    }

    fn pointers(&mut self, pointer: Pointer) -> Result<Vec<Pointer>> {
        let mut reader = Reader(self.load_block(pointer)?);
        let mut found = Vec::new();
        for _ in 0..FAN {
            match reader.pointer()? {
                NOWHERE => break,
                child => found.push(child),
            }
        }
        Ok(found)
    }

    /// Escreve um bloco num sítio livre.
    fn store_block(&mut self, data: &[u8]) -> Result<Pointer> {
        let reserve = if self.freeing { 0 } else { (self.map.total / 8).min(64) };
        if self.map.used + reserve >= self.map.total {
            return Err(Error::Full);
        }
        let block = self.map.find().ok_or(Error::Full)?;
        self.fresh.push(block);
        let mut full = Box::new([0; BLOCK]);
        full[..data.len()].copy_from_slice(data);
        if !self.disk.write(block, &full) {
            return Err(Error::Disk);
        }
        let sum = checksum(&full[..]);
        if self.cache.len() >= CACHE {
            self.cache.clear();
        }
        self.cache.insert(block, full);
        Ok(Pointer { block, born: self.generation + 1, sum })
    }

    fn store(&mut self, kind: Kind, data: &[u8]) -> Result<Node> {
        let mut level = Vec::new();
        for chunk in data.chunks(BLOCK) {
            level.push(self.store_block(chunk)?);
        }
        let mut height = 0;
        while level.len() > 1 {
            let mut above = Vec::new();
            for group in level.chunks(FAN) {
                let mut bytes = Vec::with_capacity(BLOCK);
                group.iter().for_each(|pointer| put_pointer(&mut bytes, *pointer));
                above.push(self.store_block(&bytes)?);
            }
            level = above;
            height += 1;
        }
        Ok(Node {
            kind,
            size: data.len() as u64,
            modified: (self.clock)(),
            height,
            top: level.first().copied().unwrap_or(NOWHERE),
        })
    }

    fn read_all(&mut self, node: &Node) -> Result<Vec<u8>> {
        let size = usize::try_from(node.size).map_err(|_| Error::Damaged)?;
        if size.div_ceil(BLOCK) > self.map.total as usize {
            return Err(Error::Damaged);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(size).map_err(|_| Error::TooBig)?;
        if node.top != NOWHERE {
            self.read_tree(node.top, node.height, size, &mut data)?;
        }
        if data.len() == size { Ok(data) } else { Err(Error::Damaged) }
    }

    fn read_tree(&mut self, pointer: Pointer, height: u8, size: usize, data: &mut Vec<u8>) -> Result<()> {
        if height > 0 {
            for child in self.pointers(pointer)? {
                self.read_tree(child, height - 1, size, data)?;
            }
        } else {
            let left = (size - data.len()).min(BLOCK);
            data.extend(&self.load_block(pointer)?[..left]);
        }
        Ok(())
    }

    /// Aponta os blocos de um ficheiro, ou só da lista de uma pasta, como já não
    /// sendo precisos na versão nova.
    fn discard(&mut self, node: &Node) -> Result<()> {
        if node.top != NOWHERE {
            self.discard_pointer(node.top, node.height)?;
        }
        Ok(())
    }

    fn discard_pointer(&mut self, pointer: Pointer, height: u8) -> Result<()> {
        if height > 0 {
            for child in self.pointers(pointer)? {
                self.discard_pointer(child, height - 1)?;
            }
        }
        self.stale.push(pointer);
        Ok(())
    }

    fn discard_all(&mut self, node: &Node) -> Result<()> {
        if node.kind == Kind::Directory {
            for entry in self.entries(node)? {
                self.discard_all(&entry.node)?;
            }
        }
        self.discard(node)
    }

    fn entries(&mut self, directory: &Node) -> Result<Vec<Entry>> {
        if directory.kind != Kind::Directory {
            return Err(Error::NotDirectory);
        }
        let data = self.read_all(directory)?;
        let mut reader = Reader(&data);
        let mut entries = Vec::new();
        while !reader.0.is_empty() {
            entries.push(Entry { name: reader.name()?, node: reader.node()? });
        }
        Ok(entries)
    }

    fn store_entries(&mut self, entries: &[Entry]) -> Result<Node> {
        let mut data = Vec::new();
        for entry in entries {
            put_name(&mut data, &entry.name);
            put_node(&mut data, &entry.node);
        }
        self.store(Kind::Directory, &data)
    }

    /// Faz uma mudança: ou fica toda gravada, ou não aconteceu nada. Se não houver
    /// espaço, as versões guardadas mais antigas vão saindo até haver.
    fn change(&mut self, action: impl Fn(&mut Self) -> Result<Node>) -> Result<()> {
        loop {
            let result = action(self).and_then(|root| self.commit(root));
            self.settle(result.is_ok());
            if result != Err(Error::Full) || self.versions.is_empty() {
                return result;
            }
            let newer = self.versions[1..].to_vec();
            self.set_versions(newer)?;
            self.recount()?;
        }
    }

    /// Arruma o que uma mudança deixou. Se falhou, os blocos dela voltam a estar
    /// livres.
    fn settle(&mut self, good: bool) {
        for block in core::mem::take(&mut self.fresh) {
            if !good {
                self.cache.remove(&block);
                self.map.release(block);
            }
        }
        self.stale.clear();
    }

    /// Torna `root` a versão atual. É a escrita do cabeçalho que conta, e tudo
    /// aquilo a que ele chega tem de estar no disco antes.
    fn commit(&mut self, root: Node) -> Result<()> {
        let generation = self.generation + 1;
        let mut body = Vec::with_capacity(BLOCK);
        body.extend(generation.to_le_bytes());
        body.extend(self.map.total.to_le_bytes());
        put_node(&mut body, &root);
        put_node(&mut body, &self.versions_at);
        body.resize(BLOCK - 16, 0);
        let mut header = [0; BLOCK];
        header[..8].copy_from_slice(MAGIC);
        header[8..16].copy_from_slice(&checksum(&body).to_le_bytes());
        header[16..].copy_from_slice(&body);
        if !(self.disk.flush() && self.disk.write(generation % HEADERS, &header) && self.disk.flush()) {
            return Err(Error::Disk);
        }
        self.generation = generation;
        self.root = root;
        // Só agora se podem reciclar os blocos antigos, e só os que nenhuma
        // versão guardada ainda usa.
        let kept = self.versions.last().map_or(0, |version| version.generation);
        for pointer in core::mem::take(&mut self.stale) {
            if pointer.born > kept {
                self.cache.remove(&pointer.block);
                self.map.release(pointer.block);
            }
        }
        Ok(())
    }

    /// Reescreve a pasta em `path` depois de `edit` lhe mexer na lista, e todas
    /// as que estão acima dela, até à raiz.
    fn edit_directory(
        &mut self,
        directory: Node,
        path: &[&str],
        edit: &mut dyn FnMut(&mut Self, &mut Vec<Entry>) -> Result<()>,
    ) -> Result<Node> {
        let mut entries = self.entries(&directory)?;
        match path.split_first() {
            Some((first, rest)) => {
                let index = position(&entries, first).map_err(|_| Error::NotFound)?;
                entries[index].node = self.edit_directory(entries[index].node, rest, edit)?;
            }
            None => edit(self, &mut entries)?,
        }
        let new = self.store_entries(&entries)?;
        self.discard(&directory)?;
        Ok(new)
    }

    fn find(&mut self, parts: &[&str]) -> Result<Node> {
        let mut node = self.root;
        for part in parts {
            let entries = self.entries(&node)?;
            node = entries[position(&entries, part).map_err(|_| Error::NotFound)?].node;
        }
        Ok(node)
    }

    pub fn stat(&mut self, path: &str) -> Result<Node> {
        self.find(&split(path))
    }

    /// O que há numa pasta, por ordem alfabética.
    pub fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        let node = self.stat(path)?;
        self.entries(&node)
    }

    pub fn read(&mut self, path: &str) -> Result<Vec<u8>> {
        let node = self.stat(path)?;
        if node.kind == Kind::Directory {
            return Err(Error::IsDirectory);
        }
        self.read_all(&node)
    }

    pub fn read_at(&mut self, path: &str, offset: usize, len: usize) -> Result<Vec<u8>> {
        let node = self.stat(path)?;
        if node.kind == Kind::Directory {
            return Err(Error::IsDirectory);
        }
        let size = usize::try_from(node.size).map_err(|_| Error::Damaged)?;
        if len == 0 || offset >= size {
            return Ok(Vec::new());
        }
        let end = offset.saturating_add(len).min(size);
        let mut all = Vec::new();
        all.try_reserve_exact(end - offset).map_err(|_| Error::TooBig)?;
        if node.top != NOWHERE {
            self.read_at_tree(node.top, node.height, size, offset, end, &mut all)?;
        }
        Ok(all)
    }

    fn read_at_tree(&mut self, pointer: Pointer, height: u8, size: usize, offset: usize, end: usize, data: &mut Vec<u8>) -> Result<()> {
        self.read_at_at(pointer, height, size, 0, offset, end, data)
    }

    fn read_at_at(&mut self, pointer: Pointer, height: u8, size: usize, block_start: usize, offset: usize, end: usize, data: &mut Vec<u8>) -> Result<()> {
        if height > 0 {
            let fan_bytes = BLOCK.checked_mul(FAN.checked_pow(height.saturating_sub(1) as u32).unwrap_or(usize::MAX)).unwrap_or(usize::MAX);
            let mut child_start = block_start;
            for child in self.pointers(pointer)? {
                let child_end = child_start.saturating_add(fan_bytes).min(size);
                if child_end > offset && child_start < end {
                    self.read_at_at(child, height - 1, size, child_start, offset, end, data)?;
                }
                child_start = child_end;
            }
        } else {
            let block_end = block_start.saturating_add(BLOCK).min(size);
            if block_end <= offset || block_start >= end {
                return Ok(());
            }
            let block = self.load_block(pointer)?;
            let from = offset.saturating_sub(block_start).max(0);
            let to = end.saturating_sub(block_start).min(BLOCK);
            if from < to {
                data.extend_from_slice(&block[from..to]);
            }
        }
        Ok(())
    }

    /// Cria o ficheiro ou troca-lhe o conteúdo todo.
    pub fn append(&mut self, path: &str, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return match self.stat(path) {
                Ok(node) if node.kind == Kind::Directory => Err(Error::IsDirectory),
                Ok(_) => Ok(()),
                Err(Error::NotFound) => self.write(path, data),
                Err(error) => Err(error),
            };
        }
        let parts = split(path);
        let (name, parent) = parts.split_last().ok_or(Error::IsDirectory)?;
        check_new(name, parent)?;
        self.change(|fs| {
            fs.edit_directory(fs.root, parent, &mut |fs, entries| {
                match position(entries, name) {
                    Ok(index) if entries[index].node.kind == Kind::Directory => Err(Error::IsDirectory),
                    Ok(index) => {
                        let mut old = fs.read_all(&entries[index].node)?;
                        old.try_reserve(data.len()).map_err(|_| Error::TooBig)?;
                        old.extend_from_slice(data);
                        let node = fs.store(Kind::File, &old)?;
                        let previous = core::mem::replace(&mut entries[index].node, node);
                        fs.discard(&previous)
                    }
                    Err(index) => {
                        let node = fs.store(Kind::File, data)?;
                        entries.insert(index, Entry { name: name.to_string(), node });
                        Ok(())
                    }
                }
            })
        })
    }

    pub fn write(&mut self, path: &str, data: &[u8]) -> Result<()> {
        let parts = split(path);
        let (name, parent) = parts.split_last().ok_or(Error::IsDirectory)?;
        check_new(name, parent)?;
        self.change(|fs| {
            fs.edit_directory(fs.root, parent, &mut |fs, entries| {
                let slot = position(entries, name);
                if let Ok(index) = slot {
                    if entries[index].node.kind == Kind::Directory {
                        return Err(Error::IsDirectory);
                    }
                }
                let node = fs.store(Kind::File, data)?;
                match slot {
                    Ok(index) => {
                        let old = core::mem::replace(&mut entries[index].node, node);
                        fs.discard(&old)
                    }
                    Err(index) => {
                        entries.insert(index, Entry { name: name.to_string(), node });
                        Ok(())
                    }
                }
            })
        })
    }

    pub fn make_directory(&mut self, path: &str) -> Result<()> {
        let parts = split(path);
        let (name, parent) = parts.split_last().ok_or(Error::AlreadyExists)?;
        check_new(name, parent)?;
        self.change(|fs| {
            let modified = (fs.clock)();
            fs.edit_directory(fs.root, parent, &mut |_, entries| {
                let index = position(entries, name).err().ok_or(Error::AlreadyExists)?;
                let node = Node { modified, ..empty(Kind::Directory) };
                entries.insert(index, Entry { name: name.to_string(), node });
                Ok(())
            })
        })
    }

    /// Apaga um ficheiro ou uma pasta. Uma pasta com coisas lá dentro só
    /// desaparece se `everything` for verdade.
    pub fn remove(&mut self, path: &str, everything: bool) -> Result<()> {
        let parts = split(path);
        let (name, parent) = parts.split_last().ok_or(Error::BadName)?;
        self.freeing = true;
        let result = self.change(|fs| {
            fs.edit_directory(fs.root, parent, &mut |fs, entries| {
                let entry = entries.remove(position(entries, name).map_err(|_| Error::NotFound)?);
                if entry.node.size > 0 && entry.node.kind == Kind::Directory && !everything {
                    return Err(Error::NotEmpty);
                }
                fs.discard_all(&entry.node)
            })
        });
        self.freeing = false;
        result
    }

    /// Muda o nome ou a pasta. Não substitui nada que já exista.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        let (from, to) = (split(from), split(to));
        let (old_name, old_parent) = from.split_last().ok_or(Error::BadName)?;
        let (new_name, new_parent) = to.split_last().ok_or(Error::AlreadyExists)?;
        check_new(new_name, new_parent)?;
        if new_parent.starts_with(&from) {
            return Err(Error::InsideItself);
        }
        let moving = self.find(&from)?;
        if new_parent.len() + self.depth(&moving)? > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        self.change(|fs| {
            let mut moved = None;
            let without = fs.edit_directory(fs.root, old_parent, &mut |_, entries| {
                moved = Some(entries.remove(position(entries, old_name).map_err(|_| Error::NotFound)?).node);
                Ok(())
            })?;
            let node = moved.ok_or(Error::NotFound)?;
            fs.edit_directory(without, new_parent, &mut |_, entries| {
                let index = position(entries, new_name).err().ok_or(Error::AlreadyExists)?;
                entries.insert(index, Entry { name: new_name.to_string(), node });
                Ok(())
            })
        })
    }

    /// Quantos níveis tem uma pasta, a contar com ela.
    fn depth(&mut self, node: &Node) -> Result<usize> {
        let mut deepest = 0;
        if node.kind == Kind::Directory {
            for entry in self.entries(node)? {
                deepest = deepest.max(self.depth(&entry.node)?);
            }
        }
        Ok(deepest + 1)
    }

    /// As versões guardadas, da mais antiga para a mais recente.
    pub fn versions(&self) -> impl Iterator<Item = &Version> {
        self.versions.iter().filter(|version| !version.label.is_empty())
    }

    /// Como `save_version`, mas se nada mudou desde a última versão essa já serve.
    pub fn ensure_version(&mut self, label: &str) -> Result<()> {
        if self.versions.last().is_some_and(|last| last.root == self.root && !last.label.is_empty()) {
            return Ok(());
        }
        self.save_version(label)
    }

    /// Guarda o disco como está agora. Não copia nada: só deixa de reciclar.
    pub fn save_version(&mut self, label: &str) -> Result<()> {
        let mut versions = self.versions.clone();
        // Se nada mudou desde a última, só o nome é que passa a ser outro.
        if versions.last().is_some_and(|last| last.root == self.root) {
            versions.pop();
        }
        let dropped = versions.len() >= MAX_VERSIONS;
        if dropped {
            versions.remove(0);
        }
        let mut end = label.len().min(60);
        while !label.is_char_boundary(end) {
            end -= 1;
        }
        versions.push(Version {
            generation: self.generation,
            time: (self.clock)(),
            label: label[..end].to_string(),
            root: self.root,
        });
        self.set_versions(versions)?;
        if dropped { self.recount() } else { Ok(()) }
    }

    fn set_versions(&mut self, versions: Vec<Version>) -> Result<()> {
        let mut data = Vec::new();
        for version in &versions {
            data.extend(version.generation.to_le_bytes());
            data.extend(version.time.to_le_bytes());
            put_name(&mut data, &version.label);
            put_node(&mut data, &version.root);
        }
        let old = (core::mem::replace(&mut self.versions, versions), self.versions_at);
        let freeing = core::mem::replace(&mut self.freeing, true);
        let result = self.store_versions(&data);
        self.freeing = freeing;
        if result.is_err() {
            (self.versions, self.versions_at) = old;
        }
        self.settle(result.is_ok());
        result
    }

    fn store_versions(&mut self, data: &[u8]) -> Result<()> {
        let old = self.versions_at;
        self.versions_at = self.store(Kind::File, data)?;
        self.discard(&old)?;
        // Esta lista não pertence a nenhuma versão: a antiga sai sempre.
        let blocks = core::mem::take(&mut self.stale);
        self.commit(self.root)?;
        for pointer in blocks {
            self.cache.remove(&pointer.block);
            self.map.release(pointer.block);
        }
        Ok(())
    }

    /// Volta a pôr o disco como estava numa versão guardada. O estado atual
    /// também fica guardado, por isso dá para desfazer.
    pub fn restore(&mut self, generation: u32) -> Result<()> {
        let wanted = |version: &&Version| version.generation == generation;
        let root = self.versions().find(wanted).ok_or(Error::NotFound)?.root;
        self.ensure_version("antes de voltar atras")?;
        self.commit(root)?;
        // `commit` decide o que reciclar pela última versão, que tem de ser o
        // passado da atual. Uma versão sem nome, que não se mostra, garante isso.
        self.ensure_version("")?;
        self.recount()
    }

    /// Quantas vezes o disco já mudou.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Bytes ocupados e bytes no total.
    pub fn usage(&self) -> (u64, u64) {
        (u64::from(self.map.used) * BLOCK as u64, u64::from(self.map.total) * BLOCK as u64)
    }

    /// Lê tudo e confirma as somas. Devolve quantos blocos leu.
    pub fn verify(&mut self) -> Result<u32> {
        self.cache.clear();
        let roots: Vec<Node> = self.versions.iter().map(|version| version.root).chain([self.root, self.versions_at]).collect();
        let mut seen = Map::new(self.map.total);
        for root in roots {
            self.verify_node(&mut seen, &root)?;
        }
        Ok(seen.used - HEADERS)
    }

    fn verify_node(&mut self, seen: &mut Map, node: &Node) -> Result<()> {
        if node.top == NOWHERE || !self.verify_pointer(seen, node.top, node.height)? {
            return Ok(());
        }
        if node.kind == Kind::Directory {
            for entry in self.entries(node)? {
                self.verify_node(seen, &entry.node)?;
            }
        }
        Ok(())
    }

    fn verify_pointer(&mut self, seen: &mut Map, pointer: Pointer, height: u8) -> Result<bool> {
        if !seen.take(pointer.block) {
            return Ok(false);
        }
        self.load_block(pointer)?;
        if height > 0 {
            for child in self.pointers(pointer)? {
                self.verify_pointer(seen, child, height - 1)?;
            }
        }
        Ok(true)
    }

    #[cfg(test)]
    pub fn into_disk(self) -> D {
        self.disk
    }

    /// Confirma que o mapa de blocos bate certo com o que se alcança no disco.
    #[cfg(test)]
    pub fn check(&mut self) {
        let before = (self.map.bits.clone(), self.map.used);
        self.recount().unwrap();
        assert_eq!(before.1, self.map.used, "blocos perdidos ou contados duas vezes");
        assert!(before.0 == self.map.bits);
    }
}

fn position(entries: &[Entry], name: &str) -> core::result::Result<usize, usize> {
    entries.binary_search_by(|entry| entry.name.as_str().cmp(name))
}

fn check_new(name: &str, parent: &[&str]) -> Result<()> {
    if parent.len() >= MAX_DEPTH {
        return Err(Error::TooDeep);
    }
    let bad = name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control);
    if bad { Err(Error::BadName) } else { Ok(()) }
}
