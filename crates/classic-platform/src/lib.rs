//! # Skill: `classic-platform`
//!
//! **Read `.agents/skills/classic-platform/SKILL.md` before working on this module.**
//!
//! classic-platform: Windowing, GL context, and asset I/O.
//!
//! Two backends:
//! - Native:  winit + glutin + glow (desktop GL)
//! - Web:     winit-canvas + web-sys + glow (WebGL2)

use glam::Vec2;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Input state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct InputState {
    pub mouse_pos: Vec2,
    pub mouse_axis: Vec2,
    pub mouse_wheel: f32,
    pub mouse_down: [bool; 3],
    pub mouse_pressed: [bool; 3],
    pub mouse_released: [bool; 3],
    pub keys_down: std::collections::HashMap<String, bool>,
    pub keys_pressed: std::collections::HashMap<String, bool>,
    pub keys_released: std::collections::HashMap<String, bool>,
    pub mouse_sensitivity: f32,
    pub focused: bool,
    pub frame_had_click: bool,
}

impl InputState {
    pub fn new() -> Self {
        Self { mouse_sensitivity: 1.0, ..Default::default() }
    }

    pub fn is_mouse_down(&self, button: usize) -> bool {
        self.mouse_down.get(button).copied().unwrap_or(false)
    }

    pub fn was_mouse_pressed(&self, button: usize) -> bool {
        self.mouse_pressed.get(button).copied().unwrap_or(false)
    }

    pub fn was_mouse_released(&self, button: usize) -> bool {
        self.mouse_released.get(button).copied().unwrap_or(false)
    }

    pub fn is_key_down(&self, code: &str) -> bool {
        self.keys_down.get(code).copied().unwrap_or(false)
    }

    pub fn was_key_pressed(&self, code: &str) -> bool {
        self.keys_pressed.get(code).copied().unwrap_or(false)
    }

    pub fn was_key_released(&self, code: &str) -> bool {
        self.keys_released.get(code).copied().unwrap_or(false)
    }

    /// Reset per-frame press/release flags (called at end of frame).
    pub fn end_frame(&mut self) {
        self.mouse_pressed = [false; 3];
        self.mouse_released = [false; 3];
        self.keys_pressed.clear();
        self.keys_released.clear();
    }
}

// ---------------------------------------------------------------------------
// Boot timing
// ---------------------------------------------------------------------------

/// A platform-neutral monotonic boot timer.
///
/// `std::time::Instant` panics on `wasm32-unknown-unknown` ("time not
/// implemented on this platform"), so boot timing uses this: [`std::time::Instant`]
/// on native, `js_sys::Date::now()` (milliseconds since the Unix epoch) on web.
#[derive(Clone, Copy, Debug)]
pub struct BootTimer {
    #[cfg(not(target_arch = "wasm32"))]
    start: std::time::Instant,
    #[cfg(target_arch = "wasm32")]
    start: f64,
}

impl BootTimer {
    pub fn start() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self { start: std::time::Instant::now() }
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self { start: js_sys::Date::now() }
        }
    }

    pub fn elapsed_secs(&self) -> f32 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.start.elapsed().as_secs_f32()
        }
        #[cfg(target_arch = "wasm32")]
        {
            ((js_sys::Date::now() - self.start) / 1000.0) as f32
        }
    }

    pub fn elapsed_ms(&self) -> u128 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.start.elapsed().as_millis()
        }
        #[cfg(target_arch = "wasm32")]
        {
            (js_sys::Date::now() - self.start) as u128
        }
    }

    pub fn elapsed_duration(&self) -> std::time::Duration {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.start.elapsed()
        }
        #[cfg(target_arch = "wasm32")]
        {
            std::time::Duration::from_secs_f64((js_sys::Date::now() - self.start) / 1000.0)
        }
    }
}

// ---------------------------------------------------------------------------
// Display scale (logical points vs physical pixels)
// ---------------------------------------------------------------------------

