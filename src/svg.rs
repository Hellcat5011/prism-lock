//! Minimal SVG path data support for icons drawn with cairo.
//!
//! Paths are in a 24x24 viewBox (Material / Feather icons) and are
//! scaled to the requested size. Filled glyphs use the non-zero rule; stroked glyphs use a
//! 2-unit stroke with round caps and joins.

use std::f64::consts::PI;

use crate::cairo_backend::{self as cb, Cairo};
pub type Rgba = (f64, f64, f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    /// Elliptical arc from the current point: rx, ry, x-rotation (deg), large, sweep, end.
    Arc(f64, f64, f64, bool, bool, f64, f64),
    Close,
}

/// Parse SVG path data into absolute segments (quadratics are raised to cubics).
fn parse(d: &str) -> Vec<Seg> {
    parse_full(d).0
}

/// Segments, and whether the whole string was understood.
fn parse_full(d: &str) -> (Vec<Seg>, bool) {
    let mut toks = Tokens { s: d.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let (mut cx, mut cy) = (0.0, 0.0); // current point
    let (mut sx, mut sy) = (0.0, 0.0); // subpath start
    let mut last_ctrl: Option<(f64, f64)> = None; // for S
    let mut last_q: Option<(f64, f64)> = None; // for T
    let mut cmd = b'M';
    let mut ok = true;
    loop {
        match toks.command() {
            Some(c) => cmd = c,
            None if toks.at_end() => break,
            None => {} // implicit repeat of the previous command
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let mut ctrl = None;
        let mut q = None;
        match cmd.to_ascii_uppercase() {
            b'Z' => {
                out.push(Seg::Close);
                cx = sx;
                cy = sy;
                if toks.at_end() {
                    break;
                }
                // Z takes no arguments; the next token must be a command.
                if toks.peek_command().is_none() {
                    ok = false;
                    break;
                }
                last_ctrl = None;
                last_q = None;
                continue;
            }
            b'M' => {
                let (Some(x), Some(y)) = (toks.num(), toks.num()) else { ok = false; break };
                cx = ox + x;
                cy = oy + y;
                sx = cx;
                sy = cy;
                out.push(Seg::Move(cx, cy));
                // Further pairs after a moveto are implicit linetos.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let (Some(x), Some(y)) = (toks.num(), toks.num()) else { ok = false; break };
                cx = ox + x;
                cy = oy + y;
                out.push(Seg::Line(cx, cy));
            }
            b'H' => {
                let Some(x) = toks.num() else { ok = false; break };
                cx = ox + x;
                out.push(Seg::Line(cx, cy));
            }
            b'V' => {
                let Some(y) = toks.num() else { ok = false; break };
                cy = oy + y;
                out.push(Seg::Line(cx, cy));
            }
            b'C' => {
                let v: Option<Vec<f64>> = (0..6).map(|_| toks.num()).collect();
                let Some(v) = v else { ok = false; break };
                let (x1, y1, x2, y2) = (ox + v[0], oy + v[1], ox + v[2], oy + v[3]);
                cx = ox + v[4];
                cy = oy + v[5];
                out.push(Seg::Cubic(x1, y1, x2, y2, cx, cy));
                ctrl = Some((x2, y2));
            }
            b'S' => {
                let v: Option<Vec<f64>> = (0..4).map(|_| toks.num()).collect();
                let Some(v) = v else { ok = false; break };
                let (x1, y1) = match last_ctrl {
                    Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let (x2, y2) = (ox + v[0], oy + v[1]);
                cx = ox + v[2];
                cy = oy + v[3];
                out.push(Seg::Cubic(x1, y1, x2, y2, cx, cy));
                ctrl = Some((x2, y2));
            }
            b'Q' | b'T' => {
                let (qx, qy) = if cmd.eq_ignore_ascii_case(&b'Q') {
                    let (Some(a), Some(b)) = (toks.num(), toks.num()) else { ok = false; break };
                    (ox + a, oy + b)
                } else {
                    match last_q {
                        Some((px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                        None => (cx, cy),
                    }
                };
                let (Some(x), Some(y)) = (toks.num(), toks.num()) else { ok = false; break };
                let (ex, ey) = (ox + x, oy + y);
                out.push(Seg::Cubic(
                    cx + 2.0 / 3.0 * (qx - cx),
                    cy + 2.0 / 3.0 * (qy - cy),
                    ex + 2.0 / 3.0 * (qx - ex),
                    ey + 2.0 / 3.0 * (qy - ey),
                    ex,
                    ey,
                ));
                cx = ex;
                cy = ey;
                q = Some((qx, qy));
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot)) = (toks.num(), toks.num(), toks.num()) else { ok = false; break };
                let (Some(large), Some(sweep)) = (toks.flag(), toks.flag()) else { ok = false; break };
                let (Some(x), Some(y)) = (toks.num(), toks.num()) else { ok = false; break };
                cx = ox + x;
                cy = oy + y;
                out.push(Seg::Arc(rx, ry, rot, large, sweep, cx, cy));
            }
            _ => {
                ok = false;
                break;
            }
        }
        last_ctrl = ctrl;
        last_q = q;
    }
    (out, ok)
}

struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl Tokens<'_> {
    fn skip_sep(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip_sep();
        self.i >= self.s.len()
    }

    fn peek_command(&mut self) -> Option<u8> {
        self.skip_sep();
        self.s.get(self.i).copied().filter(|c| c.is_ascii_alphabetic() && *c != b'e' && *c != b'E')
    }

    fn command(&mut self) -> Option<u8> {
        let c = self.peek_command()?;
        self.i += 1;
        Some(c)
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    /// One number; handles "1.65.33" (two numbers) and "-.06".
    fn num(&mut self) -> Option<f64> {
        self.skip_sep();
        let start = self.i;
        let s = self.s;
        let mut j = self.i;
        if j < s.len() && (s[j] == b'-' || s[j] == b'+') {
            j += 1;
        }
        let mut dot = false;
        let mut digits = false;
        while j < s.len() {
            match s[j] {
                b'0'..=b'9' => {
                    digits = true;
                    j += 1;
                }
                b'.' if !dot => {
                    dot = true;
                    j += 1;
                }
                b'e' | b'E' if digits => {
                    j += 1;
                    if j < s.len() && (s[j] == b'-' || s[j] == b'+') {
                        j += 1;
                    }
                    while j < s.len() && s[j].is_ascii_digit() {
                        j += 1;
                    }
                    break;
                }
                _ => break,
            }
        }
        if !digits {
            return None;
        }
        self.i = j;
        std::str::from_utf8(&s[start..j]).ok()?.parse().ok()
    }
}

/// Emit the path to cairo (in the current transform).
fn emit(cr: *mut Cairo, segs: &[Seg]) {
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    unsafe {
        for s in segs {
            match *s {
                Seg::Move(x, y) => {
                    cb::cairo_move_to(cr, x, y);
                    (cx, cy, sx, sy) = (x, y, x, y);
                }
                Seg::Line(x, y) => {
                    cb::cairo_line_to(cr, x, y);
                    (cx, cy) = (x, y);
                }
                Seg::Cubic(a, b, c, d, x, y) => {
                    cb::cairo_curve_to(cr, a, b, c, d, x, y);
                    (cx, cy) = (x, y);
                }
                Seg::Arc(rx, ry, rot, large, sweep, x, y) => {
                    arc_to(cr, (cx, cy), rx, ry, rot, large, sweep, (x, y));
                    (cx, cy) = (x, y);
                }
                Seg::Close => {
                    cb::cairo_close_path(cr);
                    (cx, cy) = (sx, sy);
                }
            }
        }
    }
}

/// SVG endpoint arc to cairo (SVG 1.1 implementation notes, F.6.5).
#[allow(clippy::too_many_arguments)]
fn arc_to(cr: *mut Cairo, p0: (f64, f64), rx: f64, ry: f64, rot_deg: f64, large: bool, sweep: bool, p1: (f64, f64)) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-9 || ry < 1e-9 || (p0.0 - p1.0).abs() + (p0.1 - p1.1).abs() < 1e-9 {
        unsafe { cb::cairo_line_to(cr, p1.0, p1.1) };
        return;
    }
    let phi = rot_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let dx = (p0.0 - p1.0) / 2.0;
    let dy = (p0.1 - p1.1) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = (num / den).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1 / ry;
    let cyp = -coef * ry * x1 / rx;
    let ccx = cos * cxp - sin * cyp + (p0.0 + p1.0) / 2.0;
    let ccy = sin * cxp + cos * cyp + (p0.1 + p1.1) / 2.0;
    let angle = |ux: f64, uy: f64| uy.atan2(ux);
    let t1 = angle((x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dt = angle((-x1 - cxp) / rx, (-y1 - cyp) / ry) - t1;
    if sweep && dt < 0.0 {
        dt += 2.0 * PI;
    } else if !sweep && dt > 0.0 {
        dt -= 2.0 * PI;
    }
    unsafe {
        cb::cairo_save(cr);
        cb::cairo_translate(cr, ccx, ccy);
        cb::cairo_rotate(cr, phi);
        cb::cairo_scale(cr, rx, ry);
        if sweep {
            cb::cairo_arc(cr, 0.0, 0.0, 1.0, t1, t1 + dt);
        } else {
            cb::cairo_arc_negative(cr, 0.0, 0.0, 1.0, t1, t1 + dt);
        }
        cb::cairo_restore(cr);
    }
}

/// Fill (or stroke, width in viewBox units) a 24x24 path at (x, y) scaled to `size`.
pub fn draw_path(cr: *mut Cairo, d: &str, x: f64, y: f64, size: f64, color: Rgba, stroke: Option<f64>) {
    let segs = parse(d);
    unsafe {
        cb::cairo_save(cr);
        cb::cairo_translate(cr, x, y);
        cb::cairo_scale(cr, size / 24.0, size / 24.0);
        cb::cairo_new_path(cr);
        emit(cr, &segs);
        cb::cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        match stroke {
            Some(w) => {
                cb::cairo_set_line_width(cr, w);
                cb::cairo_set_line_cap(cr, 1);
                cb::cairo_set_line_join(cr, 1);
                cb::cairo_stroke(cr);
            }
            None => cb::cairo_fill(cr),
        }
        cb::cairo_restore(cr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_without_separators() {
        let segs = parse("M1.65.33l-.06.06");
        assert_eq!(segs[0], Seg::Move(1.65, 0.33));
        match segs[1] {
            Seg::Line(x, y) => {
                assert!((x - 1.59).abs() < 1e-9 && (y - 0.39).abs() < 1e-9)
            }
            ref s => panic!("{s:?}"),
        }
    }

    #[test]
    fn implicit_lineto_after_move_and_close() {
        let segs = parse("M2 2 4 4 6 2zm1 1h2v2");
        assert_eq!(segs[1], Seg::Line(4.0, 4.0));
        assert_eq!(segs[3], Seg::Close);
        // relative move after Z is from the subpath start (2, 2)
        assert_eq!(segs[4], Seg::Move(3.0, 3.0));
        assert_eq!(segs[5], Seg::Line(5.0, 3.0));
        assert_eq!(segs[6], Seg::Line(5.0, 5.0));
    }

    #[test]
    fn arc_flags_and_smooth_curves() {
        let segs = parse("M12 8a4 4 0 1 0 0 8s2-1 3 0");
        assert!(matches!(segs[1], Seg::Arc(_, _, _, true, false, x, y) if x == 12.0 && y == 16.0));
        assert!(matches!(segs[2], Seg::Cubic(..)));
    }

    #[test]
    fn the_lock_icon_parses_fully() {
        let (segs, ok) = parse_full(crate::LOCK_ICON);
        assert!(ok && segs.len() > 1);
    }
}
