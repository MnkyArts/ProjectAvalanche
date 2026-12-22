use std::path::{Path, PathBuf};

use super::*;

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("ssx-pick-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn png_rgba(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    let mut writer = e.write_header().unwrap();
    writer.write_image_data(&[10, 20, 30, 255].repeat((w * h) as usize)).unwrap();
    drop(writer);
    out
}

fn wav16(frames: usize) -> Vec<u8> {
    let data = frames as u32 * 2;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    for x in [16u32, 1 | (1 << 16), 22_050, 44_100, 2 | (16 << 16)] {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    v.extend(std::iter::repeat_n(0u8, frames * 2));
    v
}

fn entries(root: &Path, package: &str, kind: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root.join(package).join(kind))
        .map(|r| r.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.retain(|n| n != ".titles.tsv"); // (the names the files had, kept beside them)
    v.sort();
    v
}

#[test]
fn a_picked_picture_and_sound_are_copied_checked_and_named() {
    let (src, root) = (Dir::new("src"), Dir::new("root"));
    let pic = src.file("My Sunset.PNG", &png_rgba(64, 32));
    assert_eq!(take(&root.0, "bgpack", FileKind::Image, &pic), Ok((FileKind::Image, "my_sunset".to_string())));
    assert_eq!(take(&root.0, "bgpack", FileKind::Image, &pic), Ok((FileKind::Image, "my_sunset-2".to_string())));
    assert_eq!(entries(&root.0, "bgpack", "image"), ["my_sunset-2.png", "my_sunset.png"]);
    let song = src.file("tone.wav", &wav16(22_050));
    assert_eq!(take(&root.0, "bgpack", FileKind::Audio, &song), Ok((FileKind::Audio, "tone".to_string())));
    assert_eq!(entries(&root.0, "bgpack", "audio"), ["tone.wav"]);
}

#[test]
fn a_picture_over_the_side_cap_is_taken_as_a_scaled_copy() {
    let (src, root) = (Dir::new("bsrc"), Dir::new("broot"));
    let bytes = png_rgba(4100, 8);
    let wide = src.file("Wide Shot.png", &bytes);
    assert_eq!(take(&root.0, "bg", FileKind::Image, &wide), Ok((FileKind::Image, "wide_shot".to_string())));
    assert_eq!(entries(&root.0, "bg", "image"), ["wide_shot.png"]);
    let copy = std::fs::read(root.0.join("bg/image/wide_shot.png")).unwrap();
    let info = png::Decoder::new(std::io::Cursor::new(&copy)).read_info().unwrap().info().clone();
    assert_eq!((info.width, info.height, info.color_type), (4096, 8, png::ColorType::Rgb));
    let limits = ssx_content::texture::Limits::default();
    let t = ssx_content::texture::decode_file("c.png", &copy, &Default::default(), &limits).unwrap();
    assert_eq!(t.levels[0].images[0][..4], [10, 20, 30, 255], "a box of one colour keeps its colour");
    assert_eq!(std::fs::read(&wide).unwrap(), bytes, "the player's file is not changed");
}

#[test]
fn hostile_picks_are_refused_and_leave_nothing() {
    let (src, root) = (Dir::new("hsrc"), Dir::new("hroot"));
    let gif = src.file("a.gif", b"GIF89a");
    let err = take(&root.0, "p", FileKind::Image, &gif).unwrap_err();
    assert!(err.contains("not a file of the kind image"), "{err}");
    let renamed = src.file("text.png", b"just some text, renamed to .png");
    let err = take(&root.0, "p", FileKind::Image, &renamed).unwrap_err();
    assert!(err.contains("named .png, but its content is"), "{err}");
    let wide = src.file("wide.png", &png_rgba(16_385, 1));
    let err = take(&root.0, "p", FileKind::Image, &wide).unwrap_err();
    assert!(err.contains("16385×1 is larger than 16384×16384"), "{err}");
    let movie = src.file("clip.webm", b"\x1a\x45\xdf\xa3 not really a movie");
    let err = take(&root.0, "p", FileKind::Movie, &movie).unwrap_err();
    assert!(!err.is_empty());
    let mut cut = wav16(22_050);
    cut.truncate(100);
    let short = src.file("cut.wav", &cut);
    assert!(take(&root.0, "p", FileKind::Audio, &short).is_err());
    #[cfg(target_os = "linux")]
    {
        let fifo = src.0.join("pipe.png");
        let c = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let err = take(&root.0, "p", FileKind::Image, &fifo).unwrap_err();
        assert_eq!(err, "not a regular file");
    }
    for kind in ["image", "audio", "movie"] {
        assert_eq!(entries(&root.0, "p", kind), Vec::<String>::new(), "{kind}");
    }
}

/// The Enhanced Menus game update: an MP4 (H.264) picked as a movie is converted with ffmpeg to AV1 in WebM.
/// (Skipped where ffmpeg isn't installed.)
#[test]
fn a_picked_mp4_is_converted_to_an_av1_webm() {
    let Some(ffmpeg) = super::super::convert::find_ffmpeg() else {
        ssx_core::eprintln!("no ffmpeg: skipped");
        return;
    };
    let src = Dir::new("msrc");
    let mp4 = src.0.join("My Clip.mp4");
    let made = std::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=30:duration=2",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&mp4)
        .status()
        .unwrap();
    assert!(made.success());
    // (taking it needs the game's movie checker beside the program, which a test hasn't: the converted file itself)
    let webm = super::super::convert::to_webm(&mp4).unwrap();
    let bytes = std::fs::read(&webm).unwrap();
    let _ = std::fs::remove_file(&webm);
    assert!(bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]), "not a WebM");
    assert!(bytes.windows(5).any(|w| w == b"V_AV1"), "not AV1");
    assert!(std::fs::exists(&mp4).unwrap(), "the picked file is kept");
    // Taken as a pick is, where the game's movie checker is beside the program.
    if ssx_movie::isolate::program().is_ok() {
        let root = Dir::new("mroot");
        assert_eq!(take(&root.0, "bg", FileKind::Movie, &mp4), Ok((FileKind::Movie, "my_clip".to_string())));
        assert_eq!(entries(&root.0, "bg", "movie"), ["my_clip.webm"]);
    }
}