/// The smallest display scale a backend accepts (a smaller or non-finite
/// value from a display, `CLASSIC_PIXEL_RATIO` or `?pixel_ratio=` is
/// clamped up to it / replaced by 1).
pub const MIN_PIXEL_RATIO: f32 = 0.5;

/// The largest display scale a backend accepts.  Shipping displays stop at
/// about 4 (phones) and a browser zoomed to 400% on a 2x screen reports 8;
/// past that a 1280x720-pixel window is a view under 160x90 points, too
/// small to lay any UI out in, and an absurd value (`?pixel_ratio=1e30`)
/// used to give a near-zero one.
pub const MAX_PIXEL_RATIO: f32 = 8.0;

/// Sanitise a display scale: non-finite or non-positive -> 1, else within
/// [`MIN_PIXEL_RATIO`]`..=`[`MAX_PIXEL_RATIO`].
pub fn clamp_pixel_ratio(ratio: f64) -> f32 {
    if ratio.is_finite() && ratio > 0.0 {
        ratio.clamp(MIN_PIXEL_RATIO as f64, MAX_PIXEL_RATIO as f64) as f32
    } else {
        1.0
    }
}

/// A frame's view size.  The engine works in **logical points**: `width` /
/// `height`, the mouse position and every layout / camera / pick
/// coordinate.  The drawable is `pixel_ratio` physical pixels per point
/// (`physical()`), so a 4K screen at scale 2 renders a 1920x1080-point view
/// at full resolution instead of a half-size one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSize {
    pub width: f32,
    pub height: f32,
    pub pixel_ratio: f32,
}

impl FrameSize {
    /// The logical size of a `pw`x`ph` physical drawable at `pixel_ratio`
    /// (sanitised through [`clamp_pixel_ratio`]).
    pub fn from_physical(pw: u32, ph: u32, pixel_ratio: f32) -> Self {
        let r = clamp_pixel_ratio(pixel_ratio as f64);
        Self { width: pw as f32 / r, height: ph as f32 / r, pixel_ratio: r }
    }

    /// A logical size at scale 1 (headless tests, the old callers).
    pub fn logical(width: f32, height: f32) -> Self {
        Self { width, height, pixel_ratio: 1.0 }
    }

    /// The physical drawable size in pixels (logical × ratio, rounded).
    pub fn physical(&self) -> (u32, u32) {
        (to_physical(self.width, self.pixel_ratio), to_physical(self.height, self.pixel_ratio))
    }
}

/// A logical length as whole physical pixels (rounded; recovers the exact
/// drawable size [`FrameSize::from_physical`] divided out).
pub fn to_physical(logical: f32, pixel_ratio: f32) -> u32 {
    (logical * pixel_ratio).round().max(0.0) as u32
}

/// A physical-pixel position (a window event) as logical points.
pub fn to_logical(physical: Vec2, pixel_ratio: f32) -> Vec2 {
    physical / pixel_ratio
}

/// The native window's default view, in logical points.
pub const DEFAULT_WINDOW_POINTS: (u32, u32) = (1280, 720);

/// The size to request a native window at (winit's `LogicalSize` /
/// `PhysicalSize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowSize {
    /// Points at the display's own scale factor.
    Logical(u32, u32),
    /// Exact drawable pixels, whatever the display's scale factor.
    Physical(u32, u32),
}

