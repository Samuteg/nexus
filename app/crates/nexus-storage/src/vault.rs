use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const APP_FOLDER: &str = ".nexus";

/// One item in the vault recycle bin, as the UI lists it.
#[derive(Clone, Debug)]
pub struct TrashEntry {
    /// File name inside `.nexus/trash` (usually `{stamp}-{basename}`).
    pub trash_name: String,
    /// Vault-relative path it came from, when the side index knows it.
    pub original_rel: Option<String>,
    /// When the item was trashed, from the side index or the `{stamp}-` prefix.
    pub trashed_at: Option<SystemTime>,
    pub is_dir: bool,
}

/// Side index entry stored in `.nexus/trash/index.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrashMeta {
    original_rel: String,
    trashed_at: u64,
}

type TrashIndex = BTreeMap<String, TrashMeta>;

#[derive(Clone, Debug)]
pub struct NoteMeta {
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct TreeNode {
    pub name: String,
    pub rel: String,
    pub is_dir: bool,
    pub children: Vec<TreeNode>,
}

#[derive(Clone, Debug)]
pub struct Vault {
    pub root: PathBuf,
    pub name: String,
    pub tree: Vec<TreeNode>,
    pub notes: BTreeMap<String, NoteMeta>,
    pub errors: Vec<String>,
}

fn is_hidden_or_internal(name: &str) -> bool {
    matches!(
        name,
        ".nexus" | ".obsidian" | ".git" | ".trash" | ".stfolder" | "node_modules" | "__pycache__"
    )
}

pub fn normalize_rel(rel: &str) -> Option<String> {
    let trimmed = rel.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return Some(String::new());
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in trimmed.split('/') {
        match part {
            "" | "." => continue,
            ".." => return None,
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let normalized = normalize_rel(rel).ok_or_else(|| "caminho inválido".to_string())?;
    let path = if normalized.is_empty() {
        root.to_path_buf()
    } else {
        let mut p = root.to_path_buf();
        for part in normalized.split('/') {
            p.push(part);
        }
        p
    };
    if !path.starts_with(root) {
        return Err("caminho fora do vault".to_string());
    }
    Ok(path)
}

/// Writes `content` to `root/rel` through a temporary file in the same folder,
/// then renames. A crash therefore leaves the previous note intact.
///
/// Free function on purpose: the background save worker writes without owning a
/// [`Vault`] (which holds the note tree and is not `Send`).
///
/// `sync` asks for an fsync before the rename. Autosave leaves it off — an fsync
/// per typing pause stalls on slower disks and the recovery journal covers the
/// crash window — while shutdown turns it on.
pub fn write_note_at(root: &Path, rel: &str, content: &str, sync: bool) -> Result<(), String> {
    let path = safe_join(root, rel)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("não foi possível criar a pasta: {e}"))?;
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "nota.md".to_string());
    let tmp = path.with_file_name(format!(".{file_name}.nexus-tmp"));
    let mut file = File::create(&tmp).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(30) {
            "o vault está em um sistema de arquivos somente leitura; não é possível salvar"
                .to_string()
        } else {
            format!("não foi possível gravar: {e}")
        }
    })?;
    file.write_all(content.as_bytes())
        .map_err(|e| format!("não foi possível gravar: {e}"))?;
    if sync {
        let _ = file.sync_all();
    }
    if fs::rename(&tmp, &path).is_err() {
        // Windows cannot replace an existing file with rename.
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path).map_err(|e| format!("não foi possível salvar: {e}"))?;
    }
    Ok(())
}

fn sanitize_name(name: &str) -> String {
    let mut out: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    out = out.trim().trim_matches('.').trim().to_string();
    if out.is_empty() {
        out = "Sem título".to_string();
    }
    if out.chars().count() > 90 {
        out = out.chars().take(90).collect();
    }
    out
}

fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut candidate = if ext.is_empty() {
        dir.join(stem)
    } else {
        dir.join(format!("{stem}.{ext}"))
    };
    let mut n = 1;
    while candidate.exists() {
        let name = if ext.is_empty() {
            format!("{stem} {n}")
        } else {
            format!("{stem} {n}.{ext}")
        };
        candidate = dir.join(name);
        n += 1;
        if n > 9999 {
            break;
        }
    }
    candidate
}

/// `{stamp}-{basename}` -> stamp seconds, when the prefix is numeric.
fn trash_stamp(trash_name: &str) -> Option<u64> {
    match trash_name.split_once('-') {
        Some((stamp, rest))
            if !stamp.is_empty()
                && !rest.is_empty()
                && stamp.chars().all(|c| c.is_ascii_digit()) =>
        {
            stamp.parse().ok()
        }
        _ => None,
    }
}

