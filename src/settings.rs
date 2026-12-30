use crate::desktop::Paste;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Settings {
    pub key: String,
    pub source: String,
    pub pack: String,
    pub language: String,
    pub paste: Paste,
    pub toggle: bool,
    pub preserve: bool,
    pub history: bool,
    pub login: bool,
    pub sounds: bool,
    pub punctuation: bool,
    pub cleanup: bool,
    pub review: bool,
    pub vocabulary: String,
    pub snippets: String,
    pub rules: Vec<Rule>,
    pub file: String,
    pub portal: bool,
    pub fallback: bool,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Rule {
    pub app: String,
    pub paste: Paste,
    pub plain: bool,
}

fn base(key: &str, default: &str) -> PathBuf {
    env::var_os(key)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").expect("HOME")).join(default))
}

fn config() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("mimir-voice/settings.json")
}
fn journal() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state").join("mimir-voice/history.json")
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = f.write_all(bytes).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    Ok(result?)
}

impl Settings {
    pub fn load() -> Result<Self> {
        if !config().try_exists()? {
            return Ok(Self {
                key: "F8".into(),
                language: "en".into(),
                pack: "en-ru-uk".into(),
                preserve: true,
                ..Default::default()
            });
        }
        serde_json::from_slice(&fs::read(config())?).context("Invalid Mimir Voice settings")
    }
    pub fn validate(&self) -> Result<()> {
        crate::desktop::shortcut(&self.key)?;
        for line in self
            .snippets
            .lines()
            .chain(self.vocabulary.lines())
            .filter(|s| !s.trim().is_empty())
        {
            ensure!(
                line.split_once('=')
                    .is_some_and(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty()),
                "Use one spoken phrase = replacement per line"
            );
        }
        ensure!(
            self.rules.iter().all(|r| !r.app.trim().is_empty()),
            "Enter an application name for each rule"
        );
        if !self.file.is_empty() {
            let path = Path::new(&self.file);
            ensure!(
                path.is_absolute()
                    && matches!(
                        path.extension().and_then(|e| e.to_str()),
                        Some("md" | "txt")
                    )
                    && path.parent().is_some_and(Path::is_dir)
                    && (!path.exists() || path.is_file()),
                "Choose a full .md or .txt path in an existing folder"
            );
        }
        Ok(())
    }
    pub fn save(&self) -> Result<()> {
        let login = base("XDG_CONFIG_HOME", ".config").join("autostart/mimir-voice.desktop");
        if self.login {
            let entry =
                base("XDG_DATA_HOME", ".local/share").join("applications/mimir-voice.desktop");
            let mut contents = fs::read_to_string(entry)
                .context("Install the launcher before enabling login startup")?;
            contents.push_str("\nX-GNOME-Autostart-Delay=5\n");
            write_private(&login, contents.as_bytes())?;
        } else if login.try_exists()? {
            fs::remove_file(login)?;
        }
        write_private(&config(), &serde_json::to_vec_pretty(self)?)
    }
    pub fn backend_paste(&self) -> Paste {
        if self.rules.iter().any(|r| r.paste != Paste::Clipboard) {
            Paste::CtrlV
        } else {
            self.paste
        }
    }
    pub fn profile(&self, class: &str) -> (Paste, bool) {
        self.rules
            .iter()
            .find(|r| class.to_lowercase().contains(&r.app.trim().to_lowercase()))
            .map_or((self.paste, false), |r| (r.paste, r.plain))
    }
    pub fn append(&self, text: &str) -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(&self.file)?;
        writeln!(file, "{text}")?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub struct Entry {
    time: u64,
    text: String,
}
pub fn history() -> Result<Vec<Entry>> {
    if !journal().try_exists()? {
        return Ok(vec![]);
    }
    Ok(serde_json::from_slice(&fs::read(journal())?)?)
}
pub fn remember(text: String) -> Result<()> {
    let mut entries = history()?;
    entries.insert(
        0,
        Entry {
            time: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_secs(),
            text,
        },
    );
    entries.truncate(50);
    write_private(&journal(), &serde_json::to_vec(&entries)?)
}
pub fn clear() -> Result<()> {
    if journal().try_exists()? {
        fs::remove_file(journal())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_rules_use_the_first_case_insensitive_match() {
        let mut s = Settings::default();
        s.rules.push(Rule {
            app: "terminal".into(),
            plain: true,
            paste: Paste::CtrlShiftV,
        });
        s.rules.push(Rule {
            app: "Gnome".into(),
            plain: false,
            paste: Paste::Clipboard,
        });
        assert!(matches!(
            s.profile("gnome-terminal-server Gnome-terminal"),
            (Paste::CtrlShiftV, true)
        ));
        assert!(matches!(s.profile("firefox"), (Paste::CtrlV, false)));
    }
    #[test]
    fn invalid_replacements_and_note_paths_are_rejected() {
        let mut s = Settings {
            key: "F8".into(),
            vocabulary: "missing replacement".into(),
            ..Default::default()
        };
        assert!(s.validate().is_err());
        s.vocabulary.clear();
        s.file = "relative.md".into();
        assert!(s.validate().is_err());
        s.file = "/tmp/mimir-test.md".into();
        assert!(s.validate().is_ok());
    }
}
