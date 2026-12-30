mod app;
mod asr;
mod audio;
mod control;
mod desktop;
mod format;
mod indicator;
mod panel;
mod settings;
mod ui;

use anyhow::{Context, Result, ensure};
use asr::Recognizer;
use clap::Parser;
use desktop::{Desktop, Paste};
use settings::Settings;
use std::{env, path::PathBuf, process::Command, time::Instant};

#[derive(Parser)]
#[command(version, about = "Local dictation for Ubuntu")]
struct Options {
    /// Function key or modified shortcut, e.g. Ctrl+Alt+Space
    #[arg(long)]
    key: Option<String>,
    /// One language code present in the selected pack
    #[arg(long)]
    language: Option<String>,
    /// TinyASR pack name without the .tzf extension
    #[arg(long)]
    pack: Option<String>,
    /// PulseAudio or PipeWire-Pulse input name (defaults to system input)
    #[arg(long)]
    source: Option<String>,
    /// Paste shortcut or clipboard only
    #[arg(long, value_enum)]
    paste: Option<Paste>,
    /// Transcribe a 16 kHz mono PCM16 WAV to stdout without opening the desktop
    #[arg(long, conflicts_with = "check")]
    wav: Option<PathBuf>,
    /// Run from the application launcher, with a required panel and desktop errors
    #[arg(long, conflicts_with_all = ["check", "wav"])]
    desktop: bool,
    /// Send a command to the running desktop instance
    #[arg(long, value_enum)]
    control: Option<control::Control>,
    /// Toggle recording with two presses
    #[arg(long)]
    toggle: bool,
    /// Print the selected pack's language codes as JSON
    #[arg(long)]
    languages: bool,
    /// Include timing and duration in JSON when decoding a WAV
    #[arg(long, requires = "wav")]
    benchmark: bool,
    /// Check models, audio input, X11 and key availability without recording
    #[arg(long)]
    check: bool,
}

fn model_dir() -> Result<PathBuf> {
    let var = |key| {
        env::var_os(key)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    };
    if let Some(path) = var("MIMIR_MODEL_DIR") {
        return Ok(path);
    }
    let data = var("XDG_DATA_HOME")
        .or_else(|| var("HOME").map(|p| p.join(".local/share")))
        .context("set MIMIR_MODEL_DIR to the directory containing TinyASR models")?;
    Ok(data.join("mimir-voice"))
}

fn wayland() -> bool {
    env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
}

fn main() -> Result<()> {
    let options = Options::parse();
    if let Some(cmd) = options.control {
        return control::send(cmd);
    }
    let desktop = options.desktop;
    let result = launch(options);
    if desktop && let Err(e) = &result {
        let _ = Command::new("notify-send")
            .args([
                "--app-name=Mimir Voice",
                "--icon=mimir-voice",
                "Mimir Voice",
                &format!("{e:#}"),
            ])
            .status();
    }
    result
}

fn launch(opt: Options) -> Result<()> {
    let mut s = Settings::load()?;
    if let Some(x) = opt.key {
        s.key = x
    }
    if let Some(x) = opt.language {
        s.language = x
    }
    if let Some(x) = opt.pack {
        s.pack = x
    }
    if let Some(x) = opt.source {
        s.source = x
    }
    if let Some(x) = opt.paste {
        s.paste = x
    }
    s.toggle |= opt.toggle;
    if opt.languages {
        println!(
            "{}",
            serde_json::to_string(&Recognizer::languages(&model_dir()?, &s.pack)?)?
        );
        return Ok(());
    }
    let recognizer = Recognizer::load(&model_dir()?, &s.pack, s.language.clone())?;
    if let Some(path) = opt.wav {
        let audio = audio::read_wav(&path)?;
        let start = Instant::now();
        let text = recognizer.transcribe(&audio);
        if opt.benchmark {
            println!(
                "{}",
                serde_json::json!({"seconds":start.elapsed().as_secs_f64(),"duration":audio.len() as f64/16000.,"text":text})
            );
        } else {
            println!("{text}")
        }
        return Ok(());
    }
    s.validate()?;
    ensure!(
        Command::new("parec")
            .arg("--version")
            .output()
            .context("Install pulseaudio-utils")?
            .status
            .success(),
        "parec --version failed"
    );
    if opt.check {
        if !wayland() {
            let desk = Desktop::connect(&s.key, s.backend_paste())?;
            desk.watch_escape(true)
                .context("cannot reserve Escape for cancellation")?;
            desk.watch_escape(false)?;
        }
        let source = if s.source.is_empty() {
            "@DEFAULT_SOURCE@"
        } else {
            &s.source
        };
        let mute = Command::new("pactl")
            .env("LC_ALL", "C")
            .args(["get-source-mute", source])
            .output()?;
        ensure!(
            mute.status.success(),
            "cannot query input {source}: {}",
            String::from_utf8_lossy(&mute.stderr).trim()
        );
        ensure!(
            mute.stdout.trim_ascii() != b"Mute: yes",
            "input {source} is muted"
        );
        eprintln!("Models, recorder and input available. No audio captured.");
        return Ok(());
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR missing")?;
    let lock = std::fs::File::create(PathBuf::from(runtime).join("mimir-voice.lock"))?;
    if let Err(e) = lock.try_lock() {
        if opt.desktop {
            return control::send(control::Control::Settings);
        }
        return Err(e).context("Mimir Voice is already running");
    }
    app::run(s, recognizer, opt.desktop)
}
