use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use x11rb::{
    connection::Connection,
    protocol::{
        xkb::{self, ConnectionExt as _},
        xproto::*,
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};
use xkeysym::key;

#[derive(Clone, Copy, PartialEq, ValueEnum, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Paste {
    #[default]
    CtrlV,
    CtrlShiftV,
    Clipboard,
}

pub struct Desktop {
    pub conn: RustConnection,
    pub root: Window,
    pub trigger: Keycode,
    pub escape: Keycode,
    ignored: u16,
    modifiers: u16,
    paste_keys: Vec<Keycode>,
    restore: Option<(std::time::Instant, Window, String)>,
    selection: Atom,
    clipboard: arboard::Clipboard,
}

pub fn shortcut(name: &str) -> Result<(Keysym, u16)> {
    let lower = name.to_ascii_lowercase();
    let mut parts = lower.split('+');
    let last = parts.next_back().unwrap();
    let mut mods = 0;
    for part in parts {
        let mask = match part {
            "ctrl" => ModMask::CONTROL,
            "alt" => ModMask::M1,
            "shift" => ModMask::SHIFT,
            "super" => ModMask::M4,
            _ => bail!("unknown modifier '{part}'. Use Ctrl, Alt, Super or Shift"),
        };
        ensure!(mods & u16::from(mask) == 0, "duplicate modifier '{part}'");
        mods |= u16::from(mask);
    }
    let sym = match last {
        "space" if mods != 0 => key::space,
        _ if last.len() == 1 && last.as_bytes()[0].is_ascii_lowercase() && mods != 0 => {
            u32::from(last.as_bytes()[0])
        }
        _ => {
            let n = last
                .strip_prefix('f')
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            ensure!(
                (1..=24).contains(&n),
                "use F1–F24 or a modified key like Ctrl+Alt+Space"
            );
            key::F1 + n - 1
        }
    };
    ensure!(
        sym != key::v || ![4, 5].contains(&mods),
        "shortcut conflicts with paste"
    );
    Ok((sym, mods))
}

fn combinations(locks: u16) -> Vec<u16> {
    (0..=255).filter(|n| n & !locks == 0).collect()
}

impl Desktop {
    pub fn connect(name: &str, mode: Paste) -> Result<Self> {
        ensure!(
            std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland"),
            "global dictation requires an Xorg session. Select Ubuntu on Xorg at login"
        );
        let (sym, mods) = shortcut(name)?;
        let (conn, index) = x11rb::connect(None).context("cannot connect to X11. Check DISPLAY")?;
        let setup = conn.setup();
        let root = setup.roots[index].root;
        let first = setup.min_keycode;
        let map = conn
            .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
            .reply()?;
        let code = |sym| {
            map.keysyms
                .chunks(map.keysyms_per_keycode as usize)
                .position(|row| row[0] == sym)
                .map(|i| first + i as u8)
                .with_context(|| format!("keysym {sym:#x} missing from primary keyboard layout"))
        };
        let trigger = code(sym)?;
        let escape = code(key::Escape)?;
        let mut paste_keys = Vec::new();
        if mode != Paste::Clipboard {
            conn.xtest_get_version(2, 2)?
                .reply()
                .context("XTEST unavailable. Try --paste clipboard")?;
            paste_keys.push(code(key::Control_L)?);
            {
                paste_keys.push(code(key::Shift_L)?);
            }
            paste_keys.push(code(key::v).context("cannot locate V. Try --paste clipboard")?);
        }

        // XKB keeps auto-repeat from generating false release/press pairs.
        ensure!(
            conn.xkb_use_extension(1, 0)?.reply()?.supported,
            "XKB unavailable"
        );
        let repeat = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
        let flags = conn
            .xkb_per_client_flags(
                xkb::ID::USE_CORE_KBD.into(),
                repeat,
                repeat,
                Default::default(),
                Default::default(),
                Default::default(),
            )?
            .reply()?;
        ensure!(
            flags.value.contains(repeat),
            "XKB detectable repeat unavailable"
        );

        let mapping = conn.get_modifier_mapping()?.reply()?;
        let mut ignored = u16::from(ModMask::LOCK);
        for (i, codes) in mapping
            .keycodes
            .chunks(usize::from(mapping.keycodes_per_modifier()).max(1))
            .enumerate()
        {
            for lock in [key::Num_Lock, key::Scroll_Lock] {
                if code(lock).is_ok_and(|k| codes.contains(&k)) {
                    ignored |= 1 << i;
                }
            }
        }
        let clipboard = arboard::Clipboard::new().context("cannot open X11 clipboard")?;
        let selection = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
        let desktop = Self {
            selection,
            restore: None,
            conn,
            root,
            trigger,
            escape,
            ignored,
            modifiers: mods,
            paste_keys,
            clipboard,
        };
        desktop
            .enable()
            .with_context(|| format!("cannot grab {name}. Another app may own it. Try --key F9"))?;
        Ok(desktop)
    }

