def settings(data):
    if "settings" in windows:
        windows["settings"].present()
        return
    cfg = data["config"]
    w = window("settings", "Mimir Voice Settings", 780, 720)
    stack = Gtk.Stack()
    w.view.set_content(stack)
    w.bar.set_title_widget(Gtk.StackSwitcher(stack=stack))
    getters = {}

    def apply():
        w.save.set_sensitive(False)
        send("apply", config={**cfg, **{k: getter() for k, getter in getters.items()}})

    w.save = button("Save", apply, "suggested-action")
    w.bar.pack_start(w.save)
    keys = Gtk.EventControllerKey()

    def shortcut_key(_, code, hardware, state):
        if code == Gdk.KEY_s and state & Gdk.ModifierType.CONTROL_MASK and w.save.get_sensitive():
            apply()
            return True
        if code == Gdk.KEY_Escape:
            w.close()
            return True
        return False

    keys.connect("key-pressed", shortcut_key)
    w.add_controller(keys)

    def page(title):
        body = Adw.PreferencesPage()
        stack.add_titled(body, title, title)
        return body

    def toggle(section, k, title, desc=""):
        getters[k] = switch(section, title, cfg[k], desc).get_active

    body = page("Dictation")
    controls = group(body, "Recording")
    shortcut = field(controls, "Shortcut", cfg["key"])
    getters["key"] = lambda: shortcut.get_text().strip()
    if data["wayland"]:
        shortcut_controls(w, controls, shortcut)
    else:
        toggle(
            controls,
            "toggle",
            "Toggle to talk",
            "Press once to start and again to finish. Otherwise hold the shortcut.",
        )
    inputs = {"": "System default"}
    try:
        for source in json.loads(
            subprocess.check_output(["pactl", "-f", "json", "list", "sources"], timeout=3)
        ):
            inputs[source["name"]] = source["description"]
    except Exception:
        pass
    if cfg["source"] not in inputs:
        inputs[cfg["source"]] = "Disconnected · " + cfg["source"]
    source = choice(controls, "Microphone", inputs, cfg["source"])
    getters["source"] = source.value
    fallback = switch(
        controls,
        "Use default if disconnected",
        cfg["fallback"],
        "Allow another input if the selected microphone disappears.",
    )
    fallback.set_visible(bool(source.value()))
    source.connect("notify::selected", lambda *_: fallback.set_visible(bool(source.value())))
    getters["fallback"] = fallback.get_active
    toggle(controls, "sounds", "Sound cues", "Play a sound on start, stop and errors.")
    engine = group(body, "Speech recognition")
    packs = {p.stem: p.stem for p in sorted(models.glob("*.tzf"))}
    if (models / "miskal-en.fry").exists() and (models / "spm-en-1024-v1.model").exists():
        packs["miskal-en"] = "Miskal English (no punctuation)"
    packs.setdefault(cfg["pack"], cfg["pack"])
    pack = choice(engine, "Model pack", packs, cfg["pack"])
    lang = choice(engine, "Language", {cfg["language"]: cfg["language"]}, cfg["language"])
    getters.update(pack=pack.value, language=lang.value)

    def refresh(*_):
        names = {
            "en": "English",
            "ru": "Russian",
            "uk": "Ukrainian",
            "es": "Spanish",
            "pt": "Portuguese",
            "it": "Italian",
            "fr": "French",
            "de": "German",
            "ta": "Tamil",
            "te": "Telugu",
            "kn": "Kannada",
            "ml": "Malayalam",
            "hi": "Hindi",
        }
        try:
            codes = languages(pack.value())
            lang.reset({c: names.get(c, c) for c in codes}, lang.value())
        except Exception as e:
            w.toast("Could not load model pack")

    pack.connect("notify::selected", refresh)
    refresh()
    system = group(body, "Preferences")
    toggle(system, "login", "Start at login")
    toggle(
        system,
        "history",
        "Save recent dictations",
        "Keep up to 50 transcripts locally. Clear them in Recent dictations.",
    )
    body = page("Text")
    processing = group(body, "Formatting")
    toggle(
        processing,
        "punctuation",
        "Spoken punctuation",
        "Say comma, full stop, new line or new paragraph in English.",
    )
    toggle(
        processing,
        "cleanup",
        "Remove filler words",
        "Remove English fillers such as um, uh and erm.",
    )
    for key, title, desc in [
        (
            "vocabulary",
            "Personal vocabulary",
            "One correction per line, for example    tiny asr = TinyASR",
        ),
        (
            "snippets",
            "Voice snippets",
            "One phrase per line, for example    insert email = me@example.com\nUse \\n for a line break.",
        ),
    ]:
        section = group(body, title, desc)
        box = editor(cfg[key])
        section.add(box)
        getters[key] = box.value
    body = page("Output")
    delivery = group(body, "Destination")
    modes = (
        paste_modes
        if not data["wayland"]
        else {
            "ctrl-v": "Direct text or Ctrl+V",
            "ctrl-shift-v": "Direct text or Ctrl+Shift+V",
            "clipboard": "Clipboard only",
        }
    )
    getters["paste"] = choice(delivery, "Paste method", modes, cfg["paste"]).value
    if data["wayland"]:
        toggle(
            delivery,
            "portal",
            "Use desktop keyboard permission",
            "On GNOME, approve once and paste the first result manually. Otherwise try wtype.",
        )
    else:
        toggle(
            delivery,
            "preserve",
            "Restore plain-text clipboard",
            "After automatic paste, unless another app has copied something.",
        )
    toggle(
        delivery,
        "review",
        "Review before inserting",
        "Edit the transcript, then press Ctrl+Enter to confirm.",
    )
    notes = group(
        body,
        "Write to a file",
        "Leave empty to paste normally. Enter a full .md or .txt path to append each dictation instead.",
    )
    path = field(notes, "Note file", cfg["file"])
    getters["file"] = lambda: os.path.expanduser(path.get_text().strip())

    def browse():
        chooser = Gtk.FileDialog(title="Choose note", initial_name="Dictation.md")

        def complete(dialog, result):
            try:
                path.set_text(dialog.save_finish(result).get_path())
            except GLib.Error:
                pass

        chooser.save(w, None, complete)

    path.add_suffix(button("Browse…", browse, "flat"))
    if not data["wayland"]:
        apps = group(
            body,
            "Application rules",
            "Match part of an X11 app class, such as Terminal or Firefox. First match wins. Plain text skips all text rules.",
        )
        rules = []

        def add_rule(rule):
            row = Adw.ExpanderRow(title=rule["app"] or "New application")
            name = Adw.EntryRow(title="Application class contains", text=rule["app"])
            name.connect(
                "changed",
                lambda e: row.set_title(GLib.markup_escape_text(e.get_text()) or "New application"),
            )
            row.add_row(name)
            mode = Adw.ComboRow(
                title="Paste method",
                model=Gtk.StringList.new(list(paste_modes.values())),
                selected=list(paste_modes).index(rule["paste"]),
            )
            row.add_row(mode)
            plain = Adw.SwitchRow(title="Plain text", active=rule["plain"])
            row.add_row(plain)
            get = lambda: dict(
                app=name.get_text(),
                paste=list(paste_modes)[mode.get_selected()],
                plain=plain.get_active(),
            )
            rules.append(get)

            def remove():
                rules.remove(get)
                apps.remove(row)

            row.add_suffix(button("Remove", remove, "flat"))
            apps.add(row)
            row.set_expanded(not rule["app"])

        for rule in cfg["rules"]:
            add_rule(rule)
        apps.set_header_suffix(
            button("Add rule", lambda: add_rule(dict(app="", paste="ctrl-shift-v", plain=False)))
        )
        getters["rules"] = lambda: [r() for r in rules]
    Comparison(w, page("Compare"), source, lang)
    w.present()


def receive(msg):
    op = msg["op"]
    if op == "settings":
        settings(msg)
    elif op == "saved" and "settings" in windows:
        w = windows["settings"]
        w.save.set_sensitive(True)
        if msg["error"]:
            w.toast(msg["error"])
        else:
            if not msg.get("portal", False):
                portal.session = None
                if portal.bus:
                    portal.bus.close()
                    portal.bus = None
            w.close()
    elif op in ("review", "rescue"):
        review(msg)
    elif op == "dismiss" and "review" in windows:
        windows.pop("review").destroy()
    elif op == "history":
        history(msg["entries"])
    elif op == "wayland":
        wayland_insert(msg)


loop = GLib.MainLoop()


def listen():
    for line in sys.stdin:
        GLib.idle_add(receive, json.loads(line))
    GLib.idle_add(loop.quit)


threading.Thread(target=listen, daemon=True).start()
loop.run()
for w in list(windows.values()):
    if w.get_title() == "Mimir Voice Settings":
        w.close()
