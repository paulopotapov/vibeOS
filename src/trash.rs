//! Lixeira do sistema em `/.lixeira`, com metadados de origem e recuperação.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::disk::Disk;
use crate::files;
use crate::fs::{self, Entry, Error, Fs, Kind};

pub const DIR: &str = "/.lixeira";
const MAX_NAME: usize = 255;

static LAST_ID: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub original: String,
    pub is_dir: bool,
}

/// Indica se o caminho é a própria lixeira ou está dentro dela.
pub fn is_inside(path: &str) -> bool {
    let clean = fs::clean(path);
    clean == DIR || clean.starts_with("/.lixeira/")
}

/// Move um ficheiro ou pasta para `/.lixeira` e guarda o caminho original em `<id>.meta`.
pub fn put(path: &str) -> Result<Item, &'static str> {
    let clean = fs::clean(path);
    if clean == "/" {
        return Err("nao se pode apagar a pasta raiz");
    }
    if is_inside(&clean) {
        return Err("esse caminho ja esta na lixeira");
    }
    let name = fs::split(&clean).last().ok_or("caminho invalido")?.to_string();

    with_fs(|fs| {
        let node = fs.stat(&clean).map_err(files::explain)?;
        let is_dir = node.kind == Kind::Directory;
        ensure_dir(fs)?;

        let entries = fs.list(DIR).map_err(files::explain)?;
        let max_on_disk = max_existing_id(&entries);
        let id = max_on_disk
            .max(LAST_ID.load(Ordering::Relaxed))
            .checked_add(1)
            .ok_or("nao ha mais numeros livres na lixeira")?;

        let stored_name = alloc::format!("{id}_{name}");
        if stored_name.len() > MAX_NAME {
            return Err("nome demasiado comprido para a lixeira");
        }
        let stored_path = alloc::format!("{DIR}/{stored_name}");
        let meta_path = alloc::format!("{DIR}/{id}.meta");

        fs.rename(&clean, &stored_path).map_err(files::explain)?;
        if let Err(error) = fs.write(&meta_path, clean.as_bytes()) {
            let _ = fs.rename(&stored_path, &clean);
            return Err(files::explain(error));
        }
        LAST_ID.store(id, Ordering::Relaxed);
        Ok(Item { id, name, original: clean, is_dir })
    })
}

/// Lista os itens atualmente na lixeira, ordenados por identificador.
pub fn list() -> Result<Vec<Item>, &'static str> {
    with_fs(|fs| {
        let entries = match fs.list(DIR) {
            Ok(entries) => entries,
            Err(Error::NotFound) => return Ok(Vec::new()),
            Err(error) => return Err(files::explain(error)),
        };
        let mut items = Vec::new();
        for entry in &entries {
            if entry.node.kind != Kind::File {
                continue;
            }
            let Some(id) = parse_meta_id(&entry.name) else { continue };
            let Some((payload_name, is_dir)) = find_payload(&entries, id) else { continue };
            let meta_path = alloc::format!("{DIR}/{}", entry.name);
            let data = fs.read(&meta_path).map_err(files::explain)?;
            let original = String::from_utf8_lossy(&data).trim_end_matches(['\r', '\n']).to_string();
            items.push(Item {
                id,
                name: payload_name.to_string(),
                original,
                is_dir,
            });
        }
        items.sort_by_key(|item| item.id);
        Ok(items)
    })
}

/// Restaura o item com `id` para o caminho original (ou para um nome livre se já existir).
pub fn restore(id: u32) -> Result<String, &'static str> {
    with_fs(|fs| {
        let meta_path = alloc::format!("{DIR}/{id}.meta");
        let data = match fs.read(&meta_path) {
            Ok(data) => data,
            Err(Error::NotFound) => return Err("esse item nao existe na lixeira"),
            Err(error) => return Err(files::explain(error)),
        };
        let original = fs::clean(String::from_utf8_lossy(&data).trim_end_matches(['\r', '\n']));
        if original == "/" || is_inside(&original) {
            return Err("caminho original invalido nos metadados");
        }

        let entries = fs.list(DIR).map_err(files::explain)?;
        let Some((payload_name, _)) = find_payload(&entries, id) else {
            return Err("ficheiro da lixeira nao encontrado");
        };
        let stored_path = alloc::format!("{DIR}/{id}_{payload_name}");
        let target = collision_free_path(fs, &original)?;
        ensure_parents(fs, &target)?;

        fs.rename(&stored_path, &target).map_err(files::explain)?;
        if let Err(error) = fs.remove(&meta_path, false) {
            let _ = fs.rename(&target, &stored_path);
            return Err(files::explain(error));
        }
        Ok(target)
    })
}