/// The size the native window opens at.  Following the display (no pinned
/// ratio, nothing forced) it is [`DEFAULT_WINDOW_POINTS`] logical, which the
/// window system multiplies by its scale factor.  A **pinned** ratio `r`
/// (`CLASSIC_PIXEL_RATIO`, or the 1 of a `CLASSIC_TEST` / golden run) makes
/// the view `drawable / r` whatever the display, so the drawable is asked
/// for in pixels, `points × r`: a logical request on a 2x display would give
/// a pinned-1 test run a 2560x1440-point view.  A **forced** drawable side
/// (`CLASSIC_WIDTH` / `CLASSIC_HEIGHT`, physical pixels) is asked for as is;
/// an unforced side beside it is `points × r` (`r` = 1 when unpinned, where
/// the display's scale is not known before the window exists).
pub fn initial_window_size(
    pinned_ratio: Option<f32>,
    forced_px: (Option<u32>, Option<u32>),
) -> WindowSize {
    let (pw, ph) = DEFAULT_WINDOW_POINTS;
    if pinned_ratio.is_none() && forced_px == (None, None) {
        return WindowSize::Logical(pw, ph);
    }
    let r = pinned_ratio.map_or(1.0, |r| clamp_pixel_ratio(r as f64));
    let side = |forced: Option<u32>, points: u32| {
        forced.unwrap_or_else(|| to_physical(points as f32, r)).max(1)
    };
    WindowSize::Physical(side(forced_px.0, pw), side(forced_px.1, ph))
}

/// The backing-store side limit the web backend assumes when the context
/// does not report one (a lost context answers its size queries with
/// nothing): 4096, twice what WebGL 2 guarantees (2048) and what every
/// WebGL 2 device in practice supports.
pub const FALLBACK_MAX_BACKING_DIM: u32 = 4096;

/// The web canvas's two ratios.  `dpr` (`window.devicePixelRatio`) is the
/// browser's device pixels per CSS pixel: it sets the canvas **resolution**
/// (backing store = CSS size × `dpr`).  `ui_scale` is the engine's physical
/// pixels per logical point: it sets the **layout** (logical = backing /
/// `ui_scale` = CSS size × `dpr` / `ui_scale`).  Unpinned they are equal, so
/// a logical point is a CSS pixel; `?pixel_ratio=` pins only `ui_scale`, so
/// it enlarges (or shrinks) the UI like native `CLASSIC_PIXEL_RATIO` while
/// the canvas keeps rendering at the display's real resolution.
///
/// [`WebScale::capped`] lowers both together when the backing store would
/// pass the GL size limit, so the picture gets softer and the layout stays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WebScale {
    pub dpr: f32,
    pub ui_scale: f32,
}

impl WebScale {
    /// `dpr` from the browser (sanitised); `pinned` (already sanitised) wins
    /// for `ui_scale`.
    pub fn new(dpr: f64, pinned: Option<f32>) -> Self {
        let dpr = clamp_pixel_ratio(dpr);
        Self { dpr, ui_scale: pinned.unwrap_or(dpr) }
    }

    /// This scale with its **effective** `dpr` lowered until neither side of
    /// a `css_w`x`css_h` box's backing store passes `max_dim` pixels (the
    /// context's `MAX_RENDERBUFFER_SIZE` / `MAX_TEXTURE_SIZE`).  Past that
    /// limit the browser shrinks the drawing buffer behind a canvas that
    /// still reports the size asked for, and the engine sizes its viewport
    /// and render targets from the canvas.  `ui_scale` drops by the same
    /// factor, so the logical view (`CSS × dpr / ui_scale`) and the pointer
    /// mapping do not change: only the sharpness does.  A box within the
    /// limit returns `self`.
    ///
    /// `ui_scale` stays at or above [`MIN_PIXEL_RATIO`] (the engine clamps
    /// its ratio the same way), so a scale pinned that low on a canvas this
    /// far over the limit gets a smaller view rather than an invalid ratio.
    pub fn capped(self, css_w: f32, css_h: f32, max_dim: u32) -> Self {
        let longest = css_w.max(css_h) * self.dpr;
        let max = max_dim.max(1) as f32;
        if longest.is_nan() || longest <= max {
            return self;
        }
        let k = max / longest;
        Self { dpr: self.dpr * k, ui_scale: (self.ui_scale * k).max(MIN_PIXEL_RATIO) }
    }

    /// The canvas backing store for a `css_w`x`css_h` CSS box (at least 1x1).
    pub fn backing_size(&self, css_w: f32, css_h: f32) -> (u32, u32) {
        (to_physical(css_w, self.dpr).max(1), to_physical(css_h, self.dpr).max(1))
    }

