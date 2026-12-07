use std::ffi::CString;
use std::os::raw::{c_char, c_void};
use std::path::PathBuf;

#[repr(C)]
pub struct CairoSurface(c_void);

#[repr(C)]
pub struct Cairo(c_void);

#[repr(C)]
pub struct PangoLayout(c_void);

#[repr(C)]
pub struct PangoFontDescription(c_void);

#[repr(C)]
pub struct GdkPixbuf(c_void);

pub const CAIRO_FORMAT_ARGB32: i32 = 0;

#[link(name = "cairo")]
#[link(name = "pangocairo-1.0")]
#[link(name = "pango-1.0")]
#[link(name = "gobject-2.0")]
#[link(name = "gdk_pixbuf-2.0")]
#[link(name = "gdk-3")]
extern "C" {
    pub fn cairo_image_surface_create_for_data(
        data: *mut u8,
        format: i32,
        width: i32,
        height: i32,
        stride: i32,
    ) -> *mut CairoSurface;
    pub fn cairo_create(target: *mut CairoSurface) -> *mut Cairo;
    pub fn cairo_destroy(cr: *mut Cairo);
    pub fn cairo_surface_destroy(surface: *mut CairoSurface);

    pub fn cairo_set_source_rgba(cr: *mut Cairo, r: f64, g: f64, b: f64, a: f64);
    pub fn cairo_set_operator(cr: *mut Cairo, op: i32);
    pub fn cairo_translate(cr: *mut Cairo, tx: f64, ty: f64);
    pub fn cairo_scale(cr: *mut Cairo, sx: f64, sy: f64);
    pub fn cairo_paint(cr: *mut Cairo);
    pub fn cairo_new_path(cr: *mut Cairo);
    pub fn cairo_new_sub_path(cr: *mut Cairo);
    pub fn cairo_close_path(cr: *mut Cairo);
    pub fn cairo_arc(cr: *mut Cairo, xc: f64, yc: f64, radius: f64, angle1: f64, angle2: f64);
    pub fn cairo_rectangle(cr: *mut Cairo, x: f64, y: f64, width: f64, height: f64);
    pub fn cairo_fill(cr: *mut Cairo);
    pub fn cairo_stroke(cr: *mut Cairo);
    pub fn cairo_set_line_width(cr: *mut Cairo, width: f64);
    pub fn cairo_clip(cr: *mut Cairo);
    pub fn cairo_save(cr: *mut Cairo);
    pub fn cairo_restore(cr: *mut Cairo);
    pub fn cairo_move_to(cr: *mut Cairo, x: f64, y: f64);
    pub fn cairo_line_to(cr: *mut Cairo, x: f64, y: f64);

    pub fn pango_cairo_create_layout(cr: *mut Cairo) -> *mut PangoLayout;
    pub fn pango_layout_set_text(layout: *mut PangoLayout, text: *const c_char, length: i32);
    pub fn pango_layout_set_width(layout: *mut PangoLayout, width: i32);
    pub fn pango_layout_set_height(layout: *mut PangoLayout, height: i32);
    pub fn pango_layout_set_wrap(layout: *mut PangoLayout, wrap: i32);
    pub fn pango_layout_set_ellipsize(layout: *mut PangoLayout, ellipsize: i32);
    pub fn pango_layout_get_pixel_size(layout: *mut PangoLayout, width: *mut i32, height: *mut i32);
    pub fn pango_font_description_from_string(str: *const c_char) -> *mut PangoFontDescription;
    pub fn pango_layout_set_font_description(layout: *mut PangoLayout, desc: *mut PangoFontDescription);
    pub fn pango_font_description_free(desc: *mut PangoFontDescription);
    pub fn pango_cairo_show_layout(cr: *mut Cairo, layout: *mut PangoLayout);

    pub fn g_object_unref(object: *mut c_void);
    pub fn pango_cairo_layout_path(cr: *mut Cairo, layout: *mut PangoLayout);
    pub fn cairo_in_fill(cr: *mut Cairo, x: f64, y: f64) -> i32;
    pub fn cairo_pattern_create_radial(cx0: f64, cy0: f64, radius0: f64, cx1: f64, cy1: f64, radius1: f64) -> *mut c_void;
    pub fn cairo_surface_write_to_png(surface: *mut CairoSurface, filename: *const std::ffi::c_char) -> i32;
    pub fn gdk_pixbuf_new_from_file_at_scale(
        filename: *const c_char,
        width: i32,
        height: i32,
        preserve_aspect_ratio: i32,
        error: *mut *mut c_void,
    ) -> *mut GdkPixbuf;
    pub fn gdk_cairo_set_source_pixbuf(cr: *mut Cairo, pixbuf: *mut GdkPixbuf, pixbuf_x: f64, pixbuf_y: f64);
    pub fn gdk_pixbuf_get_width(pixbuf: *mut GdkPixbuf) -> i32;
    pub fn gdk_pixbuf_get_height(pixbuf: *mut GdkPixbuf) -> i32;
    pub fn cairo_image_surface_create(format: i32, width: i32, height: i32) -> *mut CairoSurface;
    pub fn cairo_paint_with_alpha(cr: *mut Cairo, alpha: f64);
    pub fn cairo_get_source(cr: *mut Cairo) -> *mut c_void;
    pub fn cairo_pattern_set_filter(pattern: *mut c_void, filter: i32);
    pub fn cairo_pattern_create_linear(x0: f64, y0: f64, x1: f64, y1: f64) -> *mut c_void;
    pub fn cairo_pattern_add_color_stop_rgba(pattern: *mut c_void, offset: f64, r: f64, g: f64, b: f64, a: f64);
    pub fn cairo_set_source(cr: *mut Cairo, pattern: *mut c_void);
    pub fn cairo_pattern_set_extend(pattern: *mut c_void, extend: i32);
    pub fn cairo_stroke_preserve(cr: *mut Cairo);
    pub fn cairo_pattern_destroy(pattern: *mut c_void);
    pub fn cairo_set_line_cap(cr: *mut Cairo, cap: i32);
    pub fn cairo_set_line_join(cr: *mut Cairo, join: i32);
    pub fn cairo_push_group(cr: *mut Cairo);
    pub fn cairo_pop_group_to_source(cr: *mut Cairo);
    pub fn cairo_curve_to(cr: *mut Cairo, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64);
    pub fn cairo_arc_negative(cr: *mut Cairo, xc: f64, yc: f64, radius: f64, angle1: f64, angle2: f64);
    pub fn cairo_image_surface_get_data(surface: *mut CairoSurface) -> *mut u8;
    pub fn cairo_image_surface_get_stride(surface: *mut CairoSurface) -> i32;
    pub fn cairo_surface_flush(surface: *mut CairoSurface);
    pub fn cairo_surface_mark_dirty(surface: *mut CairoSurface);
    pub fn cairo_rotate(cr: *mut Cairo, angle: f64);
    pub fn cairo_fill_preserve(cr: *mut Cairo);
    pub fn gdk_pixbuf_get_file_info(filename: *const c_char, width: *mut i32, height: *mut i32) -> *mut c_void;
    pub fn cairo_set_source_surface(cr: *mut Cairo, surface: *mut CairoSurface, x: f64, y: f64);
    pub fn cairo_image_surface_get_width(surface: *mut CairoSurface) -> i32;
    pub fn cairo_image_surface_get_height(surface: *mut CairoSurface) -> i32;
    pub fn cairo_get_target(cr: *mut Cairo) -> *mut CairoSurface;
}