/// Name without the leading `{stamp}-`, for legacy items or missing metadata.
fn trash_basename(trash_name: &str) -> String {
    trash_stamp(trash_name)
        .and_then(|_| trash_name.split_once('-').map(|(_, rest)| rest.to_string()))
        .unwrap_or_else(|| trash_name.to_string())
}

impl Vault {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("não foi possível abrir a pasta: {e}"))?;
        if !root.is_dir() {
            return Err("o caminho não é uma pasta".to_string());
        }
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Vault".to_string());
        let mut vault = Self {
            root,
            name,
            tree: Vec::new(),
            notes: BTreeMap::new(),
            errors: Vec::new(),
        };
        vault.rescan();
        Ok(vault)
    }

    pub fn rescan(&mut self) {
        self.tree.clear();
        self.notes.clear();
        self.errors.clear();
        let root = self.root.clone();
        let mut children = Vec::new();
        scan_dir(
            &root,
            "",
            &mut children,
            &mut self.notes,
            &mut self.errors,
            0,
        );
        self.tree = children;
    }

    pub fn rel_of(&self, path: &Path) -> Option<String> {
        path.strip_prefix(&self.root)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
    }

    pub fn load(&self, rel: &str) -> Result<String, String> {
        let path = safe_join(&self.root, rel)?;
        match fs::read(&path) {
            Ok(bytes) => String::from_utf8(bytes)
                .map_err(|_| "o arquivo não está em UTF-8 válido".to_string()),
            Err(e) => Err(format!("não foi possível ler a nota: {e}")),
        }
    }

    /// Write through a temporary file in the same folder, then rename.
    /// A crash therefore leaves the previous note intact.
    ///
    /// `sync_all` is deliberately opt-in: an fsync per keystroke-batch stalls the
    /// UI thread on slower disks. The recovery journal covers the crash window.
    pub fn save(&self, rel: &str, content: &str) -> Result<(), String> {
        self.write_note(rel, content, true)
    }

    /// Same guarantees as [`Vault::save`] minus the fsync, for autosave.
    #[allow(dead_code)]
    pub fn save_quick(&self, rel: &str, content: &str) -> Result<(), String> {
        self.write_note(rel, content, false)
    }

    fn write_note(&self, rel: &str, content: &str, sync: bool) -> Result<(), String> {
        write_note_at(&self.root, rel, content, sync)
    }

    pub fn create_note(&mut self, dir_rel: &str, name: &str) -> Result<String, String> {
        Self::create_note_with_content(self, dir_rel, name, "")
    }

    /// Create a note with initial content. The name follows the same sanitize
    /// and collision-numbering rules as [`Vault::create_note`]; the content is
    /// written as-is (templates are expanded by the caller before this).
    pub fn create_note_with_content(
        &mut self,
        dir_rel: &str,
        name: &str,
        content: &str,
    ) -> Result<String, String> {
        let dir = safe_join(&self.root, dir_rel)?;
        if !dir.is_dir() {
            return Err("a pasta de destino não existe".to_string());
        }
        // Try the actual operation first; the write probe can be too strict on some filesystems.
        let mut stem = sanitize_name(name);
        if stem.to_lowercase().ends_with(".md") {
            stem.truncate(stem.len() - 3);
        }
        let path = unique_path(&dir, &stem, "md");
        fs::write(&path, content).map_err(|e| format!("não foi possível criar a nota: {e}"))?;
        let rel = self
            .rel_of(&path)
            .ok_or_else(|| "caminho inválido".to_string())?;
        self.rescan();
        Ok(rel)
    }

    pub fn create_folder(&mut self, dir_rel: &str, name: &str) -> Result<String, String> {
        let dir = safe_join(&self.root, dir_rel)?;
        if !dir.is_dir() {
            return Err("a pasta de destino não existe".to_string());
        }
        // Try the actual operation first; the write probe can be too strict on some filesystems.
        let stem = sanitize_name(name);
        let path = unique_path(&dir, &stem, "");
        fs::create_dir(&path).map_err(|e| format!("não foi possível criar a pasta: {e}"))?;
        let rel = self
            .rel_of(&path)
            .ok_or_else(|| "caminho inválido".to_string())?;
        self.rescan();
        Ok(rel)
    }

    pub fn rename(&mut self, rel: &str, new_name: &str) -> Result<String, String> {
        let path = safe_join(&self.root, rel)?;
        if !path.exists() {
            return Err("o item não existe mais".to_string());
        }
        let is_dir = path.is_dir();
        let mut stem = sanitize_name(new_name);
        let ext = if is_dir {
            String::new()
        } else {
            stem = stem.trim_end_matches(".md").to_string();
            "md".to_string()
        };
        if stem.is_empty() {
            return Err("informe um nome".to_string());
        }
        let parent = path.parent().unwrap_or(&self.root);
        let mut target = if ext.is_empty() {
            parent.join(&stem)
        } else {
            parent.join(format!("{stem}.{ext}"))
        };
        let mut n = 1;
        while target.exists() && target != path {
            if ext.is_empty() {
                target = parent.join(format!("{stem} {n}"));
            } else {
                target = parent.join(format!("{stem} {n}.{ext}"));
            }
            n += 1;
        }
        if target == path {
            return Ok(rel.to_string());
        }
        fs::rename(&path, &target).map_err(|e| format!("não foi possível renomear: {e}"))?;
        self.rescan();
        self.rel_of(&target)
            .ok_or_else(|| "caminho inválido".to_string())
    }

    pub fn duplicate(&mut self, rel: &str) -> Result<String, String> {
        let path = safe_join(&self.root, rel)?;
        if !path.is_file() {
            return Err("só é possível duplicar notas".to_string());
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Nota".to_string());
        let path_target = unique_path(path.parent().unwrap_or(&self.root), &stem, "md");
        fs::copy(&path, &path_target).map_err(|e| format!("não foi possível duplicar: {e}"))?;
        self.rescan();
        self.rel_of(&path_target)
            .ok_or_else(|| "caminho inválido".to_string())
    }

    /// Deletions are recoverable: the item moves into `.nexus/trash`.
    pub fn trash(&mut self, rel: &str) -> Result<String, String> {
        let path = safe_join(&self.root, rel)?;
        if !path.exists() {
            return Err("o item não existe mais".to_string());
        }
        if path == self.root {
            return Err("não é possível excluir o vault".to_string());
        }
        let trash = self.root.join(APP_FOLDER).join("trash");
        fs::create_dir_all(&trash).map_err(|e| format!("não foi possível criar a lixeira: {e}"))?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".to_string());
        let original_rel = self.rel_of(&path).unwrap_or_else(|| rel.to_string());
        let target = unique_path(&trash, &format!("{stamp}-{name}"), "");
        fs::rename(&path, &target)
            .map_err(|e| format!("não foi possível mover para a lixeira: {e}"))?;
        // Metadata is best effort: an unwritable side index must never make a
        // deletion fail, and a corrupt one is simply ignored on read.
        if let Some(trash_name) = target.file_name() {
            let mut index = self.load_trash_index();
            index.insert(
                trash_name.to_string_lossy().to_string(),
                TrashMeta {
                    original_rel,
                    trashed_at: stamp,
                },
            );
            self.save_trash_index(&index);
        }
        self.rescan();
        Ok(target.to_string_lossy().to_string())
    }

    /// Side index path under `.nexus/trash`.
    fn trash_index_path(&self) -> PathBuf {
        self.trash_dir().join("index.json")
    }

    fn trash_dir(&self) -> PathBuf {
        self.root.join(APP_FOLDER).join("trash")
    }

    /// Missing or corrupt index reads as empty: the bin still works without it.
    fn load_trash_index(&self) -> TrashIndex {
        let mut index = TrashIndex::new();
        if let Ok(text) = fs::read_to_string(self.trash_index_path()) {
            if let Ok(parsed) = serde_json::from_str::<TrashIndex>(&text) {
                index = parsed;
            }
        }
        index
    }

    /// Write the side index, swallowing failures on purpose.
    fn save_trash_index(&self, index: &TrashIndex) {
        let path = self.trash_index_path();
        if let Some(parent) = path.parent() {
            if fs::create_dir_all(parent).is_err() {
                return;
            }
        }
        if let Ok(json) = serde_json::to_string_pretty(index) {
            let _ = fs::write(path, json);
        }
    }

    /// Resolve a bin item name to a path that stays directly inside the bin.
    fn trash_path(&self, trash_name: &str) -> Result<PathBuf, String> {
        if trash_name.is_empty()
            || trash_name == "."
            || trash_name == ".."
            || trash_name == "index.json"
            || trash_name.contains('/')
            || trash_name.contains('\\')
        {
            return Err("nome de item da lixeira inválido".to_string());
        }
        let dir = self.trash_dir();
        let path = dir.join(trash_name);
        if path.parent() != Some(dir.as_path()) {
            return Err("caminho fora da lixeira".to_string());
        }
        Ok(path)
    }

    /// Items in the bin, newest first. A missing folder is an empty bin.
    pub fn trash_entries(&self) -> Result<Vec<TrashEntry>, String> {
        let dir = self.trash_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let index = self.load_trash_index();
        let read =
            fs::read_dir(&dir).map_err(|e| format!("não foi possível ler a lixeira: {e}"))?;
        let mut entries = Vec::new();
        for item in read {
            let item = match item {
                Ok(item) => item,
                Err(_) => continue,
            };
            let trash_name = item.file_name().to_string_lossy().to_string();
            if trash_name == "index.json" {
                continue;
            }
            let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let meta = index.get(&trash_name);
            let parsed_stamp = trash_stamp(&trash_name);
            let trashed_at = meta
                .map(|m| UNIX_EPOCH + Duration::from_secs(m.trashed_at))
                .or_else(|| parsed_stamp.map(|secs| UNIX_EPOCH + Duration::from_secs(secs)));
            entries.push(TrashEntry {
                trash_name,
                original_rel: meta.map(|m| m.original_rel.clone()),
                trashed_at,
                is_dir,
            });
        }
        entries.sort_by(|a, b| match (a.trashed_at, b.trashed_at) {
            (Some(a_at), Some(b_at)) => b_at.cmp(&a_at),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.trash_name.cmp(&b.trash_name),
        });
        Ok(entries)
    }

    /// Restore a bin item, returning the vault-relative path it landed on.
    pub fn restore_trash(&mut self, trash_name: &str) -> Result<String, String> {
        let path = self.trash_path(trash_name)?;
        if !path.exists() {
            return Err("o item não está mais na lixeira".to_string());
        }
        let index = self.load_trash_index();
        let original_rel = index
            .get(trash_name)
            .map(|m| m.original_rel.clone())
            .unwrap_or_else(|| trash_basename(trash_name));
        let normalized = normalize_rel(&original_rel)
            .filter(|rel| !rel.is_empty())
            .ok_or_else(|| "caminho original inválido".to_string())?;
        let dest = safe_join(&self.root, &normalized)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("não foi possível recriar a pasta: {e}"))?;
        }
        let file_name = dest
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| normalized.clone());
        // Never overwrite an existing file: reuse the same suffix rule as moves.
        let target = if dest.exists() {
            let stem = Path::new(&file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file_name.clone());
            let ext = Path::new(&file_name)
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default();
            unique_path(dest.parent().unwrap_or(&self.root), &stem, &ext)
        } else {
            dest
        };
        fs::rename(&path, &target)
            .map_err(|e| format!("não foi possível restaurar o item: {e}"))?;
        let mut index = self.load_trash_index();
        if index.remove(trash_name).is_some() {
            self.save_trash_index(&index);
        }
        self.rescan();
        self.rel_of(&target)
            .ok_or_else(|| "caminho de destino inválido".to_string())
    }

    /// Delete a bin item for good.
    pub fn purge_trash(&mut self, trash_name: &str) -> Result<(), String> {
        let path = self.trash_path(trash_name)?;
        let meta = fs::symlink_metadata(&path)
            .map_err(|_| "o item não está mais na lixeira".to_string())?;
        if meta.is_dir() {
            fs::remove_dir_all(&path)
                .map_err(|e| format!("não foi possível excluir a pasta: {e}"))?;
        } else {
            fs::remove_file(&path).map_err(|e| format!("não foi possível excluir o item: {e}"))?;
        }
        let mut index = self.load_trash_index();
        if index.remove(trash_name).is_some() {
            self.save_trash_index(&index);
        }
        Ok(())
    }

    pub fn resolve_link(&self, target: &str, from_rel: &str) -> Option<String> {
        let mut t = target.trim().to_string();
        if let Some((before, _)) = t.split_once('#') {
            t = before.trim().to_string();
        }
        if t.is_empty() {
            return Some(from_rel.to_string());
        }
        let t = t.trim_end_matches(".md").replace('\\', "/");
        let lower = t.to_lowercase();

        if t.contains('/') {
            for rel in self.notes.keys() {
                let rel_lower = rel.to_lowercase();
                let no_ext = rel_lower
                    .strip_suffix(".md")
                    .or_else(|| rel_lower.strip_suffix(".markdown"))
                    .unwrap_or(&rel_lower);
                if no_ext == lower || rel_lower == lower {
                    return Some(rel.clone());
                }
            }
            return None;
        }

        let from_folder = from_rel.rsplit_once('/').map(|(f, _)| f).unwrap_or("");
        let mut loose: Option<String> = None;
        for (rel, meta) in &self.notes {
            if meta.title.to_lowercase() == lower {
                let folder = rel.rsplit_once('/').map(|(f, _)| f).unwrap_or("");
                if folder == from_folder {
                    return Some(rel.clone());
                }
                if loose.is_none() {
                    loose = Some(rel.clone());
                }
            }
        }
        loose
    }

    pub fn absolute(&self, rel: &str) -> Result<PathBuf, String> {
        safe_join(&self.root, rel)
    }

    /// Returns all note relative paths (required by IndexRepository).
    pub fn all_note_rels(&self) -> Vec<String> {
        self.notes.keys().cloned().collect()
    }

    /// Returns NoteMeta for a given relative path (required by IndexRepository).
    pub fn get_note_meta(&self, rel: &str) -> Option<&NoteMeta> {
        self.notes.get(rel)
    }
}

