use ssx_assets::career::profile::{ATTRIB_EARNED, ATTRIB_MPUR, Profile};
use ssx_ridernet_proto::online::{self, Online, Pending, Status};
use ssx_ridernet_proto::util::{
    DLC_WORDS, Setting, SettingKey, SettingsLoadRequest, UserSettingsLoad, UserSettingsSave,
};

use super::dime::Dime;

pub const RETRY_WAIT: i32 = 0x708;
pub const UNIT: i32 = 10_000;
pub const MODE_CREDIT: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Post {
    MoneyPack { value: i32, code: i32 },
}

#[derive(Debug)]
pub struct Transaction {
    pub busy: bool,
    pub consuming: bool,
    pub wait: i32,
    pub words: [i32; DLC_WORDS],
    load: Option<Pending<UserSettingsLoad>>,
    save: Option<Pending<UserSettingsSave>>,
    pub notes: Vec<String>,
}

impl Default for Transaction {
    fn default() -> Self {
        let mut words = [0; DLC_WORDS];
        words[0] = -1;
        Transaction { busy: false, consuming: false, wait: 0, words, load: None, save: None, notes: Vec::new() }
    }
}

impl Transaction {
    pub fn state(&self) -> i32 {
        self.words[0]
    }

    pub fn reset(&mut self) {
        (self.busy, self.consuming, self.wait) = (false, false, 0);
        self.words = [0; DLC_WORDS];
        self.words[0] = -1;
    }

    fn error_reset(&mut self) {
        self.reset();
        self.wait = RETRY_WAIT;
    }

    pub fn poll(&mut self, online: &mut dyn Online, profile: &mut Profile, values: &mut crate::game::values::UiValues) {
        if let Some(p) = &self.load
            && let Status::Ready(answer) = p.poll(online)
        {
            self.load = None;
            self.on_load(answer.ok(), profile, values);
        }
        if let Some(p) = &self.save
            && let Status::Ready(answer) = p.poll(online)
        {
            self.save = None;
            self.on_save(answer.is_ok());
        }
    }

    pub fn on_load(
        &mut self,
        answer: Option<Setting>,
        profile: &mut Profile,
        values: &mut crate::game::values::UiValues,
    ) {
        match answer {
            Some(Setting::DlcKey(words)) => {
                self.words = words;
                self.busy = false;
                if self.state() == 0 {
                    credit(self, profile, values);
                }
            }
            _ => {
                self.error_reset();
                self.notes.push("dlc_key load: an error or not 24 words, loaded again 0x708 steps on".into());
            }
        }
        self.busy = false;
    }

    pub fn on_save(&mut self, ok: bool) {
        if ok {
            self.busy = false;
        } else {
            self.error_reset();
            self.notes.push("dlc_key save: an error, loaded again 0x708 steps on".into());
        }
    }

    pub fn on_consume(&mut self, result: i32) {
        self.consuming = false;
        if result != 1 {
            self.error_reset();
        }
    }

    pub fn start(&mut self, online: &mut dyn Online, id: u32, count: i32, used: i32, unit: i32) -> bool {
        if self.state() != 0 {
            return false;
        }
        let base = self.words[7];
        self.words[2] = id as i32;
        self.words[3] = count;
        self.words[4] = count.wrapping_sub(used);
        self.words[5] = base;
        self.words[6] = used.wrapping_mul(unit).wrapping_add(base);
        self.words[1] = MODE_CREDIT;
        self.words[0] = 1;
        self.send_save(online);
        true
    }

    pub fn step(
        &mut self,
        online: &mut dyn Online,
        dime: &mut Dime,
        profile: &mut Profile,
        values: &mut crate::game::values::UiValues,
    ) -> Option<Post> {
        let mut post = None;
        if !self.busy && !self.consuming && self.wait == 0 {
            match self.state() {
                -2 => {
                    self.words = [0; DLC_WORDS];
                    self.send_save(online);
                }
                -1 => self.send_load(online),
                1 => {
                    let id = self.words[2] as u32;
                    match dime.record(id).map(|r| r.count) {
                        None => self.error_reset(),
                        Some(count) if count > self.words[4] as u32 => self.consume(dime),
                        Some(_) => {
                            self.words[0] = 2;
                            self.words[7] = self.words[6];
                            self.send_save(online);
                        }
                    }
                }
                2 if self.words[1] == MODE_CREDIT => {
                    let delta = credit(self, profile, values);
                    post = Some(self.finish(online, delta));
                }
                _ => {}
            }
        }
        if self.wait > 0 {
            self.wait -= 1;
        }
        post
    }

    fn consume(&mut self, dime: &mut Dime) {
        let id = self.words[2] as u32;
        let count = self.words[3].wrapping_sub(self.words[4]);
        if dime.record(id).is_none() || count <= 0 {
            self.error_reset();
            return;
        }
        dime.consume(id, count as u32);
        self.consuming = true;
    }

    fn finish(&mut self, online: &mut dyn Online, delta: i32) -> Post {
        for w in [0, 1, 3, 4, 5, 6] {
            self.words[w] = 0;
        }
        self.send_save(online);
        Post::MoneyPack { value: delta, code: 0 }
    }

    fn send_load(&mut self, online: &mut dyn Online) {
        match online::send::<UserSettingsLoad>(online, &SettingsLoadRequest { key: SettingKey::DlcKey }) {
            Ok(p) => self.load = Some(p),
            Err(e) => self.notes.push(format!("dlc_key load not encoded: {e}")),
        }
        self.busy = true;
    }

    fn send_save(&mut self, online: &mut dyn Online) {
        match online::send::<UserSettingsSave>(online, &Setting::DlcKey(self.words)) {
            Ok(p) => self.save = Some(p),
            Err(e) => self.notes.push(format!("dlc_key save not encoded: {e}")),
        }
        self.busy = true;
    }
}

// PORT(choice): the port's save keeps attributes as 64-bit integers; a value outside i32 (only a hand-edited save has one)
// is saturated to the console's 32-bit word, which could not hold it.
fn attrib(profile: &Profile, key: u32) -> i32 {
    let v = profile.attribs.get(&key).copied().unwrap_or(0);
    i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX })
}

pub fn credit(t: &mut Transaction, profile: &mut Profile, values: &mut crate::game::values::UiValues) -> i32 {
    let target = t.words[7];
    let old = attrib(profile, ATTRIB_MPUR);
    let delta = target.wrapping_sub(old);
    if delta <= 0 {
        return 0;
    }
    let found = profile.attribs.contains_key(&ATTRIB_MPUR);
    let mpur = if found && i32::MAX.wrapping_sub(target) < old { i32::MAX } else { target };
    profile.attribs.insert(ATTRIB_MPUR, i64::from(mpur));
    profile.add_credits(i64::from(delta), false);
    let bill = profile.credits();
    crate::game::bank::set_balance(values, bill);
    t.notes.push(format!(
        "0xC89877DC {{{delta}, BILL {bill}, EARN {}, MPUR {mpur}}}: FMTelemetry's (no TLM3 queue)",
        attrib(profile, ATTRIB_EARNED)
    ));
    delta
}
