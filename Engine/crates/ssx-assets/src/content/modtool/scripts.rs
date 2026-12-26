use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ssx_content::ContentId;
use ssx_content::check::{Checked, Severity};
use ssx_content::manifest::Manifest;

use super::check::{push, push_in};

const HELPER_WAIT: Duration = Duration::from_secs(120);
const MAX_OUTPUT: u64 = 4 << 20;

pub fn helper_path(given: Option<&Path>) -> PathBuf {
    beside("ssx-script-check", given)
}

pub(super) fn beside(name: &str, given: Option<&Path>) -> PathBuf {
    given.map_or_else(|| ssx_core::layout::program(name), Path::to_path_buf)
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Wait {
    Total(Duration),
    Quiet { quiet: Duration, total: Duration },
}

#[derive(Debug)]
pub(super) enum HelperError {
    Start(String),
    Stopped(Duration),
    Quiet(Duration),
    Flooded,
}

impl std::fmt::Display for HelperError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HelperError::Start(e) => f.write_str(e),
            HelperError::Stopped(d) => write!(f, "it did not finish within {} s and was stopped", d.as_secs()),
            HelperError::Quiet(d) => write!(f, "it printed nothing for {} s and was stopped", d.as_secs()),
            HelperError::Flooded => write!(f, "its output passed {MAX_OUTPUT} bytes and it was stopped"),
        }
    }
}

const POLL: Duration = Duration::from_millis(20);

