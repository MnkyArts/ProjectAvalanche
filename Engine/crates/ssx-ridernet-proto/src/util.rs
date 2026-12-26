use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{Empty, Invalid, Reason, Validate, check_text, invalid};

pub const TIMEOUT_MS: u32 = 10_000;
pub const MAX_CONFIG_STRING_BYTES: usize = 0x10F;
pub const DLC_WORDS: usize = 24;

define_command! {
    FetchClientConfig: Util "util", 1 "fetchClientConfig",
    Empty => ClientConfig,
    request 64, response 4_096, timeout TIMEOUT_MS
}

define_command! {
    GetTelemetryServer: Util "util", 5 "getTelemetryServer",
    TelemetryServerRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    UserSettingsLoad: Util "util", 10 "userSettingsLoad",
    SettingsLoadRequest => Setting,
    request 64, response 512, timeout TIMEOUT_MS
}

define_command! {
    UserSettingsSave: Util "util", 11 "userSettingsSave",
    Setting => Empty,
    request 512, response 64, timeout TIMEOUT_MS
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
    pub min_globalevent_exp: Option<u32>,
    pub max_globalevent_exp: Option<u32>,
    pub globalevent_exp_playerscale: Option<u32>,
    pub online_pass_reminder_threshold: Option<u32>,
    pub bigworld_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h2h_enabled: Option<bool>,
    pub onlinepass_enabled: Option<bool>,
    pub tuning_update_crc: Option<u32>,
    pub tuning_update_url: Option<String>,
    pub dime_config_url: Option<String>,
    pub dime_description_url: Option<String>,
}

// PORT(choice): empty, or an https:// address of at most 0x10F bytes (the field FUN_82462D28 fills): the port fetches
// over HTTPS only. The console's downloader (FUN_82FAD750) took whatever EA's server sent.
fn check_url(field: &'static str, value: &str) -> Result<(), Invalid> {
    check_text(field, value, MAX_CONFIG_STRING_BYTES)?;
    if value.is_empty() || value.starts_with("https://") {
        Ok(())
    } else {
        Err(invalid(field, Reason::Inconsistent("not an https:// address")))
    }
}

impl Validate for ClientConfig {
    fn validate(&self) -> Result<(), Invalid> {
        if let (Some(min), Some(max)) = (self.min_globalevent_exp, self.max_globalevent_exp)
            && min > max
        {
            return Err(invalid("min_globalevent_exp", Reason::Inconsistent("above max_globalevent_exp")));
        }
        if let Some(url) = &self.tuning_update_url {
            check_url("tuning_update_url", url)?;
        }
        if let Some(url) = &self.dime_config_url {
            check_url("dime_config_url", url)?;
        }
        if let Some(url) = &self.dime_description_url {
            check_url("dime_description_url", url)?;
            check_format(url)?;
        }
        Ok(())
    }
}

fn check_format(value: &str) -> Result<(), Invalid> {
    let mut conversions = 0usize;
    let mut rest = value;
    while let Some(at) = rest.find('%') {
        if rest[at..].starts_with("%s") {
            conversions += 1;
            rest = &rest[at + 2..];
        } else {
            return Err(invalid("dime_description_url", Reason::Inconsistent("a % other than one %s")));
        }
    }
    if conversions > 1 {
        return Err(invalid("dime_description_url", Reason::Inconsistent("a % other than one %s")));
    }
    Ok(())
}

// PORT(choice): the request carries neither field and the answer is error 0 with no `SKEY` (an empty body): the port
// uploads no telemetry and sends no machine address (privacy); the console sent its MAC and EA's server answered a
// telemetry host with `SKEY`, `ADRS`, `PORT`, `LOC`, `SESS`, `SDLY`, `SPCT`, `DISA`, `FILT` and `STIM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TelemetryServerRequest {}

impl Validate for TelemetryServerRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKey {
    DlcKey,
    FirstTimeFlag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsLoadRequest {
    pub key: SettingKey,
}

impl Validate for SettingsLoadRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Setting {
    DlcKey([i32; DLC_WORDS]),
    FirstTimeFlag,
}

impl Setting {
    pub const fn key(&self) -> SettingKey {
        match self {
            Self::DlcKey(_) => SettingKey::DlcKey,
            Self::FirstTimeFlag => SettingKey::FirstTimeFlag,
        }
    }

    pub fn answers(&self, request: &SettingsLoadRequest) -> Result<(), Invalid> {
        if self.key() == request.key { Ok(()) } else { Err(invalid("key", Reason::Inconsistent("not the asked key"))) }
    }
}

impl Validate for Setting {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}
