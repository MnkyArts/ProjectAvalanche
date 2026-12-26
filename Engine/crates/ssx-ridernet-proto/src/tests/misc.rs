use super::samples::content;
use super::{fits, id, name, reason, refuses_unknown_field, round_trip, worst_name, worst_text};
use crate::association::{FriendLists, GetLists, ListMember, MAX_FRIENDS, MAX_PENDING};
use crate::gamereporting::{ExploreReport, ExploreStats, MAX_PERCENT, SubmitOfflineGameReport};
use crate::locker::{
    ConfirmUpload, ConfirmUploadAnswer, ConfirmUploadRequest, ContentInfo, CreateContent, CreateContentRequest,
    GetContentInfo, GetContentInfoRequest, GhostCategory, SetOwnerGroup, SetOwnerGroupRequest,
};
use crate::stats::*;
use crate::util::*;
use crate::{AccountName, COMMANDS, DropKey, Empty, Endpoint, EntityId, Reason, Validate};

fn report() -> ExploreReport {
    ExploreReport {
        track: DropKey(0x0102_0304),
        stats: ExploreStats {
            score: Some(12_345),
            ghost: -1,
            unk_flag: true,
            equip_wall_id: 3,
            unk_scha: 0,
            unk_tlst: false,
            unk_dead: false,
            unk_vald: true,
            percent: 80,
        },
    }
}

fn friends() -> FriendLists {
    FriendLists {
        friends: vec![ListMember { entity: id(2), name: name("Friend") }],
        pending: vec![ListMember { entity: id(3), name: name("Asking") }],
    }
}

fn board() -> BoardRequest {
    BoardRequest { entities: vec![id(1), id(2)], track: DropKey(0x0102_0304) }
}

fn values() -> BoardValues {
    BoardValues { rows: vec![EntityStats { entity: id(1), values: vec!["12345".to_owned(), "0".to_owned()] }] }
}

fn config() -> ClientConfig {
    ClientConfig {
        min_globalevent_exp: Some(50),
        max_globalevent_exp: Some(5_000),
        bigworld_enabled: Some(false),
        tuning_update_url: Some("https://ridernet.example/tuning/".to_owned()),
        dime_description_url: Some("https://ridernet.example/dime/descriptions_%s.xml".to_owned()),
        ..ClientConfig::default()
    }
}

#[test]
fn every_command_round_trips() {
    round_trip::<GetKeyScopesMap>(&Empty {}, &Empty {});
    let group =
        StatGroup { columns: vec![StatColumn { name: "score".to_owned() }, StatColumn { name: "time".to_owned() }] };
    round_trip::<GetStatGroup>(&Empty {}, &group);
    round_trip::<GetStatsByGroupAsync>(&board(), &values());
    round_trip::<SubmitOfflineGameReport>(&report(), &Empty {});
    round_trip::<GetLists>(&Empty {}, &friends());
    let info = ContentInfo { content: content(12), category: GhostCategory::Explore, size: 1_000 };
    round_trip::<CreateContent>(&CreateContentRequest { category: GhostCategory::Explore, expires: 0 }, &info);
    let confirm =
        ConfirmUploadRequest { content: content(12), category: GhostCategory::LiveEvent, size: 1_000, failed: false };
    round_trip::<ConfirmUpload>(&confirm, &ConfirmUploadAnswer { content: content(12) });
    let get = GetContentInfoRequest { content: content(12), category: GhostCategory::Developer };
    round_trip::<GetContentInfo>(&get, &info);
    let group = SetOwnerGroupRequest { content: content(12), category: GhostCategory::LiveEvent };
    round_trip::<SetOwnerGroup>(&group, &Empty {});
    assert_eq!(
        serde_json::to_string(&group).expect("written"),
        r#"{"content":12,"category":"liveevent_ghost"}"#,
        "CID and CCAT as the game fills them; GPID and the two words after it are not carried"
    );
    round_trip::<FetchClientConfig>(&Empty {}, &config());
    round_trip::<FetchClientConfig>(&Empty {}, &ClientConfig::default());
    round_trip::<UserSettingsLoad>(&SettingsLoadRequest { key: SettingKey::DlcKey }, &Setting::DlcKey([7; DLC_WORDS]));
    round_trip::<UserSettingsLoad>(&SettingsLoadRequest { key: SettingKey::FirstTimeFlag }, &Setting::FirstTimeFlag);
    round_trip::<UserSettingsSave>(&Setting::DlcKey([i32::MIN; DLC_WORDS]), &Empty {});
    round_trip::<GetTelemetryServer>(&TelemetryServerRequest {}, &Empty {});
}