    /// The frame of a `bw`x`bh` backing store: logical = backing / `ui_scale`.
    pub fn frame_size(&self, bw: u32, bh: u32) -> FrameSize {
        FrameSize::from_physical(bw, bh, self.ui_scale)
    }

    /// A CSS-pixel position or delta (`clientX/Y`, `movementX/Y`, a pixel
    /// wheel delta) as logical points.
    pub fn css_to_logical(&self, css: Vec2) -> Vec2 {
        css * (self.dpr / self.ui_scale)
    }
}

/// Set `input`'s mouse position from a logical-point position, clamped to the
/// `w`x`h` logical view, and derive `mouse_axis` (`[-1, 1]`).
pub fn set_mouse_pos(input: &mut InputState, pos: Vec2, w: f32, h: f32) {
    let (w, h) = (w.max(1.0), h.max(1.0));
    input.mouse_pos = Vec2::new(pos.x.clamp(0.0, w), pos.y.clamp(0.0, h));
    input.mouse_axis =
        Vec2::new((input.mouse_pos.x / w - 0.5) * 2.0, (input.mouse_pos.y / h - 0.5) * 2.0);
}

// ---------------------------------------------------------------------------
// Platform trait
// ---------------------------------------------------------------------------

/// The platform needs to be constructable, then yields a window + GL context.
///
/// The `run` method takes control of the event loop and calls the provided
/// closure each frame with the current GL context and input state.
pub trait Platform {
    type Window;

    fn window(&self) -> &Self::Window;
    fn gl_context(&self) -> &glow::Context;
    /// The current view size in logical points (plus its pixel ratio).
    fn viewport(&self) -> FrameSize;

    /// Run the main event loop.
    /// The callback receives `(gl, input, size, delta, should_close)`, with
    /// `size` and `input`'s mouse in logical points (see [`FrameSize`]).
    fn run_loop<F>(self, on_frame: F)
    where
        F: FnMut(Rc<glow::Context>, &mut InputState, FrameSize, f32, &mut bool) + 'static;
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn physical_to_logical_at_common_ratios() {
        for (r, lw, lh) in [(1.0, 2560.0, 1440.0), (1.5, 2560.0 / 1.5, 960.0), (2.0, 1280.0, 720.0)]
        {
            let s = FrameSize::from_physical(2560, 1440, r);
            assert_eq!(s.pixel_ratio, r);
            assert!((s.width - lw).abs() < 1e-3 && (s.height - lh).abs() < 1e-3, "{r}: {s:?}");
            assert_eq!(s.physical(), (2560, 1440), "round trip at {r}");
        }
        // 4K at 1.5 has a fractional logical width; the drawable is exact.
        let s = FrameSize::from_physical(3840, 2160, 1.5);
        assert_eq!((s.width, s.height), (2560.0, 1440.0));
        let s = FrameSize::from_physical(1921, 1081, 1.5);
        assert_eq!(s.physical(), (1921, 1081));
    }

