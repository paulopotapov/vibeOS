//! Projetos importados por HTTPS com revisões locais, restauro seguro e exportação
//! de ficheiros `.patch`. Nunca executa código do repositório importado.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use crate::diff::{self, Change};
use crate::fs::{self, Error as FsError, Kind};
use crate::http::{self, Stream, Url};
use crate::net::Error as NetError;
use crate::{clock, files, network, scheduler, share, zip};

pub const ROOT: &str = "/projetos";
pub const META_DIR: &str = ".vibeproj";

/// Limite total de bytes descomprimidos para evitar encher o disco com um .zip malicioso.
const MAX_PROJECT_BYTES: usize = 16 << 20;
/// Intervalo mínimo entre atualizações de progresso durante o descarregamento.
const PROGRESS_STEP: usize = 16 << 10;
const MAX_NAME_LEN: usize = 64;
const MAX_TREE_DEPTH: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPlan {
    pub display_url: String,
    pub archive_urls: Vec<String>,
    pub default_name: String,
    pub reference: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Connecting,
    Downloading { bytes: usize, total: Option<usize> },
    Unpacking { done: usize, total: usize },
    SavingBaseline,
}

#[derive(Clone, Debug)]
pub struct ProjectInfo {
    pub name: String,
    pub path: String,
    pub url: String,
    pub reference: String,
    pub head: u32,
    pub latest: u32,
    pub imported_at: u64,
}

#[derive(Clone, Debug)]
pub struct RevisionInfo {
    pub id: u32,
    pub parent: u32,
    pub timestamp: u64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct StatusReport {
    pub project: ProjectInfo,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug)]
pub struct RestoreResult {
    pub restored: u32,
    pub backup_rev: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct ExportResult {
    pub rev_id: u32,
    pub local_path: String,
    pub share_path: Option<String>,
    pub bytes: usize,
    pub files_changed: usize,
}

#[derive(Debug)]
enum LineError {
    Network(NetError),
    Cancelled,
    Insecure,
}

struct DownloadTracker<'a> {
    received: Cell<usize>,
    last_reported: Cell<usize>,
    on_progress: RefCell<&'a mut dyn FnMut(Progress)>,
    is_cancelled: &'a dyn Fn() -> bool,
}