// ─────────────────────────────────────────────────────────────────────────
// Image cache
//
// Icons and wallpaper thumbnails used to be decoded from disk with gdk-pixbuf
// on every draw call, i.e. dozens of synchronous decodes per frame during
// animations. Images are now decoded once into ready-to-paint cairo image
// surfaces keyed by (path, mtime, size, aspect mode). Missing/undecodable files
// are cached as misses too. The cache is bounded and simply cleared when full.
// ─────────────────────────────────────────────────────────────────────────

const IMAGE_CACHE_MAX: usize = 96;

#[derive(Hash, PartialEq, Eq, Clone)]
struct ImageKey {
    path: String,
    mtime: Option<std::time::SystemTime>,
    w: i32,
    h: i32,
    preserve_aspect: bool,
}

struct CachedSurface(*mut CairoSurface);

impl Drop for CachedSurface {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { cairo_surface_destroy(self.0) };
        }
    }
}

thread_local! {
    static IMAGE_CACHE: std::cell::RefCell<std::collections::HashMap<ImageKey, CachedSurface>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static ICON_PATH_CACHE: std::cell::RefCell<std::collections::HashMap<String, Option<PathBuf>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    static ICON_CACHE_GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Decode `path` scaled to fit (w, h) once, then reuse. Returns a borrowed surface pointer that
/// stays valid until the cache is next cleared (callers paint it immediately), or None.
pub fn cached_image(path: &str, w: i32, h: i32, preserve_aspect: bool) -> Option<*mut CairoSurface> {
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    mtime?;
    let key = ImageKey { path: path.to_string(), mtime, w, h, preserve_aspect };

    if let Some(hit) = IMAGE_CACHE.with(|c| c.borrow().get(&key).map(|s| s.0)) {
        return if hit.is_null() { None } else { Some(hit) };
    }

    let surface = unsafe {
        match CString::new(path) {
            Ok(c_path) => {
                let pixbuf = gdk_pixbuf_new_from_file_at_scale(
                    c_path.as_ptr(),
                    w,
                    h,
                    if preserve_aspect { 1 } else { 0 },
                    std::ptr::null_mut(),
                );
                if pixbuf.is_null() {
                    std::ptr::null_mut()
                } else {
                    let pw = gdk_pixbuf_get_width(pixbuf);
                    let ph = gdk_pixbuf_get_height(pixbuf);
                    let img = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, pw.max(1), ph.max(1));
                    let icr = cairo_create(img);
                    gdk_cairo_set_source_pixbuf(icr, pixbuf, 0.0, 0.0);
                    cairo_paint(icr);
                    cairo_destroy(icr);
                    g_object_unref(pixbuf as *mut c_void);
                    img
                }
            }
            Err(_) => std::ptr::null_mut(),
        }
    };

    IMAGE_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= IMAGE_CACHE_MAX {
            c.clear();
        }
        c.insert(key, CachedSurface(surface));
    });
    if surface.is_null() { None } else { Some(surface) }
}

