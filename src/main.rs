//! prism-lock: a Wayland lock screen (ext-session-lock-v1) with animated designs.
//!
//!   prism-lock                 lock the session
//!   prism-lock --daemonize     lock, and return once the screen is locked (for swayidle's before-sleep)
//!   prism-lock --check-auth    check your password against PAM from a terminal (no Wayland)
//!   prism-lock --check-config  report problems in the configuration file
//!
//! Safety rules (a broken lock client leaves the session locked by design):
//! * lock surfaces are created for every output right after the lock request, as the protocol
//!   requires, never only after `locked`;
//! * PAM runs on a worker thread so the Wayland connection keeps being serviced;
//! * nothing on the event path panics, and a design that fails to draw falls back to Classic;
//! * a configuration file that cannot be read never stops the lock: the defaults are used.
//!
//! Exit codes: 0 unlocked, 1 error, 2 bad arguments, 3 compositor cannot lock.

#![allow(clippy::too_many_arguments)]

mod auth;
mod cairo_backend;
mod config;
mod secret;
mod svg;
mod themes;

use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::path::PathBuf;
use std::process::exit;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use cairo_backend::{self as cb, Cairo, CairoSurface};
use config::Config;
use themes::{Fx, Layers, LockTheme};
use wayland_client::protocol::{wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self, ExtSessionLockV1},
};
use xkbcommon::xkb;

type Rgba = (f64, f64, f64, f64);

const DESIGN_H: f64 = 1440.0;
const FADE_IN_MS: f64 = 600.0;
const FADE_OUT_MS: f64 = 350.0;
const BOX_MS: f64 = 300.0;
const SHAKE_MS: f64 = 300.0;
const POP_MS: f64 = 120.0;
const MASK_FONT: &str = "CaskaydiaCove Nerd Font";
const MASK_GLYPHS: [char; 4] = ['\u{f0d7}', '\u{f0d8}', '\u{f0d9}', '\u{f0da}'];
const LOCK_ICON: &str = "M7 10h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3v-6a3 3 0 0 1 3-3zM7 10V6a5 5 0 0 1 10 0v4";