impl DownloadTracker<'_> {
    fn reset(&self) {
        self.received.set(0);
        self.last_reported.set(0);
    }

    fn check_cancel(&self) -> Result<(), LineError> {
        if (self.is_cancelled)() || scheduler::is_doomed() {
            Err(LineError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn emit(&self, progress: Progress) {
        (self.on_progress.borrow_mut())(progress);
    }

    fn add_bytes(&self, count: usize) {
        let total = self.received.get().saturating_add(count);
        self.received.set(total);
        let last = self.last_reported.get();
        if last == 0 || total.saturating_sub(last) >= PROGRESS_STEP {
            self.last_reported.set(total);
            self.emit(Progress::Downloading { bytes: total, total: None });
        }
    }
}

struct WatchedLine<'t, 'a> {
    inner: network::Line,
    tracker: &'t DownloadTracker<'a>,
}

impl Stream for WatchedLine<'_, '_> {
    type Error = LineError;

    fn now_ms() -> u64 {
        clock::milliseconds()
    }

    fn read(&mut self, data: &mut [u8]) -> Result<usize, LineError> {
        self.tracker.check_cancel()?;
        let count = self.inner.read(data).map_err(LineError::Network)?;
        self.tracker.check_cancel()?;
        if count > 0 {
            self.tracker.add_bytes(count);
        }
        Ok(count)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), LineError> {
        self.tracker.check_cancel()?;
        self.inner.write(data).map_err(LineError::Network)
    }

    fn is_pending(error: &LineError) -> bool {
        matches!(error, LineError::Network(NetError::NoAnswer))
    }
}

/// Valida e transforma um endereço público `https://` num plano de importação por `.zip`.
pub fn parse_repo_url(url: &str) -> Result<ImportPlan, &'static str> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("O endereço não pode estar vazio.");
    }
    if trimmed.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("O endereço contém caracteres inválidos.");
    }
    if trimmed.starts_with("git@") {
        return Err("Apenas endereços https:// são suportados (SSH não é suportado).");
    }
    let Some((scheme, _)) = trimmed.split_once("://") else {
        return Err("O endereço tem de começar por https://.");
    };
    if scheme.eq_ignore_ascii_case("http") {
        return Err("Apenas ligações seguras https:// são permitidas (http:// foi recusado).");
    }
    if !scheme.eq_ignore_ascii_case("https") {
        return Err("Apenas endereços https:// são suportados.");
    }

    let without_fragment = trimmed.split('#').next().unwrap_or(trimmed);
    let rest = &without_fragment[scheme.len() + 3..];
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path_and_query) = rest.split_at(authority_end);
    if authority.is_empty() {
        return Err("Falta o servidor no endereço https://.");
    }
    if authority.contains('@') {
        return Err("Endereços com credenciais embutidas (utilizador@servidor) são recusados.");
    }

    let parsed = Url::parse(without_fragment).ok_or("Endereço https:// inválido.")?;
    if !parsed.secure || parsed.port == 0 {
        return Err("Endereço https:// inválido.");
    }

    let raw_path = path_and_query.split('?').next().unwrap_or(path_and_query);
    if raw_path.to_ascii_lowercase().ends_with(".zip") {
        let last_seg = raw_path.rsplit('/').next().unwrap_or("");
        let stem = last_seg.get(..last_seg.len().saturating_sub(4)).unwrap_or("");
        return Ok(ImportPlan {
            display_url: without_fragment.to_string(),
            archive_urls: vec![without_fragment.to_string()],
            default_name: sanitize_name(stem),
            reference: String::from("zip"),
        });
    }

    let host = parsed.host.as_str();
    let segs: Vec<&str> = raw_path.split('/').filter(|seg| !seg.is_empty()).collect();

    if host == "github.com" || host == "www.github.com" {
        if segs.len() < 2 {
            return Err("Endereço GitHub incompleto. Usa https://github.com/dono/repo.");
        }
        let owner = segs[0];
        let repo = segs[1].strip_suffix(".git").unwrap_or(segs[1]);
        if !is_safe_segment(owner, false) || !is_safe_segment(repo, false) {
            return Err("Nome de repositório GitHub inválido.");
        }
        match &segs[2..] {
            [] => Ok(ImportPlan {
                display_url: format!("https://github.com/{owner}/{repo}"),
                archive_urls: vec![
                    format!("https://github.com/{owner}/{repo}/archive/HEAD.zip"),
                    format!("https://codeload.github.com/{owner}/{repo}/zip/refs/heads/main"),
                    format!("https://codeload.github.com/{owner}/{repo}/zip/refs/heads/master"),
                ],
                default_name: sanitize_name(repo),
                reference: String::from("HEAD"),
            }),
            ["tree", ref_parts @ ..] if !ref_parts.is_empty() => {
                if !ref_parts.iter().all(|part| is_safe_segment(part, true)) {
                    return Err("Referência GitHub inválida.");
                }
                let reference = ref_parts.join("/");
                Ok(ImportPlan {
                    display_url: format!("https://github.com/{owner}/{repo}/tree/{reference}"),
                    archive_urls: vec![format!(
                        "https://codeload.github.com/{owner}/{repo}/zip/refs/heads/{reference}"
                    )],
                    default_name: sanitize_name(repo),
                    reference,
                })
            }
            _ => Err("Endereço GitHub não reconhecido. Usa https://github.com/dono/repo ou .../tree/ramo."),
        }
    } else if host == "gitlab.com" || host == "www.gitlab.com" {
        if segs.len() != 2 {
            return Err("Endereço GitLab não reconhecido. Usa https://gitlab.com/dono/repo.");
        }
        let owner = segs[0];
        let repo = segs[1].strip_suffix(".git").unwrap_or(segs[1]);
        if !is_safe_segment(owner, false) || !is_safe_segment(repo, false) {
            return Err("Nome de repositório GitLab inválido.");
        }
        Ok(ImportPlan {
            display_url: format!("https://gitlab.com/{owner}/{repo}"),
            archive_urls: vec![format!(
                "https://gitlab.com/{owner}/{repo}/-/archive/HEAD/{repo}-HEAD.zip"
            )],
            default_name: sanitize_name(repo),
            reference: String::from("HEAD"),
        })
    } else {
        Err("Endereço não suportado. Usa um ficheiro .zip, GitHub ou GitLab por https://.")
    }
}

