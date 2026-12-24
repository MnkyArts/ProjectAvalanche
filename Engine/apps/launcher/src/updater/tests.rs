use ssx_update::pointer::Addresses;
use ssx_update::testkit::disk::Scratch;
use ssx_update::testkit::docs::PointerOf;
use ssx_update::testkit::publisher::{Publisher, ROOTS};
use ssx_update::testkit::site::{Serve, Server, Site};
use ssx_update::testkit::tree::Build;
use ssx_update::types::Hash;

use super::*;

#[test]
fn news_that_cannot_be_written_down_offer_nothing_and_say_why() {
    let (scratch, site) = (Scratch::new("look"), Site::default());
    let server = Server::start(site.clone()).unwrap();
    let mut publisher = Publisher::at(site, move |host| server.address(host));
    publisher.now = pc();
    publisher.publish_keys(1, publisher.now);
    let of = |version, build| Build::new(version, build, &[("project-avalanche", b"launcher", "core")]);
    let (old, new) = (of("0.5.0", 217), of("0.5.1", 218));
    publisher.publish(Channel::Release, &new, &[]);
    let folder = Folder::new(scratch.path().join("program"), Platform::LinuxX64);
    old.install(&folder, Channel::Release);
    let me = Me { version: old.list.id.version, build: Some(217), built: Time(0) };
    let player = Player::at(&scratch.path().join("player"));
    let config = Config { folder, trust: publisher.trust(), me, player };
    let (web, goal) = (Web::new(Addresses::HttpsOrThisPc).unwrap(), Goal::News(None));
    let held = Lock::take(&config.folder).unwrap();
    let looked = look(&config, &web, &goal).unwrap();
    assert!(looked.step.is_none() && matches!(looked.problem, Some(Error::Busy)), "{:?}", looked.problem);
    assert!(words::looked(&goal, &looked).unwrap().text.starts_with("Another launcher"));
    assert_eq!(words::news(&looked, pc()), None, "said once");
    drop(held);
    let looked = look(&config, &web, &goal).unwrap();
    assert!(looked.problem.is_none(), "{:?}", looked.problem);
    assert_eq!(looked.step.unwrap().target.list.id, new.list.id);
}

#[test]
fn setup_comes_from_the_signed_pointer_of_this_very_build() {
    let (scratch, site) = (Scratch::new("setup"), Site::default());
    let server = Server::start(site.clone()).unwrap();
    let mut publisher = Publisher::at(site.clone(), move |host| server.address(host));
    publisher.platform = Platform::WindowsX64;
    publisher.now = pc();
    publisher.publish_keys(1, publisher.now);
    let of = |version, build| {
        Build::on(Platform::WindowsX64, version, build, &[("Project Avalanche.exe", b"launcher", "core")])
    };
    let (this, other) = (of("0.5.0", 217), of("0.5.0", 218));
    let folder = Folder::new(scratch.path().join("program"), Platform::WindowsX64);
    std::fs::create_dir_all(folder.root()).unwrap();
    let me = Me { version: this.list.id.version, build: Some(217), built: Time(0) };
    let player = Player::at(&scratch.path().join("player"));
    let config = Config { folder, trust: publisher.trust(), me, player };
    let web = Web::new(Addresses::HttpsOrThisPc).unwrap();
    let setup = ssx_update::pointer::Setup { sha256: Hash::of(b"Setup 217"), size: 9 };
    let asked = || signed_setup_of(&config, &web);
    assert!(asked().unwrap_err().contains("No signed pointer names build 217"));
    publisher.store(&this);
    publisher.point(&publisher.pointer_to(Channel::Release, &this));
    assert!(asked().unwrap_err().contains("names no Setup"), "a pointer without it");
    publisher.store(&other);
    publisher.point(&PointerOf { setup: Some(setup), ..publisher.pointer_to(Channel::Release, &other) });
    assert!(asked().unwrap_err().contains("No signed pointer names build 217"), "another build's");
    publisher.point(&PointerOf { setup: Some(setup), ..publisher.pointer_to(Channel::Dev, &this) });
    assert!(asked().is_err(), "the dev channel's");
    let document = |channel| PointerOf { setup: Some(setup), ..publisher.pointer_to(channel, &this) };
    let by_dev = publisher.keys[&Channel::Dev]
        .sign(&ssx_update::json::write(&ssx_update::testkit::docs::pointer(&document(Channel::Release))));
    let unsigned = ssx_update::json::write(&ssx_update::testkit::docs::pointer(&document(Channel::Candidate)));
    for (channel, file) in [(Channel::Release, by_dev), (Channel::Candidate, unsigned)] {
        for root in ROOTS {
            site.put(publisher.path(root, channel), Serve::File(file.clone()));
        }
    }
    assert!(asked().unwrap_err().contains("No signed pointer names build 217"), "neither is believed");
    publisher.point(&document(Channel::Candidate));
    assert_eq!(asked(), Ok(setup));
    publisher.point(&PointerOf { withdrawn: vec![217], ..publisher.pointer_to(Channel::Release, &other) });
    assert!(asked().unwrap_err().contains("withdrawn"));
}

#[test]
fn the_games_answer_says_up_to_date_only_when_a_check_confirmed_it() {
    use ssx_assets::launcher_start::State;
    let (scratch, site) = (Scratch::new("status"), Site::default());
    let server = Server::start(site.clone()).unwrap();
    let mut publisher = Publisher::at(site.clone(), move |host| server.address(host));
    publisher.now = pc();
    publisher.publish_keys(1, publisher.now);
    let of = |version, build| Build::new(version, build, &[("project-avalanche", b"launcher", "core")]);
    let (old, new) = (of("0.5.0", 217), of("0.5.1", 218));
    let folder = Folder::new(scratch.path().join("program"), Platform::LinuxX64);
    old.install(&folder, Channel::Release);
    let me = Me { version: old.list.id.version, build: Some(217), built: Time(0) };
    let player = Player::at(&scratch.path().join("player"));
    let config = Config { folder, trust: publisher.trust(), me, player };
    let web = Web::new(Addresses::HttpsOrThisPc).unwrap();
    let ask = || status::of(&look(&config, &web, &Goal::News(None)).unwrap(), pc());
    let offline = |on: bool| ROOTS.iter().for_each(|root| site.block(root, on));

    offline(true);
    assert_eq!(ask().state, State::Unknown, "never checked");
    offline(false);
    publisher.publish(Channel::Release, &old, &[]);
    let status = ask();
    assert_eq!((status.state, status.version), (State::Current, None), "{}", status.text);
    offline(true);
    let status = ask();
    assert_eq!(status.state, State::Unknown, "an earlier check is not this one: {}", status.text);
    offline(false);
    publisher.publish(Channel::Release, &new, &[]);
    let status = ask();
    assert_eq!(status.state, State::Update, "{}", status.text);
    assert_eq!(status.version, Some(new.list.id.to_string()), "with the build's number, as the installed one");
}
