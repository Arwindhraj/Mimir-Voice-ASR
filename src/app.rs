use crate::{
    asr::Recognizer,
    audio::{self, Recording},
    control::{self, Control},
    desktop::{Desktop, Paste},
    indicator::{Indicator, Status},
    model_dir,
    panel::{Action, Panel},
    settings::{self, Settings},
    ui::Ui,
    wayland,
};
use anyhow::{Context, Result, anyhow, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde_json::{Value, json};
use signal_hook::{
    consts::{SIGINT, SIGTERM},
    flag,
};
use std::{
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::Window},
};

struct Target {
    window: Window,
    paste: Paste,
    plain: bool,
    terminal: bool,
}
enum State {
    Idle,
    Listening(Recording, bool),
    Processing(JoinHandle<String>, Option<Target>),
    Review(Target),
    Sending(Target, String, Instant),
}
struct X11 {
    desk: Desktop,
    hud: Indicator,
}
impl X11 {
    fn new(s: &Settings, paused: bool) -> Result<Option<Self>> {
        if wayland() {
            return Ok(None);
        }
        let desk = Desktop::connect(&s.key, s.backend_paste())?;
        if paused {
            desk.disable()?;
        }
        let hud = Indicator::new(&desk.conn, desk.root)?;
        Ok(Some(Self { desk, hud }))
    }
}
struct App {
    x: Option<X11>,
    ui: Ui,
    engine: Arc<Recognizer>,
    cfg: Settings,
    state: State,
    held: bool,
    paused: bool,
    meter: Instant,
    recovered: bool,
    switched: bool,
    segments: Option<(Sender<Vec<f32>>, JoinHandle<String>)>,
}
impl App {
    fn listening(&self) -> bool {
        matches!(self.state, State::Listening(..))
    }
    fn label(&self) -> String {
        match &self.state {
            State::Listening(r, _) if self.x.is_none() => format!(
                "Listening {}",
                "▏▎▍▌▋▊▉█".chars().nth((r.level() * 7.) as usize).unwrap()
            ),
            State::Listening(..) => "Listening".into(),
            State::Processing(_, Some(_)) => "Transcribing".into(),
            State::Review(_) => "Review".into(),
            _ => String::new(),
        }
    }
    fn show(&mut self, status: Status, label: &str) -> Result<()> {
        eprintln!("{label}");
        if self.cfg.sounds {
            match status {
                Status::Listening => audio::cue("audio-volume-change"),
                Status::Working => audio::cue("complete"),
                Status::Warning => audio::cue("dialog-error"),
                _ => {}
            }
        }
        if let Some(x) = &mut self.x {
            x.hud.show(&x.desk.conn, x.desk.root, status, label, 0.)?;
        } else {
            let label = label.to_owned();
            thread::spawn(move || {
                let _ = Command::new("notify-send")
                    .args([
                        "-a",
                        "Mimir Voice",
                        "-i",
                        "mimir-voice",
                        "-t",
                        "1500",
                        "Mimir Voice",
                        &label,
                    ])
                    .status();
            });
        }
        Ok(())
    }
    fn escape(&self, enable: bool) -> Result<()> {
        if let Some(x) = &self.x {
            x.desk.watch_escape(enable)?;
        }
        Ok(())
    }
    fn start(&mut self, hold: bool) -> Result<()> {
        if self.paused || !matches!(self.state, State::Idle) {
            return Ok(());
        }
        self.recovered = false;
        self.switched = false;
        let source = (!self.cfg.source.is_empty()).then_some(self.cfg.source.as_str());
        let rec = Recording::start(source)?;
        self.escape(true)?;
        let (send, recv) = mpsc::channel::<Vec<f32>>();
        let engine = self.engine.clone();
        let worker = thread::spawn(move || {
            let mut parts = Vec::new();
            for audio in recv {
                let text = engine.transcribe(&audio);
                if !text.is_empty() {
                    parts.push(text);
                }
            }
            parts.join(" ")
        });
        self.segments = Some((send, worker));
        self.state = State::Listening(rec, hold);
        self.show(
            Status::Listening,
            if self.x.is_some() {
                "Listening  ·  Esc to cancel"
            } else {
                "Listening"
            },
        )
    }
    fn target(&self) -> Result<Target> {
        let (window, class) = if let Some(x) = &self.x {
            let id = x.desk.focus()?;
            (id, x.desk.class(id))
        } else {
            (0, String::new())
        };
        let (paste, plain) = self.cfg.profile(&class);
        let terminal = [
            "terminal",
            "xterm",
            "alacritty",
            "kitty",
            "tilix",
            "konsole",
            "wezterm",
            "ghostty",
            "terminator",
            "urxvt",
            "foot",
        ]
        .iter()
        .any(|n| class.to_lowercase().contains(n));
        Ok(Target {
            window,
            paste,
            plain,
            terminal,
        })
    }
    fn finish(&mut self) -> Result<()> {
        if !self.listening() {
            return Ok(());
        }
        let State::Listening(rec, _) = std::mem::replace(&mut self.state, State::Idle) else {
            unreachable!()
        };
        self.escape(false)?;
        let target = self.target()?;
        let audio = rec.finish()?;
        let (send, worker) = self
            .segments
            .take()
            .context("missing transcription worker")?;
        if !audio.is_empty() {
            send.send(audio).context("transcription worker stopped")?;
        }
        drop(send);
        self.show(Status::Working, "Transcribing…")?;
        self.state = State::Processing(worker, Some(target));
        Ok(())
    }
    fn toggle(&mut self) -> Result<()> {
        if self.listening() {
            self.finish()
        } else {
            self.start(false)
        }
    }
    fn cancel(&mut self) -> Result<()> {
        self.segments.take();
        match &mut self.state {
            State::Processing(_, target) => *target = None,
            State::Review(_) => {
                self.state = State::Idle;
                let _ = self.ui.send(json!({"op":"dismiss"}));
            }
            _ => self.state = State::Idle,
        }
        self.escape(false)
    }
    fn pause(&mut self, value: bool) -> Result<()> {
        if value == self.paused {
            return Ok(());
        }
        if value {
            self.cancel()?;
        }
        self.held = false;
        if let Some(x) = &self.x {
            if value {
                x.desk.disable()?
            } else {
                x.desk.enable().context("Shortcut busy, still paused")?;
                self.held = x.desk.trigger_down()?;
            }
        }
        self.paused = value;
        self.show(
            Status::Done,
            if value {
                "Dictation paused"
            } else {
                "Dictation resumed"
            },
        )
    }
    fn apply(&mut self, s: Settings) -> Result<()> {
        ensure!(
            !self.held && matches!(self.state, State::Idle),
            "Finish dictating first"
        );
        s.validate()?;
        let engine = Recognizer::load(&model_dir()?, &s.pack, s.language.clone())?;
        if let Some(x) = &self.x {
            x.desk.disable()?;
        }
        let result = X11::new(&s, self.paused).and_then(|x| {
            s.save()?;
            Ok(x)
        });
        match result {
            Ok(x) => {
                self.x = x;
                self.cfg = s;
                self.engine = Arc::new(engine);
            }
            Err(e) => {
                if !self.paused
                    && let Some(x) = &self.x
                {
                    x.desk.enable()?;
                }
                return Err(e);
            }
        }
        Ok(())
    }
    fn insert(&mut self, target: Target, mut text: String) -> Result<()> {
        if text.trim().is_empty() {
            return self.show(Status::Warning, "No speech detected");
        }
        if self.cfg.history
            && let Err(e) = settings::remember(text.clone())
        {
            eprintln!("History unavailable: {e}");
            self.show(Status::Warning, "History unavailable")?;
        }
        if !self.cfg.file.is_empty() {
            if let Err(e) = self.cfg.append(&text) {
                eprintln!("Note write failed: {e}");
                self.ui.send(json!({"op":"rescue","text":text,"error":"Could not append to the note. Copy your text below."}))?;
                return self.show(Status::Warning, "Could not save note");
            }
            return self.show(Status::Done, "Added to note");
        }
        if target.terminal
            || (self.x.is_none() && self.cfg.portal && target.paste != Paste::Clipboard)
        {
            text = text.replace(['\r', '\n'], " ");
        }
        if let Some(x) = &mut self.x {
            let msg = x.desk.deliver(
                text,
                if self.held { 0 } else { target.window },
                target.paste,
                self.cfg.preserve,
            )?;
            self.show(Status::Done, msg)
        } else {
            self.ui.send(
                json!({"op":"wayland","text":text,"paste":target.paste,"portal":self.cfg.portal}),
            )
        }
    }
    fn message(&mut self, v: Value) -> Result<()> {
        match v["op"].as_str().unwrap_or_default() {
            "apply" => {
                let result = serde_json::from_value(v["config"].clone())
                    .map_err(anyhow::Error::from)
                    .and_then(|s| self.apply(s));
                self.ui
                    .send(json!({"op":"saved","portal":self.cfg.portal,"error":result.err().map(|e|format!("{e:#}"))}))?;
            }
            "clear" => {
                settings::clear()?;
                self.ui.send(json!({"op":"history","entries":[]}))?;
            }
            "review" if matches!(self.state, State::Review(_)) => {
                let State::Review(t) = std::mem::replace(&mut self.state, State::Idle) else {
                    unreachable!()
                };
                if let Some(text) = v["text"].as_str() {
                    self.state =
                        State::Sending(t, text.into(), Instant::now() + Duration::from_millis(300));
                } else {
                    self.show(Status::Done, "Cancelled")?;
                }
            }
            "copied" => self.show(Status::Done, "Copied")?,
            _ => {}
        }
        Ok(())
    }
    fn action(&mut self, a: Action) -> Result<()> {
        match a {
            Action::Pause => self.pause(true),
            Action::Resume => self.pause(false),
            Action::Toggle => self.toggle(),
            Action::Cancel => {
                self.cancel()?;
                self.show(Status::Done, "Cancelled")
            }
            Action::Settings => self
                .ui
                .send(json!({"op":"settings","config":self.cfg,"wayland":self.x.is_none()})),
            Action::History => self
                .ui
                .send(json!({"op":"history","entries":settings::history()?})),
            Action::Ui(v) => self.message(v),
            Action::Closed if matches!(self.state, State::Review(_)) => {
                self.state = State::Idle;
                self.show(Status::Warning, "Review closed")
            }
            _ => Ok(()),
        }
    }
    fn events(&mut self) -> Result<()> {
        while let Some(x) = &self.x {
            let Some(e) = x.desk.conn.poll_for_event()? else {
                break;
            };
            if let Event::Error(err) = e {
                return Err(anyhow!("X11: {err:?}"));
            }
            if let Event::KeyPress(e) = e {
                x.desk.release_keyboard(e.time)?;
                if self.paused {
                    continue;
                }
                if e.detail == x.desk.trigger && !self.held {
                    self.held = true;
                    x.desk.catch_repeats(true)?;
                    if self.cfg.toggle || matches!(self.state, State::Listening(_, false)) {
                        self.toggle()?
                    } else {
                        self.start(true)?
                    }
                } else if e.detail == x.desk.escape && self.listening() {
                    self.action(Action::Cancel)?;
                }
            }
        }
        if self.held
            && let Some(x) = &self.x
            && !x.desk.trigger_down()?
        {
            self.held = false;
            x.desk.catch_repeats(false)?;
            if matches!(self.state, State::Listening(_, true)) {
                self.finish()?;
            }
        }
        Ok(())
    }
    fn update(&mut self) -> Result<()> {
        if let Some(x) = &mut self.x {
            x.hud.tick(&x.desk.conn)?;
            x.desk.restore_clipboard()?;
        }
        match &mut self.state {
            State::Listening(r, _) => {
                if let Err(e) = r.update() {
                    if self.recovered {
                        return Err(e.context("Check microphone input"));
                    }
                    self.recovered = true;
                    let selected =
                        (!self.cfg.source.is_empty()).then_some(self.cfg.source.as_str());
                    let retry = selected.filter(|source| audio::source_available(source));
                    self.switched = selected.is_some() && retry.is_none();
                    if self.switched && !self.cfg.fallback {
                        self.cancel()?;
                        return self.show(Status::Warning, "Input lost · check Settings");
                    }
                    r.reconnect(retry)?;
                    self.show(
                        Status::Listening,
                        if self.switched {
                            "Listening · default input"
                        } else {
                            "Listening · reconnected"
                        },
                    )?;
                } else if let Some(segment) = r.take_segment() {
                    self.segments
                        .as_ref()
                        .context("missing transcription worker")?
                        .0
                        .send(segment)
                        .context("transcription worker stopped")?;
                } else if self.meter.elapsed() >= Duration::from_millis(90) {
                    self.meter = Instant::now();
                    if let Some(x) = &mut self.x {
                        let label = if self.switched {
                            "Listening · default input"
                        } else {
                            "Listening  ·  Esc to cancel"
                        };
                        x.hud.show(
                            &x.desk.conn,
                            x.desk.root,
                            Status::Listening,
                            label,
                            r.level(),
                        )?;
                    }
                }
            }
            State::Processing(job, _) if job.is_finished() => {
                let State::Processing(job, target) =
                    std::mem::replace(&mut self.state, State::Idle)
                else {
                    unreachable!()
                };
                let raw = job.join().map_err(|_| anyhow!("TinyASR worker failed"))?;
                let Some(target) = target else { return Ok(()) };
                let text = crate::format::render(&self.cfg, raw, target.plain);
                if self.cfg.review && !text.trim().is_empty() {
                    self.ui.send(
                        json!({"op":"review","text":text,"file":!self.cfg.file.is_empty()}),
                    )?;
                    self.state = State::Review(target);
                    self.show(Status::Done, "Review transcript")?;
                } else {
                    self.insert(target, text)?;
                }
            }
            State::Sending(_, _, when) if Instant::now() >= *when => {
                let State::Sending(target, text, _) =
                    std::mem::replace(&mut self.state, State::Idle)
                else {
                    unreachable!()
                };
                self.insert(target, text)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn report(&mut self, err: anyhow::Error) -> Result<()> {
        eprintln!("Mimir Voice: {err:#}");
        if self.listening() {
            self.cancel()?;
        }
        self.show(
            Status::Warning,
            if self.paused {
                "Shortcut busy · still paused"
            } else {
                "Check input or settings"
            },
        )
    }
}

pub fn run(cfg: Settings, engine: Recognizer, desktop: bool) -> Result<()> {
    let x = X11::new(&cfg, false)?;
    let sock = control::listen()?;
    let (sender, commands) = std::sync::mpsc::channel();
    let panel = match Panel::start(sender.clone()) {
        Ok(h) => Some(h),
        Err(e) if !desktop => {
            eprintln!("Panel unavailable: {e}");
            None
        }
        Err(e) => return Err(e).context("Enable Ubuntu AppIndicators"),
    };
    let mut app = App {
        x,
        ui: Ui::new(sender),
        engine: Arc::new(engine),
        cfg,
        held: false,
        paused: false,
        state: State::Idle,
        meter: Instant::now(),
        recovered: false,
        switched: false,
        segments: None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        flag::register(signal, stop.clone())?;
    }
    let mut last = (false, String::new());
    eprintln!("Ready. Use {} or the Mimir Voice panel menu.", app.cfg.key);
    while !stop.load(Ordering::Relaxed) {
        while let Some(control) = control::next(&sock) {
            let result = match control {
                Control::Start => app.start(false),
                Control::Stop => app.finish(),
                Control::Toggle => app.toggle(),
                Control::Cancel => app.action(Action::Cancel),
                Control::Pause => app.pause(true),
                Control::Resume => app.pause(false),
                Control::Settings => app.action(Action::Settings),
                Control::History => app.action(Action::History),
                Control::Quit => return Ok(()),
            };
            if let Err(err) = result {
                app.report(err)?;
            }
        }
        while let Ok(action) = commands.try_recv() {
            if matches!(action, Action::Quit) {
                return Ok(());
            }
            if let Err(e) = app.action(action) {
                app.report(e)?;
            }
        }
        if let Err(e) = app.events().and_then(|_| app.update()) {
            app.report(e)?;
        }
        let current = (app.paused, app.label());
        if let Some(handle) = &panel
            && current != last
        {
            handle.update(|panel| {
                panel.label = current.1.clone();
                panel.set_paused(current.0);
            });
            last = current;
        }
        let ms = if !app.held && matches!(app.state, State::Idle) {
            100
        } else {
            10
        };
        let mut fds = vec![PollFd::new(&sock, PollFlags::IN)];
        if let Some(x) = &app.x {
            fds.push(PollFd::new(x.desk.conn.stream(), PollFlags::IN));
        }
        match poll(
            &mut fds,
            Some(&Timespec {
                tv_sec: 0,
                tv_nsec: ms * 1_000_000,
            }),
        ) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