/// Descarrega um repositório/arquivo `.zip` por HTTPS para `/projetos/<nome>` e grava a revisão base `r0`.
pub fn import(
    url: &str,
    name: Option<&str>,
    on_progress: &mut dyn FnMut(Progress),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<ProjectInfo, String> {
    let plan = parse_repo_url(url).map_err(String::from)?;
    let project_name = match name {
        Some(raw) => validate_project_name(raw)?,
        None => plan.default_name.clone(),
    };
    check_cancel(is_cancelled)?;

    ensure_directory(ROOT)?;
    let project_path = join_path(ROOT, &project_name);
    match files::with(|fs| fs.stat(&project_path)) {
        Ok(_) => return Err(format!("Já existe um projeto ou pasta em {project_path}.")),
        Err(FsError::NotFound) => {}
        Err(error) => return Err(String::from(files::explain(error))),
    }

    let data = download_archive(&plan.archive_urls, on_progress, is_cancelled)?;
    check_cancel(is_cancelled)?;

    files::with(|fs| fs.make_directory(&project_path)).map_err(|e| String::from(files::explain(e)))?;
    let result = unpack_and_save_baseline(
        &project_path,
        &project_name,
        &plan,
        data,
        on_progress,
        is_cancelled,
    );
    if result.is_err() {
        let _ = files::with(|fs| fs.remove(&project_path, true));
    }
    result
}

/// Lista os projetos válidos presentes em `/projetos`.
/// Um site de ficheiros pode abrir diretamente na pré-visualização.
pub fn preview_entry(path: &str) -> Result<String, String> {
    if !is_project(path) {
        return Err(String::from("Abre primeiro um projeto importado."));
    }
    let package = alloc::format!("{path}/package.json");
    if crate::files::with(|fs| fs.stat(&package)).is_ok_and(|node| node.kind == crate::fs::Kind::File) {
        return Err(String::from("Este projeto tem um package.json. Arranca o servidor no Mac e usa projeto ver-mac <porta>."));
    }
    let entry = alloc::format!("{path}/index.html");
    if crate::files::with(|fs| fs.stat(&entry)).is_ok_and(|node| node.kind == crate::fs::Kind::File) {
        Ok(entry)
    } else {
        Err(String::from("Não encontrei index.html na pasta do projeto."))
    }
}

pub fn list_projects() -> Result<Vec<ProjectInfo>, String> {
    let entries = match files::with(|fs| fs.list(ROOT)) {
        Ok(entries) => entries,
        Err(FsError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(String::from(files::explain(error))),
    };
    let mut projects = Vec::new();
    for entry in entries {
        if entry.node.kind == Kind::Directory {
            let path = join_path(ROOT, &entry.name);
            if let Ok(project) = load_meta(&path) {
                projects.push(project);
            }
        }
    }
    Ok(projects)
}

/// Indica se `path` contém um projeto vibeOS válido (`.vibeproj/meta.txt`).
pub fn is_project(path: &str) -> bool {
    let clean = fs::clean(path);
    matches!(
        files::with(|fs| fs.stat(&meta_file_path(&clean))),
        Ok(node) if node.kind == Kind::File
    )
}

/// Lê os metadados de um projeto existente.
pub fn info(path: &str) -> Result<ProjectInfo, String> {
    load_meta(&fs::clean(path))
}

/// Calcula as alterações da árvore de trabalho face à revisão `head`.
pub fn status(path: &str) -> Result<StatusReport, String> {
    let project = info(path)?;
    let base_tree = read_tree(&rev_tree_path(&project.path, project.head), false)?;
    let work_tree = read_tree(&project.path, true)?;
    let (changes, _) = diff::diff_trees(&base_tree, &work_tree);
    Ok(StatusReport { project, changes })
}

/// Devolve o diff unificado das alterações pendentes (`rev == None`) ou de uma revisão face ao seu pai.
pub fn diff(path: &str, rev: Option<u32>) -> Result<String, String> {
    let project = info(path)?;
    match rev {
        None => {
            let base_tree = read_tree(&rev_tree_path(&project.path, project.head), false)?;
            let work_tree = read_tree(&project.path, true)?;
            let (_, body) = diff::diff_trees(&base_tree, &work_tree);
            Ok(body)
        }
        Some(rev_id) => {
            let rev_info = read_rev_info(&project.path, rev_id)?;
            let old_tree = if rev_id == 0 {
                BTreeMap::new()
            } else {
                read_tree(&rev_tree_path(&project.path, rev_info.parent), false)?
            };
            let new_tree = read_tree(&rev_tree_path(&project.path, rev_id), false)?;
            let (_, body) = diff::diff_trees(&old_tree, &new_tree);
            Ok(body)
        }
    }
}

/// Guarda as alterações pendentes como uma nova revisão local (`latest + 1`).
pub fn commit(path: &str, message: &str) -> Result<RevisionInfo, String> {
    let mut project = info(path)?;
    let clean_msg = clean_message(message);
    if clean_msg.is_empty() {
        return Err(String::from("A mensagem da revisão não pode estar vazia."));
    }
    let base_tree = read_tree(&rev_tree_path(&project.path, project.head), false)?;
    let work_tree = read_tree(&project.path, true)?;
    let (changes, _) = diff::diff_trees(&base_tree, &work_tree);
    if changes.is_empty() {
        return Err(String::from("Não há alterações para guardar."));
    }
    commit_snapshot(&mut project, &work_tree, &clean_msg)
}

/// Devolve o histórico de revisões do projeto, da mais recente para a mais antiga.
pub fn history(path: &str) -> Result<Vec<RevisionInfo>, String> {
    let project = info(path)?;
    let revs_root = revs_dir_path(&project.path);
    let entries = match files::with(|fs| fs.list(&revs_root)) {
        Ok(entries) => entries,
        Err(error) => return Err(String::from(files::explain(error))),
    };
    let mut revs = Vec::new();
    for entry in entries {
        if entry.node.kind == Kind::Directory {
            if let Ok(rev_id) = entry.name.parse::<u32>() {
                if let Ok(info) = read_rev_info(&project.path, rev_id) {
                    revs.push(info);
                }
            }
        }
    }
    revs.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(revs)
}

/// Restaura o projeto para `rev_id`, guardando antes uma revisão de backup se houver alterações pendentes.
pub fn restore(path: &str, rev_id: u32) -> Result<RestoreResult, String> {
    let mut project = info(path)?;
    // Confirma que a revisão de destino existe antes de criar qualquer backup.
    let _ = read_rev_info(&project.path, rev_id)?;
    let target_tree_dir = rev_tree_path(&project.path, rev_id);
    ensure_is_dir(&target_tree_dir, "Snapshot da revisão não encontrado.")?;

    let head_tree = read_tree(&rev_tree_path(&project.path, project.head), false)?;
    let work_tree = read_tree(&project.path, true)?;
    let (changes, _) = diff::diff_trees(&head_tree, &work_tree);

    let backup_rev = if !changes.is_empty() {
        let msg = format!("backup: alterações pendentes antes de restaurar r{rev_id}");
        let saved = commit_snapshot(&mut project, &work_tree, &msg)?;
        Some(saved.id)
    } else {
        None
    };

    let target_tree = read_tree(&target_tree_dir, false)?;
    sync_tree_to_dir(&project.path, &work_tree, &target_tree)?;

    // Mantém `latest` monotónico para que novas revisões nunca colidam com backups ou revisões antigas.
    project.head = rev_id;
    save_meta(&project)?;
    Ok(RestoreResult { restored: rev_id, backup_rev })
}

/// Exporta o diff acumulado desde `r0` em formato `.patch` para `/projetos/` e, opcionalmente, para a partilha.
pub fn export_patch(path: &str, rev: Option<u32>, to_share: bool) -> Result<ExportResult, String> {
    let project = info(path)?;
    let base_tree = read_tree(&rev_tree_path(&project.path, 0), false)?;

    let (rev_id, target_tree, subject) = match rev {
        Some(id) => {
            let rev_info = read_rev_info(&project.path, id)?;
            let target = read_tree(&rev_tree_path(&project.path, id), false)?;
            (id, target, rev_info.message)
        }
        None if project.head == 0 => {
            let work_tree = read_tree(&project.path, true)?;
            let (changes_vs_base, _) = diff::diff_trees(&base_tree, &work_tree);
            if !changes_vs_base.is_empty() {
                (0, work_tree, String::from("alterações locais"))
            } else {
                let rev_info = read_rev_info(&project.path, 0)?;
                (0, base_tree.clone(), rev_info.message)
            }
        }
        None => {
            let rev_info = read_rev_info(&project.path, project.head)?;
            let target = read_tree(&rev_tree_path(&project.path, project.head), false)?;
            (project.head, target, rev_info.message)
        }
    };

    let (changes, diff_body) = diff::diff_trees(&base_tree, &target_tree);
    let source_url = (!project.url.is_empty()).then_some(project.url.as_str());
    let patch = diff::format_patch(&subject, source_url, rev_id, &diff_body);
    let patch_bytes = patch.as_bytes();

    ensure_directory(ROOT)?;
    let safe_name = sanitize_name(&project.name);
    let share_name = format!("{safe_name}-r{rev_id}.patch");
    let local_path = join_path(ROOT, &share_name);
    files::with(|fs| fs.write(&local_path, patch_bytes)).map_err(|e| String::from(files::explain(e)))?;

    let share_path = if to_share {
        if !share::is_open() {
            return Err(format!("Patch guardado em {local_path}, mas a pasta partilhada não está aberta."));
        }
        share::send(&local_path, &share_name, true).map_err(|e| {
            format!("Patch guardado em {local_path}, mas falhou o envio para a partilha: {e}")
        })?;
        Some(share_name)
    } else {
        None
    };

    Ok(ExportResult {
        rev_id,
        local_path,
        share_path,
        bytes: patch_bytes.len(),
        files_changed: changes.len(),
    })
}

fn download_archive(
    urls: &[String],
    on_progress: &mut dyn FnMut(Progress),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    if urls.is_empty() {
        return Err(String::from("Nenhum endereço de arquivo disponível."));
    }
    let tracker = DownloadTracker {
        received: Cell::new(0),
        last_reported: Cell::new(0),
        on_progress: RefCell::new(on_progress),
        is_cancelled,
    };
    let mut last_error = String::from("Não foi possível descarregar o arquivo .zip.");
    for candidate in urls {
        tracker.check_cancel().map_err(|_| String::from("Importação cancelada."))?;
        tracker.reset();
        tracker.emit(Progress::Connecting);
        let result = http::get(candidate, |target| {
            if !target.secure {
                return Err(LineError::Insecure);
            }
            tracker.check_cancel()?;
            let inner = network::Line::open(&target.host, target.port, true)
                .map_err(LineError::Network)?;
            Ok(WatchedLine { inner, tracker: &tracker })
        });
        match result {
            Ok((_, response)) if (200..300).contains(&response.status) => {
                let len = response.body.len();
                tracker.emit(Progress::Downloading { bytes: len, total: Some(len) });
                return Ok(response.body);
            }
            Ok((_, response)) if matches!(response.status, 404 | 410) => {
                last_error = format!(
                    "Repositório ou ficheiro .zip não encontrado (HTTP {}).",
                    response.status
                );
            }
            Ok((_, response)) => {
                return Err(format!("O servidor respondeu com erro HTTP {}.", response.status));
            }
            Err(http::Error::Network(LineError::Cancelled)) => {
                return Err(String::from("Importação cancelada."));
            }
            Err(http::Error::Network(LineError::Insecure)) | Err(http::Error::UnsafeRedirect) => {
                return Err(String::from("O redirecionamento foi bloqueado por segurança."));
            }
            Err(error) => {
                return Err(explain_http_error(error));
            }
        }
    }
    Err(last_error)
}

fn unpack_and_save_baseline(
    project_path: &str,
    project_name: &str,
    plan: &ImportPlan,
    data: Vec<u8>,
    on_progress: &mut dyn FnMut(Progress),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<ProjectInfo, String> {
    let entries = zip::list(&data).map_err(|e| String::from(explain_zip(e)))?;
    let top = only_folder(&entries);

    let mut filtered: Vec<(&zip::Entry, String)> = Vec::new();
    let mut total_files = 0usize;
    for entry in &entries {
        let inside = match top {
            Some(prefix) => entry.path[prefix.len()..].trim_start_matches('/'),
            None => entry.path.as_str(),
        };
        if inside.is_empty() || is_reserved_meta(inside) {
            continue;
        }
        if !inside.split('/').all(|part| !part.is_empty() && part != "." && part != "..") {
            return Err(String::from("O ficheiro .zip contém um caminho inválido."));
        }
        if !entry.is_directory {
            total_files += 1;
        }
        filtered.push((entry, String::from(inside)));
    }
    if total_files == 0 {
        return Err(String::from("O ficheiro .zip não contém ficheiros."));
    }

    let mut unpacked_bytes = 0usize;
    let mut done_files = 0usize;
    for (entry, inside) in &filtered {
        check_cancel(is_cancelled)?;
        let parts: Vec<&str> = inside.split('/').collect();
        let depth = if entry.is_directory { parts.len() } else { parts.len() - 1 };
        if depth > MAX_TREE_DEPTH {
            return Err(String::from("O projeto tem pastas dentro de pastas a mais."));
        }
        let dir_parts = &parts[..depth];
        let mut current = String::from(project_path);
        for part in dir_parts {
            current = join_path(&current, part);
            ensure_directory(&current)?;
        }
        if !entry.is_directory {
            let content = zip::extract(&data, entry).map_err(|e| String::from(explain_zip(e)))?;
            unpacked_bytes = unpacked_bytes
                .checked_add(content.len())
                .filter(|total| *total <= MAX_PROJECT_BYTES)
                .ok_or_else(|| String::from("O projeto descomprimido excede o limite permitido."))?;
            let target = join_path(project_path, inside);
            files::with(|fs| fs.write(&target, &content)).map_err(|e| String::from(files::explain(e)))?;
            done_files += 1;
            on_progress(Progress::Unpacking { done: done_files, total: total_files });
        }
    }
    // Liberta o arquivo .zip da memória antes de copiar a revisão base.
    drop(data);

    check_cancel(is_cancelled)?;
    on_progress(Progress::SavingBaseline);

    let imported_at = clock::date();
    let rev0_dir = rev_dir_path(project_path, 0);
    let rev0_tree = rev_tree_path(project_path, 0);
    ensure_directory(&meta_dir_path(project_path))?;
    ensure_directory(&revs_dir_path(project_path))?;
    ensure_directory(&rev0_dir)?;
    ensure_directory(&rev0_tree)?;

    copy_tree(project_path, &rev0_tree, true, 0, is_cancelled)?;
    check_cancel(is_cancelled)?;

    let rev0 = RevisionInfo {
        id: 0,
        parent: 0,
        timestamp: imported_at,
        message: String::from("importação inicial"),
    };
    save_rev_info(project_path, &rev0)?;

    let project = ProjectInfo {
        name: String::from(project_name),
        path: String::from(project_path),
        url: plan.display_url.clone(),
        reference: plan.reference.clone(),
        head: 0,
        latest: 0,
        imported_at,
    };
    save_meta(&project)?;
    Ok(project)
}

fn commit_snapshot(
    project: &mut ProjectInfo,
    tree: &BTreeMap<String, Vec<u8>>,
    message: &str,
) -> Result<RevisionInfo, String> {
    let new_id = project
        .latest
        .checked_add(1)
        .ok_or_else(|| String::from("Limite de revisões atingido."))?;
    let rev_dir = rev_dir_path(&project.path, new_id);
    let rev_tree = rev_tree_path(&project.path, new_id);
    ensure_directory(&revs_dir_path(&project.path))?;
    files::with(|fs| fs.make_directory(&rev_dir)).map_err(|e| String::from(files::explain(e)))?;

    let write_res = (|| {
        ensure_directory(&rev_tree)?;
        write_tree(&rev_tree, tree)?;
        let rev = RevisionInfo {
            id: new_id,
            parent: project.head,
            timestamp: clock::date(),
            message: clean_message(message),
        };
        save_rev_info(&project.path, &rev)?;
        let mut updated = project.clone();
        updated.head = new_id;
        updated.latest = new_id;
        save_meta(&updated)?;
        *project = updated;
        Ok(rev)
    })();

    if write_res.is_err() {
        let _ = files::with(|fs| fs.remove(&rev_dir, true));
    }
    write_res
}

fn copy_tree(
    src_root: &str,
    dst_root: &str,
    skip_meta: bool,
    depth: usize,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err(String::from("O projeto tem pastas dentro de pastas a mais."));
    }
    let entries = files::with(|fs| fs.list(src_root)).map_err(|e| String::from(files::explain(e)))?;
    for entry in entries {
        check_cancel(is_cancelled)?;
        if skip_meta && entry.name == META_DIR {
            continue;
        }
        let src = join_path(src_root, &entry.name);
        let dst = join_path(dst_root, &entry.name);
        if entry.node.kind == Kind::Directory {
            ensure_directory(&dst)?;
            copy_tree(&src, &dst, false, depth + 1, is_cancelled)?;
        } else {
            let content = files::with(|fs| fs.read(&src)).map_err(|e| String::from(files::explain(e)))?;
            files::with(|fs| fs.write(&dst, &content)).map_err(|e| String::from(files::explain(e)))?;
        }
    }
    Ok(())
}

fn read_tree(root: &str, skip_meta: bool) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut files_map = BTreeMap::new();
    collect_tree_files(root, "", skip_meta, 0, &mut files_map)?;
    Ok(files_map)
}

fn collect_tree_files(
    abs_dir: &str,
    rel_prefix: &str,
    skip_meta: bool,
    depth: usize,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err(String::from("O projeto tem pastas dentro de pastas a mais."));
    }
    let entries = files::with(|fs| fs.list(abs_dir)).map_err(|e| String::from(files::explain(e)))?;
    for entry in entries {
        if skip_meta && entry.name == META_DIR {
            continue;
        }
        let abs = join_path(abs_dir, &entry.name);
        let rel = if rel_prefix.is_empty() {
            entry.name.clone()
        } else {
            format!("{rel_prefix}/{}", entry.name)
        };
        if entry.node.kind == Kind::Directory {
            collect_tree_files(&abs, &rel, false, depth + 1, out)?;
        } else {
            let content = files::with(|fs| fs.read(&abs)).map_err(|e| String::from(files::explain(e)))?;
            out.insert(rel, content);
        }
    }
    Ok(())
}

