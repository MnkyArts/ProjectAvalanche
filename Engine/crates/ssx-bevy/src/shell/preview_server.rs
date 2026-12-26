use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use bevy::app::PluginsState;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use serde_json::Value;
use ssx_content::check::{Finding, Severity};
use ssx_modtool::content::modtool::preview::{
    self as protocol, Draw, Drawn, Light, Line, Lines, OutDir, Parsed, Prepared, Request, Session,
};

use crate::model_view::preview::{PreviewDraw, PreviewLight, PreviewSpec};
use crate::model_view::{ModelViews, RenderId};
use crate::shell::level;

const OWNER: &str = "preview server";
const INBOX: usize = 16;
const IDLE_WAIT: Duration = Duration::from_millis(250);
const BUSY_FRAME: Duration = Duration::from_millis(1);

pub struct PreviewServerOptions {
    pub package: PathBuf,
    pub big_root: PathBuf,
    pub app_dir: PathBuf,
    pub dlc: PathBuf,
    pub out_dir: PathBuf,
    pub timeout: Duration,
}

enum Input {
    Line(Line),
    End,
}

struct Current {
    id: Value,
    request: Box<Request>,
    started: Instant,
    phase: Phase,
}

enum Phase {
    Preparing(Task<Prepared>),
    Rendering { render: RenderId, draw: Draw, findings: Vec<Finding> },
}

#[derive(Resource)]
struct Server {
    inbox: Mutex<Receiver<Input>>,
    waiting: Vec<Input>,
    session: Arc<Mutex<Session>>,
    out: OutDir,
    timeout: Duration,
    current: Option<Current>,
    ending: bool,
}

impl Server {
    fn idle(&self) -> bool {
        self.current.is_none() && self.waiting.is_empty() && !self.ending
    }
}

fn say(line: &str, exit: &mut MessageWriter<AppExit>) {
    let mut out = std::io::stdout().lock();
    if out.write_all(line.as_bytes()).and_then(|()| out.write_all(b"\n")).and_then(|()| out.flush()).is_err() {
        warn!("preview server: stdout is closed; ending");
        exit.write(AppExit::error());
    }
}

fn refuse(id: &Value, started: Instant, message: impl Into<String>, exit: &mut MessageWriter<AppExit>) {
    let ms = started.elapsed().as_millis() as u64;
    say(&protocol::reply(id, None, ms, &[protocol::finding(Severity::Error, message)]), exit);
}

pub fn run(o: PreviewServerOptions) -> Result<AppExit> {
    ssx_assets::content::data::tuning::set_bundle_reader(ssx_physics::tuning::read_check);
    let out = OutDir::open(&o.out_dir).map_err(|e| anyhow::anyhow!("--out-dir: {e}"))?;
    let options = protocol::bind::Options {
        package: o.package.clone(),
        big_root: o.big_root.clone(),
        app_dir: o.app_dir.clone(),
        dlc: o.dlc.clone(),
    };
    let (session, findings) = Session::open(&options).map_err(|e| anyhow::anyhow!("--package: {e}"))?;
    let package = session.root().to_string_lossy().into_owned();
    let ready = protocol::ready(&package, &out.path().to_string_lossy(), o.timeout.as_secs(), &findings);
    crate::render::fx_states::init(&o.big_root);
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .build()
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>()
            .set(bevy::window::WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                close_when_requested: false,
                ..default()
            })
            .set(level::render_plugin())
            .set(level::log_plugin())
            .set(level::task_pool_plugin()),
    );
    level::register(
        &mut app,
        level::Registration {
            view_distance: ssx_assets::port_options::ViewDistance::ORIGINAL,
            viewer_hud: false,
            shadow_quality: ssx_assets::port_options::ShadowQuality::Original,
            post_levels: crate::render::post::PostLevels::default(),
        },
    );
    app.world_mut().resource_mut::<ModelViews>().set_data_root(&o.big_root);
    let (tx, rx) = sync_channel(INBOX);
    let reader = std::thread::Builder::new().name("preview stdin".into()).spawn(move || read_stdin(&tx));
    reader.map_err(|e| anyhow::anyhow!("the stdin reader's thread: {e}"))?;
    app.insert_resource(Server {
        inbox: Mutex::new(rx),
        waiting: Vec::new(),
        session: Arc::new(Mutex::new(session)),
        out,
        timeout: o.timeout,
        current: None,
        ending: false,
    });
    app.add_systems(Update, drive);
    app.set_runner(move |app| runner(app, &ready));
    Ok(app.run())
}

