"""Embedded GTK frontend. One private pipe pair connects it to the Rust service."""

import datetime
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading
import wave
import gi

gi.require_version("Adw", "1")
gi.require_version("Gtk", "4.0")
from gi.repository import Adw, Gtk, Gdk, GLib, Gio

Adw.init()
GLib.set_application_name("Mimir Voice")
GLib.set_prgname("mimir-voice")
Gtk.Window.set_default_icon_name("mimir-voice")
exe = os.environ["MIMIR_EXE"]
models = Path(os.environ["MIMIR_MODEL_DIR"])
windows = {}
paste_modes = {"ctrl-v": "Ctrl+V", "ctrl-shift-v": "Ctrl+Shift+V", "clipboard": "Clipboard only"}


def send(op, **fields):
    print(json.dumps(dict(op=op, **fields)), flush=True)


def button(label, callback, style=None):
    b = Gtk.Button(label=label, valign=Gtk.Align.CENTER)
    if style:
        b.add_css_class(style)
    b.connect("clicked", lambda _: callback())
    return b


def window(name, title, width, height):
    w = Adw.Window(title=title, default_width=width, default_height=height)
    windows[name] = w

    def forget(*_):
        windows.pop(name, None)
        return False

    w.connect("close-request", forget)
    bar = Adw.HeaderBar()
    view = Adw.ToolbarView()
    view.add_top_bar(bar)
    overlay = Adw.ToastOverlay(child=view)
    w.set_content(overlay)
    w.toast = lambda message: overlay.add_toast(
        Adw.Toast(title=GLib.markup_escape_text(message), timeout=5)
    )
    w.view = view
    w.bar = bar
    return w


def group(page, title="", description=""):
    section = Adw.PreferencesGroup(title=title, description=description or None)
    page.add(section)
    return section


def choice(section, title, choices, value):
    row = Adw.ComboRow(title=title)

    def reset(items, selected):
        row.keys = list(items)
        row.set_model(Gtk.StringList.new(list(items.values())))
        row.set_selected(row.keys.index(selected) if selected in row.keys else 0)

    reset(choices, value)
    row.reset = reset
    row.value = lambda: row.keys[row.get_selected()]
    section.add(row)
    return row


def field(section, title, value):
    row = Adw.EntryRow(title=title, text=value)
    section.add(row)
    return row


def switch(section, title, value, subtitle=""):
    row = Adw.SwitchRow(title=title, active=value, subtitle=subtitle or None)
    section.add(row)
    return row


def editor(value, height=100):
    box = Gtk.TextView(
        wrap_mode=Gtk.WrapMode.WORD_CHAR,
        top_margin=12,
        bottom_margin=12,
        left_margin=14,
        right_margin=14,
    )
    buf = box.get_buffer()
    buf.set_text(value)
    scroll = Gtk.ScrolledWindow(child=box, min_content_height=height, vexpand=True)
    scroll.add_css_class("card")
    scroll.value = lambda: buf.get_text(*buf.get_bounds(), True)
    return scroll


def copy_text(text):
    Gdk.Display.get_default().get_clipboard().set(text)


def review(data):
    rescue = data["op"] == "rescue"
    name = data["op"]
    w = window(name, "Copy transcript" if rescue else "Review dictation", 510, 260)
    box = editor(data["text"], 130)
    for edge in ("top", "bottom", "start", "end"):
        getattr(box, "set_margin_" + edge)(16)
    w.view.set_content(box)
    w.bar.set_show_end_title_buttons(False)

    def accept():
        windows.pop(name, None)
        if rescue:
            copy_text(box.value())
        else:
            send("review", text=box.value())
        w.destroy()

    if not rescue:
        w.connect("close-request", lambda *_: send("review"))
    w.bar.pack_start(button("Cancel", w.close))
    submit = button(
        "Copy" if rescue else ("Append" if data["file"] else "Insert"), accept, "suggested-action"
    )
    w.bar.pack_end(submit)
    keys = Gtk.EventControllerKey()

    def key(_, code, hardware, state):
        if code == Gdk.KEY_Escape:
            w.close()
            return True
        if code == Gdk.KEY_Return and state & Gdk.ModifierType.CONTROL_MASK:
            accept()
            return True
        return False

    keys.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
    keys.connect("key-pressed", key)
    w.add_controller(keys)
    w.present()
    box.get_child().grab_focus()
    if rescue:
        w.toast(data["error"])


def history(entries):
    if "history" in windows:
        windows.pop("history").destroy()
    w = window("history", "Recent dictations", 560, 520)
    if entries:
        page = Adw.PreferencesPage()
        section = group(page, "", "Up to 50 transcripts on this computer")
        for item in entries:
            row = Adw.ActionRow(
                title=datetime.datetime.fromtimestamp(item["time"]).strftime("%d %b · %H:%M"),
                subtitle=item["text"],
                use_markup=False,
            )

            def copy(text=item["text"]):
                copy_text(text)
                w.toast("Copied")

            row.add_suffix(button("Copy", copy, "flat"))
            section.add(row)

        def clear():
            dialog = Adw.AlertDialog(
                heading="Clear recent dictations?",
                body="This deletes the saved transcripts from this computer.",
            )
            dialog.add_response("cancel", "Cancel")
            dialog.add_response("delete", "Clear")
            dialog.set_response_appearance("delete", Adw.ResponseAppearance.DESTRUCTIVE)
            dialog.connect("response", lambda _, r: send("clear") if r == "delete" else None)
            dialog.present(w)

        w.bar.pack_start(button("Clear", clear))
        w.view.set_content(page)
    else:
        w.view.set_content(
            Adw.StatusPage(
                icon_name="document-open-recent-symbolic",
                title="No saved dictations",
                description="Turn on local history in Settings to keep your last 50 transcripts.",
            )
        )
    w.present()
