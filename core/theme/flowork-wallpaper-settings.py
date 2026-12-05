#!/usr/bin/env python3
# =============================================================================
# 🚀 Flowork Sovereign OS — Quantum Glass Wallpaper Manager
# Ultra-Modern Frosted Glass Wallpaper Selector with Live Motion Sync
# =============================================================================

import os
import sys
import json
import time
import subprocess
import hashlib
import re
from PIL import Image
import gi
gi.require_version('Gtk', '3.0')
gi.require_version('Gdk', '3.0')
gi.require_version('GdkPixbuf', '2.0')
from gi.repository import Gtk, Gdk, GdkPixbuf, GLib

WALLPAPERS = [
    ("Flowork Desktop Blueprint", "/opt/floworkos/theme/flowork-desktop-base.png"),
    ("Flowork Quantum Wallpaper (Default)", "/opt/floworkos/theme/flowork-quantum-wallpaper.png"),
    ("Flowork Sovereign Core", "/opt/floworkos/theme/wallpaper-flowork.png"),
    ("Flowork Sovereign Identity", "/opt/floworkos/theme/wallpapers/FLOWORK.jpeg"),
    ("Flowork Aurora Dark", "/opt/floworkos/theme/wallpapers/flowork-aurora-dark.jpg"),
    ("Flowork Monolith Dark", "/opt/floworkos/theme/wallpapers/flowork-monolith-dark.jpg"),
    ("Sonoma Dark Glass", "/opt/floworkos/theme/wallpapers/Sonoma-dark.jpg"),
    ("Sonoma Light Glass", "/opt/floworkos/theme/wallpapers/Sonoma-light.jpg"),
    ("Ventura Dark Glass", "/opt/floworkos/theme/wallpapers/Ventura-dark.jpg"),
    ("Ventura Light Glass", "/opt/floworkos/theme/wallpapers/Ventura-light.jpg"),
    ("Monterey Dark Indigo", "/opt/floworkos/theme/wallpapers/Monterey-dark.jpg"),
    ("Monterey Light Breeze", "/opt/floworkos/theme/wallpapers/Monterey-light.jpg"),
    ("Monterey Morning Amber", "/opt/floworkos/theme/wallpapers/Monterey-morning.jpg"),
    ("WhiteSur Dark Obsidian", "/opt/floworkos/theme/wallpapers/WhiteSur-dark.jpg"),
    ("WhiteSur Clean Glass", "/opt/floworkos/theme/wallpapers/WhiteSur.jpg"),
    ("WhiteSur Light Glacier", "/opt/floworkos/theme/wallpapers/WhiteSur-light.jpg"),
    ("WhiteSur Morning Aurora", "/opt/floworkos/theme/wallpapers/WhiteSur-morning.jpg"),
]

def xfce_wallpaper_properties(configured_properties, xrandr_output):
    properties = [
        prop.strip()
        for prop in configured_properties
        if prop.strip().endswith("/last-image")
    ]
    if properties:
        return properties

    monitors = re.findall(r"^(\S+)\s+connected(?:\s|$)", xrandr_output, re.MULTILINE)
    return [
        f"/backdrop/screen0/monitor{monitor}/workspace0/last-image"
        for monitor in monitors
    ]