fn collect_dirs(abs_dir: &str, rel_prefix: &str, skip_meta: bool, out: &mut Vec<String>) -> Result<(), String> {
    let entries = files::with(|fs| fs.list(abs_dir)).map_err(|e| String::from(files::explain(e)))?;
    for entry in entries {
        if skip_meta && entry.name == META_DIR {
            continue;
        }
        if entry.node.kind == Kind::Directory {
            let abs = join_path(abs_dir, &entry.name);
            let rel = if rel_prefix.is_empty() {
                entry.name.clone()
            } else {
                format!("{rel_prefix}/{}", entry.name)
            };
            out.push(rel.clone());
            collect_dirs(&abs, &rel, false, out)?;
        }
    }
    Ok(())
}

fn write_tree(root: &str, tree: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    for (rel, content) in tree {
        ensure_parent_dirs(root, rel)?;
        let abs = join_path(root, rel);
        files::with(|fs| fs.write(&abs, content)).map_err(|e| String::from(files::explain(e)))?;
    }
    Ok(())
}

fn sync_tree_to_dir(
    root: &str,
    current_files: &BTreeMap<String, Vec<u8>>,
    target_files: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    // 1. Escreve/atualiza os ficheiros da revisão alvo, resolvendo trocas ficheiro <-> pasta.
    for (rel, content) in target_files {
        if current_files.get(rel).is_some_and(|old| old == content) {
            continue;
        }
        ensure_parent_dirs_replacing_files(root, rel)?;
        let abs = join_path(root, rel);
        match files::with(|fs| fs.stat(&abs)) {
            Ok(node) if node.kind == Kind::Directory => {
                files::with(|fs| fs.remove(&abs, true)).map_err(|e| String::from(files::explain(e)))?;
            }
            Ok(_) | Err(FsError::NotFound) => {}
            Err(error) => return Err(String::from(files::explain(error))),
        }
        files::with(|fs| fs.write(&abs, content)).map_err(|e| String::from(files::explain(e)))?;
    }

    // 2. Remove ficheiros que não existem na revisão alvo.
    for rel in current_files.keys() {
        if !target_files.contains_key(rel) {
            let abs = join_path(root, rel);
            match files::with(|fs| match fs.stat(&abs) {
                Ok(node) if node.kind == Kind::File => fs.remove(&abs, false),
                Ok(_) | Err(FsError::NotFound | FsError::NotDirectory) => Ok(()),
                Err(error) => Err(error),
            }) {
                Ok(()) => {}
                Err(error) => return Err(String::from(files::explain(error))),
            }
        }
    }

    // 3. Remove pastas vazias fora da revisão alvo (da mais funda para a raiz).
    let mut dirs = Vec::new();
    collect_dirs(root, "", true, &mut dirs)?;
    dirs.sort_by(|a, b| b.matches('/').count().cmp(&a.matches('/').count()).then_with(|| b.cmp(a)));
    for rel in dirs {
        let needed = target_files.keys().any(|file| {
            file.strip_prefix(rel.as_str()).is_some_and(|rest| rest.starts_with('/'))
        });
        if !needed {
            let abs = join_path(root, &rel);
            let _ = files::with(|fs| fs.remove(&abs, false));
        }
    }
    Ok(())
}

