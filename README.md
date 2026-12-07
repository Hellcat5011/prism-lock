# prism-lock

A Wayland lock screen with animated designs, in the spirit of swaylock and hyprlock. It works on
any compositor that supports `ext-session-lock-v1` (Sway, Hyprland, niri, MangoWM, river, ...).

Designs: `classic`, `stencil`, `sentence`, `aperture`, `tide`, `ink`, `rings`, `fireflies`,
`halftone`, `slits`.

## Install

```
git clone https://github.com/Hellcat5011/prism-lock.git
cd prism-lock
cargo build --release
install -Dm755 target/release/prism-lock ~/.local/bin/prism-lock
sudo install -Dm644 deploy/prism-lock.pam /etc/pam.d/prism-lock
```

Dependencies for each distribution, fonts and compositor setup: [docs/INSTALL.md](docs/INSTALL.md).

## Use

```
prism-lock                   # lock now
prism-lock -f                # lock, return once locked (swayidle's before-sleep)
prism-lock -t slits          # lock with another design this time
prism-lock --check-auth      # test your password against PAM without locking
prism-lock --help            # every option
```

## Configuration

`~/.config/prism-lock/config.toml`, every key optional. The commented sample is
[docs/config.example.toml](docs/config.example.toml):

```
mkdir -p ~/.config/prism-lock
cp docs/config.example.toml ~/.config/prism-lock/config.toml
prism-lock --check-config
```

It sets the design, wallpaper, side, font, 12/24-hour clock, power buttons and colours (single
`#rrggbb` values or a matugen-style JSON palette). A broken file never stops the lock: problems
go to stderr and the defaults are used.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
