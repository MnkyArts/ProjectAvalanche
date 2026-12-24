use ssx_assets::launcher_start::{State, Status};
use ssx_core::output::{Keep, Stream};
use ssx_update::error::Error;
use ssx_update::judge::Found;
use ssx_update::types::Time;

use super::{Config, Goal, Kind, Looked, Web, look, pc, start, words};

pub fn answer() -> i32 {
    let line = format!("{}\n", asked().line());
    match ssx_core::output::line(Stream::Out, Keep::Always, line.into_bytes()) {
        Ok(()) => 0,
        Err(e) => {
            ssx_core::eprintln!("error: the status was not printed: {e}");
            1
        }
    }
}

fn asked() -> Status {
    let state = if crate::update::managed_by_recomplauncher() { State::Managed } else { State::Unknown };
    let config = match Config::this() {
        Ok(config) => config,
        Err(why) => return Status { state, version: None, text: why },
    };
    if start::half_done() {
        return failed(&Error::Unfinished("a journal".into()));
    }
    let looked =
        Web::new(config.trust.addresses).map_err(Error::Refused).and_then(|web| look(&config, &web, &Goal::News(None)));
    match looked {
        Ok(looked) => of(&looked, pc()),
        Err(why) => failed(&why),
    }
}

fn failed(why: &Error) -> Status {
    ssx_core::eprintln!("update: {why}");
    Status::unknown(words::of(why).text)
}

// PORT(choice): "up to date" only when this very check confirmed it; a newer version known from an earlier check is not
// offered while nothing answers, because it could not be fetched either. A version that is downloaded already counts
// as an update. The console had no launcher.
pub(super) fn of(looked: &Looked, pc: Time) -> Status {
    if let Some(change) = &looked.ready {
        let version = change.after.id.to_string();
        return Status {
            state: State::Update,
            text: format!("Version {version} is downloaded and ready to install."),
            version: Some(version),
        };
    }
    if let Some(why) = &looked.problem {
        return failed(why);
    }
    let judged = looked.checked.as_ref().and_then(|checked| checked.judged.as_ref());
    let confirmed = judged.is_some_and(|judged| judged.confirmed);
    if let Some(step) = looked.step.as_ref().filter(|step| step.offered())
        && confirmed
    {
        let version = step.id().to_string();
        let text = match step.kind {
            Kind::Update => format!("Version {version} is available."),
            _ => words::step(step),
        };
        return Status { state: State::Update, version: Some(version), text };
    }
    let in_a_channel = looked.checked.as_ref().is_some_and(|checked| checked.found != Some(Found::Ask));
    match words::news(looked, pc) {
        Some(told) if told.good && in_a_channel => Status { state: State::Current, version: None, text: told.text },
        Some(told) => Status::unknown(told.text),
        None if confirmed => Status { state: State::Current, version: None, text: words::LATEST.into() },
        None => Status::unknown(words::UNCONFIRMED),
    }
}