/// Remove todos os ficheiros e pastas dentro de `/.lixeira` e devolve quantos itens existiam.
pub fn empty() -> Result<usize, &'static str> {
    with_fs(|fs| {
        let entries = match fs.list(DIR) {
            Ok(entries) => entries,
            Err(Error::NotFound) => return Ok(0),
            Err(error) => return Err(files::explain(error)),
        };
        let mut count = 0usize;
        for entry in entries {
            let is_meta = entry.node.kind == Kind::File && parse_meta_id(&entry.name).is_some();
            if !is_meta {
                count += 1;
            }
            let path = alloc::format!("{DIR}/{}", entry.name);
            fs.remove(&path, true).map_err(files::explain)?;
        }
        Ok(count)
    })
}

fn with_fs<T>(action: impl FnOnce(&mut Fs<Disk>) -> Result<T, &'static str>) -> Result<T, &'static str> {
    let mut result: Option<Result<T, &'static str>> = None;
    files::with(|fs| {
        result = Some(action(fs));
        Ok(())
    })
    .map_err(files::explain)?;
    result.ok_or("operacao incompleta")?
}

fn ensure_dir(fs: &mut Fs<Disk>) -> Result<(), &'static str> {
    match fs.stat(DIR) {
        Ok(node) if node.kind == Kind::Directory => Ok(()),
        Ok(_) => Err("existe um ficheiro em /.lixeira"),
        Err(Error::NotFound) => fs.make_directory(DIR).map_err(files::explain),
        Err(error) => Err(files::explain(error)),
    }
}

fn ensure_parents(fs: &mut Fs<Disk>, path: &str) -> Result<(), &'static str> {
    let parts = fs::split(path);
    if parts.len() <= 1 {
        return Ok(());
    }
    let mut current = String::new();
    for part in &parts[..parts.len() - 1] {
        current.push('/');
        current.push_str(part);
        match fs.stat(&current) {
            Ok(node) if node.kind == Kind::Directory => {}
            Ok(_) => return Err("o caminho de destino tem um ficheiro em vez de pasta"),
            Err(Error::NotFound) => fs.make_directory(&current).map_err(files::explain)?,
            Err(error) => return Err(files::explain(error)),
        }
    }
    Ok(())
}

fn collision_free_path(fs: &mut Fs<Disk>, original: &str) -> Result<String, &'static str> {
    match fs.stat(original) {
        Err(Error::NotFound) => return Ok(original.to_string()),
        Ok(_) => {}
        Err(error) => return Err(files::explain(error)),
    }

    let parts = fs::split(original);
    let (file_name, parent_parts) = parts.split_last().ok_or("caminho original invalido")?;
    let parent = if parent_parts.is_empty() {
        String::from("/")
    } else {
        alloc::format!("/{}", parent_parts.join("/"))
    };
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, alloc::format!(".{ext}")),
        _ => (*file_name, String::new()),
    };

    for n in 1u32.. {
        let suffix = alloc::format!("_restaurado_{n}{ext}");
        let max_stem = MAX_NAME.saturating_sub(suffix.len());
        let mut end = stem.len().min(max_stem);
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        let candidate_name = alloc::format!("{}{suffix}", &stem[..end]);
        let candidate = if parent == "/" {
            alloc::format!("/{candidate_name}")
        } else {
            alloc::format!("{parent}/{candidate_name}")
        };
        match fs.stat(&candidate) {
            Err(Error::NotFound) => return Ok(candidate),
            Ok(_) => continue,
            Err(error) => return Err(files::explain(error)),
        }
    }
    Err("nao foi possivel escolher um nome livre")
}

fn max_existing_id(entries: &[Entry]) -> u32 {
    let mut max = 0u32;
    for entry in entries {
        if let Some(id) = parse_meta_id(&entry.name) {
            max = max.max(id);
        } else if let Some((id, _)) = parse_payload_id(&entry.name) {
            max = max.max(id);
        }
    }
    max
}

fn find_payload(entries: &[Entry], id: u32) -> Option<(&str, bool)> {
    for entry in entries {
        if let Some((entry_id, name)) = parse_payload_id(&entry.name) {
            if entry_id == id {
                return Some((name, entry.node.kind == Kind::Directory));
            }
        }
    }
    None
}

fn parse_meta_id(name: &str) -> Option<u32> {
    let digits = name.strip_suffix(".meta")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn parse_payload_id(name: &str) -> Option<(u32, &str)> {
    let (digits, rest) = name.split_once('_')?;
    if digits.is_empty() || rest.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, rest))
}