fn out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn in_out_cubic(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn out_back(t: f64) -> f64 {
    let (c1, t) = (1.70158, t.clamp(0.0, 1.0));
    1.0 + (c1 + 1.0) * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn ms_since(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

// ── Look ─────────────────────────────────────────────────────────────────

/// Colours and settings from the configuration file.
pub(crate) struct Look {
    fg: Rgba,
    primary: Rgba,
    error: Rgba,
    outline: Rgba,
    background: Rgba,
    /// The solid colour of the Stencil design (`fg` reads on it).
    container: Rgba,
    right: bool,
    /// `alignment = "center"`: every design but Classic (which keeps the left side) centres.
    center: bool,
    session_controls: bool,
    font: String,
    wallpaper: Option<String>,
    clock_24h: bool,
    theme: LockTheme,
}

impl Look {
    fn new(cfg: &Config) -> Self {
        let p = cfg.palette();
        let wallpaper = Some(config::expand(&cfg.wallpaper)).filter(|p| !cfg.wallpaper.is_empty() && p.is_file());
        Look {
            fg: cb::hex_to_rgba(&p.foreground, 1.0),
            primary: cb::hex_to_rgba(&p.accent, 1.0),
            error: cb::hex_to_rgba(&p.error, 1.0),
            outline: cb::hex_to_rgba(&p.outline, 0.4),
            background: cb::hex_to_rgba(&p.background, 1.0),
            container: cb::hex_to_rgba(&p.container, 1.0),
            right: cfg.alignment == "right",
            center: cfg.alignment == "center",
            session_controls: cfg.session_controls,
            font: cfg.font.clone(),
            wallpaper: wallpaper.map(|p| p.to_string_lossy().into_owned()),
            clock_24h: cfg.clock_24h,
            theme: LockTheme::from_id(&cfg.theme),
        }
    }

    /// "11:42" (12-hour clocks keep the leading zero, as the designs are laid out for it).
    fn clock(&self) -> String {
        let (hour, minute) = local_now();
        let hour = if self.clock_24h { hour } else if hour % 12 == 0 { 12 } else { hour % 12 };
        format!("{hour:02}:{minute:02}")
    }

    fn f(&self, weight: &str, px: f64) -> String {
        format!("{} {} {}px", self.font, weight, px.round().max(1.0))
    }
}

// ── Surfaces ─────────────────────────────────────────────────────────────

struct Buf {
    buffer: wl_buffer::WlBuffer,
    ptr: *mut u8,
    len: usize,
    busy: bool,
}

impl Drop for Buf {
    fn drop(&mut self) {
        self.buffer.destroy();
        unsafe { libc::munmap(self.ptr as *mut libc::c_void, self.len) };
    }
}

struct Surf {
    output: u32,
    surface: wl_surface::WlSurface,
    role: ExtSessionLockSurfaceV1,
    size: (i32, i32),
    configured: bool,
    bufs: Vec<Buf>,
    /// Wallpaper + overlays rendered once per size.
    background: Option<(*mut CairoSurface, i32, i32)>,
    /// The same for the other designs (themes.rs).
    layers: Option<Layers>,
    frame_cb: Option<wl_callback::WlCallback>,
    /// Hit rectangles from the last draw: (what, x, y, w, h).
    hits: Vec<(Hit, f64, f64, f64, f64)>,
}

impl Drop for Surf {
    fn drop(&mut self) {
        if let Some((bg, _, _)) = self.background.take() {
            unsafe { cb::cairo_surface_destroy(bg) };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Hit {
    User,
    Field,
    Go,
    Shutdown,
    Reboot,
    Session,
}

// ── State ────────────────────────────────────────────────────────────────

enum AuthResult {
    Ok,
    Failed(String),
}

struct App {
    look: Look,
    /// Commands of the SHUTDOWN and REBOOT buttons.
    shutdown_command: Vec<String>,
    reboot_command: Vec<String>,
    /// No input this long closes and clears an open password field.
    idle_clear: Duration,
    /// `--daemonize`: the pipe the waiting parent reads; written to (and closed) once locked.
    locked_notify: Option<std::fs::File>,
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    lock_manager: Option<ExtSessionLockManagerV1>,
    outputs: Vec<(u32, wl_output::WlOutput)>,
    session_lock: Option<ExtSessionLockV1>,
    surfaces: Vec<Surf>,
    xkb_ctx: xkb::Context,
    xkb: Option<xkb::State>,
    repeat_rate: i32,
    repeat_delay: i32,
    repeat: Option<(u32, Instant)>,
    pointer_on: Option<wl_surface::WlSurface>,
    pointer_pos: (f64, f64),
    hover: Option<Hit>,

    user: String,
    text: String,
    masks: Vec<(usize, Instant)>,
    password_mode: bool,
    box_anim: (f64, f64, Instant),
    last_input: Instant,
    checking: bool,
    failed_at: Option<Instant>,
    status: String,
    status_error: bool,
    opened: Instant,
    closing: Option<Instant>,
    done: bool,
    fx: Fx,
    /// The Nerd Font with the mask glyphs is installed.
    mask_font_ok: bool,
    error: Option<String>,
    auth_tx: Sender<AuthResult>,
    auth_rx: Receiver<AuthResult>,
    wake_fd: i32,
    wake_write: i32,
}

impl App {
    fn scale(&self, h: i32) -> f64 {
        (h as f64 / DESIGN_H).max(0.1)
    }

    fn any_animating(&self) -> bool {
        ms_since(self.opened) < FADE_IN_MS
            || self.closing.is_some()
            || ms_since(self.box_anim.2) < BOX_MS
            || self.failed_at.map(|t| ms_since(t) < SHAKE_MS).unwrap_or(false)
            || self.masks.iter().any(|(_, t)| ms_since(*t) < POP_MS)
            || self.checking
            || (self.look.theme != LockTheme::Classic && self.fx.animating(Instant::now()))
    }

    /// What the designs in themes.rs show this frame.
    fn scene(&self) -> themes::Scene {
        themes::Scene {
            now: Instant::now(),
            opened: self.opened,
            closing: self.closing,
            clock: self.look.clock(),
            date: date_label(),
            weekday: weekday_name(),
            user: self.user.to_uppercase(),
            typed: self.masks.len(),
            status: self.status.clone(),
            status_error: self.status_error,
            caps_lock: self.xkb.as_ref().is_some_and(|x| x.mod_name_is_active(xkb::MOD_NAME_CAPS, xkb::STATE_MODS_EFFECTIVE)),
            session: session_label().to_uppercase(),
            power_buttons: self.look.session_controls,
            hover: self.hover,
        }
    }

    fn set_password_mode(&mut self, on: bool) {
        if self.password_mode == on {
            return;
        }
        let cur = self.box_value();
        self.password_mode = on;
        self.box_anim = (cur, if on { 1.0 } else { 0.0 }, Instant::now());
        if !on {
            self.clear_text();
        }
    }

    fn box_value(&self) -> f64 {
        let (from, to, start) = self.box_anim;
        from + (to - from) * out_cubic(ms_since(start) / BOX_MS)
    }

    fn clear_text(&mut self) {
        secret::wipe(&mut self.text);
        self.masks.clear();
    }

    fn push_char(&mut self, c: char) {
        // The buffer never grows: a reallocation would leave a copy of the password behind.
        if self.text.len() + c.len_utf8() > TEXT_CAP {
            return;
        }
        self.text.push(c);
        let prev = self.masks.last().map(|m| m.0);
        let seed = (Instant::now().elapsed().subsec_nanos() as usize ^ (self.text.len() * 2654435761)) % MASK_GLYPHS.len();
        let idx = if Some(seed) == prev { (seed + 1) % MASK_GLYPHS.len() } else { seed };
        self.masks.push((idx, Instant::now()));
    }

    fn submit(&mut self) {
        if self.checking || self.closing.is_some() {
            return;
        }
        if self.text.is_empty() {
            return;
        }
        self.checking = true;
        self.status = String::from("Checking…");
        self.status_error = false;
        let password = std::mem::replace(&mut self.text, String::with_capacity(TEXT_CAP));
        self.masks.clear();
        let user = self.user.clone();
        let tx = self.auth_tx.clone();
        let wake = self.wake_write;
        std::thread::spawn(move || {
            let mut password = password;
            let result = if auth::authenticate(&user, &password) {
                AuthResult::Ok
            } else {
                AuthResult::Failed("Authentication failed".into())
            };
            secret::wipe(&mut password);
            let _ = tx.send(result);
            unsafe { libc::write(wake, b"x".as_ptr() as *const libc::c_void, 1) };
        });
    }

    fn take_auth_result(&mut self) {
        while let Ok(r) = self.auth_rx.try_recv() {
            self.checking = false;
            match r {
                AuthResult::Ok => {
                    self.status.clear();
                    self.closing = Some(Instant::now());
                }
                AuthResult::Failed(msg) => {
                    eprintln!("[prism-lock] authentication failed");
                    self.status = msg;
                    self.status_error = true;
                    self.failed_at = Some(Instant::now());
                }
            }
        }
    }

    // ── Input ────────────────────────────────────────────────────────

    fn key(&mut self, raw: u32) {
        if self.checking || self.closing.is_some() {
            return;
        }
        let Some(state) = self.xkb.as_ref() else { return };
        let kc = xkb::Keycode::new(raw + 8);
        let sym = state.key_get_one_sym(kc);
        let text = state.key_get_utf8(kc);
        let ctrl = state.mod_name_is_active(xkb::MOD_NAME_CTRL, xkb::STATE_MODS_EFFECTIVE);
        self.last_input = Instant::now();
        if self.failed_at.is_some() && !self.checking {
            self.status.clear();
            self.status_error = false;
        }
        match sym.raw() {
            0xff1b => {
                // Escape: the password field collapses into the lock badge; any key or click
                // opens it again.
                self.set_password_mode(false);
                return;
            }
            0xff0d | 0xff8d => {
                if self.password_mode {
                    self.submit();
                } else {
                    self.set_password_mode(true);
                }
                return;
            }
            0xff08 => {
                if ctrl {
                    self.clear_text();
                } else if secret::pop(&mut self.text).is_some() {
                    self.masks.pop();
                }
                return;
            }
            _ => {}
        }
        if !self.password_mode {
            // Classic: the first key only opens the password field (as QML).
            self.set_password_mode(true);
            if self.look.theme == LockTheme::Classic {
                return;
            }
        }
        if ctrl {
            if text == "\u{15}" || sym.raw() == 0x75 {
                self.clear_text();
            }
            return;
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            self.push_char(c);
        }
    }

    fn click(&mut self) {
        if self.checking || self.closing.is_some() {
            return;
        }
        self.last_input = Instant::now();
        match self.hover {
            Some(Hit::Go) => self.submit(),
            Some(Hit::Shutdown) => spawn_detached(&self.shutdown_command),
            Some(Hit::Reboot) => spawn_detached(&self.reboot_command),
            _ => self.set_password_mode(true),
        }
    }

    fn update_hover(&mut self) {
        let (x, y) = self.pointer_pos;
        let on = self.pointer_on.clone();
        self.hover = self
            .surfaces
            .iter()
            .find(|s| Some(&s.surface) == on.as_ref())
            .and_then(|s| s.hits.iter().find(|h| x >= h.1 && x < h.1 + h.3 && y >= h.2 && y < h.2 + h.4).map(|h| h.0));
    }

    // ── Surfaces ─────────────────────────────────────────────────────

    fn add_lock_surface(&mut self, name: u32, output: &wl_output::WlOutput, qh: &QueueHandle<Self>) {
        let (Some(lock), Some(comp)) = (&self.session_lock, &self.compositor) else { return };
        if self.surfaces.iter().any(|s| s.output == name) {
            return;
        }
        let surface = comp.create_surface(qh, ());
        let ls = lock.get_lock_surface(&surface, output, qh, ());
        self.surfaces.push(Surf::new(name, surface, ls));
    }

    fn draw_all(&mut self, qh: &QueueHandle<Self>) {
        for i in 0..self.surfaces.len() {
            let s = &self.surfaces[i];
            if s.configured && s.frame_cb.is_none() {
                self.draw(i, qh);
            }
        }
    }

    /// A design failed to draw (a bug in themes.rs): carry on with Classic, so the session can
    /// still be unlocked instead of the lock client dying and being restarted into the same bug.
    fn fall_back_to_classic(&mut self, i: usize, qh: &QueueHandle<Self>) {
        eprintln!("[prism-lock] the {:?} design failed to draw; falling back to Classic", self.look.theme);
        self.look.theme = LockTheme::Classic;
        for s in &mut self.surfaces {
            s.layers = None;
        }
        self.draw(i, qh);
    }

    fn draw(&mut self, i: usize, qh: &QueueHandle<Self>) {
        let Some(shm) = self.shm.clone() else { return };
        let (w, h) = self.surfaces[i].size;
        if w <= 0 || h <= 0 {
            return;
        }
        let s = &mut self.surfaces[i];
        let idx = match s.bufs.iter().position(|b| !b.busy) {
            Some(k) => k,
            None if s.bufs.len() < 3 => match new_buf(&shm, qh, w, h) {
                Some(b) => {
                    s.bufs.push(b);
                    s.bufs.len() - 1
                }
                None => return,
            },
            None => return,
        };
        let classic = self.look.theme == LockTheme::Classic;
        if classic && !matches!(s.background, Some((_, bw, bh)) if bw == w && bh == h) {
            if let Some((old, _, _)) = s.background.take() {
                unsafe { cb::cairo_surface_destroy(old) };
            }
            s.background = Some((render_background(&self.look, w, h), w, h));
        }
        if !classic && s.layers.as_ref().is_none_or(|l| l.size != (w, h)) {
            let look = &self.look;
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Layers::render(look, w, h))) {
                Ok(layers) => s.layers = Some(layers),
                Err(_) => return self.fall_back_to_classic(i, qh),
            }
        }
        let bg = s.background.map(|b| b.0);
        let ptr = s.bufs[idx].ptr;
        s.bufs[idx].busy = true;
        let hits = unsafe {
            let surf = cb::cairo_image_surface_create_for_data(ptr, cb::CAIRO_FORMAT_ARGB32, w, h, w * 4);
            let cr = cb::cairo_create(surf);
            let hits = match (bg, self.surfaces[i].layers.as_ref()) {
                (Some(bg), _) if classic => Some(self.paint(cr, bg, w, h)),
                (_, Some(layers)) => {
                    let scene = self.scene();
                    let (look, fx) = (&self.look, &self.fx);
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| themes::paint(cr, look, &scene, fx, layers, w, h))).ok()
                }
                _ => Some(Vec::new()),
            };
            cb::cairo_destroy(cr);
            cb::cairo_surface_destroy(surf);
            hits
        };
        let Some(hits) = hits else {
            self.surfaces[i].bufs[idx].busy = false;
            return self.fall_back_to_classic(i, qh);
        };
        let s = &mut self.surfaces[i];
        s.hits = hits;
        // The row re-centres when a name changes: what is under the pointer may be something else.
        if !classic {
            self.update_hover();
        }
        let s = &mut self.surfaces[i];
        s.surface.attach(Some(&s.bufs[idx].buffer), 0, 0);
        s.surface.damage_buffer(0, 0, w, h);
        s.frame_cb = Some(s.surface.frame(qh, ()));
        s.surface.commit();
    }

    /// Draw one frame; returns hit rectangles.
    unsafe fn paint(&self, cr: *mut Cairo, bg: *mut CairoSurface, w: i32, h: i32) -> Vec<(Hit, f64, f64, f64, f64)> {
        let l = &self.look;
        let sc = self.scale(h);
        let px = |v: f64| (v * sc).round();
        let mut hits = Vec::new();
        let fade = match self.closing {
            Some(t) => 1.0 - in_out_cubic(ms_since(t) / FADE_OUT_MS),
            None => out_cubic(ms_since(self.opened) / FADE_IN_MS),
        };

        // Background colour, wallpaper, then the dark overlays fading in.
        let bgc = l.background;
        cb::cairo_set_source_rgba(cr, bgc.0, bgc.1, bgc.2, 1.0);
        cb::cairo_paint(cr);
        cb::cairo_set_source_surface(cr, bg, 0.0, 0.0);
        cb::cairo_paint(cr);
        // `bg` already has the overlays; while fading, blend the plain wallpaper back in.
        let content = ((fade - 0.25) / 0.75).clamp(0.0, 1.0);
        if content <= 0.0 && self.closing.is_none() {
            return hits;
        }
        cb::cairo_push_group(cr);

        let (w, hf) = (w as f64, h as f64);
        let col_w = px(600.0);
        let margin = px(120.0);
        let x0 = if l.right { w - margin - col_w } else { margin };
        let align = |tw: f64| if l.right { x0 + col_w - tw } else { x0 };
        let fg = l.fg;
        let a = |c: Rgba, v: f64| (c.0, c.1, c.2, c.3 * v);

        // Clock and date.
        let clock = l.clock();
        let cf = l.f("Black", px(160.0));
        let (cw, ch) = text_size(cr, &clock, &cf);
        let mut y = px(120.0);
        cb::draw_pango_text(cr, align(cw), y, &clock, &cf, fg, None);
        y += ch + px(15.0);
        let date = date_label();
        let df = l.f("Bold", px(16.0));
        let dw = spaced_width(cr, &date, &df, px(8.0));
        draw_spaced(cr, align(dw), y, &date, &df, a(fg, 0.8), px(8.0));

        // User block, slightly below the centre.
        let block_w = px(400.0);
        let bx = if l.right { x0 + col_w - block_w } else { x0 };
        let balign = |tw: f64| if l.right { bx + block_w - tw } else { bx };
        let label_f = l.f("Bold", px(12.0));
        let user_f = l.f("Black", px(48.0));
        let (_, lh) = text_size(cr, "A", &label_f);
        let (_, uh) = text_size(cr, "A", &user_f);
        let field_h = px(55.0);
        let block_h = lh + px(5.0) + uh + px(15.0) + px(5.0) + field_h;
        let mut by = (hf - block_h) / 2.0 + px(80.0);
        let label = "CURRENT OPERATIVE";
        let lw = spaced_width(cr, label, &label_f, px(4.0));
        draw_spaced(cr, balign(lw), by, label, &label_f, a(fg, 0.6), px(4.0));
        by += lh + px(5.0);
        let shown_user = self.user.to_uppercase();
        let user_hover = self.hover == Some(Hit::User);
        let (uw, _) = text_size(cr, &shown_user, &user_f);
        let ucol = if user_hover { l.primary } else { fg };
        cb::draw_pango_text(cr, balign(uw), by, &shown_user, &user_f, ucol, Some(block_w as i32 + 200));
        if user_hover {
            cb::fill_rounded_rect(cr, balign(uw), by + uh - px(2.0), uw, px(2.0), 0.0, ucol);
        }
        hits.push((Hit::User, balign(uw), by, uw, uh));
        by += uh + px(15.0) + px(5.0);

        // Password field: a 55 px lock badge that widens to 400 px.
        {
            let t = self.box_value();
            let fw = field_h + (block_w - field_h) * t;
            let shake = self.failed_at.map(|f| shake_offset(ms_since(f)) * sc).unwrap_or(0.0);
            let fx = balign(fw) + shake;
            let radius = field_h / 2.0 + (px(8.0) - field_h / 2.0) * t;
            let border = if self.status_error { l.error } else if self.password_mode { l.primary } else { l.outline };
            cb::stroke_rounded_rect(cr, fx + 0.5, by + 0.5, fw - 1.0, field_h - 1.0, radius, border, 1.0);
            hits.push((Hit::Field, fx, by, fw, field_h));
            // Lock icon fades/shrinks away.
            let ia = 0.7 * (1.0 - t);
            if ia > 0.01 {
                let isz = px(32.0) * (1.0 - 0.5 * t);
                svg::draw_path(cr, LOCK_ICON, fx + (fw - isz) / 2.0, by + (field_h - isz) / 2.0, isz, a(fg, ia), Some(2.0));
            }
            if t > 0.01 {
                cb::cairo_save(cr);
                cb::rounded_rect_path(cr, fx, by, fw, field_h, radius);
                cb::cairo_clip(cr);
                let go_f = l.f("Bold", px(14.0));
                let go_w = spaced_width(cr, "GO", &go_f, px(2.0));
                let go_x = fx + fw - px(20.0) - go_w;
                let (_, go_h) = text_size(cr, "GO", &go_f);
                let go_a = if self.text.is_empty() { 0.4 } else { 1.0 } * t;
                draw_spaced(cr, go_x, by + (field_h - go_h) / 2.0, "GO", &go_f, a(fg, go_a), px(2.0));
                hits.push((Hit::Go, go_x - px(10.0), by, go_w + px(30.0), field_h));
                if self.text.is_empty() && !self.checking {
                    let pf = l.f("", px(16.0));
                    let (_, ph) = text_size(cr, "P", &pf);
                    cb::draw_pango_text(cr, fx + px(20.0), by + (field_h - ph) / 2.0, "Password...", &pf, a(fg, 0.4 * t), None);
                }
                // Masked characters pop in.
                cb::cairo_save(cr);
                cb::cairo_rectangle(cr, fx + px(20.0), by, (go_x - px(20.0) - (fx + px(20.0))).max(0.0), field_h);
                cb::cairo_clip(cr);
                let mf = if self.mask_font_ok { format!("{MASK_FONT} {}px", px(32.0)) } else { l.f("Black", px(28.0)) };
                let mut mx = fx + px(20.0);
                let total = self.masks.len();
                let (gw, gh) = text_size(cr, if self.mask_font_ok { "\u{f0d7}" } else { "•" }, &mf);
                let room = go_x - px(20.0) - mx;
                let step = gw + px(10.0);
                // Keep the newest glyphs visible.
                let shift = (total as f64 * step - room).max(0.0);
                mx -= shift;
                for (g, born) in &self.masks {
                    let p = (ms_since(*born) / POP_MS).clamp(0.0, 1.0);
                    let s = 0.7 + 0.3 * out_back(p);
                    let glyph = if self.mask_font_ok { MASK_GLYPHS[*g].to_string() } else { "•".to_string() };
                    cb::cairo_save(cr);
                    cb::cairo_translate(cr, mx + gw / 2.0, by + field_h / 2.0);
                    cb::cairo_scale(cr, s, s);
                    cb::draw_pango_text(cr, -gw / 2.0, -gh / 2.0, &glyph, &mf, a(fg, p.min(1.0) * t), None);
                    cb::cairo_restore(cr);
                    mx += step;
                }
                cb::cairo_restore(cr);
                cb::cairo_restore(cr);
            }
            by += field_h;
        }

        // Status line.
        if !self.status.is_empty() {
            let sf = l.f("", px(14.0));
            let (sw, _) = text_size(cr, &self.status, &sf);
            let c = if self.status_error { l.error } else { a(fg, 0.7) };
            cb::draw_pango_text(cr, balign(sw), by + px(5.0), &self.status, &sf, c, None);
        }

        // Bottom row: SHUTDOWN  REBOOT  • SESSION
        if l.session_controls {
            let bf = l.f("Bold", px(14.0));
            let session_name = session_label().to_uppercase();
            let items = [(Hit::Shutdown, "SHUTDOWN".to_string()), (Hit::Reboot, "REBOOT".to_string()), (Hit::Session, session_name)];
            let (_, bh) = text_size(cr, "A", &bf);
            let ry = hf - px(120.0) - bh;
            let gap = px(40.0);
            let widths: Vec<f64> = items.iter().map(|(k, t)| spaced_width(cr, t, &bf, px(2.0)) + if *k == Hit::Session { px(21.0) } else { 0.0 }).collect();
            let total: f64 = widths.iter().sum::<f64>() + gap * (items.len() as f64 - 1.0);
            let mut rx = if l.right { x0 + col_w - total } else { x0 };
            let order: Vec<usize> = if l.right { vec![2, 1, 0] } else { vec![0, 1, 2] };
            for k in order {
                let (hit, text) = &items[k];
                let hov = self.hover == Some(*hit);
                let col = if hov { l.primary } else if *hit == Hit::Session { a(fg, 0.6) } else { fg };
                let mut tx = rx;
                if *hit == Hit::Session {
                    let dot = px(6.0);
                    cb::fill_circle(cr, rx + dot / 2.0, ry + bh / 2.0, dot / 2.0, a(if hov { l.primary } else { fg }, 0.5));
                    tx += dot + px(15.0);
                }
                draw_spaced(cr, tx, ry, text, &bf, col, px(2.0));
                hits.push((*hit, rx - px(10.0), ry - px(10.0), widths[k] + px(20.0), bh + px(20.0)));
                rx += widths[k] + gap;
            }
        }

        cb::cairo_pop_group_to_source(cr);
        cb::cairo_paint_with_alpha(cr, content.max(0.0));
        hits
    }
}

impl Surf {
    fn new(output: u32, surface: wl_surface::WlSurface, role: ExtSessionLockSurfaceV1) -> Self {
        Surf { output, surface, role, size: (0, 0), configured: false, bufs: Vec::new(), background: None, layers: None, frame_cb: None, hits: Vec::new() }
    }
}

/// QML shake: -20, 20, -15, 15, -5, 0 px over 6 x 50 ms (design pixels).
fn shake_offset(ms: f64) -> f64 {
    let keys = [0.0, -20.0, 20.0, -15.0, 15.0, -5.0, 0.0];
    if ms >= SHAKE_MS {
        return 0.0;
    }
    let seg = (ms / 50.0) as usize;
    let t = (ms % 50.0) / 50.0;
    let (a, b) = (keys[seg], keys[(seg + 1).min(6)]);
    a + (b - a) * (1.0 - (1.0 - t) * (1.0 - t))
}

fn session_label() -> String {
    for k in ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                return v;
            }
        }
    }
    if std::env::var_os("MANGO_INSTANCE_SIGNATURE").is_some() {
        "MangoWM".into()
    } else {
        "Wayland".into()
    }
}