    #[test]
    fn pixel_ratio_is_sanitised() {
        assert_eq!(clamp_pixel_ratio(2.0), 2.0);
        assert_eq!(clamp_pixel_ratio(0.25), MIN_PIXEL_RATIO);
        assert_eq!(clamp_pixel_ratio(8.0), MAX_PIXEL_RATIO);
        // Huge but finite: clamped in f64, before the cast can overflow f32.
        for big in [8.5, 1e30, 1e300, f64::MAX] {
            assert_eq!(clamp_pixel_ratio(big), MAX_PIXEL_RATIO, "{big}");
        }
        let view = FrameSize::from_physical(1280, 720, 1e30);
        assert_eq!((view.width, view.height), (160.0, 90.0), "never a near-zero view");
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(clamp_pixel_ratio(bad), 1.0, "{bad}");
        }
    }

    #[test]
    fn mouse_converts_to_clamped_logical_points() {
        let mut input = InputState::new();
        for (r, phys, want) in [
            (1.0, Vec2::new(640.0, 360.0), Vec2::new(640.0, 360.0)),
            (1.5, Vec2::new(960.0, 540.0), Vec2::new(640.0, 360.0)),
            (2.0, Vec2::new(1280.0, 720.0), Vec2::new(640.0, 360.0)),
        ] {
            set_mouse_pos(&mut input, to_logical(phys, r), 1280.0, 720.0);
            assert_eq!(input.mouse_pos, want, "{r}");
            assert_eq!(input.mouse_axis, Vec2::ZERO, "{r}");
        }
        set_mouse_pos(&mut input, to_logical(Vec2::new(9000.0, -5.0), 2.0), 1280.0, 720.0);
        assert_eq!(input.mouse_pos, Vec2::new(1280.0, 0.0));
        assert_eq!(input.mouse_axis, Vec2::new(1.0, -1.0));
    }

    /// The web's two ratios on a 1920x1080 CSS window: `dpr` sets the
    /// backing store, `ui_scale` the logical layout, and the mouse maps CSS
    /// to logical so the window's centre is the view's centre at any pair.
    #[test]
    fn web_scale_splits_resolution_from_layout() {
        // dpr, pinned ui scale, backing, logical
        type Case = (f64, Option<f32>, (u32, u32), (f32, f32));
        let (css_w, css_h) = (1920.0f32, 1080.0f32);
        #[rustfmt::skip]
        let cases: [Case; 7] = [
            (1.0, None,            (1920, 1080), (1920.0, 1080.0)),
            (1.0, Some(2.0),       (1920, 1080), (960.0, 540.0)),
            (1.0, Some(5.0 / 3.0), (1920, 1080), (1152.0, 648.0)),
            (2.0, None,            (3840, 2160), (1920.0, 1080.0)),
            (2.0, Some(2.0),       (3840, 2160), (1920.0, 1080.0)),
            (2.0, Some(1.0),       (3840, 2160), (3840.0, 2160.0)),
            (1.5, Some(1.5),       (2880, 1620), (1920.0, 1080.0)),
        ];
        for (dpr, pinned, backing, (lw, lh)) in cases {
            let s = WebScale::new(dpr, pinned);
            assert_eq!(s.ui_scale, pinned.unwrap_or(dpr as f32), "{dpr} {pinned:?}");
            assert_eq!(s.backing_size(css_w, css_h), backing, "{dpr} {pinned:?}");
            let f = s.frame_size(backing.0, backing.1);
            assert_eq!(f.pixel_ratio, s.ui_scale);
            assert!((f.width - lw).abs() < 1e-2 && (f.height - lh).abs() < 1e-2, "{f:?}");
            assert_eq!(f.physical(), backing, "drawable round trip {dpr} {pinned:?}");
            // The CSS centre / corner land on the logical centre / corner.
            let mid = s.css_to_logical(Vec2::new(css_w, css_h) * 0.5);
            assert!((mid - Vec2::new(lw, lh) * 0.5).length() < 1e-2, "{mid}");
            let mut input = InputState::new();
            set_mouse_pos(&mut input, s.css_to_logical(Vec2::new(css_w, css_h)), f.width, f.height);
            assert!((input.mouse_axis - Vec2::ONE).length() < 1e-4, "{:?}", input.mouse_axis);
        }
        // Unpinned, a logical point is a CSS pixel whatever the dpr.
        for dpr in [1.0, 1.25, 2.0, 3.0] {
            let p = Vec2::new(123.0, 45.0);
            assert_eq!(WebScale::new(dpr, None).css_to_logical(p), p, "{dpr}");
        }
        // A bogus dpr is sanitised like any ratio.
        assert_eq!(WebScale::new(f64::NAN, None), WebScale { dpr: 1.0, ui_scale: 1.0 });
    }

    /// The native window: logical points when it follows the display, exact
    /// pixels (`points × ratio`, or the forced drawable) when the ratio is
    /// pinned or a side is forced, so the view never depends on the display.
    #[test]
    fn the_window_is_requested_in_pixels_when_the_view_is_pinned() {
        use WindowSize::{Logical, Physical};
        assert_eq!(initial_window_size(None, (None, None)), Logical(1280, 720));
        // The deterministic paths pin 1: 1280x720 px on any display, which
        // the resize path turns back into a 1280x720-point view.
        for (r, px) in [(1.0, (1280, 720)), (1.5, (1920, 1080)), (2.0, (2560, 1440))] {
            assert_eq!(initial_window_size(Some(r), (None, None)), Physical(px.0, px.1), "{r}");
            let view = FrameSize::from_physical(px.0, px.1, r);
            assert_eq!((view.width, view.height), (1280.0, 720.0), "{r}");
        }
        // `CLASSIC_WIDTH` / `CLASSIC_HEIGHT` are the drawable, pinned or not.
        assert_eq!(initial_window_size(None, (Some(800), Some(600))), Physical(800, 600));
        assert_eq!(initial_window_size(Some(2.0), (Some(800), Some(600))), Physical(800, 600));
        assert_eq!(initial_window_size(Some(2.0), (Some(800), None)), Physical(800, 1440));
        assert_eq!(initial_window_size(None, (None, Some(600))), Physical(1280, 600));
        // Bogus input never asks for an empty or absurd window.
        assert_eq!(initial_window_size(Some(f32::NAN), (None, None)), Physical(1280, 720));
        assert_eq!(initial_window_size(Some(1.0), (Some(0), None)), Physical(1, 720));
    }

    /// A backing store over the GL size limit lowers the effective dpr, not
    /// the layout: the logical view and the pointer mapping stay put.
    #[test]
    fn web_scale_caps_the_backing_store_not_the_layout() {
        // css box, dpr, pinned ui scale, limit, backing
        type Case = ((f32, f32), f64, Option<f32>, u32, (u32, u32));
        #[rustfmt::skip]
        let cases: [Case; 7] = [
            // A dpr-3 phone: inside a 4096 limit, over a 2048 one.
            ((430.0, 932.0),   3.0, None,      4096, (1290, 2796)),
            ((430.0, 932.0),   3.0, None,      2048, (945, 2048)),
            // A 4K CSS window on a 2x display (or 200% browser zoom).
            ((3840.0, 2160.0), 2.0, None,      4096, (4096, 2304)),
            ((3840.0, 2160.0), 2.0, Some(1.0), 4096, (4096, 2304)),
            ((3840.0, 2160.0), 2.0, Some(4.0), 4096, (4096, 2304)),
            // Portrait: the taller side is the one that binds.
            ((2160.0, 3840.0), 2.0, None,      4096, (2304, 4096)),
            // Exactly at the limit: untouched.
            ((2048.0, 1024.0), 2.0, None,      4096, (4096, 2048)),
        ];
        for ((css_w, css_h), dpr, pinned, limit, backing) in cases {
            let raw = WebScale::new(dpr, pinned);
            let s = raw.capped(css_w, css_h, limit);
            let (bw, bh) = s.backing_size(css_w, css_h);
            assert_eq!((bw, bh), backing, "{css_w}x{css_h}  {pinned:?} / {limit}");
            assert!(bw <= limit && bh <= limit);
            let (rw, rh) = raw.backing_size(css_w, css_h);
            assert_eq!(s == raw, rw <= limit && rh <= limit, "capped only when over");
            // The same logical view as the uncapped scale (to the pixel
            // rounding of the smaller backing store) ...
            let (want, got) = (raw.frame_size(rw, rh), s.frame_size(bw, bh));
            assert!((got.width - want.width).abs() < 0.5, "{got:?} vs {want:?}");
            assert!((got.height - want.height).abs() < 0.5, "{got:?} vs {want:?}");
            assert_eq!(got.physical(), (bw, bh), "drawable round trip");
            // ... and the same CSS -> logical pointer mapping.
            let p = Vec2::new(css_w, css_h);
            assert!((s.css_to_logical(p) - raw.css_to_logical(p)).length() < 1e-2);
        }
        // A UI scale pinned so low that the cap would take it under the
        // floor keeps the floor: a smaller view, still a consistent one.
        let s = WebScale::new(2.0, Some(0.5)).capped(3840.0, 2160.0, 4096);
        assert_eq!(s.ui_scale, MIN_PIXEL_RATIO);
        let f = s.frame_size(4096, 2304);
        assert_eq!((f.width, f.height), (8192.0, 4608.0));
        let corner = s.css_to_logical(Vec2::new(3840.0, 2160.0));
        assert!((corner - Vec2::new(f.width, f.height)).length() < 1e-2, "{corner}");
        // A zero limit (a failed query the caller did not replace) is 1.
        assert_eq!(
            WebScale::new(1.0, None).capped(800.0, 600.0, 0).backing_size(800.0, 600.0).0,
            1
        );
    }
}