fn ensure_parent_dirs(root: &str, rel_file: &str) -> Result<(), String> {
    let mut parts = rel_file.split('/').peekable();
    let mut current = String::from(root);
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        current = join_path(&current, part);
        ensure_directory(&current)?;
    }
    Ok(())
}

fn ensure_parent_dirs_replacing_files(root: &str, rel_file: &str) -> Result<(), String> {
    let mut parts = rel_file.split('/').peekable();
    let mut current = String::from(root);
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        current = join_path(&current, part);
        match files::with(|fs| fs.stat(&current)) {
            Ok(node) if node.kind == Kind::Directory => {}
            Ok(_) => {
                files::with(|fs| fs.remove(&current, false)).map_err(|e| String::from(files::explain(e)))?;
                files::with(|fs| fs.make_directory(&current)).map_err(|e| String::from(files::explain(e)))?;
            }
            Err(FsError::NotFound) => {
                files::with(|fs| fs.make_directory(&current)).map_err(|e| String::from(files::explain(e)))?;
            }
            Err(error) => return Err(String::from(files::explain(error))),
        }
    }
    Ok(())
}

fn ensure_directory(path: &str) -> Result<(), String> {
    files::with(|fs| match fs.stat(path) {
        Ok(node) if node.kind == Kind::Directory => Ok(()),
        Ok(_) => Err(FsError::NotDirectory),
        Err(FsError::NotFound) => fs.make_directory(path),
        Err(error) => Err(error),
    })
    .map_err(|e| String::from(files::explain(e)))
}