    fn grab(&self, key: Keycode, modifiers: u16) -> Result<()> {
        for lock in combinations(self.ignored) {
            if let Err(error) = self
                .conn
                .grab_key(
                    false,
                    self.root,
                    (modifiers | lock).into(),
                    key,
                    GrabMode::ASYNC,
                    GrabMode::SYNC,
                )?
                .check()
            {
                // Roll back partial registration if any lock combination conflicts.
                self.ungrab(key)?;
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn ungrab(&self, key: Keycode) -> Result<()> {
        self.conn
            .ungrab_key(key, self.root, ModMask::ANY)?
            .check()?;
        Ok(())
    }

    pub fn enable(&self) -> Result<()> {
        self.grab(self.trigger, self.modifiers)
    }

    pub fn disable(&self) -> Result<()> {
        self.ungrab(self.trigger)?;
        self.ungrab(self.escape)?;
        self.conn.ungrab_keyboard(x11rb::CURRENT_TIME)?.check()?;
        Ok(())
    }

    // Repeats of a held F8 acquire the *current* modifiers. Catch Ctrl+F8,
    // Alt+F8, etc. only during the hold, without changing X11 repeat settings.
    // Leave combinations owned by another client alone.
    pub fn catch_repeats(&self, active: bool) -> Result<()> {
        let common = ModMask::SHIFT | ModMask::CONTROL | ModMask::M1 | ModMask::M4;
        for mask in combinations(self.ignored | u16::from(common)) {
            if mask & !self.ignored == self.modifiers {
                continue;
            }
            if active {
                self.conn
                    .grab_key(
                        false,
                        self.root,
                        mask.into(),
                        self.trigger,
                        GrabMode::ASYNC,
                        GrabMode::SYNC,
                    )?
                    .ignore_error();
            } else {
                self.conn.ungrab_key(self.trigger, self.root, mask.into())?;
            }
        }
        self.conn.flush()?;
        Ok(())
    }

    pub fn watch_escape(&self, active: bool) -> Result<()> {
        if active {
            self.grab(self.escape, 0)
        } else {
            self.ungrab(self.escape)
        }
    }

    // A passive XGrabKey turns into an exclusive keyboard grab on press.
    // End that active grab immediately so other shortcuts reach their owners.
    pub fn release_keyboard(&self, time: Timestamp) -> Result<()> {
        self.conn.ungrab_keyboard(time)?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn trigger_down(&self) -> Result<bool> {
        let keys = self.conn.query_keymap()?.reply()?.keys;
        Ok(keys[usize::from(self.trigger / 8)] & (1 << (self.trigger % 8)) != 0)
    }

    pub fn focus(&self) -> Result<Window> {
        Ok(self.conn.get_input_focus()?.reply()?.focus)
    }

    pub fn class(&self, mut window: Window) -> String {
        for _ in 0..12 {
            if window <= 1 || window == self.root {
                break;
            }
            if let Some(p) = self
                .conn
                .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
                .ok()
                .and_then(|r| r.reply().ok())
                && !p.value.is_empty()
            {
                return String::from_utf8_lossy(&p.value)
                    .replace('\0', " ")
                    .trim()
                    .to_owned();
            }
            let Some(tree) = self
                .conn
                .query_tree(window)
                .ok()
                .and_then(|r| r.reply().ok())
            else {
                break;
            };
            window = tree.parent;
        }
        String::new()
    }

    pub fn restore_clipboard(&mut self) -> Result<()> {
        if self
            .restore
            .as_ref()
            .is_some_and(|r| r.0 <= std::time::Instant::now())
            && let Some((_, owner, text)) = self.restore.take()
            && self
                .conn
                .get_selection_owner(self.selection)?
                .reply()?
                .owner
                == owner
        {
            self.clipboard.set_text(text)?;
        }
        Ok(())
    }

    pub fn deliver(
        &mut self,
        text: String,
        target: Window,
        mode: Paste,
        preserve: bool,
    ) -> Result<&'static str> {
        let previous = if preserve && mode != Paste::Clipboard {
            self.clipboard
                .get_text()
                .ok()
                .filter(|t| t.len() <= 1024 * 1024)
        } else {
            None
        };
        self.restore = None;
        self.clipboard
            .set_text(text.as_str())
            .context("could not copy transcript")?;
        if mode == Paste::Clipboard || self.paste_keys.is_empty() {
            return Ok("Copied");
        }
        // arboard owns the selection on another X connection. Round-trip on
        // that connection before checking ownership or sending a paste.
        if self.clipboard.get_text()? != text {
            return Ok("Clipboard changed · skipped");
        }
        let owner = self
            .conn
            .get_selection_owner(self.selection)?
            .reply()?
            .owner;
        let mask = u16::from(self.conn.query_pointer(self.root)?.reply()?.mask);
        if mask & !self.ignored != 0 {
            return Ok("Keys held · copied only");
        }
        if target <= 1 || target == self.root || target != self.focus()? {
            return Ok("Focus changed · copied only");
        }

        // Queue the entire chord, including releases, before checking for X errors.
        let mut sent = Vec::new();
        let mut chord = self.paste_keys.clone();
        if mode == Paste::CtrlV {
            chord.remove(1);
        }
        for (kind, &code) in chord
            .iter()
            .map(|k| (KEY_PRESS_EVENT, k))
            .chain(chord.iter().rev().map(|k| (KEY_RELEASE_EVENT, k)))
        {
            sent.push(
                self.conn
                    .xtest_fake_input(kind, code, 0, self.root, 0, 0, 0)?,
            );
        }
        for request in sent {
            request.check().context("copied, but XTEST failed")?;
        }
        if let Some(value) = previous {
            self.restore = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(650),
                owner,
                value,
            ));
        }
        Ok("Paste sent")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_validation() {
        assert_eq!(shortcut("F8").unwrap(), (key::F8, 0));
        assert_eq!(shortcut("CTRL+Alt+Space").unwrap(), (key::space, 12));
        for bad in [
            "",
            "F0",
            "F25",
            "space",
            "v",
            "Ctrl+V",
            "Ctrl+Shift+v",
            "Alt+Alt+x",
        ] {
            assert!(shortcut(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lock_variations_do_not_grab_other_modifiers() {
        assert_eq!(
            combinations(2 | 16 | 128),
            [0, 2, 16, 18, 128, 130, 144, 146]
        );
    }
}