// ---------------------------------------------------------------------------
// Asset source (abstracts filesystem vs. fetch)
// ---------------------------------------------------------------------------

// The `AssetLoader` abstraction lives in `classic-rom` (the resource
// foundation crate) so `ResourceSet` can build from either a `RomArchive` or
// an `AssetLoader` without pulling in a platform/GL dependency.  Re-export
// the surface here for the existing `classic_platform::AssetLoader` callers.
#[cfg(not(target_arch = "wasm32"))]
pub use classic_rom::FsAssetLoader;
pub use classic_rom::{AssetBytes, AssetLoader, EmbeddedAssetLoader};

/// Longest real frame delta (seconds) a backend hands the frame callback.
/// A slower frame (a stall, a backgrounded tab resuming, a software
/// rasteriser) slows the game down instead of taking one huge step: the
/// engine's explicit integrators (vehicle springs, animation, particles)
/// are tuned for ~60 Hz steps.  Every backend clamps through
/// [`frame_delta`], so native, headless and web agree.
pub const MAX_FRAME_DT: f32 = 0.1;

/// Clamp a measured frame delta to `[0, MAX_FRAME_DT]` (a non-finite delta
/// counts as zero).
pub fn frame_delta(seconds: f32) -> f32 {
    if seconds.is_finite() {
        seconds.clamp(0.0, MAX_FRAME_DT)
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// ROM source resolution (named registry / file path / URL)
// ---------------------------------------------------------------------------

pub mod rom;
pub use rom::LogBootSink;
#[cfg(not(target_arch = "wasm32"))]
pub use rom::{load_rom_bytes, resolve_rom, resolve_roms};
#[cfg(target_arch = "wasm32")]
pub use rom::{load_rom_bytes_async, resolve_rom_async, resolve_roms_async};
pub use rom::{parse_rom_selector, resolve_rom_source};

// ---------------------------------------------------------------------------
// Boot resource sampling (native sysinfo CPU+RSS, web JS-heap memory)
// ---------------------------------------------------------------------------

pub mod metrics;
pub use metrics::ResourceUsageSampler;

// ---------------------------------------------------------------------------
// Native backend  (not wasm32)
// ---------------------------------------------------------------------------

#[cfg(feature = "native")]
pub mod native;

#[cfg(feature = "native")]
pub use native::NativePlatform;

// Headless EGL needs no window system (libEGL is `dlopen`ed at runtime), so
// it is built on every native target, `native` feature or not: engine tests
// use it for a real GL context and skip when libEGL is absent.
#[cfg(not(target_arch = "wasm32"))]
pub mod headless;

#[cfg(not(target_arch = "wasm32"))]
pub use headless::HeadlessPlatform;

// ---------------------------------------------------------------------------
// Web backend  (wasm32)
// ---------------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
pub mod web;

#[cfg(target_arch = "wasm32")]
pub use web::WebPlatform;