/// The Enhanced Menus game update: no ffmpeg installed, the first conversion downloads one into the app folder (its
/// SHA-256 checked) and converts with it. Ignored: it downloads about 120 MB. Run it with no ffmpeg to find: a scratch
/// `PROJECT_AVALANCHE_HOME`, `LOCALAPPDATA` (winget's links) and a `PATH` without ffmpeg.
#[test]
#[ignore = "downloads ffmpeg (about 120 MB)"]
fn ffmpeg_is_downloaded_when_none_is_found() {
    use super::super::convert::{downloaded_ffmpeg, ffmpeg_or_download, to_webm};
    let ffmpeg = ffmpeg_or_download().unwrap();
    assert_eq!(ffmpeg, downloaded_ffmpeg(), "an ffmpeg was found: this test needs none installed");
    let src = Dir::new("dsrc");
    let mp4 = src.0.join("clip.mp4");
    let made = std::process::Command::new(&ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=30:duration=2",
        ])
        .args(["-c:v", "mpeg4"])
        .arg(&mp4)
        .status()
        .unwrap();
    assert!(made.success());
    let webm = to_webm(&mp4).unwrap();
    let bytes = std::fs::read(&webm).unwrap();
    let _ = std::fs::remove_file(&webm);
    assert!(bytes.windows(5).any(|w| w == b"V_AV1"), "not AV1");
    // (the second time: found, not downloaded again)
    assert_eq!(ffmpeg_or_download().unwrap(), ffmpeg);
}

/// The Enhanced Menus game update: a picture wider than the game's 4096 (an ultrawide wallpaper) is scaled down to
/// fit, its shape kept, rather than refused.
#[test]
fn an_oversized_picture_is_scaled_down_to_fit() {
    let (src, root) = (Dir::new("wsrc"), Dir::new("wroot"));
    let wide = src.file("Ultrawide.png", &png_rgba(5120, 1440));
    assert_eq!(take(&root.0, "bg", FileKind::Image, &wide), Ok((FileKind::Image, "ultrawide".to_string())));
    assert_eq!(entries(&root.0, "bg", "image"), ["ultrawide.png"]);
    let (w, h) = image::image_dimensions(root.0.join("bg").join("image").join("ultrawide.png")).unwrap();
    assert_eq!((w, h), (4096, 1152));
    let fits = src.file("fits.png", &png_rgba(4096, 16));
    assert_eq!(take(&root.0, "bg", FileKind::Image, &fits), Ok((FileKind::Image, "fits".to_string())));
}
