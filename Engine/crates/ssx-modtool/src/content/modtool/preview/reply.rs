use serde_json::{Value, json};
use ssx_content::check::{Finding, Severity};
use ssx_content::live::view::{MAX_VIEW_PIXELS, MAX_VIEW_SIDE};

use super::super::report::json_findings;
use super::request::{MAX_LINE_BYTES, MAX_LOD};

pub const VERSION: u32 = 1;

pub fn finding(severity: Severity, message: impl Into<String>) -> Finding {
    Finding {
        severity,
        file: String::new(),
        line: 0,
        column: 0,
        message: ssx_core::text::Text::from(message.into()),
        id: None,
    }
}

pub struct Drawn {
    pub out: String,
    pub size: [u32; 2],
    pub subject: String,
    pub lod: usize,
    pub lighting: String,
    pub triangles: u64,
}

pub fn reply(id: &Value, drawn: Option<&Drawn>, ms: u64, findings: &[Finding]) -> String {
    let (list, counts) = json_findings(findings);
    let ok = drawn.is_some() && !findings.iter().any(|f| f.severity == Severity::Error);
    let v = json!({
        "version": VERSION,
        "id": id,
        "ok": ok,
        "out": drawn.filter(|_| ok).map(|d| d.out.as_str()),
        "ms": ms,
        "drawn": drawn.filter(|_| ok).map(|d| json!({
            "size": d.size,
            "subject": d.subject,
            "lod": d.lod,
            "lighting": d.lighting,
            "triangles": d.triangles,
        })),
        "findings": list,
        "counts": counts,
    });
    line(&v)
}

pub fn ready(package: &str, out_dir: &str, timeout_s: u64, findings: &[Finding]) -> String {
    let (list, counts) = json_findings(findings);
    let v = json!({
        "version": VERSION,
        "ready": true,
        "package": package,
        "out_dir": out_dir,
        "caps": {
            "line_bytes": MAX_LINE_BYTES,
            "side": MAX_VIEW_SIDE,
            "pixels": MAX_VIEW_PIXELS,
            "lod": MAX_LOD,
            "timeout_s": timeout_s,
        },
        "findings": list,
        "counts": counts,
    });
    line(&v)
}

fn line(v: &Value) -> String {
    v.to_string()
}