pub(super) fn run_helper(
    exe: &Path,
    args: &[&OsStr],
    wait: Wait,
) -> Result<(String, std::process::ExitStatus), HelperError> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| HelperError::Start(e.to_string()))?;
    let stop = |child: &mut std::process::Child, why: HelperError| {
        let _ = child.kill();
        let _ = child.wait();
        Err(why)
    };
    let Some(mut out) = child.stdout.take() else {
        return stop(&mut child, HelperError::Start("no output pipe".into()));
    };
    let (sent, output) = std::sync::mpsc::channel::<Option<Vec<u8>>>();
    std::thread::spawn(move || {
        let mut piece = [0u8; 8192];
        let mut read = 0u64;
        while read <= MAX_OUTPUT {
            match out.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => {
                    read += n as u64;
                    if sent.send(Some(piece[..n].to_vec())).is_err() {
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let _ = sent.send(None);
    });
    let start = Instant::now();
    let mut heard = start;
    let (mut status, mut bytes, mut ended) = (None, Vec::new(), false);
    loop {
        while let Ok(piece) = output.try_recv() {
            match piece {
                Some(p) => {
                    bytes.extend_from_slice(&p);
                    heard = Instant::now();
                    if bytes.len() as u64 > MAX_OUTPUT {
                        return stop(&mut child, HelperError::Flooded);
                    }
                }
                None => ended = true,
            }
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(s) => status = s,
                Err(e) => return stop(&mut child, HelperError::Start(e.to_string())),
            }
        }
        if let (Some(status), true) = (status, ended) {
            return Ok((String::from_utf8_lossy(&bytes).into_owned(), status));
        }
        let (total, quiet) = match wait {
            Wait::Total(total) => (total, None),
            Wait::Quiet { quiet, total } => (total, Some(quiet)),
        };
        if start.elapsed() > total {
            return stop(&mut child, HelperError::Stopped(total));
        }
        if let Some(quiet) = quiet
            && heard.elapsed() > quiet
        {
            return stop(&mut child, HelperError::Quiet(quiet));
        }
        std::thread::sleep(POLL);
    }
}

pub(super) fn check(c: &mut Checked, m: &Manifest, helper: Option<&Path>) {
    let s = &m.scripts;
    if s.client.is_empty() && s.server.is_empty() && s.shared.is_empty() {
        return;
    }
    let Some(root) = c.tree.as_ref().map(|t| t.root().to_path_buf()) else { return };
    let exe = helper_path(helper);
    let (text, status) = match run_helper(&exe, &[root.as_os_str()], Wait::Total(HELPER_WAIT)) {
        Ok(r) => r,
        Err(e) => {
            let message = format!(
                "the scripts' check needs {} ({e}): it comes beside ssx-assets in the game's folder (from \
                 source: `cargo build --release -p ssx-script-check`); name another with \
                 --script-check",
                exe.display()
            );
            return push(c, Severity::Error, "", (0, 0), message);
        }
    };
    let errors = push_findings(c, &text, "script: ", None);
    if !status.success() && errors == 0 {
        push(c, Severity::Error, "", (0, 0), format!("the scripts' check failed: {status}"));
    }
}

pub(super) fn push_findings(c: &mut Checked, text: &str, prefix: &str, id: Option<&ContentId>) -> usize {
    let mut errors = 0;
    for l in text.lines() {
        let parts: Vec<&str> = l.splitn(5, '\t').collect();
        let [severity, file, line, column, message] = parts.as_slice() else { continue };
        let severity = match *severity {
            "error" => Severity::Error,
            "warning" => Severity::Warning,
            "note" => Severity::Note,
            _ => continue,
        };
        errors += usize::from(severity == Severity::Error);
        let at = (line.parse().unwrap_or(0), column.parse().unwrap_or(0));
        let message = format!("{prefix}{message}");
        push_in(c, id, severity, file, at, message);
    }
    errors
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    pub(in super::super) struct Dir(pub PathBuf);

    impl Dir {
        pub fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("ssx helper {name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }

        pub fn program(&self, name: &str, body: &str) -> PathBuf {
            let p = self.0.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(target_os = "linux")]
    pub(in super::super) fn gone(pid: &str) -> bool {
        !Path::new(&format!("/proc/{}", pid.trim())).exists()
    }

    #[test]
    fn a_helper_is_read_to_its_end_and_its_exit() {
        let t = Dir::new("ends");
        let exe = t.program("helper", "printf 'note\\tx\\t1\\t2\\tfine\\n'; exit 3");
        let (text, status) = run_helper(&exe, &[], Wait::Total(Duration::from_secs(20))).unwrap();
        assert_eq!((text.as_str(), status.code()), ("note\tx\t1\t2\tfine\n", Some(3)));
        let e = run_helper(&t.0.join("none"), &[], Wait::Total(Duration::from_secs(20))).unwrap_err();
        assert!(matches!(e, HelperError::Start(_)), "{e}");
    }

    #[test]
    fn a_helper_that_never_ends_is_stopped_at_its_time() {
        let t = Dir::new("never");
        let pid = t.0.join("pid");
        let exe = t.program("helper", &format!("echo $$ > '{}'; exec sleep 600", pid.display()));
        let start = Instant::now();
        let e = run_helper(&exe, &[], Wait::Total(Duration::from_secs(1))).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
        assert!(matches!(e, HelperError::Stopped(_)), "{e}");
        assert_eq!(e.to_string(), "it did not finish within 1 s and was stopped");
        #[cfg(target_os = "linux")]
        assert!(gone(&std::fs::read_to_string(&pid).unwrap()), "killed and reaped");
    }

    #[test]
    fn a_helper_that_goes_quiet_is_stopped_at_its_quiet_time_and_one_that_reports_is_not() {
        let t = Dir::new("quiet");
        let pid = t.0.join("pid");
        let exe = t.program(
            "helper",
            &format!(
                "echo $$ > '{}'; i=0; while [ $i -lt 15 ]; do echo progress; sleep 0.2; i=$((i+1)); done; exec sleep 600",
                pid.display()
            ),
        );
        let start = Instant::now();
        let wait = Wait::Quiet { quiet: Duration::from_secs(1), total: Duration::from_secs(120) };
        let e = run_helper(&exe, &[], wait).unwrap_err();
        let took = start.elapsed();
        assert!(took > Duration::from_secs(3) && took < Duration::from_secs(20), "{took:?}");
        assert!(matches!(e, HelperError::Quiet(_)), "{e}");
        assert_eq!(e.to_string(), "it printed nothing for 1 s and was stopped");
        #[cfg(target_os = "linux")]
        assert!(gone(&std::fs::read_to_string(&pid).unwrap()), "killed and reaped");
        let exe = t.program("busy", "while true; do echo progress; sleep 0.2; done");
        let start = Instant::now();
        let wait = Wait::Quiet { quiet: Duration::from_secs(1), total: Duration::from_secs(2) };
        let e = run_helper(&exe, &[], wait).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
        assert_eq!(e.to_string(), "it did not finish within 2 s and was stopped");
    }

    #[test]
    fn a_helper_that_floods_its_output_is_stopped_at_the_bound() {
        let t = Dir::new("flood");
        let pid = t.0.join("pid");
        let exe = t.program("helper", &format!("echo $$ > '{}'; exec yes", pid.display()));
        let start = Instant::now();
        let e = run_helper(&exe, &[], Wait::Total(Duration::from_secs(120))).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
        assert!(matches!(e, HelperError::Flooded), "{e}");
        assert_eq!(e.to_string(), format!("its output passed {MAX_OUTPUT} bytes and it was stopped"));
        #[cfg(target_os = "linux")]
        assert!(gone(&std::fs::read_to_string(&pid).unwrap()), "killed and reaped");
    }

    #[test]
    fn output_a_helpers_child_holds_open_is_bounded_by_the_time_too() {
        let t = Dir::new("orphan");
        let pid = t.0.join("pid");
        let exe = t.program("helper", &format!("sleep 600 & echo $! > '{}'; exit 0", pid.display()));
        let start = Instant::now();
        let e = run_helper(&exe, &[], Wait::Total(Duration::from_secs(1))).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
        assert!(matches!(e, HelperError::Stopped(_)), "{e}");
        let left = std::fs::read_to_string(&pid).unwrap();
        let _ = Command::new("kill").arg(left.trim()).status();
    }
}
