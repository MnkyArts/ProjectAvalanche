//! The Enhanced Menus game update: a picked video the game can't play as it is (an MP4, a MOV, a VP9 WebM...) is
//! converted with ffmpeg to what it plays (AV1 in WebM): its first two minutes, at most 1920 x 1080 and 60 fps, no
//! sound. The picked file is never changed: the converted copy goes into a folder in the system's temporary files and
//! is then taken as a picked WebM would be. Runs on the pick's own thread (the game keeps going).
//!
//! No ffmpeg installed: on Windows (x64) and Linux (x86-64, ARM64), the first video that needs one downloads it (a fixed
//! release, its SHA-256 checked) into the app folder's `Tools/ffmpeg`, with the system's own `curl` and `tar`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use bevy::log::{info, warn};

/// The videos a picker offers besides WebM (converted first).
pub(super) const OTHER_VIDEOS: &[&str] =
    &["mp4", "m4v", "mov", "mkv", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "3gp", "ogv", "gif"];
/// How much of a converted video is kept, in seconds (a background loops).
const MAX_SECONDS: f64 = 120.0;
/// A conversion's folder, in the system's temporary files (the copy is removed once taken, or on failure).
const WORK: &str = "ProjectAvalanche-converting";

/// The picked video converted for the game: a WebM file to take in its place, removed by the caller once taken.
pub(super) fn to_webm(input: &Path) -> Result<PathBuf, String> {
    let ffmpeg = ffmpeg_or_download()?;
    let dir = std::env::temp_dir().join(WORK);
    std::fs::create_dir_all(&dir).map_err(|e| format!("no folder for the conversion ({})", e.kind()))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let out = dir.join(format!("{}-{stamp}.webm", std::process::id()));
    let total = duration(&ffmpeg, input).map_or(MAX_SECONDS, |d| d.min(MAX_SECONDS)).max(0.1);
    info!("scripts: converting a picked video with ffmpeg ({total:.0} s of it, AV1 in WebM)");
    // libaom first: its track header matches the one in the pictures (SVT-AV1's may not, which the game refuses).
    // High quality: a background is on screen the whole time in the menus.
    let encoders: [&[&str]; 2] = [
        &[
            "-c:v",
            "libaom-av1",
            "-usage",
            "realtime",
            "-cpu-used",
            "7",
            "-row-mt",
            "1",
            "-tiles",
            "2x2",
            "-crf",
            "20",
            "-b:v",
            "0",
            "-g",
            "240",
        ],
        &["-c:v", "libsvtav1", "-preset", "8", "-crf", "22", "-g", "240"],
    ];
    let mut last = String::new();
    for enc in encoders {
        let _ = std::fs::remove_file(&out);
        match convert(&ffmpeg, input, &out, enc) {
            Ok(()) => return Ok(out),
            Err(e) => {
                warn!("scripts: ffmpeg's conversion ({}) failed: {e}", enc[1]);
                last = e;
            }
        }
    }
    let _ = std::fs::remove_file(&out);
    Err(format!("the video couldn't be converted: {last}"))
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing up
    }
    cmd
}

/// ffmpeg: the one downloaded for the game, on the PATH, or where winget puts it.
pub(super) fn find_ffmpeg() -> Option<PathBuf> {
    let mut candidates = vec![downloaded_ffmpeg(), PathBuf::from("ffmpeg")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Microsoft").join("WinGet").join("Links").join("ffmpeg.exe"));
    }
    candidates.into_iter().find(|c| {
        quiet(Command::new(c).arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()))
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// The video's length in seconds, from ffmpeg's look at it.
fn duration(ffmpeg: &Path, path: &Path) -> Option<f64> {
    let out = quiet(Command::new(ffmpeg).args(["-hide_banner", "-nostdin", "-i"]).arg(path).stdin(Stdio::null()))
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let at = text.find("Duration: ")? + "Duration: ".len();
    let t = text.get(at..at + 11)?;
    let mut parts = t.split(':');
    let h: f64 = parts.next()?.trim().parse().ok()?;
    let m: f64 = parts.next()?.trim().parse().ok()?;
    let s: f64 = parts.next()?.trim().parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Converts the video to AV1 in WebM for the game: its first two minutes, at most 1920 x 1080 and 60 fps, no sound.
fn convert(ffmpeg: &Path, input: &Path, out: &Path, encoder: &[&str]) -> Result<(), String> {
    let seconds = format!("{MAX_SECONDS}");
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-y", "-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(input)
        .args(["-t", seconds.as_str(), "-an", "-sn", "-dn", "-map", "0:v:0"])
        .args([
            "-vf",
            "scale=w='min(1920,iw)':h='min(1080,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:\
             flags=lanczos,format=yuv420p",
            "-fpsmax",
            "60",
        ])
        .args(encoder)
        .args(["-f", "webm"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = quiet(&mut cmd).spawn().map_err(|e| format!("ffmpeg didn't start: {e}"))?;
    let mut errs = String::new();
    if let Some(e) = child.stderr.take() {
        for line in BufReader::new(e).lines().map_while(Result::ok).take(200) {
            errs.push_str(&line);
            errs.push('\n');
        }
    }
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    if ok && out.is_file() {
        Ok(())
    } else {
        let first = errs.lines().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").trim().to_string();
        Err(first.chars().take(300).collect())
    }
}

/// An ffmpeg the game downloads for this computer: a fixed release with the libaom-av1 and SVT-AV1 encoders, its
/// archive's SHA-256 as GitHub publishes it, and the archive's folder holding `bin/<program>` and its licence.
struct Download {
    url: &'static str,
    sha256: &'static str,
    folder: &'static str,
    license: &'static str,
}

/// Windows (x64): Gyan Doshi's "essentials" build of FFmpeg 9.1 (a release of its own, kept).
#[cfg(all(windows, target_arch = "x86_64"))]
const DOWNLOAD: Option<Download> = Some(Download {
    url: "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
    sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
    folder: "ffmpeg-9.1-essentials_build",
    license: "LICENSE",
});
/// Linux (x86-64, ARM64): BtbN's static LGPL build of FFmpeg 9.1 (a month's last build: kept for about two years).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const DOWNLOAD: Option<Download> = Some(Download {
    url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/\
          ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1.tar.xz",
    sha256: "bf268ec74d429d326b1aabcce78012d463f383ada0a2d1c438f9343a753cb1d6",
    folder: "ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1",
    license: "LICENSE.txt",
});
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const DOWNLOAD: Option<Download> = Some(Download {
    url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/\
          ffmpeg-n9.1-7-gb19b76de55-linuxarm64-lgpl-9.1.tar.xz",
    sha256: "73e935cda863b75a3b6d7ff9e4ce69c6a07620de345f6bca4d4a1052ae011f34",
    folder: "ffmpeg-n9.1-7-gb19b76de55-linuxarm64-lgpl-9.1",
    license: "LICENSE.txt",
});
#[cfg(not(any(
    all(windows, target_arch = "x86_64"),
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))
)))]
const DOWNLOAD: Option<Download> = None;