/// Decode `path` scaled to *cover* (w, h) keeping its aspect ratio (QML PreserveAspectCrop);
/// the result is at least as large as the box and is meant to be drawn centred and clipped.
pub fn cached_image_cover(path: &str, w: i32, h: i32) -> Option<*mut CairoSurface> {
    let c = CString::new(path).ok()?;
    let (mut iw, mut ih) = (0i32, 0i32);
    let fmt = unsafe { gdk_pixbuf_get_file_info(c.as_ptr(), &mut iw, &mut ih) };
    if fmt.is_null() || iw <= 0 || ih <= 0 {
        return cached_image(path, w, h, false);
    }
    let s = (w as f64 / iw as f64).max(h as f64 / ih as f64);
    let (dw, dh) = ((iw as f64 * s).ceil() as i32, (ih as f64 * s).ceil() as i32);
    cached_image(path, dw.max(1), dh.max(1), true)
}

/// Draw `path` covering the rectangle (cropped, centred), clipped to a rounded rect.
pub fn draw_image_cover(cr: *mut Cairo, path: &str, x: f64, y: f64, w: f64, h: f64, radius: f64) -> bool {
    let Some(img) = cached_image_cover(path, w.round() as i32, h.round() as i32) else { return false };
    let (iw, ih) = image_size(img);
    unsafe {
        cairo_save(cr);
        rounded_rect_path(cr, x, y, w, h, radius);
        cairo_clip(cr);
        paint_cached(cr, img, x + (w - iw) / 2.0, y + (h - ih) / 2.0);
        cairo_restore(cr);
    }
    true
}

/// Paint a cached image with its top-left corner at (x, y). Returns its (w, h).
pub fn paint_cached(cr: *mut Cairo, img: *mut CairoSurface, x: f64, y: f64) -> (f64, f64) {
    unsafe {
        let iw = cairo_image_surface_get_width(img) as f64;
        let ih = cairo_image_surface_get_height(img) as f64;
        cairo_set_source_surface(cr, img, x, y);
        cairo_paint(cr);
        (iw, ih)
    }
}

pub fn image_size(img: *mut CairoSurface) -> (f64, f64) {
    unsafe { (cairo_image_surface_get_width(img) as f64, cairo_image_surface_get_height(img) as f64) }
}

pub const CAIRO_OPERATOR_SOURCE: i32 = 1;
pub const CAIRO_OPERATOR_OVER: i32 = 2;
pub const CAIRO_FILTER_BILINEAR: i32 = 4;

