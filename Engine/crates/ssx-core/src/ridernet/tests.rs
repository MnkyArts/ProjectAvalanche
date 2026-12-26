use super::*;

const CHILD: &str = "SSX_CORE_RIDERNET_CHILD";
const SERVICE_VARIABLE: &str = "SSX_DEV_RIDERNET";
const ISSUER_VARIABLE: &str = "SSX_DEV_RIDERNET_ISSUER";

#[test]
fn child_reports_the_addresses() {
    if std::env::var_os(CHILD).is_some() {
        println!("SERVICE={}", service().url().unwrap_or("none"));
        println!("ISSUER={}", issuer().url().unwrap_or("none"));
    }
}

fn in_a_child(service: Option<&str>, issuer: Option<&str>) -> (String, String) {
    use std::io::Read;
    use std::process::Stdio;
    let exe = std::env::current_exe().expect("the test binary");
    let mut command = std::process::Command::new(exe);
    command.args(["ridernet::tests::child_reports_the_addresses", "--exact", "--nocapture", "--test-threads=1"]);
    command.env(CHILD, "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    for (variable, value) in [(SERVICE_VARIABLE, service), (ISSUER_VARIABLE, issuer)] {
        match value {
            Some(v) => command.env(variable, v),
            None => command.env_remove(variable),
        };
    }
    let mut child = command.spawn().expect("the child runs");
    let mut out = child.stdout.take().expect("its output");
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = out.read_to_string(&mut text);
        text
    });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().expect("the child's state") {
            break status;
        }
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the child did not end within 60 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let stdout = reader.join().expect("its output read");
    assert!(status.success(), "the child failed: {status}");
    let line = |key: &str| {
        stdout
            .lines()
            .find_map(|l| l.split_once(key).map(|(_, v)| v.to_string()))
            .unwrap_or_else(|| panic!("the child reported no {key}: {stdout}"))
    };
    (line("SERVICE="), line("ISSUER="))
}

#[cfg(not(feature = "dev-ridernet"))]
#[test]
fn a_release_build_has_the_projects_addresses_whatever_the_environment_says() {
    const { assert!(!DEVELOPMENT) };
    assert_eq!(service().url(), Some(OFFICIAL_SERVICE));
    assert_eq!(issuer().url(), Some(OFFICIAL_ISSUER));
    assert!(service().is_official() && issuer().is_official());
    assert_eq!(service().kind(), Kind::Service);
    assert_eq!(issuer().kind(), Kind::Issuer);
    assert_eq!(service().describe(), "https://ridernet.projavalanche.com (the project's RiderNet service)");
    assert_eq!(
        issuer().describe(),
        "https://account.projavalanche.com/realms/community (the project's account server)"
    );
    assert_eq!(CLIENT_ID, "avalanche-game");
    for (s, i) in [
        (None, None),
        (Some("http://127.0.0.1:8080"), Some("http://127.0.0.1:8081/realms/community")),
        (Some("http://[::1]:9"), Some("http://[::1]:9/realms/x")),
        (Some("https://other.example.org"), Some("https://other.example.org/realms/community")),
    ] {
        assert_eq!(in_a_child(s, i), (OFFICIAL_SERVICE.to_owned(), OFFICIAL_ISSUER.to_owned()), "{s:?} {i:?}");
    }
}

#[cfg(feature = "dev-ridernet")]
const REFUSED_BY_BOTH: &[&str] = &[
    "",
    "127.0.0.1:8080",
    "https://127.0.0.1:8080",
    "HTTP://127.0.0.1:8080",
    OFFICIAL_SERVICE,
    OFFICIAL_ISSUER,
    "http://ridernet.projavalanche.com:80",
    "http://account.projavalanche.com:80/realms/community",
    "http://localhost:8080",
    "http://10.0.0.1:8080",
    "http://192.168.1.2:8080",
    "http://0.0.0.0:8080",
    "http://[::]:8080",
    "http://[::ffff:127.0.0.1]:8080",
    "http://127.0.0.1",
    "http://127.0.0.1:",
    "http://127.0.0.1:0",
    "http://127.0.0.1:65536",
    "http://127.0.0.1:080",
    "http://127.0.0.1:+80",
    "http://127.0.0.1:8080/",
    "http://127.0.0.1:8080?x=1",
    "http://127.0.0.1:8080#x",
    "http://user@127.0.0.1:8080",
    "http://127.000.0.1:8080",
    "http://[::1:8080",
    "http://[::1]8080",
    " http://127.0.0.1:8080",
    "http://127.0.0.1:8080\n",
];