/// The archive's size at most.
const DOWNLOAD_MAX_BYTES: u64 = 300 << 20;
const PROGRAM: &str = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };

/// Where the downloaded ffmpeg goes: the app folder's `Tools/ffmpeg`.
fn ffmpeg_dir() -> PathBuf {
    ssx_assets::setup::app_dir().join("Tools").join("ffmpeg")
}

pub(super) fn downloaded_ffmpeg() -> PathBuf {
    ffmpeg_dir().join(PROGRAM)
}

/// An ffmpeg to convert with: one found, or downloaded now (once; two picks at once wait for the one).
pub(super) fn ffmpeg_or_download() -> Result<PathBuf, String> {
    static DOWNLOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Some(found) = find_ffmpeg() {
        return Ok(found);
    }
    let Some(download) = DOWNLOAD else {
        return Err("this video needs ffmpeg to be converted (only AV1 WebM plays as it is): install it, restart \
                    the game and pick the video again"
            .into());
    };
    let _one = DOWNLOADING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(found) = find_ffmpeg() {
        return Ok(found);
    }
    info!("scripts: no ffmpeg found: downloading it for the video's conversion ({})", download.url);
    let started = std::time::Instant::now();
    download_ffmpeg(&download).map_err(|why| {
        warn!("scripts: ffmpeg's download failed: {why}");
        let install = if cfg!(windows) { "PowerShell: winget install ffmpeg" } else { "the system's package manager" };
        format!(
            "ffmpeg (to convert this video) couldn't be downloaded ({why}): check the internet connection and pick \
             the video again, or install it ({install}) and restart the game"
        )
    })?;
    info!("scripts: ffmpeg downloaded ({:.0} s) to {}", started.elapsed().as_secs_f64(), ffmpeg_dir().display());
    find_ffmpeg().ok_or_else(|| "the downloaded ffmpeg doesn't run".to_string())
}

/// The system's own `curl` and `tar` (on Windows, its own in System32: in Windows 10 and later).
fn system_program(name: &str) -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        root.join("System32").join(format!("{name}.exe"))
    } else {
        PathBuf::from(name)
    }
}

fn download_ffmpeg(download: &Download) -> Result<(), String> {
    use sha2::Digest;
    let dir = ffmpeg_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("no folder for it ({})", e.kind()))?;
    let archive = dir.join("download.part");
    let unpacked = dir.join(download.folder);
    let tidy = || {
        let _ = std::fs::remove_file(&archive);
        let _ = std::fs::remove_dir_all(&unpacked);
    };
    tidy();
    let max = DOWNLOAD_MAX_BYTES.to_string();
    let fetched = quiet(
        Command::new(system_program("curl"))
            .args(["-fsSL", "--proto", "=https", "--retry", "2", "--connect-timeout", "30", "--max-time", "1800"])
            .args(["--max-filesize", max.as_str(), "-o"])
            .arg(&archive)
            .arg(download.url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped()),
    )
    .output()
    .map_err(|e| format!("curl didn't start: {e}"))?;
    if !fetched.status.success() {
        tidy();
        let said = String::from_utf8_lossy(&fetched.stderr);
        let said = said.trim();
        return Err(if said.is_empty() {
            format!("curl failed ({})", fetched.status)
        } else {
            said.chars().take(200).collect()
        });
    }
    // (the file as published, and nothing else)
    let mut file = std::fs::File::open(&archive).map_err(|e| format!("the download can't be read ({})", e.kind()))?;
    let mut hasher = sha2::Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|e| format!("the download can't be read ({})", e.kind()))?;
    drop(file);
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != download.sha256 {
        tidy();
        return Err(format!("the download isn't the expected file (SHA-256 {got})"));
    }
    let wanted = [format!("{}/bin/{PROGRAM}", download.folder), format!("{}/{}", download.folder, download.license)];
    let unpacking = quiet(
        Command::new(system_program("tar"))
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(&dir)
            .args(&wanted)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
    .status();
    let program = unpacked.join("bin").join(PROGRAM);
    if !unpacking.is_ok_and(|s| s.success()) || !program.is_file() {
        tidy();
        return Err("the download couldn't be unpacked".into());
    }
    let _ = std::fs::rename(unpacked.join(download.license), dir.join("LICENSE.txt"));
    let moved = std::fs::rename(&program, downloaded_ffmpeg())
        .map_err(|e| format!("ffmpeg couldn't be put in place ({})", e.kind()));
    tidy();
    moved
}
