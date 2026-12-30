"""Private status notifier host and GTK paste targets for test-x11.sh."""
import sys
from pathlib import Path

import dbus.service
import gi
from dbus.mainloop.glib import DBusGMainLoop

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk

tmp = Path(sys.argv[1])
watcher = "org.kde.StatusNotifierWatcher"


class Watcher(dbus.service.Object):
    @dbus.service.method(watcher, in_signature="s", out_signature="")
    def RegisterStatusNotifierItem(self, name):
        (tmp / "service").write_text(str(name))

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, interface, prop):
        assert interface == watcher and prop == "IsStatusNotifierHostRegistered"
        return dbus.Boolean(True)


def pressed(window, event):
    if event.keyval == Gdk.KEY_F8:
        (tmp / "f8").touch()
    if event.keyval == Gdk.KEY_Tab and event.state & Gdk.ModifierType.CONTROL_MASK:
        tabs.next_page()
        tabs.get_nth_page(tabs.get_current_page()).grab_focus()
        (tmp / "switched").touch()
        return True
    return False


def entry(name):
    field = Gtk.Entry()
    field.connect("changed", lambda e: (tmp / name).write_text(e.get_text()))
    return field


DBusGMainLoop(set_as_default=True)
host = Watcher(dbus.service.BusName(watcher, bus=dbus.SessionBus()), "/StatusNotifierWatcher")
first, second = Gtk.Window(title="First"), Gtk.Window(title="Second")
tabs = Gtk.Notebook()
first.add(tabs)
for name in ("Original", "Next"):
    tabs.append_page(entry(name), Gtk.Label(label=name))
second.add(entry("Second"))
for window in (first, second):
    window.connect("key-press-event", pressed)
    window.show_all()
tabs.get_nth_page(0).grab_focus()
second.get_child().grab_focus()
(tmp / "ready").touch()
Gtk.main()