pub fn hex_to_rgba(hex: &str, alpha: f64) -> (f64, f64, f64, f64) {
    let clean = hex.trim_start_matches('#');
    if clean.len() >= 6 {
        // By checked range: a malformed palette may hold non-ASCII text.
        let byte = |at: usize| clean.get(at..at + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
        let r = byte(0) as f64 / 255.0;
        let g = byte(2) as f64 / 255.0;
        let b = byte(4) as f64 / 255.0;
        (r, g, b, alpha)
    } else {
        (1.0, 1.0, 1.0, alpha)
    }
}

pub fn rounded_rect_path(cr: *mut Cairo, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let deg = std::f64::consts::PI / 180.0;
    unsafe {
        cairo_new_sub_path(cr);
        cairo_arc(cr, x + w - r, y + r, r, -90.0 * deg, 0.0 * deg);
        cairo_arc(cr, x + w - r, y + h - r, r, 0.0 * deg, 90.0 * deg);
        cairo_arc(cr, x + r, y + h - r, r, 90.0 * deg, 180.0 * deg);
        cairo_arc(cr, x + r, y + r, r, 180.0 * deg, 270.0 * deg);
        cairo_close_path(cr);
    }
}

pub fn fill_rounded_rect(cr: *mut Cairo, x: f64, y: f64, w: f64, h: f64, r: f64, color: (f64, f64, f64, f64)) {
    unsafe {
        rounded_rect_path(cr, x, y, w, h, r);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        cairo_fill(cr);
    }
}

pub fn stroke_rounded_rect(
    cr: *mut Cairo,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
    color: (f64, f64, f64, f64),
    line_width: f64,
) {
    unsafe {
        rounded_rect_path(cr, x, y, w, h, r);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        cairo_set_line_width(cr, line_width);
        cairo_stroke(cr);
    }
}

/// Adds the outline of `text` to the current path, at the current point.
pub fn text_path(cr: *mut Cairo, text: &str, font_spec: &str) {
    unsafe {
        let layout = pango_cairo_create_layout(cr);
        if let Ok(c_text) = CString::new(text) {
            pango_layout_set_text(layout, c_text.as_ptr(), -1);
        }
        if let Ok(c_font) = CString::new(font_spec) {
            let desc = pango_font_description_from_string(c_font.as_ptr());
            pango_layout_set_font_description(layout, desc);
            pango_font_description_free(desc);
        }
        pango_cairo_layout_path(cr, layout);
        g_object_unref(layout as *mut c_void);
    }
}

pub fn draw_pango_text(
    cr: *mut Cairo,
    x: f64,
    y: f64,
    text: &str,
    font_spec: &str,
    color: (f64, f64, f64, f64),
    max_width: Option<i32>,
) {
    unsafe {
        let layout = pango_cairo_create_layout(cr);
        if let Ok(c_text) = CString::new(text) {
            pango_layout_set_text(layout, c_text.as_ptr(), -1);
        }
        if let Ok(c_font) = CString::new(font_spec) {
            let desc = pango_font_description_from_string(c_font.as_ptr());
            pango_layout_set_font_description(layout, desc);
            pango_font_description_free(desc);
        }
        if let Some(mw) = max_width {
            // Pango width in PANGO_SCALE (1024)
            pango_layout_set_width(layout, mw * 1024);
            pango_layout_set_ellipsize(layout, 3); // PANGO_ELLIPSIZE_END
        }

        cairo_save(cr);
        cairo_move_to(cr, x, y);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        pango_cairo_show_layout(cr, layout);
        cairo_restore(cr);

        g_object_unref(layout as *mut c_void);
    }
}

pub fn measure_pango_text(
    cr: *mut Cairo,
    text: &str,
    font_spec: &str,
    max_width: i32,
    max_lines: Option<i32>,
) -> (i32, i32) {
    unsafe {
        let layout = pango_cairo_create_layout(cr);
        if let Ok(c_text) = CString::new(text) {
            pango_layout_set_text(layout, c_text.as_ptr(), -1);
        }
        if let Ok(c_font) = CString::new(font_spec) {
            let desc = pango_font_description_from_string(c_font.as_ptr());
            pango_layout_set_font_description(layout, desc);
            pango_font_description_free(desc);
        }
        pango_layout_set_width(layout, max_width * 1024);
        pango_layout_set_wrap(layout, 0);
        if let Some(lines) = max_lines {
            pango_layout_set_ellipsize(layout, 3);
            pango_layout_set_height(layout, -lines);
        }

        let mut pw = 0;
        let mut ph = 0;
        pango_layout_get_pixel_size(layout, &mut pw, &mut ph);

        g_object_unref(layout as *mut c_void);
        (pw, ph)
    }
}

/// Resolve an icon name through the gsettings icon theme (see icons.rs). Memoized per name
/// and invalidated when the icon theme changes.
pub fn fill_circle(cr: *mut Cairo, cx: f64, cy: f64, radius: f64, color: (f64, f64, f64, f64)) {
    unsafe {
        cairo_new_sub_path(cr);
        cairo_arc(cr, cx, cy, radius, 0.0, 2.0 * std::f64::consts::PI);
        cairo_set_source_rgba(cr, color.0, color.1, color.2, color.3);
        cairo_fill(cr);
    }
}