/// fontconfig knows `family`.
fn font_installed(family: &str) -> bool {
    std::process::Command::new("fc-list")
        .arg(format!("{family}:"))
        .arg("family")
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(true)
}

fn spawn_detached(cmd: &[String]) {
    let Some((program, args)) = cmd.split_first() else { return };
    if let Ok(mut c) = std::process::Command::new(program).args(args).spawn() {
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }
}

fn text_size(cr: *mut Cairo, text: &str, font: &str) -> (f64, f64) {
    let (w, h) = cb::measure_pango_text(cr, text, font, 100_000, Some(1));
    (w as f64, h as f64)
}

/// Width of `text` drawn with extra `spacing` after each character (letter-spacing).
fn spaced_width(cr: *mut Cairo, text: &str, font: &str, spacing: f64) -> f64 {
    text.chars().map(|c| text_size(cr, &c.to_string(), font).0 + spacing).sum::<f64>() - spacing.min(0.0)
}

fn draw_spaced(cr: *mut Cairo, mut x: f64, y: f64, text: &str, font: &str, color: Rgba, spacing: f64) {
    for c in text.chars() {
        let s = c.to_string();
        cb::draw_pango_text(cr, x, y, &s, font, color, None);
        x += text_size(cr, &s, font).0 + spacing;
    }
}