pub fn scan_dir(
    dir: &Path,
    rel: &str,
    out: &mut Vec<TreeNode>,
    notes: &mut BTreeMap<String, NoteMeta>,
    errors: &mut Vec<String>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            errors.push(format!("{}: {e}", dir.display()));
            return;
        }
    };
    let mut dirs: Vec<TreeNode> = Vec::new();
    let mut files: Vec<TreeNode> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || is_hidden_or_internal(&name) {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if file_type.is_dir() {
            let mut sub = Vec::new();
            scan_dir(
                &entry.path(),
                &child_rel,
                &mut sub,
                notes,
                errors,
                depth + 1,
            );
            dirs.push(TreeNode {
                name: name.clone(),
                rel: child_rel,
                is_dir: true,
                children: sub,
            });
        } else if file_type.is_file() {
            let lower = name.to_lowercase();
            if lower.ends_with(".md") || lower.ends_with(".markdown") {
                let title = name
                    .trim_end_matches(".md")
                    .trim_end_matches(".markdown")
                    .to_string();
                notes.insert(child_rel.clone(), NoteMeta { title });
                files.push(TreeNode {
                    name,
                    rel: child_rel,
                    is_dir: false,
                    children: Vec::new(),
                });
            }
        }
    }
    dirs.sort_by_key(|a| a.name.to_lowercase());
    files.sort_by_key(|a| a.name.to_lowercase());
    out.extend(dirs);
    out.extend(files);
}

