use std::path::Path;

use ssx_content::check::{Finding, Severity};

use super::check::{MIN_REFUSED_BYTES, Report};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Human,
    Json,
}

pub const JSON_VERSION: u32 = 1;

pub fn human_line(dir: &Path, f: &Finding) -> String {
    let path = if f.file.is_empty() { dir.display().to_string() } else { dir.join(&f.file).display().to_string() };
    let path = ssx_core::text::shown_max(&path, ssx_core::text::PATH_CHARS);
    match f.line {
        0 => format!("{path}: {}: {}", f.severity.word(), f.message),
        l => format!("{path}:{l}:{}: {}: {}", f.column, f.severity.word(), f.message),
    }
}

pub fn human_archive(report: &Report) -> Option<String> {
    let a = report.archive.as_ref()?;
    let at = if a.prefix.is_empty() { "at its root".to_string() } else { format!("in {}", a.prefix) };
    let at = ssx_core::text::shown_max(&at, ssx_core::text::PATH_CHARS);
    Some(format!("archive: {} files, {} bytes {at}; content index: {}", a.files, a.bytes, a.index.word()))
}

pub fn human_summary(report: &Report) -> String {
    let [errors, warnings, notes] = counts(report);
    format!(
        "check: {errors} errors, {warnings} warnings, {notes} notes; {} files compared with the disc's and the exports' \
         hashes ({} below {MIN_REFUSED_BYTES} bytes not compared)",
        report.hashed, report.short
    )
}

pub fn counts(report: &Report) -> [usize; 3] {
    let count = |s: Severity| report.checked.findings.iter().filter(|f| f.severity == s).count();
    [count(Severity::Error), count(Severity::Warning), count(Severity::Note)]
}

pub fn json_document(dir: &Path, report: &Report) -> Result<String, String> {
    let package = json_package(dir)?;
    let (findings, counts) = json_findings(&report.checked.findings);
    let document = serde_json::json!({
        "version": JSON_VERSION,
        "package": package,
        "findings": findings,
        "counts": counts,
        "compared": { "files": report.hashed, "short": report.short, "min_bytes": MIN_REFUSED_BYTES },
        "archive": report.archive.as_ref().map(|a| serde_json::json!({
            "prefix": a.prefix,
            "index": a.index.word(),
            "files": a.files,
            "bytes": a.bytes,
        })),
    });
    serde_json::to_string_pretty(&document).map_err(|e| format!("the report's JSON: {e}"))
}

pub fn json_findings(findings: &[Finding]) -> (Vec<serde_json::Value>, serde_json::Value) {
    let list = findings
        .iter()
        .map(|f| {
            serde_json::json!({
                "severity": f.severity.word(),
                "file": f.file,
                "line": f.line,
                "column": f.column,
                "message": f.message.as_str(),
                "id": f.id.as_ref().map(|id| id.as_str()),
            })
        })
        .collect();
    let count = |s: Severity| findings.iter().filter(|f| f.severity == s).count();
    let counts = serde_json::json!({
        "error": count(Severity::Error),
        "warning": count(Severity::Warning),
        "note": count(Severity::Note),
    });
    (list, counts)
}

pub fn json_package(dir: &Path) -> Result<&str, String> {
    dir.to_str().ok_or_else(|| {
        format!(
            "{}: the package folder's path is not Unicode, which a JSON document cannot carry",
            ssx_core::text::shown_max(&dir.to_string_lossy(), ssx_core::text::PATH_CHARS)
        )
    })
}

#[cfg(test)]
mod tests;