#[cfg(feature = "dev-ridernet")]
#[test]
fn a_development_build_has_none_or_addresses_on_this_computer() {
    use std::ffi::OsStr;
    const { assert!(DEVELOPMENT) };
    for none in [dev_service(None), dev_issuer(None)] {
        assert_eq!(none.url(), None);
        assert!(!none.is_official());
        assert!(none.describe().contains("names none"), "{}", none.describe());
    }
    for (given, taken) in [
        ("http://127.0.0.1:8080", "http://127.0.0.1:8080"),
        ("http://127.3.2.1:1", "http://127.3.2.1:1"),
        ("http://[::1]:65535", "http://[::1]:65535"),
        ("http://[0:0:0:0:0:0:0:1]:8", "http://[::1]:8"),
    ] {
        for address in [dev_service(Some(OsStr::new(given))), dev_issuer(Some(OsStr::new(given)))] {
            assert_eq!(address.url(), Some(taken), "{given}");
            assert!(!address.is_official());
        }
    }
    for (given, taken) in [
        ("http://127.0.0.1:8081/realms/community", "http://127.0.0.1:8081/realms/community"),
        ("http://[0:0:0:0:0:0:0:1]:9/realms/a.b_c~d-e", "http://[::1]:9/realms/a.b_c~d-e"),
        ("http://127.0.0.1:1/a/b/c/d", "http://127.0.0.1:1/a/b/c/d"),
    ] {
        assert_eq!(dev_issuer(Some(OsStr::new(given))).url(), Some(taken), "{given}");
        assert_eq!(dev_service(Some(OsStr::new(given))).url(), None, "{given}: the service has no path");
    }
    let long_segment = format!("http://127.0.0.1:1/{}", "a".repeat(65));
    let paths = [
        "http://127.0.0.1:1/realms/",
        "http://127.0.0.1:1//realms",
        "http://127.0.0.1:1/realms/../admin",
        "http://127.0.0.1:1/realms/.",
        "http://127.0.0.1:1/a/b/c/d/e",
        "http://127.0.0.1:1/realms/com munity",
        "http://127.0.0.1:1/realms/%2e%2e",
        "http://127.0.0.1:1/realms/community?x",
        "http://127.0.0.1:1/realms/community#x",
        "http://127.0.0.1:1/realms/gem\u{fc}tlich",
        long_segment.as_str(),
    ];
    for refused in REFUSED_BY_BOTH.iter().copied().chain(paths) {
        for address in [dev_service(Some(OsStr::new(refused))), dev_issuer(Some(OsStr::new(refused)))] {
            assert_eq!(address.url(), None, "{refused:?} taken as {:?}", address.kind());
            assert!(address.describe().contains("refused"), "{refused:?}: {}", address.describe());
        }
    }
    let long = format!("http://\u{1b}[2J{}", "a".repeat(5000));
    for shown in [dev_service(Some(OsStr::new(&long))).describe(), dev_issuer(Some(OsStr::new(&long))).describe()] {
        assert!(shown.len() < 400 && !shown.contains('\u{1b}'), "{shown}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        assert_eq!(dev_service(Some(OsStr::from_bytes(b"http://127.0.0.1:1\xff"))).url(), None, "not UTF-8");
        assert_eq!(dev_issuer(Some(OsStr::from_bytes(b"http://127.0.0.1:1/r\xff"))).url(), None, "not UTF-8");
    }
}

#[cfg(feature = "dev-ridernet")]
#[test]
fn a_development_process_takes_the_variables_it_started_with() {
    let none = || "none".to_owned();
    assert_eq!(in_a_child(None, None), (none(), none()));
    assert_eq!(
        in_a_child(Some("http://127.0.0.1:8080"), Some("http://127.0.0.1:8081/realms/community")),
        ("http://127.0.0.1:8080".to_owned(), "http://127.0.0.1:8081/realms/community".to_owned())
    );
    assert_eq!(in_a_child(Some(OFFICIAL_SERVICE), Some(OFFICIAL_ISSUER)), (none(), none()), "never the project's");
    assert_eq!(in_a_child(Some("http://203.0.113.5:8080"), Some("http://203.0.113.5:8081/r")), (none(), none()));
}
