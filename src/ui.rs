//! GTK uses Ubuntu's system introspection bindings. Keep GUI data on private pipes.
use crate::panel::Action;
use anyhow::{Context, Result};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::Sender,
    thread,
};

pub struct Ui {
    sender: Sender<Action>,
    process: Option<(Child, ChildStdin)>,
}
impl Ui {
    pub fn new(sender: Sender<Action>) -> Self {
        Self {
            sender,
            process: None,
        }
    }
    pub fn send(&mut self, value: Value) -> Result<()> {
        if let Some((child, _)) = &mut self.process
            && child.try_wait()?.is_some()
        {
            self.process = None;
        }
        if self.process.is_none() {
            let mut child = Command::new("/usr/bin/python3")
                .arg("-I")
                .arg("-c")
                .arg(concat!(
                    include_str!("../ui/widgets.py"),
                    include_str!("../ui/models.py"),
                    include_str!("../ui/wayland.py"),
                    include_str!("../ui/main.py")
                ))
                .env("MIMIR_EXE", std::env::current_exe()?)
                .env("MIMIR_MODEL_DIR", crate::model_dir()?)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .context("Install python3-gi and gir1.2-adw-1")?;
            let sender = self.sender.clone();
            let reader = BufReader::new(child.stdout.take().unwrap());
            thread::spawn(move || {
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(message) = serde_json::from_str(&line) {
                        let _ = sender.send(Action::Ui(message));
                    }
                }
                let _ = sender.send(Action::Closed);
            });
            let input = child.stdin.take().unwrap();
            self.process = Some((child, input));
        }
        writeln!(self.process.as_mut().unwrap().1, "{value}")?;
        Ok(())
    }
}
impl Drop for Ui {
    fn drop(&mut self) {
        if let Some((mut child, input)) = self.process.take() {
            drop(input);
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}
