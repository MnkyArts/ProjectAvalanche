use ssx_formats::spa::fixtures::{Fixture, name_in};

use super::*;

fn png_of(width: u32, height: u32, colour: png::ColorType) -> Vec<u8> {
    let samples = match colour {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        _ => 1,
    };
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(colour);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    let data: Vec<u8> = (0..width * height * samples).map(|k| (k % 251) as u8).collect();
    w.write_image_data(&data).unwrap();
    w.finish().unwrap();
    out
}

fn fixture() -> Fixture {
    Fixture {
        images: vec![(4, png_of(64, 64, png::ColorType::Rgba)), (5, png_of(32, 16, png::ColorType::Rgb))],
        ..Fixture::default()
    }
}

#[test]
fn the_table_holds_names_gamerscore_and_pictures() {
    let t = TitleAchievements::from_spa(&fixture().bytes()).unwrap();
    assert_eq!((t.title_id, t.default_language), (0x4541_096D, 1));
    assert_eq!(t.achievements.keys().copied().collect::<Vec<_>>(), [7, 9]);
    let first = &t.achievements[&7];
    assert_eq!(first.gamerscore, 10);
    assert_eq!(first.names, BTreeMap::from([(1, "First".to_string()), (3, name_in("First", 3))]));
    assert_eq!((first.picture.width, first.picture.height, first.picture.rgba.len()), (64, 64, 64 * 64 * 4));
    let third = &t.achievements[&9].picture;
    assert_eq!((third.width, third.height), (32, 16));
    assert!(third.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    assert_eq!(t.name(9, 3), Some("3:Third"));
    assert_eq!(t.name(9, 5), Some("Third"));
    assert_eq!(t.name(8, 1), None);
}

#[test]
fn the_ids_are_compared_with_the_managers() {
    let t = TitleAchievements::from_spa(&fixture().bytes()).unwrap();
    assert_eq!(t.compare([7, 9]), (vec![], vec![]));
    assert_eq!(t.compare([7, 8]), (vec![9], vec![8]));
}

#[test]
fn a_bad_picture_is_refused() {
    let big = Fixture {
        images: vec![(4, png_of(257, 1, png::ColorType::Rgba)), (5, png_of(1, 1, png::ColorType::Rgba))],
        ..fixture()
    };
    let e = TitleAchievements::from_spa(&big.bytes()).unwrap_err();
    assert!(format!("{e:#}").contains("achievement 0x07: its picture"), "{e:#}");
    let cut = Fixture {
        images: vec![(4, png_of(4, 4, png::ColorType::Rgba)[..40].to_vec()), (5, png_of(1, 1, png::ColorType::Rgba))],
        ..fixture()
    };
    assert!(TitleAchievements::from_spa(&cut.bytes()).is_err());
    assert!(TitleAchievements::from_spa(b"XDBF").is_err());
    assert!(TitleAchievements::from_executable(b"XEX2 and nothing").is_err());
}

#[test]
fn the_copy_is_read_bounded_and_never_through_a_link() {
    let dir = std::env::temp_dir().join(format!("ssx-title-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("disc")).unwrap();
    assert_eq!(executable_path(&dir), dir.join("disc/default.xex"));
    assert!(TitleAchievements::load(&dir).is_err(), "none there");
    let big = std::fs::File::create(executable_path(&dir)).unwrap();
    big.set_len(MAX_EXECUTABLE_BYTES + 1).unwrap();
    let e = TitleAchievements::load(&dir).unwrap_err();
    assert!(format!("{e:#}").contains("more than"), "{e:#}");
    #[cfg(unix)]
    {
        std::fs::remove_file(executable_path(&dir)).unwrap();
        std::fs::write(dir.join("elsewhere"), b"XEX2").unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), executable_path(&dir)).unwrap();
        let e = TitleAchievements::load(&dir).unwrap_err();
        assert!(format!("{e:#}").contains("not a plain file"), "{e:#}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