fn ensure_is_dir(path: &str, msg: &str) -> Result<(), String> {
    match files::with(|fs| fs.stat(path)) {
        Ok(node) if node.kind == Kind::Directory => Ok(()),
        _ => Err(String::from(msg)),
    }
}

fn load_meta(project_path: &str) -> Result<ProjectInfo, String> {
    let data = match files::with(|fs| fs.read(&meta_file_path(project_path))) {
        Ok(data) => data,
        Err(FsError::NotFound) => {
            return Err(String::from("Essa pasta não é um projeto vibeOS (falta .vibeproj/meta.txt)."));
        }
        Err(error) => return Err(String::from(files::explain(error))),
    };
    let text = core::str::from_utf8(&data)
        .map_err(|_| String::from("Metadados do projeto corrompidos."))?;
    let (mut name, mut url, mut reference) = (None, None, None);
    let (mut head, mut latest, mut imported_at): (Option<u32>, Option<u32>, Option<u64>) =
        (None, None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        match key {
            "name" => name = Some(value.to_string()),
            "url" => url = Some(value.to_string()),
            "reference" => reference = Some(value.to_string()),
            "head" => head = value.parse().ok(),
            "latest" => latest = value.parse().ok(),
            "imported_at" => imported_at = value.parse().ok(),
            _ => {}
        }
    }
    let fallback_name = fs::split(project_path).last().copied().unwrap_or("projeto");
    let head = head.ok_or_else(|| String::from("Metadados do projeto incompletos (head)."))?;
    let latest = latest.unwrap_or(head).max(head);
    Ok(ProjectInfo {
        name: name.filter(|s| !s.is_empty()).unwrap_or_else(|| String::from(fallback_name)),
        path: String::from(project_path),
        url: url.unwrap_or_default(),
        reference: reference.unwrap_or_else(|| String::from("HEAD")),
        head,
        latest,
        imported_at: imported_at.unwrap_or(0),
    })
}

