# Installing prism-lock

prism-lock is a lock screen for Wayland compositors that support `ext-session-lock-v1`: Sway,
Hyprland, niri, MangoWM, river, labwc, Wayfire and others. GNOME and KDE Plasma use their own
lock screens and are not supported.

## 1. Build dependencies

You need a Rust toolchain (1.82 or newer, from your distribution or [rustup](https://rustup.rs)),
`pkg-config`, and the development files of cairo, pango, gdk-pixbuf, GTK 3 (only its gdk part is
used), libxkbcommon and PAM.

Arch Linux:

```
sudo pacman -S --needed rust pkgconf cairo pango gdk-pixbuf2 gtk3 libxkbcommon pam
```

Debian / Ubuntu:

```
sudo apt install cargo pkg-config libcairo2-dev libpango1.0-dev libgdk-pixbuf-2.0-dev \
    libgtk-3-dev libxkbcommon-dev libpam0g-dev
```

Fedora:

```
sudo dnf install cargo pkgconf-pkg-config cairo-devel pango-devel gdk-pixbuf2-devel \
    gtk3-devel libxkbcommon-devel pam-devel
```

## 2. Fonts

The text uses **Inter** (change it with `font` in the configuration). The password masks use
**CaskaydiaCove Nerd Font** when it is installed and plain dots otherwise.

| Distribution  | Inter              | CaskaydiaCove Nerd Font (optional)                |
|---------------|--------------------|---------------------------------------------------|
| Arch Linux    | `inter-font`       | `ttf-cascadia-code-nerd`                          |
| Debian/Ubuntu | `fonts-inter`      | from [nerdfonts.com](https://www.nerdfonts.com)   |
| Fedora        | `rsms-inter-fonts` | from [nerdfonts.com](https://www.nerdfonts.com)   |

## 3. Build and install

```
git clone https://github.com/Hellcat5011/prism-lock.git
cd prism-lock
cargo build --release
```

For your user only:

```
install -Dm755 target/release/prism-lock ~/.local/bin/prism-lock
```

(make sure `~/.local/bin` is on your `PATH`), or for every user:

```
sudo install -Dm755 target/release/prism-lock /usr/local/bin/prism-lock
```

## 4. PAM service (recommended)

prism-lock checks your password through PAM. It uses the service `prism-lock` when
`/etc/pam.d/prism-lock` exists and falls back to `login` otherwise. Installing its own service
keeps the lock screen independent of changes to `login`:

```
sudo install -Dm644 deploy/prism-lock.pam /etc/pam.d/prism-lock
```

Check that your password is accepted, without locking anything:

```
prism-lock --check-auth
```

If it says FAILED although the password is right, look at `journalctl -b | grep -i pam`.

## 5. Configuration

prism-lock reads `~/.config/prism-lock/config.toml` (or `$XDG_CONFIG_HOME/prism-lock/config.toml`).
It works without one. To start from the commented sample ([config.example.toml](config.example.toml)):

```
mkdir -p ~/.config/prism-lock
cp docs/config.example.toml ~/.config/prism-lock/config.toml
prism-lock --check-config
```

`prism-lock --print-config` prints the same sample. A configuration with mistakes never stops
the screen from locking: the problems are printed to stderr and the defaults are used.

To see a design before locking with it:

```
prism-lock --theme tide --render 1920x1080 /tmp/tide.png
```

## 6. Hook it up to your compositor

Lock with a key and when idle or going to sleep. Use `prism-lock -f` where the caller has to wait
until the screen is locked (sleep): it returns once the lock is in place and keeps running in the
background.

**swayidle** (Sway, river, niri, MangoWM, ...):

```
swayidle -w \
    timeout 300 'prism-lock -f' \
    before-sleep 'prism-lock -f'
```

**hypridle** (`~/.config/hypr/hypridle.conf`):

```
general {
    lock_cmd = pidof prism-lock || prism-lock
    before_sleep_cmd = loginctl lock-session
}

listener {
    timeout = 300
    on-timeout = loginctl lock-session
}
```

Key bindings:

| Compositor | Binding                                         |
|------------|-------------------------------------------------|
| Sway       | `bindsym $mod+Escape exec prism-lock`           |
| Hyprland   | `bind = SUPER, Escape, exec, prism-lock`        |
| niri       | `Mod+Escape { spawn "prism-lock"; }`            |
| MangoWM    | `bind=SUPER,Escape,spawn,prism-lock`            |

## If the lock screen crashes

The session stays locked: that is how the session lock protocol protects you. Switch to a text
console (Ctrl+Alt+F2), log in, and start a new lock client on your compositor's display, which
takes over the locked session:

```
WAYLAND_DISPLAY=wayland-1 prism-lock
```

(`ls $XDG_RUNTIME_DIR` shows the display name.) Hyprland allows this only with

```
misc {
    allow_session_lock_restore = true
}
```

Then switch back (Ctrl+Alt+F1 or the console your session runs on) and unlock.

## Uninstall

```
rm ~/.local/bin/prism-lock                # or: sudo rm /usr/local/bin/prism-lock
sudo rm /etc/pam.d/prism-lock
rm -r ~/.config/prism-lock
```