/// All folder paths of the tree, root (`""`) first — used by move dialogs.
pub fn collect_dirs(tree: &[TreeNode]) -> Vec<String> {
    fn walk(nodes: &[TreeNode], out: &mut Vec<String>) {
        for node in nodes {
            if node.is_dir {
                out.push(node.rel.clone());
                walk(&node.children, out);
            }
        }
    }
    let mut out = vec![String::new()];
    walk(tree, &mut out);
    out
}

pub fn today_key() -> String {
    nexus_core::clock::date_key_now()
}

pub fn seed_new_vault(root: &Path) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| format!("não foi possível criar o vault: {e}"))?;
    let app = root.join(APP_FOLDER);
    fs::create_dir_all(&app).map_err(|e| format!("não foi possível preparar o vault: {e}"))?;
    fs::write(
        app.join("vault.json"),
        "{\n  \"app\": \"nexus\",\n  \"version\": 1\n}\n",
    )
    .map_err(|e| format!("não foi possível preparar o vault: {e}"))?;
    let seed: [(&str, &str); 4] = [(
        "Bem-vindo ao NEXUS.md",
        "# Bem-vindo ao NEXUS\n\nEste é o seu espaço de conhecimento. Tudo o que você escreve aqui fica em arquivos Markdown na pasta do vault — legíveis em qualquer outro programa, mesmo sem o NEXUS.\n\n## Comece por aqui\n\n- [ ] Criar a primeira nota com o botão **+** na barra lateral\n- [ ] Abrir a busca com `Ctrl+F`\n- [ ] Alternar entre edição e leitura com `Ctrl+E`\n- [x] Explorar a barra lateral de conexões\n\n> Uma nota só vira conhecimento quando se conecta a outra. Use `[[ ]]` para criar ligações.\n\nVeja também [[Método Zettelkasten]] e [[Primeiro projeto]].\n\n#comece-aqui #nexus\n",
    ), (
        "Método Zettelkasten.md",
        "# Método Zettelkasten\n\nUma ideia por nota. Notas curtas, com título claro e ligações para o que já existe.\n\n## Princípios\n\n1. Escreva com as suas palavras.\n2. Conecte antes de guardar: procure uma nota relacionada e crie um link.\n3. Revise e reescreva com o tempo.\n\nO valor não está na quantidade de notas, mas na qualidade das conexões. Uma boa rede permite encontrar ideias por caminhos inesperados.\n\nLigações: [[Bem-vindo ao NEXUS]] · [[Leituras]]\n\n#método #estudo\n",
    ), (
        "Projetos/Primeiro projeto.md",
        "# Primeiro projeto\n\nUm lugar para reunir decisões, referências e próximos passos.\n\n## Objetivo\n\nPublicar uma primeira versão utilizável do meu sistema de notas.\n\n## Tarefas\n\n- [x] Escolher onde ficam os arquivos\n- [ ] Escrever o escopo\n- [ ] Revisar toda sexta-feira\n- [ ] Compartilhar com uma pessoa de confiança\n\n## Referências\n\n- [[Método Zettelkasten]]\n- [[Leituras]]\n\n#projeto\n",
    ), (
        "Referências/Leituras.md",
        "# Leituras\n\nUma lista simples para não perder o fio.\n\n| Título | Tema | Estado |\n| --- | --- | --- |\n| Como fazer anotações | Método | Lendo |\n| Pensamento em sistemas | Produtividade | Na fila |\n| Escrita clara | Comunicação | Concluído |\n\nAdicione uma linha para cada livro, artigo ou ideia que valha revisitar.\n\n#referências #leitura\n",
    )];
    for (name, content) in seed {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("não foi possível criar o vault: {e}"))?;
        }
        fs::write(path, content).map_err(|e| format!("não foi possível criar o vault: {e}"))?;
    }
    let daily = root.join("Diário");
    fs::create_dir_all(&daily).map_err(|e| format!("não foi possível criar o vault: {e}"))?;
    let today = today_key();
    let path = daily.join(format!("{today}.md"));
    fs::write(
        path,
        format!(
            "# {today}\n\n## Hoje\n\n- [ ] Revisar as notas que abri hoje\n- [ ] Escrever uma ideia nova\n\n## Notas\n\n- [[Bem-vindo ao NEXUS]]\n\n#diário\n"
        ),
    )
    .map_err(|e| format!("não foi possível criar o vault: {e}"))?;
    Ok(())
}