fn save_meta(project: &ProjectInfo) -> Result<(), String> {
    let text = format!(
        "name={}\nurl={}\nreference={}\nhead={}\nlatest={}\nimported_at={}\n",
        clean_line(&project.name),
        clean_line(&project.url),
        clean_line(&project.reference),
        project.head,
        project.latest.max(project.head),
        project.imported_at,
    );
    files::with(|fs| fs.write(&meta_file_path(&project.path), text.as_bytes()))
        .map_err(|e| String::from(files::explain(e)))
}

fn read_rev_info(project_path: &str, rev_id: u32) -> Result<RevisionInfo, String> {
    let info_path = join_path(&rev_dir_path(project_path, rev_id), "info.txt");
    let data = match files::with(|fs| fs.read(&info_path)) {
        Ok(data) => data,
        Err(FsError::NotFound) => {
            return Err(format!("Revisão r{rev_id} não encontrada."));
        }
        Err(error) => return Err(String::from(files::explain(error))),
    };
    let text = core::str::from_utf8(&data)
        .map_err(|_| format!("Informação da revisão r{rev_id} corrompida."))?;
    let (mut id, mut parent, mut timestamp, mut message) = (None, None, None, None);
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        match key {
            "id" => id = value.parse().ok(),
            "parent" => parent = value.parse().ok(),
            "timestamp" => timestamp = value.parse().ok(),
            "message" => message = Some(value.to_string()),
            _ => {}
        }
    }
    Ok(RevisionInfo {
        id: id.unwrap_or(rev_id),
        parent: parent.unwrap_or(0),
        timestamp: timestamp.unwrap_or(0),
        message: message.unwrap_or_default(),
    })
}

