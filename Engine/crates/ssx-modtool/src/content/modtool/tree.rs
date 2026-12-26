use std::path::Path;

use anyhow::Result;
use ssx_content::check::{Naming, Role, UNNAMEABLE, UNNAMED, case_problems, names, tree_problems};
use ssx_content::install::{ArchiveIndex, StagedArchive};
use ssx_content::path::EntryKind;
use ssx_content::zip::INDEX_FILE;

use super::check::{CheckOptions, Report, check, check_archive_with};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    File,
    Folder,
    Link,
    Other,
    Refused,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::File => "file",
            State::Folder => "folder",
            State::Link => "link",
            State::Other => "other",
            State::Refused => "refused",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub state: State,
    pub problem: Option<String>,
    pub bytes: Option<u64>,
    pub namings: Vec<Naming>,
}

pub struct Tree {
    pub namespace: Option<String>,
    pub entries: Vec<TreeEntry>,
    pub more_refused: usize,
    pub report: Report,
}

pub fn tree(path: &Path, opts: &CheckOptions<'_>) -> Result<Tree> {
    if super::reads_as_archive(path)? {
        let (report, listed) = check_archive_with(path, opts, listing_of_archive)?;
        let (entries, more_refused) = listed.unwrap_or_default();
        let namespace = report.checked.manifest.as_ref().map(|m| m.resource.name.clone());
        return Ok(Tree { namespace, entries, more_refused, report });
    }
    let report = check(path, opts)?;
    let (entries, more_refused) = listing(&report, "", &[]);
    let namespace = report.checked.manifest.as_ref().map(|m| m.resource.name.clone());
    Ok(Tree { namespace, entries, more_refused, report })
}

fn listing_of_archive(report: &Report, staged: &StagedArchive) -> (Vec<TreeEntry>, usize) {
    let disagreements: &[(String, String)] = match &staged.index {
        ArchiveIndex::Differs(problems) => problems,
        ArchiveIndex::Absent | ArchiveIndex::Matches => &[],
    };
    let (mut entries, more) = listing(report, &staged.prefix, disagreements);
    if let Some(bytes) = staged.index_bytes {
        let problems: Vec<&str> =
            disagreements.iter().filter(|(f, _)| f == INDEX_FILE).map(|(_, p)| p.as_str()).collect();
        entries.push(TreeEntry {
            path: format!("{}{INDEX_FILE}", staged.prefix),
            state: State::File,
            problem: joined(&problems),
            bytes: Some(bytes),
            namings: vec![Naming::rule(names::INDEX)],
        });
        entries.sort_by(|a, b| a.path.cmp(&b.path));
    }
    (entries, more)
}