pub fn recovery_key(rel: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in rel.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn seed_new_vault_if_empty(root: &Path) -> Result<(), String> {
    if root.exists() && root.read_dir().map(|d| d.count() > 0).unwrap_or(false) {
        return Ok(());
    }
    seed_new_vault(root)
}

// Trait implementation for VaultRepository
use crate::repository::{RepoResult, RepositoryError, VaultRepository};

impl VaultRepository for Vault {
    fn root(&self) -> &Path {
        &self.root
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn tree(&self) -> &[TreeNode] {
        &self.tree
    }
    fn notes(&self) -> &std::collections::BTreeMap<String, NoteMeta> {
        &self.notes
    }
    fn errors(&self) -> &[String] {
        &self.errors
    }
    fn rescan(&mut self) {
        Vault::rescan(self);
    }
    fn rel_of(&self, path: &Path) -> Option<String> {
        Vault::rel_of(self, path)
    }
    fn load(&self, rel: &str) -> RepoResult<String> {
        Vault::load(self, rel).map_err(RepositoryError::Vault)
    }
    fn save(&self, rel: &str, content: &str) -> RepoResult<()> {
        Vault::save(self, rel, content).map_err(RepositoryError::Vault)
    }
    fn save_quick(&self, rel: &str, content: &str) -> RepoResult<()> {
        Vault::save_quick(self, rel, content).map_err(RepositoryError::Vault)
    }
    fn create_note(&mut self, dir_rel: &str, name: &str) -> RepoResult<String> {
        Vault::create_note(self, dir_rel, name).map_err(RepositoryError::Vault)
    }
    fn create_folder(&mut self, dir_rel: &str, name: &str) -> RepoResult<String> {
        Vault::create_folder(self, dir_rel, name).map_err(RepositoryError::Vault)
    }
    fn rename(&mut self, from: &str, to: &str) -> RepoResult<String> {
        Vault::rename(self, from, to).map_err(RepositoryError::Vault)
    }
    fn trash(&mut self, rel: &str) -> RepoResult<String> {
        Vault::trash(self, rel).map_err(RepositoryError::Vault)
    }
    fn resolve_link(&self, target: &str, from_rel: &str) -> Option<String> {
        Vault::resolve_link(self, target, from_rel)
    }
    fn absolute(&self, rel: &str) -> RepoResult<std::path::PathBuf> {
        Vault::absolute(self, rel).map_err(RepositoryError::Vault)
    }
    fn all_note_rels(&self) -> Vec<String> {
        Vault::all_note_rels(self)
    }
    fn get_note_meta(&self, rel: &str) -> Option<&NoteMeta> {
        Vault::get_note_meta(self, rel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nexus-test-{name}-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_path_traversal() {
        assert!(normalize_rel("../fora").is_none());
        assert!(normalize_rel("pasta/../../fora").is_none());
        assert!(safe_join(Path::new("/tmp/vault"), "../etc/passwd").is_err());
        assert_eq!(normalize_rel("a//b/./c").unwrap(), "a/b/c");
    }

    #[test]
    fn create_note_with_content_writes_content_and_numbers_collisions() {
        let dir = temp_vault("create-with-content");
        let mut vault = Vault::open(dir.clone()).unwrap();
        let first = vault
            .create_note_with_content("", "Diário", "# {{title}}\nconteúdo\n")
            .unwrap();
        assert_eq!(first, "Diário.md");
        assert_eq!(vault.load(&first).unwrap(), "# {{title}}\nconteúdo\n");
        // Collision keeps the numbering rules; content follows the request.
        let second = vault
            .create_note_with_content("", "Diário", "outro\n")
            .unwrap();
        assert_eq!(second, "Diário 1.md");
        assert_eq!(vault.load(&second).unwrap(), "outro\n");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_note_still_creates_an_empty_file() {
        let dir = temp_vault("create-empty");
        let mut vault = Vault::open(dir.clone()).unwrap();
        let rel = vault.create_note("", "Nova").unwrap();
        assert_eq!(vault.load(&rel).unwrap(), "");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn note_round_trip_and_rename() {
        let dir = temp_vault("roundtrip");
        let mut vault = Vault::open(dir.clone()).unwrap();
        let rel = vault.create_note("", "Minha nota").unwrap();
        assert_eq!(rel, "Minha nota.md");
        vault.save(&rel, "# Olá\n\nconteúdo").unwrap();
        assert_eq!(vault.load(&rel).unwrap(), "# Olá\n\nconteúdo");
        vault.rescan();
        assert_eq!(vault.notes.len(), 1);
        let renamed = vault.rename(&rel, "Outra nota").unwrap();
        assert_eq!(renamed, "Outra nota.md");
        assert!(dir.join("Outra nota.md").exists());
        let dup = vault.duplicate(&renamed).unwrap();
        assert_eq!(dup, "Outra nota 1.md");
        vault.trash(&dup).unwrap();
        assert!(!dir.join("Outra nota 1.md").exists());
        assert!(dir.join(".nexus/trash").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn trash_roundtrip_restores_note_to_original_folder() {
        let dir = temp_vault("trash-note");
        fs::create_dir_all(dir.join("Pasta")).unwrap();
        fs::write(dir.join("Pasta/nota.md"), "conteúdo original").unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        vault.trash("Pasta/nota.md").unwrap();
        let entries = vault.trash_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].original_rel.as_deref(), Some("Pasta/nota.md"));
        assert!(!entries[0].is_dir);
        assert!(entries[0].trashed_at.is_some());

        let restored = vault.restore_trash(&entries[0].trash_name).unwrap();
        assert_eq!(restored, "Pasta/nota.md");
        assert_eq!(
            fs::read_to_string(dir.join("Pasta/nota.md")).unwrap(),
            "conteúdo original"
        );
        assert!(vault.trash_entries().unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn trash_roundtrip_restores_folder_with_contents() {
        let dir = temp_vault("trash-dir");
        fs::create_dir_all(dir.join("Pasta/sub")).unwrap();
        fs::write(dir.join("Pasta/sub/nota.md"), "dentro").unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        vault.trash("Pasta").unwrap();
        let entries = vault.trash_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].original_rel.as_deref(), Some("Pasta"));
        assert!(entries[0].is_dir);

        let restored = vault.restore_trash(&entries[0].trash_name).unwrap();
        assert_eq!(restored, "Pasta");
        assert_eq!(
            fs::read_to_string(dir.join("Pasta/sub/nota.md")).unwrap(),
            "dentro"
        );
        assert!(vault.trash_entries().unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn purge_removes_files_folders_and_listing_entries() {
        let dir = temp_vault("trash-purge");
        fs::write(dir.join("nota.md"), "nota").unwrap();
        fs::create_dir_all(dir.join("Pasta")).unwrap();
        fs::write(dir.join("Pasta/arquivo.md"), "x").unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        vault.trash("nota.md").unwrap();
        vault.trash("Pasta").unwrap();
        assert_eq!(vault.trash_entries().unwrap().len(), 2);

        let note = vault
            .trash_entries()
            .unwrap()
            .into_iter()
            .find(|e| !e.is_dir)
            .unwrap();
        vault.purge_trash(&note.trash_name).unwrap();
        let folder = vault
            .trash_entries()
            .unwrap()
            .into_iter()
            .find(|e| e.is_dir)
            .unwrap();
        vault.purge_trash(&folder.trash_name).unwrap();

        assert!(vault.trash_entries().unwrap().is_empty());
        assert!(!dir.join("nota.md").exists());
        assert!(!dir.join("Pasta").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_trash_never_overwrites_an_existing_file() {
        let dir = temp_vault("trash-collision");
        fs::write(dir.join("nota.md"), "antigo").unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        vault.trash("nota.md").unwrap();
        fs::write(dir.join("nota.md"), "novo").unwrap();
        let trash_name = vault.trash_entries().unwrap()[0].trash_name.clone();

        let restored = vault.restore_trash(&trash_name).unwrap();
        assert_eq!(restored, "nota 1.md");
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "novo");
        assert_eq!(fs::read_to_string(dir.join("nota 1.md")).unwrap(), "antigo");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_trash_item_without_metadata_restores_to_vault_root() {
        let dir = temp_vault("trash-legacy");
        fs::create_dir_all(dir.join(".nexus/trash")).unwrap();
        fs::write(dir.join(".nexus/trash/1700000000-nota.md"), "legado").unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        let entries = vault.trash_entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].trash_name, "1700000000-nota.md");
        assert!(entries[0].original_rel.is_none());
        assert!(entries[0].trashed_at.is_some());

        let restored = vault.restore_trash(&entries[0].trash_name).unwrap();
        assert_eq!(restored, "nota.md");
        assert_eq!(fs::read_to_string(dir.join("nota.md")).unwrap(), "legado");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn trash_api_rejects_traversal_names() {
        let dir = temp_vault("trash-traversal");
        fs::create_dir_all(dir.join(".nexus/trash")).unwrap();
        let mut vault = Vault::open(dir.clone()).unwrap();

        assert!(vault.restore_trash("../nota.md").is_err());
        assert!(vault.restore_trash("pasta/nota.md").is_err());
        assert!(vault.restore_trash("..").is_err());
        assert!(vault.purge_trash("../nota.md").is_err());
        assert!(vault.purge_trash("index.json").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn save_quick_persists_without_leaving_temp_files() {
        let dir = temp_vault("save-quick");
        let vault = Vault::open(dir.clone()).unwrap();
        vault.save_quick("rapida.md", "conteúdo autosalvo").unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("rapida.md")).unwrap(),
            "conteúdo autosalvo"
        );
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains("nexus-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporários restantes: {leftovers:?}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn today_key_matches_the_local_date() {
        let now = nexus_core::clock::now_secs();
        assert_eq!(
            today_key(),
            nexus_core::clock::date_key_at(now, nexus_core::clock::local_offset_secs(now))
        );
    }

    #[test]
    fn resolves_wiki_links_preferring_same_folder() {
        let dir = temp_vault("links");
        let mut vault = Vault::open(dir.clone()).unwrap();
        fs::create_dir_all(dir.join("A")).unwrap();
        fs::create_dir_all(dir.join("B")).unwrap();
        fs::write(dir.join("A/Nota.md"), "").unwrap();
        fs::write(dir.join("B/Nota.md"), "").unwrap();
        vault.rescan();
        assert_eq!(
            vault.resolve_link("Nota", "A/Outra.md").unwrap(),
            "A/Nota.md"
        );
        assert_eq!(
            vault.resolve_link("nota", "B/Outra.md").unwrap(),
            "B/Nota.md"
        );
        assert_eq!(
            vault.resolve_link("Nota#seção", "C/Outra.md").unwrap(),
            "A/Nota.md"
        );
        assert!(vault.resolve_link("Inexistente", "A/Outra.md").is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn creates_unique_names() {
        let dir = temp_vault("unique");
        let mut vault = Vault::open(dir.clone()).unwrap();
        assert_eq!(vault.create_note("", "Ideia").unwrap(), "Ideia.md");
        assert_eq!(vault.create_note("", "Ideia").unwrap(), "Ideia 1.md");
        assert_eq!(vault.create_folder("", "Pasta").unwrap(), "Pasta");
        assert_eq!(vault.create_folder("", "Pasta").unwrap(), "Pasta 1");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn collect_dirs_lists_root_and_nested_folders() {
        let dir = temp_vault("dirs");
        fs::create_dir_all(dir.join("A/B")).unwrap();
        fs::create_dir_all(dir.join("C")).unwrap();
        let vault = Vault::open(dir.clone()).unwrap();
        let dirs = collect_dirs(&vault.tree);
        assert_eq!(dirs, vec!["", "A", "A/B", "C"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn save_is_atomic_across_a_rename() {
        let dir = temp_vault("atomic");
        let vault = Vault::open(dir.clone()).unwrap();
        vault.save("Nota.md", "versão 1").unwrap();
        vault.save("Nota.md", "versão 2").unwrap();
        assert_eq!(vault.load("Nota.md").unwrap(), "versão 2");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".nexus-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporários sobrando: {leftovers:?}");
        let _ = fs::remove_dir_all(dir);
    }

    // Trait auto-checks (compile-time)
    #[test]
    fn trait_check_vault_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Vault>();
    }

    #[test]
    fn trait_check_vault_sync() {
        // Vault contains no RefCell/Mutex/UnsafeCell, so it IS Sync
        fn assert_sync<T: Sync>() {}
        assert_sync::<Vault>();
    }

    #[test]
    fn trait_check_dyn_vault_repo_send_sync() {
        // Box<dyn VaultRepository> must be Send + Sync
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Box<dyn crate::repository::VaultRepository>>();
    }
}