fn save_rev_info(project_path: &str, rev: &RevisionInfo) -> Result<(), String> {
    let info_path = join_path(&rev_dir_path(project_path, rev.id), "info.txt");
    let text = format!(
        "id={}\nparent={}\ntimestamp={}\nmessage={}\n",
        rev.id,
        rev.parent,
        rev.timestamp,
        clean_message(&rev.message),
    );
    files::with(|fs| fs.write(&info_path, text.as_bytes()))
        .map_err(|e| String::from(files::explain(e)))
}

fn meta_dir_path(project_path: &str) -> String {
    join_path(project_path, META_DIR)
}

fn meta_file_path(project_path: &str) -> String {
    join_path(&meta_dir_path(project_path), "meta.txt")
}

fn revs_dir_path(project_path: &str) -> String {
    join_path(&meta_dir_path(project_path), "revs")
}

fn rev_dir_path(project_path: &str, rev_id: u32) -> String {
    join_path(&revs_dir_path(project_path), &format!("{rev_id}"))
}

fn rev_tree_path(project_path: &str, rev_id: u32) -> String {
    join_path(&rev_dir_path(project_path, rev_id), "tree")
}

fn join_path(base: &str, rel: &str) -> String {
    let base = base.trim_end_matches('/');
    let rel = rel.trim_start_matches('/');
    if base.is_empty() {
        format!("/{rel}")
    } else if rel.is_empty() {
        String::from(base)
    } else {
        format!("{base}/{rel}")
    }
}

fn is_reserved_meta(rel: &str) -> bool {
    rel == META_DIR || rel.starts_with(".vibeproj/")
}

fn check_cancel(is_cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if is_cancelled() || scheduler::is_doomed() {
        Err(String::from("Importação cancelada."))
    } else {
        Ok(())
    }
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

fn is_safe_segment(segment: &str, allow_plus: bool) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains("..")
        && segment.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'_' | b'.')
                || (allow_plus && b == b'+')
        })
}

fn sanitize_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    while out.contains("..") {
        out = out.replace("..", ".");
    }
    let trimmed = out.trim_matches(|ch| matches!(ch, '.' | '-'));
    let mut clean = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(META_DIR) {
        String::from("projeto")
    } else {
        String::from(trimmed)
    };
    if clean.len() > MAX_NAME_LEN {
        clean.truncate(MAX_NAME_LEN);
        let cut = clean.trim_end_matches(|ch| matches!(ch, '.' | '-'));
        if cut.is_empty() {
            return String::from("projeto");
        }
        clean = String::from(cut);
    }
    clean
}

fn validate_project_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(String::from("Nome de projeto inválido."));
    }
    if name == "."
        || name == ".."
        || name.starts_with('.')
        || name.contains("..")
        || name.eq_ignore_ascii_case(META_DIR)
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(String::from(
            "Nome de projeto inválido. Usa apenas letras, números, '-', '_' ou '.' (sem '/' nem '..').",
        ));
    }
    Ok(String::from(name))
}

fn clean_line(value: &str) -> String {
    value.chars().filter(|ch| !matches!(ch, '\r' | '\n')).collect()
}

fn clean_message(message: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for ch in message.trim().chars() {
        if matches!(ch, '\r' | '\n' | '\t') {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            prev_space = ch == ' ';
            out.push(ch);
        }
    }
    out.trim().to_string()
}

fn explain_zip(error: zip::Error) -> &'static str {
    match error {
        zip::Error::NotZip => "O ficheiro descarregado não é um .zip.",
        zip::Error::Broken => "O ficheiro .zip está estragado.",
        zip::Error::Unknown => "O ficheiro .zip tem palavra-passe ou compressão não suportada.",
        zip::Error::TooBig => "O ficheiro .zip é grande demais.",
    }
}

fn explain_http_error(error: http::Error<LineError>) -> String {
    String::from(match error {
        http::Error::BadUrl => "Endereço inválido.",
        http::Error::BadAnswer => "O servidor respondeu algo que não se percebe.",
        http::Error::Timeout => "O servidor demorou demasiado a responder.",
        http::Error::UnsafeRedirect => "O redirecionamento foi bloqueado por segurança.",
        http::Error::TooBig => "O ficheiro .zip é grande demais.",
        http::Error::Lost => "Demasiados redirecionamentos seguidos.",
        http::Error::Network(LineError::Cancelled) => "Importação cancelada.",
        http::Error::Network(LineError::Insecure) => "O redirecionamento foi bloqueado por segurança.",
        http::Error::Network(LineError::Network(error)) => network::explain(error),
    })
}