fn read_stdin(tx: &SyncSender<Input>) {
    let mut lines = Lines::new(std::io::stdin().lock());
    loop {
        let input = match lines.next_line() {
            Ok(Some(line)) => Input::Line(line),
            Ok(None) => Input::End,
            Err(e) => {
                warn!("preview server: stdin: {e}; read as its end");
                Input::End
            }
        };
        let end = matches!(input, Input::End);
        if tx.send(input).is_err() || end {
            return;
        }
    }
}

fn runner(mut app: App, ready: &str) -> AppExit {
    if app.plugins_state() != PluginsState::Cleaned {
        while app.plugins_state() == PluginsState::Adding {
            bevy::tasks::tick_global_task_pools_on_main_thread();
        }
        app.finish();
        app.cleanup();
    }
    let mut out = std::io::stdout().lock();
    if out.write_all(ready.as_bytes()).and_then(|()| out.write_all(b"\n")).and_then(|()| out.flush()).is_err() {
        return AppExit::error();
    }
    drop(out);
    loop {
        let start = Instant::now();
        app.update();
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        let world = app.world_mut();
        let Some(mut server) = world.get_resource_mut::<Server>() else { return AppExit::error() };
        if server.idle() {
            let got = server.inbox.lock().unwrap_or_else(PoisonError::into_inner).recv_timeout(IDLE_WAIT);
            match got {
                Ok(input) => server.waiting.push(input),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => server.waiting.push(Input::End),
            }
        } else if let Some(rest) = BUSY_FRAME.checked_sub(start.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

fn drive(mut server: ResMut<Server>, mut views: ResMut<ModelViews>, mut exit: MessageWriter<AppExit>) {
    let server = &mut *server;
    let mut inputs = std::mem::take(&mut server.waiting);
    {
        let inbox = server.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match inbox.try_recv() {
                Ok(input) => inputs.push(input),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if !server.ending {
                        inputs.push(Input::End);
                    }
                    break;
                }
            }
        }
    }
    for input in inputs {
        take(server, input, &mut views, &mut exit);
    }
    advance(server, &mut views, &mut exit);
    if server.ending && server.current.is_none() {
        exit.write(AppExit::Success);
    }
}

fn take(server: &mut Server, input: Input, views: &mut ModelViews, exit: &mut MessageWriter<AppExit>) {
    let now = Instant::now();
    let line = match input {
        Input::End => {
            server.ending = true;
            return;
        }
        Input::Line(Line::TooLong(n)) => {
            let max = protocol::MAX_LINE_BYTES;
            return refuse(&Value::Null, now, format!("the line has {n} bytes; a request is at most {max}"), exit);
        }
        Input::Line(Line::Text(t)) => t,
    };
    if line.iter().all(u8::is_ascii_whitespace) {
        return;
    }
    let request = match protocol::parse_line(&line) {
        Parsed::Quit => {
            server.ending = true;
            return;
        }
        Parsed::Refused { id, problems } => {
            let findings: Vec<Finding> =
                problems.into_iter().map(|p| protocol::finding(Severity::Error, format!("request: {p}"))).collect();
            return say(&protocol::reply(&id, None, now.elapsed().as_millis() as u64, &findings), exit);
        }
        Parsed::Request(r) => r,
    };
    if server.ending {
        return refuse(&request.id, now, "the server is ending (quit asked or the input ended)", exit);
    }
    if let Some(c) = &server.current {
        let message = format!("one request at a time: request {} is in hand", c.id);
        return refuse(&request.id, now, message, exit);
    }
    views.close_owner(OWNER);
    let (session, r) = (server.session.clone(), request.clone());
    let task = AsyncComputeTaskPool::get().spawn(async move {
        let prepared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            session.lock().unwrap_or_else(PoisonError::into_inner).prepare(&r)
        }));
        prepared.unwrap_or_else(|_| Prepared {
            draw: None,
            findings: vec![protocol::finding(Severity::Error, "the request's reading failed (a panic, caught)")],
        })
    });
    server.current = Some(Current { id: request.id.clone(), request, started: now, phase: Phase::Preparing(task) });
}

fn timed_out(timeout: Duration, findings: Vec<Finding>, views: &mut ModelViews) -> Vec<Finding> {
    views.close_owner(OWNER);
    let message = format!("not done within {} s (the request's timeout): nothing written", timeout.as_secs());
    [protocol::finding(Severity::Error, message)].into_iter().chain(findings).collect()
}