fn listing(report: &Report, prefix: &str, extra: &[(String, String)]) -> (Vec<TreeEntry>, usize) {
    let c = &report.checked;
    let Some(tree) = &c.tree else { return (Vec::new(), 0) };
    let refusals: Vec<(String, String)> =
        tree_problems(tree).into_iter().filter(|(p, _)| !p.is_empty()).chain(case_problems(tree)).collect();
    let names_decided = c.manifest.is_some();
    let mut out = Vec::new();
    for (path, kind) in tree.entries() {
        let on = |list: &'_ [(String, String)]| -> Vec<String> {
            list.iter().filter(|(p, _)| p == path).map(|(_, m)| m.clone()).collect()
        };
        let mut problems = on(&refusals);
        let refused = !problems.is_empty();
        problems.extend(on(extra));
        let namings = c.names.of(path).to_vec();
        if kind == EntryKind::File && namings.is_empty() && names_decided {
            problems.push(UNNAMED.to_string());
        }
        let state = match kind {
            EntryKind::File | EntryKind::Folder if refused => State::Refused,
            EntryKind::File => State::File,
            EntryKind::Folder => State::Folder,
            EntryKind::Link => State::Link,
            EntryKind::Other => State::Other,
        };
        out.push(TreeEntry {
            path: format!("{prefix}{path}"),
            state,
            problem: joined(&problems),
            bytes: if kind == EntryKind::File { tree.size(path) } else { None },
            namings,
        });
    }
    for name in &tree.unnamed_names {
        out.push(TreeEntry {
            path: format!("{prefix}{name}"),
            state: State::Refused,
            problem: Some(UNNAMEABLE.to_string()),
            bytes: None,
            namings: Vec::new(),
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    (out, tree.unnamed.saturating_sub(tree.unnamed_names.len()))
}

fn joined<S: AsRef<str>>(problems: &[S]) -> Option<String> {
    let parts: Vec<&str> = problems.iter().map(AsRef::as_ref).collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn source(n: &Naming, prefix: &str) -> String {
    match n.role {
        Role::Rule => n.source(),
        _ => format!("{prefix}{}", n.source()),
    }
}

pub fn json_document(package: &Path, t: &Tree) -> Result<String, String> {
    let package = super::report::json_package(package)?;
    let prefix = t.report.archive.as_ref().map_or("", |a| a.prefix.as_str());
    let naming = |n: &Naming| {
        serde_json::json!({
            "kind": n.kind,
            "id": n.id.as_ref().map(|i| i.as_str()),
            "part_of": n.part_of.as_ref().map(|i| i.as_str()),
            "role": n.role.word(),
            "id_source": source(n, prefix),
        })
    };
    let entries: Vec<serde_json::Value> = t
        .entries
        .iter()
        .map(|e| {
            let first = e.namings.first();
            serde_json::json!({
                "path": e.path,
                "kind": first.map(|n| n.kind),
                "id": first.and_then(|n| n.id.as_ref()).map(|i| i.as_str()),
                "id_source": first.map(|n| source(n, prefix)),
                "role": first.map(|n| n.role.word()),
                "part_of": first.and_then(|n| n.part_of.as_ref()).map(|i| i.as_str()),
                "state": e.state.word(),
                "problem": e.problem,
                "bytes": e.bytes,
                "named_by": e.namings.iter().map(naming).collect::<Vec<_>>(),
            })
        })
        .collect();
    let [errors, warnings, notes] = super::report::counts(&t.report);
    let archive =
        t.report.archive.as_ref().map(
            |a| serde_json::json!({"prefix": a.prefix, "index": a.index.word(), "files": a.files, "bytes": a.bytes}),
        );
    let document = serde_json::json!({
        "version": super::report::JSON_VERSION,
        "package": package,
        "namespace": t.namespace,
        "entries": entries,
        "more_refused": t.more_refused,
        "counts": { "error": errors, "warning": warnings, "note": notes },
        "archive": archive,
    });
    Ok(format!("{document:#}"))
}

pub fn human_lines(t: &Tree) -> Vec<String> {
    let prefix = t.report.archive.as_ref().map_or("", |a| a.prefix.as_str());
    let shown = |s: &str| ssx_core::text::shown_max(s, ssx_core::text::PATH_CHARS).to_string();
    let mut out: Vec<String> = t
        .entries
        .iter()
        .map(|e| {
            let mut line = format!("{} [{}]", shown(&e.path), e.state.word());
            if let Some(n) = e.namings.first() {
                line += &format!(" {}", n.kind);
                if let Some(id) = n.id.as_ref().or(n.part_of.as_ref()) {
                    line += &format!(" {id}");
                }
                line += &match n.role {
                    Role::Rule => " (rule)".to_string(),
                    _ => format!(" ({} {})", n.role.word(), shown(&source(n, prefix))),
                };
            }
            if let Some(b) = e.bytes {
                line += &format!(", {b} bytes");
            }
            if let Some(p) = &e.problem {
                line += &format!(": {}", ssx_core::text::Text::new(p));
            }
            line
        })
        .collect();
    if t.more_refused > 0 {
        out.push(format!("{} more names packages cannot use", t.more_refused));
    }
    if let Some(line) = super::report::human_archive(&t.report) {
        out.push(line);
    }
    out.push(super::report::human_summary(&t.report));
    out
}

#[cfg(test)]
mod tests;