#[test]
fn dlc_key_is_24_signed_words() {
    let mut words = [0; DLC_WORDS];
    words[0] = -2;
    let json = serde_json::to_string(&Setting::DlcKey(words)).expect("a setting serialises");
    assert_eq!(serde_json::from_str::<Setting>(&json).ok(), Some(Setting::DlcKey(words)));
    let list = |n: usize, w: &str| format!(r#"{{"dlc_key":[{}]}}"#, vec![w; n].join(","));
    assert!(serde_json::from_str::<Setting>(&list(24, "0")).is_ok());
    for bad in [list(23, "0"), list(25, "0"), list(24, "2147483648"), list(24, "-2147483649"), list(24, "1.5")] {
        assert!(serde_json::from_str::<Setting>(&bad).is_err(), "{bad}");
    }
}

#[test]
fn telemetry_request_has_no_fields() {
    assert!(crate::decode_request::<GetTelemetryServer>(b"{}").is_ok());
    assert!(crate::decode_request::<GetTelemetryServer>(br#"{"cmac":"$001122334455"}"#).is_err());
    assert!(crate::decode_request::<GetTelemetryServer>(br#"{"snam":""}"#).is_err());
}

#[test]
fn unknown_fields_are_refused() {
    refuses_unknown_field(&Empty {}, &[]);
    refuses_unknown_field(&StatGroup { columns: vec![StatColumn { name: "a".to_owned() }] }, &["columns", "0"]);
    refuses_unknown_field(&board(), &[]);
    refuses_unknown_field(&values(), &[]);
    refuses_unknown_field(&values(), &["rows", "0"]);
    refuses_unknown_field(&report(), &[]);
    refuses_unknown_field(&report(), &["stats"]);
    refuses_unknown_field(&friends(), &[]);
    refuses_unknown_field(&friends(), &["pending", "0"]);
    refuses_unknown_field(&CreateContentRequest { category: GhostCategory::Explore, expires: 0 }, &[]);
    refuses_unknown_field(&ContentInfo { content: content(1), category: GhostCategory::Explore, size: 1 }, &[]);
    let confirm = ConfirmUploadRequest { content: content(1), category: GhostCategory::Explore, size: 1, failed: true };
    refuses_unknown_field(&confirm, &[]);
    refuses_unknown_field(&GetContentInfoRequest { content: content(1), category: GhostCategory::Explore }, &[]);
    refuses_unknown_field(&SetOwnerGroupRequest { content: content(1), category: GhostCategory::Explore }, &[]);
    let gpid = br#"{"content":1,"category":"explore_ghost","gpid":0}"#;
    assert!(crate::decode_request::<SetOwnerGroup>(gpid).is_err());
    refuses_unknown_field(&config(), &[]);
    refuses_unknown_field(&SettingsLoadRequest { key: SettingKey::DlcKey }, &[]);
    assert!(serde_json::from_str::<Setting>(r#"{"first_time_flag":null,"dlc_key":[]}"#).is_err());
}

#[test]
fn shared_types() {
    assert_eq!(AccountName::from_username("Rider").map(String::from), Some("Rider".to_owned()));
    let cut = AccountName::from_username("ÄÄÄÄÄÄÄÄÄ").map(String::from);
    assert_eq!(cut.as_deref(), Some("ÄÄÄÄÄÄÄÄ"), "18 bytes cut at the character boundary below 16");
    assert_eq!(AccountName::from_username("123456789012345€").map(String::from).as_deref(), Some("123456789012345"));
    assert_eq!(AccountName::from_username(""), None);
    assert_eq!(AccountName::from_username("bell\u{7}"), None);
    assert_eq!(AccountName::from_username("c1\u{85}"), None, "C1 controls too");
    assert!(AccountName::try_from("x".repeat(16)).is_ok());
    assert!(AccountName::try_from("x".repeat(17)).is_err());
    assert!(serde_json::from_str::<AccountName>(r#""""#).is_err());
    assert!(serde_json::from_str::<AccountName>(r#""seventeen bytes!!""#).is_err());
    assert_eq!(EntityId::new(0), None);
    assert_eq!(EntityId::new(EntityId::MAX).map(EntityId::get), Some(i64::MAX as u64));
    assert_eq!(EntityId::new(EntityId::MAX + 1), None);
    assert!(serde_json::from_str::<EntityId>("9223372036854775808").is_err());
    assert!(serde_json::from_str::<EntityId>("-1").is_err());
    assert_eq!(serde_json::from_str::<EntityId>("9223372036854775807").ok(), EntityId::new(EntityId::MAX));
}

#[test]
fn stats_and_friends_limits() {
    let group = |n: usize, bytes: usize| StatGroup {
        columns: (0..n).map(|i| StatColumn { name: worst_text(bytes, i) }).collect(),
    };
    assert_eq!(group(MAX_COLUMNS, MAX_COLUMN_NAME_BYTES).validate(), Ok(()));
    assert!(matches!(reason(&group(MAX_COLUMNS + 1, 8)), Reason::TooMany { .. }));
    assert!(matches!(reason(&group(1, MAX_COLUMN_NAME_BYTES + 1)), Reason::TooLong { .. }));
    let twice = StatGroup { columns: vec![StatColumn { name: "a".to_owned() }, StatColumn { name: "a".to_owned() }] };
    assert!(matches!(reason(&twice), Reason::Inconsistent(_)));
    let fits_group = fits(&group(MAX_COLUMNS, MAX_COLUMN_NAME_BYTES), GetStatGroup::MAX_RESPONSE_BYTES);
    assert!(fits_group > GetStatGroup::MAX_RESPONSE_BYTES / 2, "{fits_group}");

    let request = |n: u64| BoardRequest { entities: (1..=n).map(id).collect(), track: DropKey(1) };
    assert_eq!(request(MAX_ENTITIES as u64).validate(), Ok(()));
    assert!(matches!(reason(&request(MAX_ENTITIES as u64 + 1)), Reason::TooMany { .. }));
    assert!(matches!(reason(&request(0)), Reason::TooFew { .. }));
    let biggest = BoardRequest {
        entities: (0..MAX_ENTITIES as u64).map(|n| id(EntityId::MAX - n)).collect(),
        track: DropKey(u32::MAX),
    };
    fits(&biggest, GetStatsByGroupAsync::MAX_REQUEST_BYTES);
    let row = |n: u64, columns: usize, bytes: usize| EntityStats {
        entity: id(EntityId::MAX - n),
        values: (0..columns).map(|i| worst_text(bytes, i)).collect(),
    };
    let rows = BoardValues { rows: (0..MAX_ENTITIES as u64).map(|n| row(n, MAX_COLUMNS, MAX_VALUE_BYTES)).collect() };
    let size = fits(&rows, GetStatsByGroupAsync::MAX_RESPONSE_BYTES);
    assert!(size > GetStatsByGroupAsync::MAX_RESPONSE_BYTES / 2, "{size}");
    let mut over = rows.clone();
    over.rows.push(row(9_999, 1, 1));
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    assert!(matches!(reason(&BoardValues { rows: vec![row(1, MAX_COLUMNS + 1, 2)] }), Reason::TooMany { .. }));
    assert!(matches!(reason(&BoardValues { rows: vec![row(1, 1, MAX_VALUE_BYTES + 1)] }), Reason::TooLong { .. }));
    assert!(matches!(reason(&BoardValues { rows: vec![row(1, 1, 1), row(1, 1, 1)] }), Reason::Inconsistent(_)));
    assert_eq!(values().answers(&board()), Ok(()));
    assert!(BoardValues { rows: vec![row(7, 1, 1)] }.answers(&board()).is_err());

    let members = |n: u64| (1..=n).map(|i| ListMember { entity: id(i), name: worst_name(i as usize) }).collect();
    let full = FriendLists { friends: members(MAX_FRIENDS as u64), pending: members(MAX_PENDING as u64) };
    assert_eq!(full.validate(), Ok(()));
    fits(&full, GetLists::MAX_RESPONSE_BYTES);
    let over = FriendLists { friends: members(MAX_FRIENDS as u64 + 1), pending: Vec::new() };
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    let over = FriendLists { friends: Vec::new(), pending: members(MAX_PENDING as u64 + 1) };
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    let twice = FriendLists { friends: vec![friends().friends[0].clone(); 2], pending: Vec::new() };
    assert!(matches!(reason(&twice), Reason::Inconsistent(_)));
}

#[test]
fn report_locker_and_ghost_limits() {
    let mut explore = report();
    explore.stats.percent = MAX_PERCENT;
    assert_eq!(explore.validate(), Ok(()));
    explore.stats.percent += 1;
    assert_eq!(reason(&explore), Reason::OutOfRange);
    let mut explore = report();
    explore.stats.score = Some(u32::MAX);
    assert!(explore.validate().is_err(), "0xFFFFFFFF is the absent score");
    explore.stats.score = None;
    assert_eq!(explore.validate(), Ok(()));
    let mut worst = report();
    worst.track = DropKey(u32::MAX);
    worst.stats = ExploreStats {
        score: Some(u32::MAX - 1),
        ghost: i32::MAX,
        unk_flag: false,
        equip_wall_id: u32::MAX,
        unk_scha: i64::MIN,
        unk_tlst: false,
        unk_dead: false,
        unk_vald: false,
        percent: MAX_PERCENT,
    };
    fits(&worst, SubmitOfflineGameReport::MAX_REQUEST_BYTES);

    use crate::ghost::{
        CONTAINER_MAGIC, FileKind, IMAGE_BYTES, IMAGE_MAGIC, LOAD_BUFFER_BYTES, MAX_FILE_BYTES, check_file,
    };
    assert_eq!((MAX_FILE_BYTES, LOAD_BUFFER_BYTES), (289_756, 290_000));
    let size = |n: u32| ContentInfo { content: content(1), category: GhostCategory::Explore, size: n };
    assert_eq!(size(LOAD_BUFFER_BYTES as u32).validate(), Ok(()));
    assert!(size(LOAD_BUFFER_BYTES as u32 + 1).validate().is_err());
    assert!(size(u32::MAX).validate().is_err());
    let confirm =
        |n: u32| ConfirmUploadRequest { content: content(1), category: GhostCategory::Explore, size: n, failed: false };
    assert_eq!(confirm(MAX_FILE_BYTES as u32).validate(), Ok(()));
    assert!(confirm(MAX_FILE_BYTES as u32 + 1).validate().is_err());
    assert!(CreateContentRequest { category: GhostCategory::Explore, expires: -1 }.validate().is_err());
    assert!(serde_json::from_str::<GetContentInfoRequest>(r#"{"content":0,"category":"explore_ghost"}"#).is_err());
    assert!(serde_json::from_str::<GetContentInfoRequest>(r#"{"content":-1,"category":"explore_ghost"}"#).is_err());
    assert!(serde_json::from_str::<GetContentInfoRequest>(r#"{"content":1,"category":"profile"}"#).is_err());
    let worst = ConfirmUploadRequest {
        content: content(i32::MAX),
        category: GhostCategory::LiveEvent,
        size: MAX_FILE_BYTES as u32,
        failed: true,
    };
    fits(&worst, ConfirmUpload::MAX_REQUEST_BYTES);
    fits(
        &ContentInfo { content: content(i32::MAX), category: GhostCategory::LiveEvent, size: LOAD_BUFFER_BYTES as u32 },
        CreateContent::MAX_RESPONSE_BYTES,
    );

    let mut container = (IMAGE_BYTES as u32).to_be_bytes().to_vec();
    container.extend_from_slice(&CONTAINER_MAGIC);
    container.extend_from_slice(&[0x78, 0x9C, 0x03, 0x00]);
    assert_eq!(check_file(&container), Ok(FileKind::Container));
    let mut bad = container.clone();
    bad[9] = 0x9D;
    assert!(check_file(&bad).is_err(), "header check bits");
    let mut bad = container.clone();
    bad[3] ^= 1;
    assert!(check_file(&bad).is_err(), "stored size");
    let mut bad = container.clone();
    bad[8] = 0x79;
    assert!(check_file(&bad).is_err(), "not deflate");
    let mut dictionary = container.clone();
    dictionary[9] = 0xBB;
    assert!(check_file(&dictionary).is_err(), "a preset dictionary");
    container.resize(LOAD_BUFFER_BYTES, 0);
    assert_eq!(check_file(&container), Ok(FileKind::Container), "the loader takes a file as large as its buffer");
    container.push(0);
    assert!(matches!(check_file(&container), Err(e) if matches!(e.reason, Reason::TooLong { .. })));
    let mut image = vec![0u8; IMAGE_BYTES];
    image[4..8].copy_from_slice(&IMAGE_MAGIC);
    assert_eq!(check_file(&image), Ok(FileKind::Image));
    image.pop();
    assert!(check_file(&image).is_err());
    assert!(check_file(b"").is_err());
    assert!(check_file(b"\0\0\0\0JUNKJUNK").is_err());
}

#[test]
fn util_limits() {
    let url = |path: &str| Some(format!("https://ridernet.example/{path}"));
    let with = |dime: Option<String>| ClientConfig { dime_description_url: dime, ..config() };
    assert_eq!(with(url("d_%s.xml")).validate(), Ok(()));
    assert_eq!(with(url("plain.xml")).validate(), Ok(()));
    for bad in ["d_%s_%s.xml", "d_%d.xml", "d_%n", "100%", "%%s"] {
        assert!(with(url(bad)).validate().is_err(), "format {bad:?}");
    }
    let mut long = "https://".to_owned();
    long.push_str(&"a".repeat(MAX_CONFIG_STRING_BYTES - long.len()));
    let tuning = |value: &str| ClientConfig { tuning_update_url: Some(value.to_owned()), ..config() };
    assert_eq!(tuning(&long).validate(), Ok(()));
    long.push('a');
    assert!(matches!(reason(&tuning(&long)), Reason::TooLong { max: MAX_CONFIG_STRING_BYTES, .. }));
    assert_eq!(tuning("").validate(), Ok(()), "the game's default");
    for bad in ["http://ridernet.example/", "ftp://x/", "file:///etc/", "https://x/\u{0}"] {
        assert!(tuning(bad).validate().is_err(), "url {bad:?}");
    }
    let inverted = ClientConfig { min_globalevent_exp: Some(10), max_globalevent_exp: Some(9), ..config() };
    assert!(matches!(reason(&inverted), Reason::Inconsistent(_)));
    let worst = ClientConfig {
        min_globalevent_exp: Some(u32::MAX),
        max_globalevent_exp: Some(u32::MAX),
        globalevent_exp_playerscale: Some(u32::MAX),
        online_pass_reminder_threshold: Some(u32::MAX),
        bigworld_enabled: Some(false),
        h2h_enabled: Some(false),
        onlinepass_enabled: Some(false),
        tuning_update_crc: Some(u32::MAX),
        tuning_update_url: Some(format!("https://{}", "\"".repeat(MAX_CONFIG_STRING_BYTES - 8))),
        dime_config_url: Some(format!("https://{}", "\"".repeat(MAX_CONFIG_STRING_BYTES - 8))),
        dime_description_url: Some(format!("https://%s{}", "\"".repeat(MAX_CONFIG_STRING_BYTES - 10))),
    };
    fits(&worst, FetchClientConfig::MAX_RESPONSE_BYTES);
    fits(&Setting::DlcKey([i32::MIN; DLC_WORDS]), UserSettingsSave::MAX_REQUEST_BYTES);
    fits(&Setting::DlcKey([i32::MIN; DLC_WORDS]), UserSettingsLoad::MAX_RESPONSE_BYTES);
    assert!(serde_json::from_str::<Setting>(&format!(r#"{{"dlc_key":{:?}}}"#, [0u32; DLC_WORDS - 1])).is_err());
    assert!(serde_json::from_str::<Setting>(&format!(r#"{{"dlc_key":{:?}}}"#, [0u32; DLC_WORDS + 1])).is_err());
    assert_eq!(Setting::FirstTimeFlag.answers(&SettingsLoadRequest { key: SettingKey::FirstTimeFlag }), Ok(()));
    assert!(Setting::FirstTimeFlag.answers(&SettingsLoadRequest { key: SettingKey::DlcKey }).is_err());
}

#[test]
fn the_command_table() {
    assert_eq!(COMMANDS.len(), 59);
    let mut paths: Vec<&str> = COMMANDS.iter().map(|command| command.path).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), COMMANDS.len(), "every path once");
    let mut ids: Vec<(u16, u16)> = COMMANDS.iter().map(|command| (command.component.key(), command.id)).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), COMMANDS.len(), "every command number once per component");
    for command in COMMANDS {
        let prefix = format!("/v1/{}/", command.component.path_segment());
        assert_eq!(command.path, format!("{prefix}{}", command.name), "{}", command.path);
        assert_eq!(command.timeout_ms, 10_000, "{}: the game passes 0x2710 everywhere", command.path);
        assert!(command.max_request_bytes >= 64 && command.max_response_bytes >= 64, "{}", command.path);
        assert!(command.max_response_bytes <= 1 << 20, "{}", command.path);
        assert!(command.max_request_bytes.is_power_of_two(), "{}", command.path);
        assert!(command.max_response_bytes.is_power_of_two(), "{}", command.path);
    }
    assert!(paths.contains(&"/v1/gamereporting/submitOfflineGameReport"));
    assert!(paths.contains(&"/v1/association/getLists"));
    assert!(paths.contains(&"/v1/authentication/logout"));
}

#[test]
fn the_user_lookup() {
    use crate::useridentification::{LookupUser, LookupUserRequest, UserData};
    let request = LookupUserRequest { entity: id(i64::MAX as u64) };
    let answer = UserData { entity: id(i64::MAX as u64), name: worst_name(1) };
    round_trip::<LookupUser>(&request, &answer);
    refuses_unknown_field::<LookupUserRequest>(&request, &[]);
    refuses_unknown_field::<UserData>(&answer, &[]);
    fits(&request, LookupUser::MAX_REQUEST_BYTES);
    fits(&answer, LookupUser::MAX_RESPONSE_BYTES);
    assert_eq!(LookupUser::PATH, "/v1/useridentification/lookupUser");
    assert!(serde_json::from_str::<LookupUserRequest>(r#"{"entity":0}"#).is_err());
    assert!(serde_json::from_str::<UserData>(r#"{"entity":1,"name":""}"#).is_err());
    assert!(serde_json::from_str::<UserData>(r#"{"entity":1,"name":"seventeen_bytes_x"}"#).is_err());
}

#[test]
fn a_reports_result_is_gamereporting_notification_114() {
    use crate::Component;
    use crate::gamereporting::ResultNotification;
    use crate::notifications::Notification;
    for error in [0, 0x4005_0000, -1, i32::MIN, i32::MAX] {
        let notification = Notification::ReportResult(ResultNotification { error });
        assert_eq!((notification.component(), notification.id()), (Component::GameReporting, 114));
        assert_eq!(notification.kind(), "report_result");
        let bytes = notification.to_json().expect("written");
        assert_eq!(String::from_utf8_lossy(&bytes), format!(r#"{{"report_result":{{"error":{error}}}}}"#));
        assert_eq!(Notification::from_json(&bytes).ok(), Some(notification));
    }
    assert!(Notification::from_json(br#"{"report_result":{"error":0,"grid":1}}"#).is_err(), "only EROR is carried");
    assert!(Notification::from_json(br#"{"report_result":{"error":2147483648}}"#).is_err(), "EROR is an int32");
    assert!(Notification::from_json(br#"{"report_result":{}}"#).is_err());
}
