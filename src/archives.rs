//! Ficheiros .zip no disco: desfazer um numa pasta nova, e fazer um com o que se escolher.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::calendar::Date;
use crate::fs::{self, Error, Kind};
use crate::zip::{self, Writer};
use crate::{clock, files};

/// Quanto se mete num .zip, porque se faz todo na memória.
const MAX_BYTES: usize = 24 << 20;
const MAX_DEPTH: usize = 30;

const TOO_BIG: &str = "é grande demais";

fn explain(error: zip::Error) -> &'static str {
    match error {
        zip::Error::NotZip => "isto não é um .zip",
        zip::Error::Broken => "este .zip está estragado",
        zip::Error::Unknown => "este .zip tem palavra-passe ou foi feito de uma maneira que não conheço",
        zip::Error::TooBig => TOO_BIG,
    }
}

/// O primeiro destes nomes que ainda não existe: `a.zip`, `a 2.zip`, `a 3.zip`...
fn free_name(base: &str, end: &str) -> String {
    let is_free = |path: &String| matches!(files::with(|fs| fs.stat(path)), Err(Error::NotFound));
    let first = format!("{base}{end}");
    if is_free(&first) {
        return first;
    }
    (2..1_000).map(|number| format!("{base} {number}{end}")).find(is_free).unwrap_or(first)
}

pub fn list(path: &str) -> Result<Vec<zip::Entry>, &'static str> {
    let data = files::with(|fs| fs.read(path)).map_err(files::explain)?;
    zip::list(&data).map_err(explain)
}

/// A pasta onde está tudo, se só houver uma no princípio de todos os nomes.
fn only_folder(entries: &[zip::Entry]) -> Option<&str> {
    let (first, _) = entries.iter().find_map(|entry| entry.path.split_once('/'))?;
    let inside = |entry: &zip::Entry| match entry.path.split_once('/') {
        Some((top, _)) => top == first,
        None => entry.is_directory && entry.path == first,
    };
    entries.iter().all(inside).then_some(first)
}

/// Põe o que está no .zip numa pasta nova: `to`, a única que ele tiver, ou uma com o nome
/// dele. Se falhar a meio,
/// não fica nada. Devolve a pasta e quantos ficheiros tem.
pub fn unpack(path: &str, to: Option<String>) -> Result<(String, usize), &'static str> {
    let data = files::with(|fs| fs.read(path)).map_err(files::explain)?;
    let entries = zip::list(&data).map_err(explain)?;
    // Um .zip com uma pasta só não precisa de outra à volta.
    let top = if to.is_none() { only_folder(&entries) } else { None };
    let folder = to.unwrap_or_else(|| {
        let (around, name) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = name.len() - if name.to_lowercase().ends_with(".zip") { 4 } else { 0 };
        free_name(&format!("{around}/{}", top.or(name.get(..stem)).unwrap_or(name)), "")
    });
    files::with(|fs| fs.make_directory(&folder)).map_err(files::explain)?;
    let mut count = 0;
    let done = entries.iter().try_for_each(|entry| {
        let inside = match top {
            Some(top) => entry.path[top.len()..].trim_start_matches('/'),
            None => &entry.path,
        };
        if inside.is_empty() {
            return Ok(());
        }
        let parts: Vec<&str> = inside.split('/').collect();
        let folders = if entry.is_directory { &parts[..] } else { &parts[..parts.len() - 1] };
        let mut place = folder.clone();
        for part in folders {
            place = format!("{place}/{part}");
            files::with(|fs| match fs.stat(&place) {
                Err(Error::NotFound) => fs.make_directory(&place),
                other => other.map(drop),
            })
            .map_err(files::explain)?;
        }
        if !entry.is_directory {
            let content = zip::extract(&data, entry).map_err(explain)?;
            files::with(|fs| fs.write(&format!("{folder}/{inside}"), &content)).map_err(files::explain)?;
            count += 1;
        }
        Ok(())
    });
    if let Err(reason) = done {
        // A pasta é nossa e acabou de nascer: leva tudo o que lá se pôs.
        let _ = files::with(|fs| fs.remove(&folder, true));
        return Err(reason);
    }
    Ok((folder, count))
}

/// Faz um .zip com estes ficheiros e pastas: em `to`, ou ao lado do primeiro e com o nome
/// dele. Nunca troca um que já exista. Devolve onde ficou.
pub fn pack(paths: &[String], to: Option<String>) -> Result<String, &'static str> {
    let first = paths.first().ok_or("falta dizer o que lá pôr")?;
    let to = to.unwrap_or_else(|| free_name(first, ".zip"));
    if files::with(|fs| fs.stat(&to)).is_ok() {
        return Err("já existe um ficheiro com esse nome");
    }
    let (mut zip, mut room) = (Writer::default(), MAX_BYTES);
    for path in paths {
        let name = fs::split(path).last().ok_or("o disco inteiro não cabe num .zip")?.to_string();
        add(&mut zip, &mut room, path, &name, 0)?;
    }
    files::with(|fs| fs.write(&to, &zip.finish())).map_err(files::explain)?;
    Ok(to)
}

fn add(zip: &mut Writer, room: &mut usize, path: &str, name: &str, depth: usize) -> Result<(), &'static str> {
    let node = files::with(|fs| fs.stat(path)).map_err(files::explain)?;
    let time = Date(clock::zone().local(node.modified)).dos();
    let (name, content) = match node.kind {
        Kind::Directory => (format!("{name}/"), Vec::new()),
        Kind::File => {
            *room = usize::try_from(node.size).ok().and_then(|size| room.checked_sub(size)).ok_or(TOO_BIG)?;
            (name.to_string(), files::with(|fs| fs.read(path)).map_err(files::explain)?)
        }
    };
    if depth > MAX_DEPTH || !zip.add(&name, &content, time) {
        return Err(TOO_BIG);
    }
    if node.kind == Kind::Directory {
        for entry in files::with(|fs| fs.list(path)).map_err(files::explain)? {
            add(zip, room, &format!("{path}/{}", entry.name), &format!("{name}{}", entry.name), depth + 1)?;
        }
    }
    Ok(())
}
