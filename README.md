# Mimir Voice

<p align="center"><img src="assets/mimir-voice.png" alt="Mimir Voice logo" width="160"></p>

Mimir Voice is an unofficial, local-first desktop dictation app for Ubuntu. Hold a shortcut, speak, and insert the transcription into your focused application using TinyASR. Its Mimir-inspired artwork is fan art and the project is not affiliated with God of War or its creators.

## Get started

Clone the repository, install a [Rust toolchain](https://www.rust-lang.org/tools/install), then follow the [Ubuntu installation](#ubuntu-installation) steps below:

```bash
git clone https://github.com/Arwindhraj/Mimir-Voice-ASR.git
cd Mimir-Voice-ASR
```

The app targets Ubuntu 24.04 or newer with a graphical desktop and PulseAudio or PipeWire-Pulse. See the Wayland section for desktop-specific setup. No API key is needed for local transcription.

Search for **Mimir Voice** in Ubuntu Activities. Click the Mimir icon in the top panel for **Settings**, **Recent dictations**, **Pause dictation**, **Resume dictation** or **Quit Mimir Voice**. Opening the launcher again brings up Settings.

On Xorg, focus a text field and hold **F8**. Speak when **Listening** and the microphone meter appear. Switch tabs or windows while speaking if needed. Release the other modifiers, then release F8 in the destination field. Keep that field focused through **Transcribing**. Escape cancels a recording. On some laptops use Fn+F8.

The service keeps [TinyASR](https://github.com/dkaraush/tinyasr) on the CPU. It records only on request. The default is English, hold-to-talk, the current system input, automatic Ctrl+V and best-effort plain-text clipboard restoration. History, note files, startup at login, sounds, text processing, review and switching to another microphone if a named one disconnects are off initially.

## Settings

Select **Save** or press **Ctrl+S** to apply changes while idle. Escape closes Settings without saving. The GNOME Wayland shortcut has separate Assign and Remove actions.

### Dictation

- Enter a function key from F1 through F24, or use modifiers with a letter, function key or Space, such as `Ctrl+Alt+Space`. Choose an unused key. Turn on **Toggle to talk** for one press to start and a second to finish. The panel's Start and Finish actions work in either mode.
- Pause cancels current dictation, discards pending output and releases the X11 shortcut. Resume reacquires it. Pausing keeps the models loaded. If the shortcut is busy, free it or choose another.
- **System default** selects the current input at each start. Select a specific microphone to pin it. Monitor sources capture speaker output. If the stream exits or stalls, Mimir tries once to reconnect and retains the samples already captured. Audio during the interruption can be lost. For a missing named source, **Use default if disconnected** permits switching to the system input. Otherwise reconnect the device or change the input and start again. The sound server can also move streams independently. Reopen Settings to refresh the device list.
- Choose an installed model pack and one of its languages. The optional sound cues use the system sound theme. **Start at login** installs a user-only autostart entry. Switch it off to remove that entry.
- **Save recent dictations** keeps up to 50 final texts locally, including approved edits. Open Recent dictations to copy or clear them. Turning history off stops new entries. Use **Clear** to delete existing entries. Cancelled dictations are excluded.

### Text

Miskal English is an optional CPU model: run `./scripts/setup-miskal.sh`, restart Mimir Voice, and select **Miskal English** under Settings → Dictation → Model pack. Its output is lowercase and has no automatic punctuation. Select an installed TinyASR pack to switch back. Compare both on the same recording using Settings → Compare.

Spoken punctuation recognizes English phrases including “comma”, “period”, “full stop”, “question mark”, “exclamation mark”, “colon”, “semicolon”, “new line” and “new paragraph”. Text cleanup removes common English fillers such as “um” and “uh”. These are literal rules and can change intended words.

**Personal vocabulary** corrects recognized text after decoding. The pinned TinyASR version does not expose a vocabulary-bias API. Use one case-insensitive correction per line, with the spelling TinyASR actually produces on the left.

```text
tiny asr = TinyASR
pie torch = PyTorch
```

**Voice snippets** expand phrases after corrections. Use a literal `\n` for a line break.

```text
insert my email = me@example.com
sign off = Best regards,\nAlex
```

### Output

- Choose Ctrl+V, Ctrl+Shift+V or clipboard only. **Review before inserting** opens an editable transcript. Press **Ctrl+Enter** to approve or **Escape** to discard. If the original X11 window does not regain focus after review, the edited text stays on the clipboard.
- Enter or browse to a full `.md` or `.txt` path to append one transcript per line instead of pasting. The parent folder must exist. Clear the field to resume normal insertion. Notes remain until you delete them, independently of history. If writing fails, a copy window offers the text.
- Under **Application rules** on X11, enter part of the target's window class, for example `Terminal` with Ctrl+Shift+V. Run `xprop WM_CLASS` and click the target window to find its class. First match wins, ignoring case. Plain text skips cleanup, punctuation, corrections and snippets. Common terminal classes receive a single line. Review commands before submitting.
- X11 checks focus when recording ends and again before automatic paste. A changed window, held modifiers or mouse buttons cause copy-only delivery. X11 cannot identify a different tab or field within the same window. **Paste sent** confirms the keystrokes were sent. Apps can reject them.
- With restoration on, automatic X11 paste temporarily places the transcript on the clipboard, then restores previous plain text up to 1 MiB after about 650 ms if Mimir still owns the selection. Rich formatting, images and non-text data are not restored. Clipboard-only delivery and focus fallback leave the transcript available. Slow paste consumers may need restoration turned off. Other apps and clipboard managers can read or retain clipboard contents.

### Compare

Select your language on Dictation. On Compare, record a sample up to 30 seconds using the selected microphone. Enter exactly what you said, then choose **Compare models**. Each installed pack supporting that language processes the same sample. The results show raw text, decode seconds, speed relative to sample duration and word error rate. Model loading and text rules are excluded. Lower word error is better. Without reference words only timing and transcripts are available. Word comparison ignores case and punctuation and is most useful for space-separated languages.

The comparison sample uses a private temporary directory under `$XDG_RUNTIME_DIR` and is cleaned up on normal Settings close. It never enters history. Explicit comparison recording is independent of the dictation shortcut. Stop that sample or close Settings to end it.

## Ubuntu installation

### Install a downloaded package

On Ubuntu 24.04 x86-64, download `mimir-voice_0.2.0_amd64.deb` and install it from the folder containing the file:

```bash
sudo apt install ./mimir-voice_0.2.0_amd64.deb
```

Search for **Mimir Voice** in Activities. The package includes the English/Russian/Ukrainian model and copies it to your user data directory the first time you launch it. The initial launch needs enough free disk space for the model. Additional packs can be installed with `mimir-voice-setup-models PACK`, for example `mimir-voice-setup-models ta-te-kn-ml`. The package does not require Rust on the target machine. To uninstall, run `sudo apt remove mimir-voice`; personal settings and models remain in your home directory.

For maintainers, `./scripts/build-deb.sh` builds the package on Ubuntu 24.04 amd64; it requires Rust, the source-build dependencies below, `dpkg-deb`, and network access to download the pinned model. The result is placed in `dist/`.

### Build from source

Use a recent stable Rust toolchain (tested with Rust 1.96) on Ubuntu 24.04. The Rust binary embeds a GTK 4 and libadwaita frontend run with Ubuntu's system Python bindings. PulseAudio or PipeWire-Pulse supplies the audio stream. Ubuntu AppIndicators must be enabled to use the panel launcher.

```bash
sudo apt install build-essential pkg-config libcairo2-dev pulseaudio-utils curl gzip desktop-file-utils libnotify-bin python3-gi gir1.2-adw-1 python3-dbus sound-theme-freedesktop
./scripts/setup-models.sh
./scripts/setup-models.sh en-es-it-pt  # optional second English model
./scripts/install.sh
~/.local/bin/mimir-voice --check
```

The check tests the recorder, selected source mute state, models and X11 key availability without capturing audio. Quit or pause a running instance before checking the same X11 key. Rerun the installer after source changes, then quit and reopen Mimir Voice. The installer copies the executable to `~/.local/bin` and installs the launcher and generated icon under `$XDG_DATA_HOME`.

The [Rust crate](https://crates.io/crates/tinyasr/0.1.0) is pinned to 0.1.0. Setup downloads the English/Russian/Ukrainian pack and Silero voice detector by default. Other [model packs](https://github.com/dkaraush/tinyasr/tree/fd0f28d69037f8910ae432377334c790bdc21016/models) use the filename without `.tzf.gz`. For Tamil, run `./scripts/setup-models.sh ta-te-kn-ml`, reopen Settings and choose that pack and language. Setup uses a pinned HTTPS revision and gzip integrity checks. The default pack and Silero also have SHA-256 checks.

### Local data

Normal dictation uses 16 kHz mono PCM. Long recordings are transcribed in 30-second segments in the background and combined after you finish. It does not upload audio or transcripts. Settings and optional history are local, unencrypted, user-only files. Avoid storing secrets in snippets or notes. Default paths follow XDG overrides.

- `~/.config/mimir-voice/settings.json` holds preferences and text rules.
- `~/.local/state/mimir-voice/history.json` holds optional recent text.
- `~/.local/share/mimir-voice/` holds models. Set `MIMIR_MODEL_DIR` for both setup and runtime to override it.
- `~/.config/autostart/mimir-voice.desktop` exists only with login startup enabled.
- `$XDG_RUNTIME_DIR/mimir-voice.sock` accepts local control commands from the same user.

## Wayland

Wayland uses compositor shortcuts and native output, independent of X11 grabs. Install `wl-clipboard` for clipboard output. On desktops without a panel host, run `~/.local/bin/mimir-voice` in a terminal and use the control commands below.

- **GNOME** — In Dictation, enter a key and choose **Assign** to create a Mimir-only GNOME custom toggle shortcut. Choose **Remove** before switching back to Xorg so the GNOME binding does not compete with X11. GNOME keyboard settings can also remove it. The binding calls the running app and stays assigned while paused.
- **GNOME insertion** — Choose Clipboard only for manual paste, or enable **Use desktop keyboard permission** to request keyboard input through the [Remote Desktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html). No screen capture is requested. The first result stays on the clipboard while you approve. Later results use the approved shortcut. If permission is denied or unavailable, paste manually. Turning the option off and saving closes the session.
- **Sway and compatible compositors** — Install `wtype` for direct single-line typing. Bind `bindsym F8 exec ~/.local/bin/mimir-voice --control toggle` in the compositor. For hold mode use separate press and release bindings to `--control start` and `--control stop` with key repeat disabled. Multiline output falls back to the clipboard. If clipboard tooling is unavailable, Mimir offers a manual Copy window.
- Wayland cannot use the X11 focus guard, application rules or clipboard restoration. Keep the destination focused and use review or clipboard only for sensitive text. The portal paste path flattens line breaks. The panel shows the level while recording on hosts that support AppIndicator labels.

## Commands and verification

```bash
~/.local/bin/mimir-voice --control settings
~/.local/bin/mimir-voice --control history
~/.local/bin/mimir-voice --control pause
~/.local/bin/mimir-voice --control resume
~/.local/bin/mimir-voice --help
```

For a standalone terminal run, quit the panel instance first. CLI overrides include `--key F9`, `--toggle`, `--source NAME`, `--pack en-es-it-pt --language en` and `--paste ctrl-shift-v`. Use `pactl list short sources` to list input names. Settings saved from a customized run include the current overrides.

For a microphone-free test, supply a 16 kHz mono PCM16 WAV of up to 120 seconds. These commands print the result to stdout without connecting to the desktop.

```bash
ffmpeg -i input.wav -ar 16000 -ac 1 -c:a pcm_s16le speech.wav
~/.local/bin/mimir-voice --wav speech.wav --benchmark
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The desktop tests use private D-Bus, display and PipeWire sessions, WirePlumber 0.4 policy routing, prerecorded ALSA speech and real recognition. They do not exercise a physical microphone. The X11 test covers paste, clipboard restoration, app controls, focus, review, history, saving settings, shortcut changes, autostart registration, recorder interruption and note output. The headless Sway test covers a compositor shortcut and insertion into a native Wayland GTK field. It does not test GNOME portal consent.

```bash
sudo apt install xvfb xauth xdotool xclip dbus-daemon gir1.2-gtk-3.0 alsa-utils
./scripts/test-x11.sh
sudo apt install sway wl-clipboard wtype
./scripts/test-wayland.sh
```