def _sync_xfce_wallpaper(file_path):
    result = subprocess.run(
        ["xfconf-query", "-c", "xfce4-desktop", "-l"],
        capture_output=True,
        text=True,
        check=False,
    )
    configured_properties = result.stdout.splitlines() if result.returncode == 0 else []
    properties = xfce_wallpaper_properties(configured_properties, "")
    if not properties:
        monitors = subprocess.run(
            ["xrandr", "--query"],
            capture_output=True,
            text=True,
            check=True,
        )
        properties = xfce_wallpaper_properties([], monitors.stdout)
    if not properties:
        raise RuntimeError("No connected display found for XFCE wallpaper settings")

    for prop in properties:
        subprocess.run(
            [
                "xfconf-query", "-c", "xfce4-desktop", "-p", prop,
                "--create", "-t", "string", "-s", file_path,
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
        )


def get_all_wallpapers():
    """Returns combined list of user wallpapers and built-in presets."""
    items = []
    seen = set()

    # 1. Custom User Wallpapers from ~/Pictures
    pics_dir = os.path.expanduser("~/Pictures")
    if os.path.isdir(pics_dir):
        for fname in sorted(os.listdir(pics_dir)):
            fpath = os.path.join(pics_dir, fname)
            if fpath in seen or not os.path.isfile(fpath):
                continue
            ext = os.path.splitext(fname)[1].lower()
            if ext in [".gif", ".png", ".jpg", ".jpeg", ".svg", ".webp"]:
                clean_name = os.path.splitext(fname)[0].replace("-", " ").replace("_", " ").title()
                prefix = "Animated " if ext == ".gif" else "Custom "
                items.append((f"{prefix}{clean_name} ({fname})", fpath))
                seen.add(fpath)

    # 2. Built-in presets
    for label, path in WALLPAPERS:
        if path not in seen and os.path.exists(path):
            items.append((label, path))
            seen.add(path)

    return items

def apply_wallpaper_file(file_path):
    if not os.path.isfile(file_path):
        return False

    # 1. Update canonical state file
    try:
        with open("/opt/floworkos/theme/current-wallpaper.path", "w") as f:
            f.write(file_path + "\n")
    except Exception:
        pass

    # 2. Update user config file (~/.config/flowork/wallpaper.conf)
    try:
        conf_dir = os.path.expanduser("~/.config/flowork")
        os.makedirs(conf_dir, exist_ok=True)
        conf_file = os.path.join(conf_dir, "wallpaper.conf")
        with open(conf_file, "w") as f:
            f.write(f"current={file_path}\n")
    except Exception:
        pass

    # 3. Update SHM file for zero-latency detection (<1ms)
    try:
        shm_data = {
            "path": file_path,
            "timestamp": time.time(),
            "applied_by": "flowork-wallpaper-settings"
        }
        with open("/dev/shm/flowork-wallpaper.json", "w") as f:
            json.dump(shm_data, f)
    except Exception:
        pass

    # 4. Update motion-config.json
    config_file = "/opt/floworkos/theme/motion-config.json"
    try:
        data = {}
        if os.path.exists(config_file):
            with open(config_file, "r") as f:
                data = json.load(f)
        data["wallpaper"] = file_path
        data["wallpaper_image"] = file_path
        with open(config_file, "w") as f:
            json.dump(data, f, indent=2)
    except Exception:
        pass

    # 5. Sync to GNOME/XFCE
    try:
        from gi.repository import Gio
        settings = Gio.Settings.new("org.gnome.desktop.background")
        settings.set_string("picture-uri", f"file://{file_path}")
        settings.set_string("picture-uri-dark", f"file://{file_path}")
    except Exception:
        pass

    try:
        from gi.repository import Gio
        settings = Gio.Settings.new("org.cinnamon.desktop.background")
        settings.set_string("picture-uri", f"file://{file_path}")
    except GLib.Error as e:
        print(f"Warning: Could not update Cinnamon wallpaper: {e}", file=sys.stderr)

    try:
        _sync_xfce_wallpaper(file_path)
    except (OSError, subprocess.SubprocessError, RuntimeError) as e:
        detail = e.stderr.strip() if isinstance(e, subprocess.CalledProcessError) and e.stderr else str(e)
        print(f"Warning: Could not persist XFCE wallpaper: {detail}", file=sys.stderr)

    # 6. Paint immediately to X11 root window as fallback
    target = file_path
    if file_path.lower().endswith(".svg"):
        cache_png = f"/run/user/{os.getuid()}/flowork_wallpaper_rendered.png"
        try:
            subprocess.run(["rsvg-convert", "-w", "1920", "-h", "1080", file_path, "-o", cache_png], check=True)
            if os.path.exists(cache_png):
                target = cache_png
        except Exception:
            pass
    elif file_path.lower().endswith(".gif"):
        cache_png = f"/run/user/{os.getuid()}/flowork_wallpaper_rendered.png"
        try:
            with Image.open(file_path) as im:
                im.seek(0)
                im.convert("RGB").save(cache_png)
            if os.path.exists(cache_png):
                target = cache_png
        except Exception:
            pass

    try:
        subprocess.run(
            ["feh", "--bg-fill", target],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
        )
    except (OSError, subprocess.SubprocessError) as e:
        detail = e.stderr.strip() if isinstance(e, subprocess.CalledProcessError) and e.stderr else str(e)
        print(f"Warning: Could not persist wallpaper with feh: {detail}", file=sys.stderr)

    # 7. Restart flowork-motion-ambient service to cycle animation seamlessly
    try:
        subprocess.run(["systemctl", "--user", "restart", "flowork-motion-ambient.service"], check=False)
    except Exception:
        pass

    return True

class WallpaperManagerWindow(Gtk.Window):
    def __init__(self):
        super().__init__(title="Flowork Wallpaper Manager")
        self.set_default_size(880, 620)
        self.set_position(Gtk.WindowPosition.CENTER)

        # Frosted glass CSS
        css = b'''
        window {
            background-color: rgba(8, 14, 24, 0.94);
            color: #f1f5f9;
        }
        .header-title {
            font-family: 'JetBrains Mono', monospace;
            font-size: 18px;
            font-weight: 800;
            color: #00f2fe;
            letter-spacing: 1px;
        }
        .header-sub {
            font-family: 'Inter', system-ui, sans-serif;
            font-size: 12px;
            color: #64748b;
        }
        .wallpaper-card {
            background: rgba(15, 23, 42, 0.7);
            border: 2px solid rgba(255, 255, 255, 0.08);
            border-radius: 12px;
            padding: 8px;
            transition: all 200ms ease;
        }
        .wallpaper-card:hover {
            border-color: rgba(0, 242, 254, 0.6);
            background: rgba(15, 23, 42, 0.95);
        }
        .wallpaper-card.active {
            border-color: #00f2fe;
            background: rgba(0, 242, 254, 0.15);
            box-shadow: 0 0 20px rgba(0, 242, 254, 0.4);
        }
        .wallpaper-title {
            color: #e2e8f0;
            font-family: 'Inter', system-ui, sans-serif;
            font-size: 12px;
            font-weight: 600;
            margin-top: 6px;
        }
        .action-btn {
            background: linear-gradient(180deg, rgba(0, 242, 254, 0.25) 0%, rgba(13, 22, 38, 0.8) 100%);
            border: 1px solid #00f2fe;
            border-radius: 10px;
            color: #ffffff;
            font-family: 'JetBrains Mono', monospace;
            font-size: 12px;
            font-weight: 700;
            padding: 8px 16px;
        }
        .action-btn:hover {
            background: #00f2fe;
            color: #030712;
            box-shadow: 0 0 16px rgba(0, 242, 254, 0.6);
        }
        '''
        provider = Gtk.CssProvider()
        provider.load_from_data(css)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
        )

        main_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        main_box.set_margin_left(16)
        main_box.set_margin_right(16)
        main_box.set_margin_top(16)
        main_box.set_margin_bottom(16)
        self.add(main_box)

        # Header Bar
        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        vbox_titles = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        title_lbl = Gtk.Label(label="[ 🖼️ ]  FLOWORK WALLPAPER MANAGER")
        title_lbl.set_xalign(0)
        title_lbl.get_style_context().add_class('header-title')
        sub_lbl = Gtk.Label(label="Click any wallpaper to apply live • Supports Animated GIF & High-Res Vector")
        sub_lbl.set_xalign(0)
        sub_lbl.get_style_context().add_class('header-sub')
        vbox_titles.pack_start(title_lbl, False, False, 0)
        vbox_titles.pack_start(sub_lbl, False, False, 0)
        header.pack_start(vbox_titles, True, True, 0)

        # Custom Browse Button
        browse_btn = Gtk.Button(label="+ Choose Image / GIF ...")
        browse_btn.get_style_context().add_class('action-btn')
        browse_btn.connect("clicked", self._on_browse_clicked)
        header.pack_end(browse_btn, False, False, 0)

        main_box.pack_start(header, False, False, 0)

        # Scrolled Grid
        scroller = Gtk.ScrolledWindow()
        scroller.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        main_box.pack_start(scroller, True, True, 0)

        self.grid = Gtk.Grid()
        self.grid.set_column_spacing(14)
        self.grid.set_row_spacing(14)
        self.grid.set_halign(Gtk.Align.CENTER)
        scroller.add(self.grid)

        self.cards = {}
        self._populate_grid()

        self.connect("destroy", Gtk.main_quit)

    def _get_active_wallpaper(self):
        # 1. Check user config file first
        conf_file = os.path.expanduser("~/.config/flowork/wallpaper.conf")
        if os.path.exists(conf_file):
            try:
                with open(conf_file, "r") as f:
                    for line in f:
                        if line.startswith("current="):
                            return line.strip().split("=", 1)[1]
            except Exception:
                pass

        # 2. Check canonical path
        if os.path.exists("/opt/floworkos/theme/current-wallpaper.path"):
            try:
                with open("/opt/floworkos/theme/current-wallpaper.path", "r") as f:
                    return f.read().strip()
            except Exception:
                pass

        # 3. Check theme json
        if os.path.exists("/opt/floworkos/theme/current-theme.json"):
            try:
                with open("/opt/floworkos/theme/current-theme.json", "r") as f:
                    return json.load(f).get("wallpaper", "")
            except Exception:
                pass

        return ""

    def _populate_grid(self):
        current_wp = self._get_active_wallpaper()
        all_wallpapers = get_all_wallpapers()

        col = 0
        row = 0
        for name, path in all_wallpapers:
            card = self._create_card(name, path)
            self.cards[path] = card
            if os.path.abspath(path) == os.path.abspath(current_wp):
                card.get_style_context().add_class('active')
            self.grid.attach(card, col, row, 1, 1)
            col += 1
            if col >= 3:
                col = 0
                row += 1

    def _create_card(self, name, path):
        btn = Gtk.Button()
        btn.get_style_context().add_class('wallpaper-card')
        btn.connect("clicked", lambda w, p=path: self._on_select(p))

        vbox = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        btn.add(vbox)

        # Thumbnail creation
        thumb_path = path
        if path.lower().endswith(".svg"):
            cache_thumb = f"/tmp/thumb_{abs(hash(path))}.png"
            if not os.path.exists(cache_thumb):
                try:
                    subprocess.run(["rsvg-convert", "-w", "240", "-h", "135", path, "-o", cache_thumb], check=True)
                except Exception:
                    pass
            if os.path.exists(cache_thumb):
                thumb_path = cache_thumb
        elif path.lower().endswith(".gif"):
            h = hashlib.md5(path.encode()).hexdigest()[:12]
            cache_thumb = f"/tmp/thumb_{h}.png"
            if not os.path.exists(cache_thumb):
                try:
                    with Image.open(path) as im:
                        im.seek(0)
                        im.convert("RGB").save(cache_thumb)
                except Exception:
                    pass
            if os.path.exists(cache_thumb):
                thumb_path = cache_thumb

        try:
            pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(thumb_path, 240, 135, False)
            img = Gtk.Image.new_from_pixbuf(pixbuf)
        except Exception:
            img = Gtk.Image.new_from_icon_name("preferences-desktop-wallpaper", Gtk.IconSize.DIALOG)

        vbox.pack_start(img, False, False, 0)

        lbl = Gtk.Label(label=name)
        lbl.get_style_context().add_class('wallpaper-title')
        vbox.pack_start(lbl, False, False, 0)

        return btn

    def _on_select(self, path):
        apply_wallpaper_file(path)
        for p, card in self.cards.items():
            if os.path.abspath(p) == os.path.abspath(path):
                card.get_style_context().add_class('active')
            else:
                card.get_style_context().remove_class('active')

    def _on_browse_clicked(self, widget):
        dialog = Gtk.FileChooserDialog(
            title="Select Custom Wallpaper or Animation",
            parent=self,
            action=Gtk.FileChooserAction.OPEN
        )
        dialog.add_buttons(
            Gtk.STOCK_CANCEL, Gtk.ResponseType.CANCEL,
            Gtk.STOCK_OPEN, Gtk.ResponseType.OK
        )

        pictures_dir = os.path.expanduser("~/Pictures")
        if os.path.isdir(pictures_dir):
            dialog.set_current_folder(pictures_dir)

        filter_img = Gtk.FileFilter()
        filter_img.set_name("All Supported Media (*.gif, *.png, *.jpg, *.jpeg, *.svg, *.webp)")
        filter_img.add_pattern("*.gif")
        filter_img.add_pattern("*.png")
        filter_img.add_pattern("*.jpg")
        filter_img.add_pattern("*.jpeg")
        filter_img.add_pattern("*.svg")
        filter_img.add_pattern("*.webp")
        dialog.add_filter(filter_img)

        response = dialog.run()
        if response == Gtk.ResponseType.OK:
            chosen = dialog.get_filename()
            dialog.destroy()
            if chosen and os.path.isfile(chosen):
                apply_wallpaper_file(chosen)
                # If not in cards, add it and reload grid
                if chosen not in self.cards:
                    # Rebuild grid
                    for child in self.grid.get_children():
                        self.grid.remove(child)
                    self.cards.clear()
                    self._populate_grid()
                    self.show_all()
                else:
                    for p, card in self.cards.items():
                        if os.path.abspath(p) == os.path.abspath(chosen):
                            card.get_style_context().add_class('active')
                        else:
                            card.get_style_context().remove_class('active')
        else:
            dialog.destroy()

def main():
    win = WallpaperManagerWindow()
    win.show_all()
    Gtk.main()

if __name__ == '__main__':
    main()