fn advance(server: &mut Server, views: &mut ModelViews, exit: &mut MessageWriter<AppExit>) {
    let Some(mut c) = server.current.take() else { return };
    if c.started.elapsed() > server.timeout {
        let findings = match c.phase {
            Phase::Rendering { findings, .. } => findings,
            Phase::Preparing(_) => Vec::new(),
        };
        let findings = timed_out(server.timeout, findings, views);
        return answer((&c.id, c.started), None, findings, exit);
    }
    c.phase = match c.phase {
        Phase::Preparing(mut task) => match block_on(poll_once(&mut task)) {
            None => Phase::Preparing(task),
            Some(Prepared { draw: None, findings }) => return answer((&c.id, c.started), None, findings, exit),
            Some(Prepared { draw: Some(draw), mut findings }) => {
                match views.render_preview(OWNER, spec(&c.request, &draw), UVec2::from_array(c.request.size)) {
                    Ok(render) => Phase::Rendering { render, draw, findings },
                    Err(why) => {
                        findings.push(protocol::finding(Severity::Error, why));
                        return answer((&c.id, c.started), None, findings, exit);
                    }
                }
            }
        },
        Phase::Rendering { render, draw, mut findings } => match views.take_render(render) {
            None => Phase::Rendering { render, draw, findings },
            Some(result) => {
                let load = views.take_render_load(render);
                views.take_render_reads(render);
                if c.started.elapsed() > server.timeout {
                    let findings = timed_out(server.timeout, findings, views);
                    return answer((&c.id, c.started), None, findings, exit);
                }
                for note in load.iter().flat_map(|l| &l.notes) {
                    findings.push(protocol::finding(Severity::Note, note.clone()));
                }
                let written = result.and_then(|image| {
                    let png = protocol::png(image.width, image.height, &image.rgba)?;
                    server.out.write(&c.request.out, &png)
                });
                let drawn = match written {
                    Ok(path) => Some(Drawn {
                        out: path.to_string_lossy().into_owned(),
                        size: c.request.size,
                        subject: draw.to_string(),
                        lod: c.request.lod,
                        lighting: lighting_named(&c.request.light),
                        triangles: load.as_ref().map_or(0, |l| l.triangles),
                    }),
                    Err(why) => {
                        findings.push(protocol::finding(Severity::Error, why));
                        None
                    }
                };
                return answer((&c.id, c.started), drawn.as_ref(), findings, exit);
            }
        },
    };
    server.current = Some(c);
}

fn answer(
    (id, started): (&Value, Instant),
    drawn: Option<&Drawn>,
    findings: impl IntoIterator<Item = Finding>,
    exit: &mut MessageWriter<AppExit>,
) {
    let findings: Vec<Finding> = findings.into_iter().collect();
    say(&protocol::reply(id, drawn, started.elapsed().as_millis() as u64, &findings), exit);
}

fn lighting_named(light: &Light) -> String {
    match light {
        Light::Default => crate::model_view::preview::VIEW_LIGHTING.to_string(),
        Light::Preset(id) => id.to_string(),
        Light::Studio => crate::model_view::preview::STUDIO_NAME.to_string(),
    }
}

fn spec(r: &Request, draw: &Draw) -> PreviewSpec {
    let draw = match draw {
        Draw::Subject(s) => PreviewDraw::Subject(s.clone()),
        Draw::MapProp { map, node } => PreviewDraw::MapProp { map: map.clone(), node: node.clone() },
    };
    let light = match &r.light {
        Light::Default => PreviewLight::Preset(None),
        Light::Preset(id) => PreviewLight::Preset(Some(id.clone())),
        Light::Studio => PreviewLight::Studio,
    };
    PreviewSpec { draw, light, orbit: r.orbit, lod: r.lod }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bound_request_becomes_the_views_spec() {
        let line = br#"{"id":1,"model":"m.glb","use":"object","lod":1,"lighting":"studio","size":[8,8],"out":"a.png"}"#;
        let Parsed::Request(r) = protocol::parse_line(line) else { panic!("a request") };
        let object: ssx_content::ContentId = "pkg:object/rock".parse().expect("an id");
        let s = spec(&r, &Draw::Subject(ssx_content::live::view::Subject::Object { object: object.clone() }));
        assert_eq!((s.lod, s.light.clone()), (1, PreviewLight::Studio));
        assert!(s.checked().is_ok());
        let map: ssx_content::ContentId = "pkg:map/course".parse().expect("an id");
        let s = spec(&r, &Draw::MapProp { map, node: "flare".into() });
        assert!(matches!(s.draw, PreviewDraw::MapProp { .. }));
    }
}
