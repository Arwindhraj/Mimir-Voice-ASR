use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tinyasr::SAMPLE_RATE;

pub const LIMIT: Duration = Duration::from_secs(120);
const MAX_SAMPLES: usize = LIMIT.as_secs() as usize * SAMPLE_RATE as usize;

pub struct Recording {
    child: Child,
    started: Instant,
    last_sample: Instant,
    last_check: Instant,
    source: Option<String>,
    bytes: Vec<u8>,
}

impl Recording {
    pub fn start(source: Option<&str>) -> Result<Self> {
        let mut command = Command::new("parec");
        command.args([
            "--raw",
            "--format=s16le",
            "--rate=16000",
            "--channels=1",
            "--latency-msec=20",
            "--client-name=Mimir Voice",
        ]);
        if let Some(source) = source {
            command.arg("--device").arg(source);
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context("cannot start parec, install pulseaudio-utils")?;
        let recording = Self {
            child,
            started: Instant::now(),
            last_sample: Instant::now(),
            last_check: Instant::now(),
            source: source.map(str::to_owned),
            bytes: Vec::new(),
        };
        let pipe = recording.child.stdout.as_ref().unwrap();
        fcntl_setfl(pipe, fcntl_getfl(pipe)? | OFlags::NONBLOCK)?;
        Ok(recording)
    }

    // Drain on the X11 event loop. Keep partial samples together across pipe reads.
    fn drain(&mut self) -> Result<bool> {
        let pipe = self.child.stdout.as_mut().unwrap();
        let mut buf = [0; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => return Ok(false),
                Ok(n) => {
                    ensure!(
                        self.bytes.len() + n <= MAX_SAMPLES * 2,
                        "audio limit exceeded"
                    );
                    self.last_sample = Instant::now();
                    self.bytes.extend_from_slice(&buf[..n]);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(true),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    pub fn update(&mut self) -> Result<()> {
        ensure!(
            self.drain()?,
            "parec stopped, check the input source and audio server"
        );
        // PipeWire may silently move an active stream when a headset disappears.
        if let Some(source) = &self.source
            && self.last_check.elapsed() >= Duration::from_secs(2)
        {
            self.last_check = Instant::now();
            ensure!(source_available(source), "selected input disconnected");
        }
        if self.last_sample.elapsed() > Duration::from_secs(3) {
            bail!("no samples from parec, check the input source");
        }
        Ok(())
    }

    pub fn level(&self) -> f64 {
        let bytes = &self.bytes[..self.bytes.len() & !1];
        let peak = bytes
            .rchunks_exact(2)
            .take(1600)
            .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        (f64::from(peak) / 16384.).sqrt().min(1.)
    }

    pub fn reconnect(&mut self, source: Option<&str>) -> Result<()> {
        let mut new = Self::start(source)?;
        new.started = self.started;
        std::mem::swap(&mut new.bytes, &mut self.bytes);
        *self = new;
        Ok(())
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn finish(mut self) -> Result<Vec<f32>> {
        self.update()?;
        self.child.kill()?;
        self.child.wait()?;
        self.drain()?;
        Ok(decode(&self.bytes))
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // Includes cancellation, SIGTERM, X11 errors and partial startup.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn normalize(sample: i16) -> f32 {
    f32::from(sample) / 32768.0
}

fn decode(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(2)
        .map(|b| normalize(i16::from_le_bytes([b[0], b[1]])))
        .collect()
}

pub fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).with_context(|| path.display().to_string())?;
    let spec = reader.spec();
    ensure!(
        spec.sample_rate == SAMPLE_RATE
            && spec.channels == 1
            && spec.bits_per_sample == 16
            && spec.sample_format == hound::SampleFormat::Int,
        "expected 16 kHz mono signed 16-bit PCM WAV"
    );
    ensure!(
        reader.duration() as usize <= MAX_SAMPLES,
        "WAV exceeds 120 seconds"
    );
    Ok(reader
        .samples::<i16>()
        .map(|s| s.map(normalize))
        .collect::<Result<_, _>>()?)
}

pub fn source_available(name: &str) -> bool {
    Command::new("pactl")
        .args(["get-source-mute", name])
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn cue(name: &'static str) {
    std::thread::spawn(move || {
        let _ = Command::new("paplay")
            .arg("--volume=20000")
            .arg(format!("/usr/share/sounds/freedesktop/stereo/{name}.oga"))
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_little_endian_pcm_drops_only_incomplete_tail() {
        assert_eq!(
            decode(&[0, 128, 0, 0, 0, 64, 255, 127, 1]),
            [-1.0, 0.0, 0.5, 32767.0 / 32768.0]
        );
    }
}
