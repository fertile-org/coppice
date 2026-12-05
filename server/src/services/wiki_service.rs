//! Human-written wiki pages as markdown files (global `storage.wiki_dir` and
//! `<repo>/.coppice/wiki/`). Not agent worktrees; not DB rows.

use crate::domain::Id;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

const ORDER_FILE: &str = "_order.json";
const WIKI_SUBDIR: &str = ".coppice/wiki";
const MAX_FRONTMATTER_BYTES: usize = 16 * 1024;

#[derive(Debug, Error)]
pub enum WikiError {
    #[error("{0}")]
    Validation(String),
    #[error("wiki page not found")]
    NotFound,
    #[error("wiki root is not reachable")]
    Unreachable(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WikiScopeKind {
    Global,
    Repo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiScopeRef {
    pub kind: WikiScopeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_id: Option<Id>,
}

impl WikiScopeRef {
    pub fn global() -> Self {
        Self {
            kind: WikiScopeKind::Global,
            repo_id: None,
        }
    }

    pub fn repo(repo_id: Id) -> Self {
        Self {
            kind: WikiScopeKind::Repo,
            repo_id: Some(repo_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiFrontmatter {
    pub title: String,
    pub must_follow: bool,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiPageWrite {
    pub title: String,
    pub must_follow: bool,
    pub description: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiPageView {
    pub scope: WikiScopeRef,
    pub path: String,
    pub title: String,
    pub must_follow: bool,
    pub description: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiPageSummary {
    pub path: String,
    pub title: String,
    pub must_follow: bool,
    pub description: String,
    /// True when a repo page replaces a global page at the same path.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overrides: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WikiTreeEntry {
    #[serde(rename_all = "camelCase")]
    Folder {
        name: String,
        children: Vec<WikiTreeEntry>,
    },
    #[serde(rename_all = "camelCase")]
    Page {
        path: String,
        title: String,
        must_follow: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        overrides: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiTreeNode {
    pub scope: WikiScopeRef,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub children: Vec<WikiTreeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiTree {
    pub nodes: Vec<WikiTreeNode>,
}

#[derive(Debug, Clone)]
pub struct RepoWikiRoot {
    pub id: Id,
    pub name: String,
    pub local_path: PathBuf,
}

/// Validates a wiki-relative page path: `name.md` or `folder/name.md`.
pub fn validate_wiki_path(path: &str) -> Result<(), WikiError> {
    if path.is_empty() {
        return Err(WikiError::Validation("path is required".into()));
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err(WikiError::Validation("path must be relative".into()));
    }
    if path.contains('\0') {
        return Err(WikiError::Validation("path is invalid".into()));
    }
    let normalized = path.replace('\\', "/");
    if normalized != path {
        return Err(WikiError::Validation("path must use forward slashes".into()));
    }
    if !normalized.ends_with(".md") {
        return Err(WikiError::Validation("page path must end in .md".into()));
    }
    let parts: Vec<&str> = normalized.split('/').collect();
    if parts.len() > 2 {
        return Err(WikiError::Validation(
            "path may have at most one folder segment".into(),
        ));
    }
    for part in &parts {
        if part.is_empty() {
            return Err(WikiError::Validation("path has an empty segment".into()));
        }
        if *part == "." || *part == ".." || *part == ORDER_FILE {
            return Err(WikiError::Validation("path is invalid".into()));
        }
        if part.starts_with('.') {
            return Err(WikiError::Validation(
                "path segments must not start with '.'".into(),
            ));
        }
        if part.contains(':') {
            return Err(WikiError::Validation("path is invalid".into()));
        }
    }
    let file = parts.last().copied().unwrap_or("");
    if file == ".md" || !file.ends_with(".md") {
        return Err(WikiError::Validation("page name is invalid".into()));
    }
    // Folder segment (if any) must not end in .md — folders are bare names.
    if parts.len() == 2 && parts[0].ends_with(".md") {
        return Err(WikiError::Validation(
            "folder name must not end in .md".into(),
        ));
    }
    Ok(())
}

fn reject_unsafe_frontmatter(yaml: &str) -> Result<(), &'static str> {
    if yaml.len() > MAX_FRONTMATTER_BYTES {
        return Err("frontmatter is larger than 16 KB");
    }
    #[derive(Default)]
    struct AliasDetector {
        found: bool,
    }
    impl yaml_rust2::parser::EventReceiver for AliasDetector {
        fn on_event(&mut self, event: yaml_rust2::Event) {
            if matches!(event, yaml_rust2::Event::Alias(_)) {
                self.found = true;
            }
        }
    }
    let mut detector = AliasDetector::default();
    let _ = yaml_rust2::parser::Parser::new_from_str(yaml).load(&mut detector, true);
    if detector.found {
        return Err("aliases are not supported");
    }
    Ok(())
}

fn yaml_string(value: &str) -> String {
    // Double-quoted so colons and leading markers stay literal.
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("\"{escaped}\"")
}

pub fn serialize_wiki_file(fm: &WikiFrontmatter, body: &str) -> String {
    let mut out = format!(
        "---\ntitle: {}\nmustFollow: {}\ndescription: {}\n---\n",
        yaml_string(&fm.title),
        if fm.must_follow { "true" } else { "false" },
        yaml_string(&fm.description),
    );
    if !body.is_empty() {
        if !body.starts_with('\n') {
            out.push('\n');
        }
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

pub fn parse_wiki_file(text: &str) -> Result<(WikiFrontmatter, String), WikiError> {
    let text = text.replace("\r\n", "\n");
    let rest = text.strip_prefix("---\n").ok_or_else(|| {
        WikiError::Validation("wiki page must start with YAML frontmatter".into())
    })?;
    let end = rest
        .find("\n---")
        .ok_or_else(|| WikiError::Validation("wiki frontmatter is not closed".into()))?;
    let (yaml, after) = rest.split_at(end);
    let body = after["\n---".len()..].trim_start_matches('\n').to_string();

    reject_unsafe_frontmatter(yaml)
        .map_err(|reason| WikiError::Validation(format!("invalid frontmatter YAML: {reason}")))?;
    let docs = yaml_rust2::YamlLoader::load_from_str(yaml)
        .map_err(|err| WikiError::Validation(format!("invalid frontmatter YAML: {err}")))?;
    let doc = docs.first();
    let title = doc
        .and_then(|d| d["title"].as_str())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| WikiError::Validation("frontmatter `title` is required".into()))?;
    let description = doc
        .and_then(|d| d["description"].as_str())
        .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let must_follow = match doc.map(|d| &d["mustFollow"]) {
        None | Some(yaml_rust2::Yaml::BadValue) | Some(yaml_rust2::Yaml::Null) => false,
        Some(yaml_rust2::Yaml::Boolean(b)) => *b,
        Some(yaml_rust2::Yaml::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => true,
            "false" | "no" | "0" | "" => false,
            _ => {
                return Err(WikiError::Validation(
                    "frontmatter `mustFollow` must be a boolean".into(),
                ));
            }
        },
        Some(_) => {
            return Err(WikiError::Validation(
                "frontmatter `mustFollow` must be a boolean".into(),
            ));
        }
    };
    Ok((
        WikiFrontmatter {
            title,
            must_follow,
            description,
        },
        body,
    ))
}

fn repo_wiki_root(local_path: &Path) -> PathBuf {
    local_path.join(WIKI_SUBDIR)
}

fn canonicalize_root(root: &Path) -> Result<PathBuf, WikiError> {
    fs::canonicalize(root).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            WikiError::Unreachable(format!("wiki root missing: {}", root.display()))
        } else {
            WikiError::Io(err)
        }
    })
}

/// Join a validated relative path under `root` without requiring parents to exist.
fn join_under_root(root: &Path, rel: &str) -> Result<PathBuf, WikiError> {
    validate_wiki_path(rel)?;
    let mut abs = root.to_path_buf();
    for part in rel.split('/') {
        let comp = Path::new(part);
        if comp.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            return Err(WikiError::Validation("path is invalid".into()));
        }
        abs.push(part);
    }
    Ok(abs)
}

fn ensure_inside_root(root: &Path, candidate: &Path) -> Result<PathBuf, WikiError> {
    let root = canonicalize_root(root)?;
    let candidate = if candidate.exists() {
        fs::canonicalize(candidate)?
    } else {
        let parent = candidate.parent().ok_or_else(|| {
            WikiError::Validation("path resolves outside the wiki root".into())
        })?;
        let name = candidate.file_name().ok_or_else(|| {
            WikiError::Validation("path resolves outside the wiki root".into())
        })?;
        if parent == root {
            return Ok(root.join(name));
        }
        let parent = fs::canonicalize(parent).map_err(|_| {
            WikiError::Validation("path resolves outside the wiki root".into())
        })?;
        if !parent.starts_with(&root) {
            return Err(WikiError::Validation(
                "path resolves outside the wiki root".into(),
            ));
        }
        parent.join(name)
    };
    if !candidate.starts_with(&root) {
        return Err(WikiError::Validation(
            "path resolves outside the wiki root".into(),
        ));
    }
    Ok(candidate)
}

fn page_abs_path(root: &Path, rel: &str) -> Result<PathBuf, WikiError> {
    let abs = join_under_root(root, rel)?;
    ensure_inside_root(root, &abs)
}

fn read_order(dir: &Path) -> Vec<String> {
    let path = dir.join(ORDER_FILE);
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(&text).unwrap_or_default()
}

fn write_order(dir: &Path, names: &[String]) -> Result<(), WikiError> {
    fs::create_dir_all(dir)?;
    let path = dir.join(ORDER_FILE);
    let text = serde_json::to_string_pretty(names)
        .map_err(|err| WikiError::Validation(format!("order serialize failed: {err}")))?;
    fs::write(path, text)?;
    Ok(())
}

fn sort_names(dir: &Path, names: &mut [String]) {
    let order = read_order(dir);
    if order.is_empty() {
        names.sort();
        return;
    }
    let mut rank: HashMap<&str, usize> = HashMap::new();
    for (i, name) in order.iter().enumerate() {
        rank.entry(name.as_str()).or_insert(i);
    }
    names.sort_by(|a, b| {
        match (rank.get(a.as_str()), rank.get(b.as_str())) {
            (Some(i), Some(j)) => i.cmp(j).then_with(|| a.cmp(b)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.cmp(b),
        }
    });
}

fn list_child_names(dir: &Path) -> Result<Vec<String>, WikiError> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') || name == ORDER_FILE {
            continue;
        }
        let ft = entry.file_type()?;
        let keep = ft.is_dir() || (ft.is_file() && name.ends_with(".md"));
        if keep {
            names.push(name.to_string());
        }
    }
    sort_names(dir, &mut names);
    Ok(names)
}

fn read_page_at(root: &Path, rel: &str) -> Result<(WikiFrontmatter, String), WikiError> {
    let abs = page_abs_path(root, rel)?;
    if !abs.is_file() {
        return Err(WikiError::NotFound);
    }
    let text = fs::read_to_string(&abs)?;
    parse_wiki_file(&text)
}

fn scan_pages(root: &Path) -> Result<Vec<(String, WikiFrontmatter)>, WikiError> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut pages = Vec::new();
    for name in list_child_names(root)? {
        let child = root.join(&name);
        if child.is_dir() {
            for file in list_child_names(&child)? {
                if !file.ends_with(".md") {
                    continue;
                }
                let rel = format!("{name}/{file}");
                match read_page_at(root, &rel) {
                    Ok((fm, _)) => pages.push((rel, fm)),
                    Err(WikiError::Validation(_)) => continue,
                    Err(err) => return Err(err),
                }
            }
        } else if name.ends_with(".md") {
            match read_page_at(root, &name) {
                Ok((fm, _)) => pages.push((name, fm)),
                Err(WikiError::Validation(_)) => continue,
                Err(err) => return Err(err),
            }
        }
    }
    Ok(pages)
}

fn build_entries(
    root: &Path,
    override_paths: &HashSet<String>,
) -> Result<Vec<WikiTreeEntry>, WikiError> {
    let mut out = Vec::new();
    for name in list_child_names(root)? {
        let child = root.join(&name);
        if child.is_dir() {
            let mut children = Vec::new();
            for file in list_child_names(&child)? {
                if !file.ends_with(".md") {
                    continue;
                }
                let rel = format!("{name}/{file}");
                let (fm, _) = match read_page_at(root, &rel) {
                    Ok(v) => v,
                    Err(WikiError::Validation(_)) => continue,
                    Err(err) => return Err(err),
                };
                children.push(WikiTreeEntry::Page {
                    path: rel.clone(),
                    title: fm.title,
                    must_follow: fm.must_follow,
                    overrides: override_paths.contains(&rel),
                });
            }
            out.push(WikiTreeEntry::Folder { name, children });
        } else if name.ends_with(".md") {
            let (fm, _) = match read_page_at(root, &name) {
                Ok(v) => v,
                Err(WikiError::Validation(_)) => continue,
                Err(err) => return Err(err),
            };
            out.push(WikiTreeEntry::Page {
                path: name.clone(),
                title: fm.title,
                must_follow: fm.must_follow,
                overrides: override_paths.contains(&name),
            });
        }
    }
    Ok(out)
}

fn ensure_root_dir(root: &Path) -> Result<(), WikiError> {
    fs::create_dir_all(root)?;
    Ok(())
}

fn insert_into_order(dir: &Path, name: &str) -> Result<(), WikiError> {
    let mut names = list_child_names(dir)?;
    if !names.iter().any(|n| n == name) {
        names.push(name.to_string());
    }
    write_order(dir, &names)
}

fn remove_from_order(dir: &Path, name: &str) -> Result<(), WikiError> {
    let mut names = list_child_names(dir)?;
    names.retain(|n| n != name);
    if names.is_empty() && !dir.join(ORDER_FILE).exists() {
        return Ok(());
    }
    write_order(dir, &names)
}

pub struct WikiService {
    global_root: PathBuf,
}

impl WikiService {
    pub fn new(global_wiki_dir: impl Into<PathBuf>) -> Self {
        Self {
            global_root: global_wiki_dir.into(),
        }
    }

    pub fn global_root(&self) -> &Path {
        &self.global_root
    }

    fn resolve_root(&self, scope: &WikiScopeRef, repos: &[RepoWikiRoot]) -> Result<PathBuf, WikiError> {
        match scope.kind {
            WikiScopeKind::Global => Ok(self.global_root.clone()),
            WikiScopeKind::Repo => {
                let id = scope
                    .repo_id
                    .ok_or_else(|| WikiError::Validation("repoId is required for repo scope".into()))?;
                let repo = repos
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or(WikiError::NotFound)?;
                let root = repo_wiki_root(&repo.local_path);
                // Reachability: registered checkout must exist.
                if !repo.local_path.is_dir() {
                    return Err(WikiError::Unreachable(format!(
                        "repository path isn't reachable: {}",
                        repo.local_path.display()
                    )));
                }
                Ok(root)
            }
        }
    }

    pub fn tree(&self, repos: &[RepoWikiRoot]) -> WikiTree {
        let mut nodes = Vec::with_capacity(1 + repos.len());
        let global_overrides = HashSet::new();
        match ensure_root_dir(&self.global_root).and_then(|_| {
            build_entries(&self.global_root, &global_overrides)
        }) {
            Ok(children) => nodes.push(WikiTreeNode {
                scope: WikiScopeRef::global(),
                name: "Global".into(),
                error: None,
                children,
            }),
            Err(err) => nodes.push(WikiTreeNode {
                scope: WikiScopeRef::global(),
                name: "Global".into(),
                error: Some(err.to_string()),
                children: Vec::new(),
            }),
        }

        // Collect global paths so repo pages can mark overrides.
        let global_paths: HashSet<String> = scan_pages(&self.global_root)
            .unwrap_or_default()
            .into_iter()
            .map(|(p, _)| p)
            .collect();

        for repo in repos {
            let root = repo_wiki_root(&repo.local_path);
            if !repo.local_path.is_dir() {
                nodes.push(WikiTreeNode {
                    scope: WikiScopeRef::repo(repo.id),
                    name: repo.name.clone(),
                    error: Some(
                        "The repository path isn't reachable. Check it in Settings → Repositories."
                            .into(),
                    ),
                    children: Vec::new(),
                });
                continue;
            }
            let override_paths: HashSet<String> = scan_pages(&root)
                .unwrap_or_default()
                .into_iter()
                .map(|(p, _)| p)
                .filter(|p| global_paths.contains(p))
                .collect();
            match build_entries(&root, &override_paths) {
                Ok(children) => nodes.push(WikiTreeNode {
                    scope: WikiScopeRef::repo(repo.id),
                    name: repo.name.clone(),
                    error: None,
                    children,
                }),
                Err(err) => nodes.push(WikiTreeNode {
                    scope: WikiScopeRef::repo(repo.id),
                    name: repo.name.clone(),
                    error: Some(err.to_string()),
                    children: Vec::new(),
                }),
            }
        }
        WikiTree { nodes }
    }

    pub fn get_page(
        &self,
        scope: &WikiScopeRef,
        path: &str,
        repos: &[RepoWikiRoot],
    ) -> Result<WikiPageView, WikiError> {
        let root = self.resolve_root(scope, repos)?;
        let (fm, body) = read_page_at(&root, path)?;
        Ok(WikiPageView {
            scope: scope.clone(),
            path: path.to_string(),
            title: fm.title,
            must_follow: fm.must_follow,
            description: fm.description,
            body,
        })
    }

    pub fn upsert_page(
        &self,
        scope: &WikiScopeRef,
        path: &str,
        input: &WikiPageWrite,
        repos: &[RepoWikiRoot],
    ) -> Result<WikiPageView, WikiError> {
        validate_wiki_path(path)?;
        let title = input.title.trim();
        if title.is_empty() {
            return Err(WikiError::Validation("title is required".into()));
        }
        let root = self.resolve_root(scope, repos)?;
        ensure_root_dir(&root)?;
        let abs = join_under_root(&root, path)?;
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)?;
        }
        // Parents now exist; confirm the path stays under the wiki root.
        let abs = ensure_inside_root(&root, &abs)?;
        let fm = WikiFrontmatter {
            title: title.to_string(),
            must_follow: input.must_follow,
            description: input
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        };
        let text = serialize_wiki_file(&fm, &input.body);
        let is_new = !abs.exists();
        fs::write(&abs, text)?;
        if is_new {
            let file_name = abs
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| WikiError::Validation("path is invalid".into()))?;
            if let Some(parent) = abs.parent() {
                insert_into_order(parent, file_name)?;
                // New folder under root: also register the folder name.
                if parent != root {
                    if let Some(folder) = parent.file_name().and_then(|s| s.to_str()) {
                        insert_into_order(&root, folder)?;
                    }
                }
            }
        }
        self.get_page(scope, path, repos)
    }

    pub fn delete_page(
        &self,
        scope: &WikiScopeRef,
        path: &str,
        repos: &[RepoWikiRoot],
    ) -> Result<(), WikiError> {
        let root = self.resolve_root(scope, repos)?;
        let abs = page_abs_path(&root, path)?;
        if !abs.is_file() {
            return Err(WikiError::NotFound);
        }
        fs::remove_file(&abs)?;
        if let Some(parent) = abs.parent() {
            let file_name = abs
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| WikiError::Validation("path is invalid".into()))?;
            remove_from_order(parent, file_name)?;
            if parent != root {
                // Drop empty folder (and its order file).
                let remaining = list_child_names(parent)?;
                if remaining.is_empty() {
                    let _ = fs::remove_file(parent.join(ORDER_FILE));
                    let _ = fs::remove_dir(parent);
                    if let Some(folder) = parent.file_name().and_then(|s| s.to_str()) {
                        remove_from_order(&root, folder)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Reorder immediate children under `parent` (empty = wiki root). Same scope only.
    pub fn reorder(
        &self,
        scope: &WikiScopeRef,
        parent: &str,
        ordered_names: &[String],
        repos: &[RepoWikiRoot],
    ) -> Result<(), WikiError> {
        if parent.contains("..") || parent.starts_with('/') || parent.contains('\\') {
            return Err(WikiError::Validation("parent path is invalid".into()));
        }
        if parent.split('/').filter(|s| !s.is_empty()).count() > 1 {
            return Err(WikiError::Validation(
                "parent may be empty or one folder name".into(),
            ));
        }
        let root = self.resolve_root(scope, repos)?;
        ensure_root_dir(&root)?;
        let dir = if parent.is_empty() {
            root.clone()
        } else {
            if parent.ends_with(".md") || parent.starts_with('.') {
                return Err(WikiError::Validation("parent path is invalid".into()));
            }
            let dir = root.join(parent);
            ensure_inside_root(&root, &dir)?;
            dir
        };
        let existing: HashSet<String> = list_child_names(&dir)?.into_iter().collect();
        let ordered_set: HashSet<String> = ordered_names.iter().cloned().collect();
        if existing != ordered_set {
            return Err(WikiError::Validation(
                "orderedNames must list each child exactly once".into(),
            ));
        }
        if ordered_names.len() != ordered_set.len() {
            return Err(WikiError::Validation(
                "orderedNames must not contain duplicates".into(),
            ));
        }
        write_order(&dir, ordered_names)
    }

    /// Merged view for a ticket/chat run: repo pages override global at the same path.
    pub fn merge_for_repo(
        &self,
        repo_local_path: Option<&Path>,
    ) -> Result<Vec<(String, WikiFrontmatter, String, bool)>, WikiError> {
        let mut map: HashMap<String, (WikiFrontmatter, String, bool)> = HashMap::new();
        if self.global_root.exists() || self.global_root.parent().is_some() {
            let _ = ensure_root_dir(&self.global_root);
            for (path, fm) in scan_pages(&self.global_root)? {
                let body = read_page_at(&self.global_root, &path)?.1;
                map.insert(path, (fm, body, false));
            }
        }
        if let Some(local) = repo_local_path {
            if local.is_dir() {
                let root = repo_wiki_root(local);
                for (path, fm) in scan_pages(&root)? {
                    let body = read_page_at(&root, &path)?.1;
                    map.insert(path, (fm, body, true));
                }
            }
        }
        let mut pages: Vec<_> = map
            .into_iter()
            .map(|(path, (fm, body, from_repo))| (path, fm, body, from_repo))
            .collect();
        pages.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(pages)
    }

    pub fn required_pages(
        &self,
        repo_local_path: Option<&Path>,
    ) -> Result<Vec<WikiPageSummaryWithBody>, WikiError> {
        Ok(self
            .merge_for_repo(repo_local_path)?
            .into_iter()
            .filter(|(_, fm, _, _)| fm.must_follow)
            .map(|(path, fm, body, _)| WikiPageSummaryWithBody {
                path,
                title: fm.title,
                description: fm.description,
                body,
            })
            .collect())
    }

    pub fn list_optional(
        &self,
        repo_local_path: Option<&Path>,
    ) -> Result<Vec<WikiPageSummary>, WikiError> {
        Ok(self
            .merge_for_repo(repo_local_path)?
            .into_iter()
            .filter(|(_, fm, _, _)| !fm.must_follow)
            .map(|(path, fm, _, from_repo)| WikiPageSummary {
                path,
                title: fm.title,
                must_follow: false,
                description: fm.description,
                overrides: from_repo,
            })
            .collect())
    }

    pub fn get_merged(
        &self,
        path: &str,
        repo_local_path: Option<&Path>,
    ) -> Result<WikiPageSummaryWithBody, WikiError> {
        validate_wiki_path(path)?;
        let pages = self.merge_for_repo(repo_local_path)?;
        pages
            .into_iter()
            .find(|(p, _, _, _)| p == path)
            .map(|(path, fm, body, _)| WikiPageSummaryWithBody {
                path,
                title: fm.title,
                description: fm.description,
                body,
            })
            .ok_or(WikiError::NotFound)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiPageSummaryWithBody {
    pub path: String,
    pub title: String,
    pub description: String,
    pub body: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn path_rules_reject_traversal_and_deep_nesting() {
        assert!(validate_wiki_path("ok.md").is_ok());
        assert!(validate_wiki_path("folder/ok.md").is_ok());
        assert!(validate_wiki_path("../x.md").is_err());
        assert!(validate_wiki_path("/abs.md").is_err());
        assert!(validate_wiki_path("a/b/c.md").is_err());
        assert!(validate_wiki_path("nope").is_err());
        assert!(validate_wiki_path("folder/../x.md").is_err());
        assert!(validate_wiki_path(".hidden.md").is_err());
    }

    #[test]
    fn frontmatter_defaults_must_follow_false() {
        let (fm, body) = parse_wiki_file("---\ntitle: T\ndescription: d\n---\nHello\n").unwrap();
        assert_eq!(fm.title, "T");
        assert!(!fm.must_follow);
        assert_eq!(fm.description, "d");
        assert_eq!(body, "Hello\n");
    }

    #[test]
    fn frontmatter_round_trip() {
        let fm = WikiFrontmatter {
            title: "Coding: rules".into(),
            must_follow: true,
            description: "when  to   read".into(),
        };
        let text = serialize_wiki_file(&fm, "body line");
        let (parsed, body) = parse_wiki_file(&text).unwrap();
        assert_eq!(parsed.title, "Coding: rules");
        assert!(parsed.must_follow);
        assert_eq!(parsed.description, "when to read");
        assert_eq!(body.trim_end(), "body line");
    }

    #[test]
    fn rejects_yaml_aliases() {
        let text = "---\ntitle: &a [x]\nmustFollow: false\ndescription: *a\n---\n";
        assert!(parse_wiki_file(text).is_err());
    }

    #[test]
    fn crud_and_same_scope_reorder() {
        let dir = tempdir().unwrap();
        let svc = WikiService::new(dir.path().join("wiki"));
        let scope = WikiScopeRef::global();
        let repos: &[RepoWikiRoot] = &[];

        svc.upsert_page(
            &scope,
            "b.md",
            &WikiPageWrite {
                title: "B".into(),
                must_follow: false,
                description: String::new(),
                body: "bb".into(),
            },
            repos,
        )
        .unwrap();
        svc.upsert_page(
            &scope,
            "a.md",
            &WikiPageWrite {
                title: "A".into(),
                must_follow: true,
                description: "desc".into(),
                body: "aa".into(),
            },
            repos,
        )
        .unwrap();

        let tree = svc.tree(repos);
        let names: Vec<_> = tree.nodes[0]
            .children
            .iter()
            .map(|e| match e {
                WikiTreeEntry::Page { path, .. } => path.as_str(),
                WikiTreeEntry::Folder { name, .. } => name.as_str(),
            })
            .collect();
        // Default order is alphabetical when no custom order yet — but create
        // order appends, so b then a.
        assert_eq!(names, vec!["b.md", "a.md"]);

        svc.reorder(
            &scope,
            "",
            &["a.md".into(), "b.md".into()],
            repos,
        )
        .unwrap();
        let tree = svc.tree(repos);
        let names: Vec<_> = tree.nodes[0]
            .children
            .iter()
            .map(|e| match e {
                WikiTreeEntry::Page { path, .. } => path.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(names, vec!["a.md", "b.md"]);

        let page = svc.get_page(&scope, "a.md", repos).unwrap();
        assert!(page.must_follow);
        assert_eq!(page.body.trim_end(), "aa");

        svc.delete_page(&scope, "b.md", repos).unwrap();
        assert!(matches!(
            svc.get_page(&scope, "b.md", repos),
            Err(WikiError::NotFound)
        ));
    }

    #[test]
    fn repo_overrides_global_in_merge() {
        let dir = tempdir().unwrap();
        let global = dir.path().join("wiki");
        let repo_path = dir.path().join("repo");
        fs::create_dir_all(&repo_path).unwrap();
        let svc = WikiService::new(&global);
        let repos = [RepoWikiRoot {
            id: Id::parse("abc123xyz789").unwrap(),
            name: "coppice".into(),
            local_path: repo_path.clone(),
        }];
        let global_scope = WikiScopeRef::global();
        let repo_scope = WikiScopeRef::repo(repos[0].id);

        svc.upsert_page(
            &global_scope,
            "glossary.md",
            &WikiPageWrite {
                title: "Global glossary".into(),
                must_follow: false,
                description: "g".into(),
                body: "global body".into(),
            },
            &repos,
        )
        .unwrap();
        svc.upsert_page(
            &repo_scope,
            "glossary.md",
            &WikiPageWrite {
                title: "Repo glossary".into(),
                must_follow: true,
                description: "r".into(),
                body: "repo body".into(),
            },
            &repos,
        )
        .unwrap();

        let required = svc.required_pages(Some(&repo_path)).unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0].title, "Repo glossary");
        assert_eq!(required[0].body.trim_end(), "repo body");

        let optional = svc.list_optional(Some(&repo_path)).unwrap();
        assert!(optional.is_empty());

        let tree = svc.tree(&repos);
        let repo_node = tree.nodes.iter().find(|n| n.name == "coppice").unwrap();
        match &repo_node.children[0] {
            WikiTreeEntry::Page { overrides, .. } => assert!(*overrides),
            _ => panic!("expected page"),
        }
    }

    #[test]
    fn unreachable_repo_errors_only_on_its_node() {
        let dir = tempdir().unwrap();
        let svc = WikiService::new(dir.path().join("wiki"));
        let repos = [RepoWikiRoot {
            id: Id::parse("def456uvw012").unwrap(),
            name: "missing".into(),
            local_path: dir.path().join("nope"),
        }];
        svc.upsert_page(
            &WikiScopeRef::global(),
            "ok.md",
            &WikiPageWrite {
                title: "OK".into(),
                must_follow: false,
                description: String::new(),
                body: "x".into(),
            },
            &repos,
        )
        .unwrap();
        let tree = svc.tree(&repos);
        assert!(tree.nodes[0].error.is_none());
        assert!(!tree.nodes[0].children.is_empty());
        assert!(tree.nodes[1].error.is_some());
        assert!(tree.nodes[1].children.is_empty());
    }

    #[test]
    fn new_page_defaults_must_follow_off() {
        let dir = tempdir().unwrap();
        let svc = WikiService::new(dir.path().join("wiki"));
        let page = svc
            .upsert_page(
                &WikiScopeRef::global(),
                "rules/style.md",
                &WikiPageWrite {
                    title: "Style".into(),
                    must_follow: false,
                    description: "when".into(),
                    body: "body".into(),
                },
                &[],
            )
            .unwrap();
        assert!(!page.must_follow);
        let text = fs::read_to_string(dir.path().join("wiki/rules/style.md")).unwrap();
        assert!(text.contains("mustFollow: false"));
    }
}