fn local_tm() -> libc::tm {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

fn local_now() -> (i32, i32) {
    let tm = local_tm();
    (tm.tm_hour, tm.tm_min)
}

fn weekday_name() -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    DAYS[local_tm().tm_wday.clamp(0, 6) as usize].to_string()
}

/// QML "dddd / MMMM d" in upper case.
fn date_label() -> String {
    let tm = local_tm();
    const DAYS: [&str; 7] = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"];
    const MONTHS: [&str; 12] = ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];
    format!("{} / {} {}", DAYS[tm.tm_wday.clamp(0, 6) as usize], MONTHS[tm.tm_mon.clamp(0, 11) as usize], tm.tm_mday)
}

/// Wallpaper (cover-cropped) with QML's 15 % black veil and the side gradient.
fn render_background(look: &Look, w: i32, h: i32) -> *mut CairoSurface {
    unsafe {
        let img = cb::cairo_image_surface_create(cb::CAIRO_FORMAT_ARGB32, w, h);
        let cr = cb::cairo_create(img);
        let bg = look.background;
        cb::cairo_set_source_rgba(cr, bg.0, bg.1, bg.2, 1.0);
        cb::cairo_paint(cr);
        let have_wall = look.wallpaper.as_ref().is_some_and(|p| cb::draw_image_cover(cr, p, 0.0, 0.0, w as f64, h as f64, 0.0));
        if have_wall {
            cb::cairo_set_source_rgba(cr, 0.0, 0.0, 0.0, 0.15);
            cb::cairo_paint(cr);
        }
        let gw = w as f64 * 0.6;
        let (x0, x1) = if look.right { (w as f64, w as f64 - gw) } else { (0.0, gw) };
        let pat = cb::cairo_pattern_create_linear(x0, 0.0, x1, 0.0);
        cb::cairo_pattern_add_color_stop_rgba(pat, 0.0, 0.0, 0.0, 0.0, 1.0);
        cb::cairo_pattern_add_color_stop_rgba(pat, 1.0, 0.0, 0.0, 0.0, 0.0);
        cb::cairo_set_source(cr, pat);
        let rx = if look.right { w as f64 - gw } else { 0.0 };
        cb::cairo_rectangle(cr, rx, 0.0, gw, h as f64);
        cb::cairo_fill(cr);
        cb::cairo_pattern_destroy(pat);
        cb::cairo_destroy(cr);
        img
    }
}

