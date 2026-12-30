use anyhow::{Context, Result};
use clap::ValueEnum;
use std::{env, fs, os::unix::net::UnixDatagram, path::PathBuf};

#[derive(Clone, Copy, ValueEnum)]
pub enum Control {
    Toggle,
    Start,
    Stop,
    Cancel,
    Settings,
    History,
    Pause,
    Resume,
    Quit,
}
fn path() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR missing")?)
            .join("mimir-voice.sock"),
    )
}
pub fn listen() -> Result<UnixDatagram> {
    let path = path()?;
    if path.try_exists()? {
        fs::remove_file(&path)?;
    }
    let sock = UnixDatagram::bind(path)?;
    sock.set_nonblocking(true)?;
    Ok(sock)
}
pub fn send(command: Control) -> Result<()> {
    UnixDatagram::unbound()?
        .send_to(
            command.to_possible_value().unwrap().get_name().as_bytes(),
            path()?,
        )
        .context("Open Mimir Voice first")?;
    Ok(())
}
pub fn next(sock: &UnixDatagram) -> Option<Control> {
    let mut bytes = [0u8; 32];
    let n = sock.recv(&mut bytes).ok()?;
    Control::from_str(std::str::from_utf8(&bytes[..n]).ok()?, false).ok()
}
