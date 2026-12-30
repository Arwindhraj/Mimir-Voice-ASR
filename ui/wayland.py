def shortcut_controls(w, section, key):
    schema = "org.gnome.settings-daemon.plugins.media-keys"
    path = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/mimir-voice/"
    if "GNOME" not in os.getenv("XDG_CURRENT_DESKTOP", ""):
        section.set_description(
            "Bind mimir-voice --control toggle in your compositor’s shortcut settings."
        )
        return
    settings = Gio.Settings.new(schema)
    binding = Gio.Settings.new_with_path(schema + ".custom-keybinding", path)
    prop = "custom-keybindings"
    row = Adw.ActionRow(
        title="GNOME shortcut", subtitle="Uses toggle mode while Mimir Voice is running."
    )

    def refresh():
        current = binding.get_string("binding") if path in settings.get_strv(prop) else ""
        row.set_subtitle(
            f"Toggle with {current}" if current else "Assign the key above to toggle dictation."
        )
        remove.set_visible(bool(current))

    def change(delete=False):
        paths = list(settings.get_strv(prop))
        if delete:
            settings.set_strv(prop, [p for p in paths if p != path])
            for name in ("binding", "command", "name"):
                binding.reset(name)
        else:
            parts = key.get_text().strip().split("+")
            accelerator = "".join("<" + p + ">" for p in parts[:-1]) + parts[-1]
            valid, code, mods = Gtk.accelerator_parse(accelerator)
            if (
                not valid
                or not Gtk.accelerator_valid(code, mods)
                or (not mods and not re.fullmatch("F([1-9]|1[0-9]|2[0-4])", parts[-1], re.I))
            ):
                w.toast("Use a function key or a shortcut such as Ctrl+Alt+Space.")
                return
            binding.set_string("name", "Mimir Voice")
            binding.set_string("command", GLib.shell_quote(exe) + " --control toggle")
            binding.set_string("binding", Gtk.accelerator_name(code, mods))
            if path not in paths:
                settings.set_strv(prop, paths + [path])
        Gio.Settings.sync()
        refresh()

    remove = button("Remove", lambda: change(True), "flat")
    row.add_suffix(remove)
    row.add_suffix(button("Assign", change))
    section.add(row)
    refresh()


# Wayland desktops reserve keyboard injection for the compositor. Ask for
# keyboard permission only when explicitly enabled, never for screen access.
class Portal:
    def __init__(self):
        self.session = None
        self.bus = None

    def paste(self, mode):
        import dbus
        from dbus.mainloop.glib import DBusGMainLoop

        if self.session:
            self.keys(mode)
            return
        self.bus = dbus.SessionBus(private=True, mainloop=DBusGMainLoop())
        service = "org.freedesktop.portal.Desktop"
        obj = self.bus.get_object(service, "/org/freedesktop/portal/desktop")
        self.api = dbus.Interface(obj, "org.freedesktop.portal.RemoteDesktop")

        def request(method, args, options, callback):
            token = "mimir" + os.urandom(8).hex()
            sender = self.bus.get_unique_name()[1:].replace(".", "_")
            path = f"/org/freedesktop/portal/desktop/request/{sender}/{token}"

            def response(code, data):
                match.remove()
                if code:
                    send("copied")
                    return
                try:
                    callback(data)
                except Exception:
                    self.session = None
                    send("copied")

            match = self.bus.add_signal_receiver(
                response, "Response", "org.freedesktop.portal.Request", bus_name=service, path=path
            )
            options["handle_token"] = token
            method(*args, dbus.Dictionary(options, signature="sv"))

        def created(data):
            session = dbus.ObjectPath(data["session_handle"])

            def ready(data):
                if not int(data.get("devices", 0)) & 1:
                    send("copied")
                    return
                self.session = session
                self.bus.add_signal_receiver(
                    lambda *_: setattr(self, "session", None),
                    "Closed",
                    "org.freedesktop.portal.Session",
                    bus_name=service,
                    path=session,
                )
                # The consent dialog temporarily changed focus. Only paste on later turns.
                send("copied")

            request(
                self.api.SelectDevices,
                [session],
                {"types": dbus.UInt32(1)},
                lambda _: request(self.api.Start, [session, ""], {}, ready),
            )

        request(
            self.api.CreateSession,
            [],
            {"session_handle_token": "mimir" + os.urandom(8).hex()},
            created,
        )

    def keys(self, mode):
        chord = [0xFFE3] + ([0xFFE1] if mode == "ctrl-shift-v" else []) + [ord("v")]
        down = []
        try:
            for key in chord:
                self.api.NotifyKeyboardKeysym(self.session, {}, key, 1)
                down.append(key)
        finally:
            for key in reversed(down):
                self.api.NotifyKeyboardKeysym(self.session, {}, key, 0)


portal = Portal()


def wayland_insert(data):
    mode = data["paste"]
    if mode != "clipboard" and not data["portal"] and not re.search(r"[\r\n\t]", data["text"]):
        # wlroots virtual keyboard supports direct Unicode input. Never type a
        # newline as Return, which might execute a shell command or send a form.
        try:
            subprocess.run(
                ["wtype", "-"],
                input=data["text"].encode(),
                stdout=subprocess.DEVNULL,
                timeout=15,
                check=True,
            )
            return
        except (OSError, subprocess.SubprocessError):
            pass
    try:
        subprocess.run(
            ["wl-copy", "--type", "text/plain;charset=utf-8"],
            input=data["text"].encode(),
            stdout=subprocess.DEVNULL,
            timeout=3,
            check=True,
        )
    except (OSError, subprocess.SubprocessError):
        review(
            dict(
                op="rescue",
                text=data["text"],
                error="Clipboard unavailable. Use Copy or install wl-clipboard.",
            )
        )
        return
    if mode == "clipboard" or not data["portal"]:
        send("copied")
        return
    try:
        portal.paste(mode)
    except Exception:
        portal.session = None
        send("copied")