fn new_buf(shm: &wl_shm::WlShm, qh: &QueueHandle<App>, w: i32, h: i32) -> Option<Buf> {
    let stride = w * 4;
    let len = (stride * h) as usize;
    unsafe {
        let fd = libc::memfd_create(c"prism-lock".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return None;
        }
        let file = std::fs::File::from_raw_fd(fd);
        if libc::ftruncate(fd, len as libc::off_t) < 0 {
            return None;
        }
        let ptr = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0);
        if ptr == libc::MAP_FAILED {
            return None;
        }
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, stride, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        Some(Buf { buffer, ptr: ptr as *mut u8, len, busy: false })
    }
}

// ── Wayland events ───────────────────────────────────────────────────────

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(app: &mut Self, reg: &wl_registry::WlRegistry, ev: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        match ev {
            wl_registry::Event::Global { name, interface, version } => match interface.as_str() {
                "wl_compositor" => app.compositor = Some(reg.bind(name, version.min(4), qh, ())),
                "wl_shm" => app.shm = Some(reg.bind(name, 1, qh, ())),
                "wl_seat" if app.seat.is_none() => app.seat = Some(reg.bind(name, version.min(5), qh, ())),
                "ext_session_lock_manager_v1" => app.lock_manager = Some(reg.bind(name, 1, qh, ())),
                "wl_output" => {
                    let out: wl_output::WlOutput = reg.bind(name, version.min(3), qh, ());
                    app.add_lock_surface(name, &out, qh);
                    app.outputs.push((name, out));
                }
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => {
                app.outputs.retain(|(n, _)| *n != name);
                if let Some(i) = app.surfaces.iter().position(|s| s.output == name) {
                    let s = app.surfaces.remove(i);
                    s.role.destroy();
                    s.surface.destroy();
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(app: &mut Self, seat: &wl_seat::WlSeat, ev: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = ev {
            if caps.contains(wl_seat::Capability::Keyboard) && app.keyboard.is_none() {
                app.keyboard = Some(seat.get_keyboard(qh, ()));
            }
            if caps.contains(wl_seat::Capability::Pointer) && app.pointer.is_none() {
                app.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, ev: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            wl_keyboard::Event::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } => {
                let km = unsafe { xkb::Keymap::new_from_fd(&app.xkb_ctx, fd, size as usize, xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS) };
                app.xkb = km.ok().flatten().map(|k| xkb::State::new(&k));
            }
            wl_keyboard::Event::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(x) = app.xkb.as_mut() {
                    x.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                app.repeat_rate = rate;
                app.repeat_delay = delay;
            }
            wl_keyboard::Event::Key { key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } => {
                app.key(key);
                let repeats = app.xkb.as_ref().map(|x| x.get_keymap().key_repeats(xkb::Keycode::new(key + 8))).unwrap_or(false);
                app.repeat = (repeats && app.repeat_rate > 0).then(|| (key, Instant::now() + Duration::from_millis(app.repeat_delay.max(0) as u64)));
            }
            wl_keyboard::Event::Key { key, .. } => {
                if app.repeat.map(|(k, _)| k == key).unwrap_or(false) {
                    app.repeat = None;
                }
            }
            wl_keyboard::Event::Leave { .. } => app.repeat = None,
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(app: &mut Self, _: &wl_pointer::WlPointer, ev: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            wl_pointer::Event::Enter { surface, surface_x, surface_y, .. } => {
                app.pointer_on = Some(surface);
                app.pointer_pos = (surface_x, surface_y);
                app.update_hover();
            }
            wl_pointer::Event::Leave { .. } => {
                app.pointer_on = None;
                app.hover = None;
            }
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                app.pointer_pos = (surface_x, surface_y);
                app.update_hover();
            }
            wl_pointer::Event::Button { state: WEnum::Value(wl_pointer::ButtonState::Released), .. } => app.click(),
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockV1, ()> for App {
    fn event(app: &mut Self, _: &ExtSessionLockV1, ev: ext_session_lock_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            ext_session_lock_v1::Event::Locked => {
                eprintln!("[prism-lock] session locked");
                // --daemonize: the parent returns now.
                if let Some(mut pipe) = app.locked_notify.take() {
                    let _ = std::io::Write::write_all(&mut pipe, b"L");
                }
            }
            ext_session_lock_v1::Event::Finished => {
                // Denied (another locker is active) or revoked: nothing we can do.
                eprintln!("[prism-lock] compositor ended the lock");
                app.error = Some("lock finished by compositor".into());
                app.done = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, ()> for App {
    fn event(app: &mut Self, ls: &ExtSessionLockSurfaceV1, ev: ext_session_lock_surface_v1::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let ext_session_lock_surface_v1::Event::Configure { serial, width, height } = ev {
            ls.ack_configure(serial);
            if let Some(i) = app.surfaces.iter().position(|s| &s.role == ls) {
                app.surfaces[i].size = (width as i32, height as i32);
                app.surfaces[i].configured = true;
                app.surfaces[i].frame_cb = None;
                app.draw(i, qh);
            }
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for App {
    fn event(app: &mut Self, cb_obj: &wl_callback::WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        for s in app.surfaces.iter_mut() {
            if s.frame_cb.as_ref() == Some(cb_obj) {
                s.frame_cb = None;
            }
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for App {
    fn event(app: &mut Self, buffer: &wl_buffer::WlBuffer, ev: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = ev {
            for b in app.surfaces.iter_mut().flat_map(|s| s.bufs.iter_mut()) {
                if &b.buffer == buffer {
                    b.busy = false;
                }
            }
        }
    }
}

macro_rules! ignore {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for App {
            fn event(_: &mut Self, _: &$t, _: <$t as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(wl_compositor::WlCompositor, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_surface::WlSurface, wl_output::WlOutput, ExtSessionLockManagerV1);

// ── Main ─────────────────────────────────────────────────────────────────

/// `--check-auth`: read a password from the terminal and run the same PAM check as the lock.
fn check_auth() -> ! {
    let user = std::env::var("USER").unwrap_or_default();
    eprint!("PAM service '{}', user '{}'. Password: ", auth::service(), user);
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    let tty = unsafe { libc::tcgetattr(0, &mut old) } == 0;
    if tty {
        let mut t = old;
        t.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
    }
    let mut pw = String::new();
    let _ = std::io::stdin().read_line(&mut pw);
    if tty {
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &old) };
    }
    eprintln!();
    let pw = pw.trim_end_matches(['\n', '\r']);
    if auth::authenticate(&user, pw) {
        eprintln!("OK: the lock screen accepts this password.");
        exit(0);
    }
    eprintln!("FAILED: PAM rejected the password (see journalctl for pam messages).");
    exit(1);
}

/// Capacity of the password field, allocated once (see `push_char`).
const TEXT_CAP: usize = 512;

const USAGE: &str = "usage: prism-lock [options]

  (no option)            lock the session
  -f, --daemonize        return once the screen is locked (the lock keeps running)
  -c, --config FILE      configuration file (default ~/.config/prism-lock/config.toml)
  -t, --theme ID         design for this lock, overriding the configuration
  -i, --image FILE       wallpaper for this lock, overriding the configuration
      --check-auth       check your password against PAM from a terminal
      --check-config     report problems in the configuration file
      --print-config     print a commented example configuration
      --render WxH FILE  draw the lock screen at rest into a PNG (no locking)
  -h, --help             this text
  -V, --version          the version";

/// The command line. Never lock on a mistyped or unknown option: those exit with 2.
#[derive(Default)]
struct Args {
    config: Option<PathBuf>,
    theme: Option<String>,
    image: Option<String>,
    daemonize: bool,
    check_auth: bool,
    check_config: bool,
    render: Option<(String, String)>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "-c" | "--config" => args.config = Some(PathBuf::from(value(&a)?)),
            "-t" | "--theme" => {
                let id = value(&a)?;
                if !config::THEMES.contains(&id.as_str()) {
                    return Err(format!("unknown theme '{id}' (one of: {})", config::THEMES.join(", ")));
                }
                args.theme = Some(id);
            }
            "-i" | "--image" => args.image = Some(value(&a)?),
            "-f" | "--daemonize" => args.daemonize = true,
            "--check-auth" => args.check_auth = true,
            "--check-config" => args.check_config = true,
            "--render" => {
                let size = value(&a)?;
                args.render = Some((size, value(&a)?));
            }
            "--print-config" => {
                print!("{}", config::EXAMPLE);
                exit(0);
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                exit(0);
            }
            "-V" | "--version" => {
                println!("prism-lock {}", env!("CARGO_PKG_VERSION"));
                exit(0);
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    Ok(args)
}

/// The configuration with the command line's overrides; problems go to stderr.
fn load_config(args: &Args) -> Config {
    let (mut cfg, mut problems) = Config::load(args.config.as_deref());
    // `--theme` decides whether "center" meets the classic theme, not the file's `theme`.
    if let Some(t) = &args.theme {
        cfg.theme = t.clone();
        problems.retain(|p| !p.ends_with(config::CENTER_ON_CLASSIC));
        if cfg.theme == "classic" && cfg.alignment == "center" {
            problems.push(config::CENTER_ON_CLASSIC.into());
        }
    }
    for p in &problems {
        eprintln!("[prism-lock] config: {p}");
    }
    if let Some(i) = &args.image {
        cfg.wallpaper = i.clone();
    }
    cfg
}

fn main() {
    secret::harden_process();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("prism-lock: {e}\n\n{USAGE}");
            exit(2);
        }
    };
    if args.check_auth {
        check_auth();
    }
    if args.check_config {
        let path = args.config.clone().unwrap_or_else(config::default_path);
        if args.config.is_none() && !path.exists() {
            println!("{}: no file, the defaults are used", path.display());
            exit(0);
        }
        let (_, problems) = Config::load(Some(&path));
        for p in &problems {
            println!("{p}");
        }
        if problems.is_empty() {
            println!("{}: OK", path.display());
        }
        exit(if problems.is_empty() { 0 } else { 1 });
    }
    let cfg = load_config(&args);
    if let Some((size, file)) = &args.render {
        exit(match render(&cfg, size, file) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("prism-lock: {e}");
                2
            }
        });
    }
    let notify = if args.daemonize { Some(daemonize()) } else { None };
    match run(&cfg, notify) {
        Ok(()) => exit(0),
        Err((code, msg)) => {
            eprintln!("[prism-lock] {msg}");
            exit(code);
        }
    }
}

/// `--daemonize`: fork; the parent waits until the child reports the screen locked (exit 0) or
/// the child dies first (exit 1). Returns, in the child, the pipe to report on.
fn daemonize() -> std::fs::File {
    let mut pipe = [0i32; 2];
    if unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        eprintln!("[prism-lock] pipe2 failed");
        exit(1);
    }
    match unsafe { libc::fork() } {
        -1 => {
            eprintln!("[prism-lock] fork failed");
            exit(1);
        }
        0 => {
            unsafe {
                libc::close(pipe[0]);
                libc::setsid();
            }
            unsafe { std::fs::File::from_raw_fd(pipe[1]) }
        }
        _ => {
            unsafe { libc::close(pipe[1]) };
            let mut read = unsafe { std::fs::File::from_raw_fd(pipe[0]) };
            let mut b = [0u8; 1];
            let locked = matches!(std::io::Read::read(&mut read, &mut b), Ok(1));
            exit(if locked { 0 } else { 1 });
        }
    }
}

/// `--render WxH FILE`: the design at rest as a PNG. Only draws: no Wayland, no PAM.
fn render(cfg: &Config, size: &str, file: &str) -> Result<(), String> {
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?)))
        .filter(|(w, h)| (64..=8192).contains(w) && (64..=8192).contains(h))
        .ok_or("the size is WIDTHxHEIGHT")?;
    let file = std::ffi::CString::new(file).map_err(|e| e.to_string())?;
    let mut app = new_app(cfg, None).map_err(|(_, e)| e)?;
    // As it looks a few seconds after it came up.
    let now = Instant::now();
    let opened = now.checked_sub(Duration::from_secs(6)).unwrap_or(now);
    app.opened = opened;
    app.fx = Fx::new(app.look.theme, opened);
    unsafe {
        let surf = cb::cairo_image_surface_create(cb::CAIRO_FORMAT_ARGB32, w, h);
        let cr = cb::cairo_create(surf);
        if app.look.theme == LockTheme::Classic {
            let bg = render_background(&app.look, w, h);
            app.paint(cr, bg, w, h);
            cb::cairo_surface_destroy(bg);
        } else {
            let layers = Layers::render(&app.look, w, h);
            themes::paint(cr, &app.look, &app.scene(), &app.fx, &layers, w, h);
        }
        cb::cairo_destroy(cr);
        let status = cb::cairo_surface_write_to_png(surf, file.as_ptr());
        cb::cairo_surface_destroy(surf);
        if status != 0 {
            return Err(format!("the picture could not be written (cairo status {status})"));
        }
    }
    Ok(())
}

/// The state a lock screen starts in.
fn new_app(cfg: &Config, locked_notify: Option<std::fs::File>) -> Result<App, (i32, String)> {
    let (auth_tx, auth_rx) = channel();
    let mut pipe = [0i32; 2];
    if unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
        return Err((1, "pipe2 failed".into()));
    }
    let now = Instant::now();
    let look = Look::new(cfg);
    let theme = look.theme;
    Ok(App {
        look,
        shutdown_command: cfg.shutdown_command.clone(),
        reboot_command: cfg.reboot_command.clone(),
        idle_clear: Duration::from_secs(cfg.idle_clear_secs.max(1)),
        locked_notify,
        compositor: None,
        shm: None,
        seat: None,
        keyboard: None,
        pointer: None,
        lock_manager: None,
        outputs: Vec::new(),
        session_lock: None,
        surfaces: Vec::new(),
        xkb_ctx: xkb::Context::new(xkb::CONTEXT_NO_FLAGS),
        xkb: None,
        repeat_rate: 25,
        repeat_delay: 600,
        repeat: None,
        pointer_on: None,
        pointer_pos: (0.0, 0.0),
        hover: None,
        user: current_user(),
        text: String::with_capacity(TEXT_CAP),
        masks: Vec::new(),
        // Classic starts with the badge; the other designs have none to open and take the
        // password right away.
        password_mode: theme != LockTheme::Classic,
        box_anim: (0.0, 0.0, now),
        last_input: now,
        checking: false,
        failed_at: None,
        status: String::new(),
        status_error: false,
        opened: now,
        closing: None,
        done: false,
        fx: Fx::new(theme, now),
        mask_font_ok: font_installed(MASK_FONT),
        error: None,
        auth_tx,
        auth_rx,
        wake_fd: pipe[0],
        wake_write: pipe[1],
    })
}

/// The user who runs the lock (PAM checks this user's password): from the password database,
/// $USER only as a fallback.
fn current_user() -> String {
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_name.is_null() {
            if let Ok(name) = std::ffi::CStr::from_ptr((*pw).pw_name).to_str() {
                return name.to_string();
            }
        }
    }
    std::env::var("USER").unwrap_or_default()
}

fn run(cfg: &Config, locked_notify: Option<std::fs::File>) -> Result<(), (i32, String)> {
    let conn = Connection::connect_to_env().map_err(|e| (1, format!("cannot connect to Wayland: {e}")))?;
    let mut queue: EventQueue<App> = conn.new_event_queue();
    let qh = queue.handle();
    let mut app = new_app(cfg, locked_notify)?;

    let _registry = conn.display().get_registry(&qh, ());
    queue.roundtrip(&mut app).map_err(|e| (1, format!("registry roundtrip: {e}")))?;
    if app.compositor.is_none() || app.shm.is_none() {
        return Err((1, "compositor lacks wl_compositor or wl_shm".into()));
    }
    let Some(manager) = app.lock_manager.clone() else {
        return Err((3, "compositor does not support ext-session-lock-v1; not locking".into()));
    };
    app.session_lock = Some(manager.lock(&qh, ()));
    // Lock surfaces for every output now, before `locked` (protocol requirement).
    let outputs = app.outputs.clone();
    for (name, out) in &outputs {
        app.add_lock_surface(*name, out, &qh);
    }

    // Event loop: Wayland fd + auth wake pipe, with timers for the clock, key repeat and
    // animations. Errors end the loop with an error code; the session stays locked.
    loop {
        if app.done {
            break;
        }
        if let Some(t) = app.closing {
            if ms_since(t) >= app.look.theme.closing_ms() {
                break;
            }
        }
        let now = Instant::now();
        if let Some((key, at)) = app.repeat {
            if now >= at && app.repeat_rate > 0 {
                app.repeat = Some((key, now + Duration::from_micros(1_000_000 / app.repeat_rate as u64)));
                app.key(key);
            }
        }
        // `idle_clear_secs` without input clears the field and closes it.
        if !app.checking && app.closing.is_none() && app.password_mode && app.last_input.elapsed() >= app.idle_clear {
            app.set_password_mode(false);
        }
        if app.look.theme != LockTheme::Classic {
            app.fx.sync(app.masks.len(), app.checking, app.failed_at, app.closing.is_some(), Instant::now());
        }
        app.draw_all(&qh);

        queue.flush().map_err(|e| (1, format!("flush: {e}")))?;
        let mut timeout = if app.any_animating() { 8 } else { 1000 };
        if let Some((_, at)) = app.repeat {
            timeout = timeout.min(at.saturating_duration_since(Instant::now()).as_millis() as i32 + 1);
        }
        if let Some(guard) = queue.prepare_read() {
            let mut fds = [
                libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: app.wake_fd, events: libc::POLLIN, revents: 0 },
            ];
            let ret = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
            if ret > 0 && fds[0].revents & (libc::POLLIN | libc::POLLERR | libc::POLLHUP) != 0 {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
                    Err(e) => return Err((1, format!("Wayland connection lost: {e}"))),
                }
            } else {
                drop(guard);
            }
            if ret > 0 && fds[1].revents & libc::POLLIN != 0 {
                let mut b = [0u8; 64];
                unsafe { libc::read(app.wake_fd, b.as_mut_ptr() as *mut libc::c_void, b.len()) };
            }
        }
        queue.dispatch_pending(&mut app).map_err(|e| (1, format!("dispatch: {e}")))?;
        app.take_auth_result();
    }

    if let Some(e) = app.error.take() {
        return Err((1, e));
    }
    if let Some(lock) = app.session_lock.take() {
        for s in app.surfaces.drain(..) {
            s.role.destroy();
            s.surface.destroy();
        }
        lock.unlock_and_destroy();
        queue.roundtrip(&mut app).map_err(|e| (1, format!("unlock roundtrip: {e}")))?;
        eprintln!("[prism-lock] unlocked");
    }
    Ok(())
}
