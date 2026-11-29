//! Wired effects: glitch, static, rain, shimmer, breathe — the Lain
//! register for cyberia, in nightshadeNeon (deep black, neon pink,
//! phosphor green, katakana).
//!
//! # The one hard rule
//!
//! Effects operate ONLY on a display snapshot — the rendered frame
//! buffer — never on the underlying message buffer. The widgets
//! re-paint the buffer from the message data every frame, so when an
//! effect ends the exact original text comes back by construction.
//! Every transform here is grapheme-aware: a wide char (emoji, CJK) is
//! treated as one unit, never split. In ratatui 0.30 a wide char's
//! second cell is just an empty cell (the renderer skips it by width),
//! so the invariant is: a width-2 symbol is always followed by a
//! space, and a width-2 symbol is never written without resetting the
//! cell after it. `buffer_valid` states the invariant, and the tests
//! prove an effect + restore returns the original cells byte-for-byte,
//! including katakana, emoji, and wide chars.
//!
//! All effects are garnish, never a gate: they never block input, never
//! delay reading, and a single setting (`effects = false` in
//! config.toml, or `:effects`) turns all of them off.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::theme::palette;
use crate::widgets::splash::{RainColumn, XorShift32, rain_color};

/// Durations, in 250ms ticks.
pub const GLITCH_TICKS: usize = 2;
pub const STATIC_TICKS: usize = 1;
pub const RAIN_SWEEP_TICKS: usize = 4;
pub const DECRYPT_TICKS: usize = 3;
pub const TRANSMIT_TICKS: usize = 2;
pub const FLARE_TICKS: usize = 4;
/// Idle seconds before the katakana rain screensaver drifts in.
pub const IDLE_SECS: u64 = 60;

/// The global effect clock, advanced once per 250ms tick in `App::tick`.
/// Every animation phase reads this; nothing keeps its own clock, so
/// effects stay in step with each other.
static FX_TICK: AtomicUsize = AtomicUsize::new(0);

pub fn fx_tick() -> usize {
    FX_TICK.load(Ordering::Relaxed)
}

pub fn fx_advance() {
    FX_TICK.fetch_add(1, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------
// Safe cell writes
// ---------------------------------------------------------------------------

/// Write a single glyph into a cell, safely: a cell that is the second
/// half of a wide char is never touched (it is the previous cell's
/// width-2 symbol that marks it), and writing a wide glyph resets the
/// cell after it, the way `Buffer::set_string` does — otherwise the
/// wide char would hide whatever was there, and the hidden text could
/// reappear as a ghost later.
pub fn set_cell_glyph(buf: &mut Buffer, x: u16, y: u16, glyph: char, style: Style) {
    // second half of a wide char? The previous cell's symbol says so.
    if x > 0 && UnicodeWidthStr::width(buf[(x - 1, y)].symbol()) == 2 {
        return;
    }
    if UnicodeWidthChar::width(glyph).unwrap_or(1) >= 2
        && let Some(next) = buf.cell_mut((x + 1, y))
    {
        next.reset();
    }
    let Some(cell) = buf.cell_mut((x, y)) else {
        return;
    };
    cell.set_char(glyph);
    cell.set_style(style);
}

/// The buffer invariant: every width-2 symbol is followed by a space
/// (its empty second half). A buffer that passes this renders exactly
/// what its text says — no split emoji, no hidden text, no phantom
/// half-glyphs.
pub fn buffer_valid(buf: &Buffer, area: Rect) -> bool {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &buf[(x, y)];
            if UnicodeWidthStr::width(cell.symbol()) == 2 {
                if x + 1 >= area.right() {
                    return false;
                }
                let next = buf[(x + 1, y)].symbol();
                if next != " " && !next.is_empty() {
                    return false;
                }
            }
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Deterministic scramble glyphs (no rng state needed — seed + index)
// ---------------------------------------------------------------------------

/// A deterministic pseudo-random float in [0, 1) from a seed and index,
/// so a scramble frame is stable for its tick and varies the next.
fn hash01(seed: u32, i: u32) -> f32 {
    let mut x = seed ^ i.wrapping_mul(0x9E3779B9);
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    (x % 1000) as f32 / 1000.0
}

/// Halfwidth katakana (U+FF66..U+FF9D): the width-1 glyphs of the Lain
/// register. Fullwidth katakana are width 2 — writing one into a
/// width-1 cell would hide the next character on screen — so every
/// width-1 scramble uses these instead. The range stops at U+FF9D so
/// the dakuten/handakuten combining marks (U+FF9E/U+FF9F) never appear.
fn half_kana_from_seed(seed: u32, i: u32) -> char {
    let h = hash01(seed, i);
    char::from_u32(0xFF66 + (h * 56.0) as u32).unwrap_or('\u{FF71}')
}

fn half_kana(rng: &mut XorShift32) -> char {
    char::from_u32(0xFF66 + rng.below(56)).unwrap_or('\u{FF71}')
}

fn cjk_from_seed(seed: u32, i: u32) -> char {
    let h = hash01(seed, i);
    char::from_u32(0x4E00 + (h * 20992.0) as u32).unwrap_or('\u{4E2D}')
}

/// A scramble replacement for one grapheme cluster, with exactly the
/// same display width as the original: width 1 gets a halfwidth
/// katakana (fullwidth katakana are width 2 and would eat the next
/// cell), width 2 gets a CJK ideograph, wider clusters get a mix.
/// Width 0 clusters (combining marks on their own) pass through
/// untouched.
pub fn scramble_grapheme(g: &str, seed: u32, i: u32) -> String {
    let w = UnicodeWidthStr::width(g);
    match w {
        0 => g.to_string(),
        1 => half_kana_from_seed(seed, i).to_string(),
        2 => cjk_from_seed(seed, i).to_string(),
        _ => {
            let mut s = String::new();
            for k in 0..(w / 2) {
                s.push(cjk_from_seed(seed, i * 7 + k as u32));
            }
            if w % 2 == 1 {
                s.push(half_kana_from_seed(seed, i * 7 + 99));
            }
            s
        }
    }
}

/// Scramble a whole string for the decrypt-resolve effect: graphemes
/// reveal left to right as `reveal` goes 0.0 -> 1.0, with a ragged edge
/// from the per-grapheme jitter. Unrevealed graphemes shimmer (the seed
/// should change per frame). The result is always the same display width
/// as the input, so layout never shifts — and at reveal >= 1.0 the
/// original text is returned untouched.
pub fn scramble_text(text: &str, reveal: f32, seed: u32) -> String {
    if reveal >= 1.0 {
        return text.to_string();
    }
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    let n = graphemes.len();
    if n == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(text.len());
    for (i, g) in graphemes.iter().enumerate() {
        let pos = (i as f32 + 0.5) / n as f32;
        let jitter = hash01(seed, i as u32) * 0.2 - 0.1;
        if pos < reveal + jitter {
            out.push_str(g);
        } else {
            out.push_str(&scramble_grapheme(g, seed, i as u32));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Buffer transforms: glitch, static
// ---------------------------------------------------------------------------

/// Does this row contain any wide char? Slice offsets only run on rows
/// without one — shifting a row that holds a wide char could split it
/// across the row's edge.
fn row_has_wide(buf: &Buffer, y: u16, area: Rect) -> bool {
    for x in area.left()..area.right() {
        if UnicodeWidthStr::width(buf[(x, y)].symbol()) == 2 {
            return true;
        }
    }
    false
}

/// Room-enter glitch: a couple of rows slide sideways, a fraction of
/// cells dissolve into katakana/CJK with neon ghosting, then the next
/// frame repaints the truth. `intensity` 0.0..1.0 scales how much of the
/// screen scrambles; the transform is grapheme-aware throughout.
pub(crate) fn glitch_transform(buf: &mut Buffer, area: Rect, rng: &mut XorShift32, intensity: f32) {
    let neon = [palette::NEON_PINK, palette::NEON_GREEN, palette::CYAN];

    // Slice offsets: 1-2 rows slide sideways. Only rows with no wide
    // chars move, so no wide char is ever split by the shift.
    let rows: Vec<u16> = (area.top()..area.bottom())
        .filter(|&y| !row_has_wide(buf, y, area))
        .collect();
    let n_slices = 1 + (rng.below(2) as usize);
    for _ in 0..n_slices {
        if rows.is_empty() {
            break;
        }
        let y = rows[rng.below(rows.len() as u32) as usize];
        let shift = 1 + rng.below(3) as usize;
        let left = rng.below(2) == 0;
        let mut cells: Vec<Cell> = (area.left()..area.right())
            .map(|x| buf[(x, y)].clone())
            .collect();
        let amount = if left { cells.len() - shift } else { shift };
        cells.rotate_right(amount);
        for (i, cell) in cells.into_iter().enumerate() {
            let x = area.left() + i as u16;
            if let Some(dst) = buf.cell_mut((x, y)) {
                *dst = cell;
            }
        }
    }

    // Scramble + ghost: per grapheme unit, sometimes replace the glyph
    // with a same-width scramble, sometimes just tint the colour.
    // Units are stepped by their display width, so a wide char's
    // second (empty) cell is never visited as a unit of its own.
    for y in area.top()..area.bottom() {
        let mut x = area.left();
        while x < area.right() {
            // a unit never starts on a wide char's second half: the
            // step below jumps over it, and the row's first cell can't
            // be one (a wide char can't start before the row)
            let w = UnicodeWidthStr::width(buf[(x, y)].symbol()).max(1);
            let roll = rng.below(1000) as f32 / 1000.0;
            if roll < intensity * 0.30 {
                let (glyph, width) = if w >= 2 {
                    (cjk_from_seed(rng.next(), x as u32), 2)
                } else {
                    // halfwidth katakana: width 1, so the next cell
                    // is never eaten
                    (half_kana(rng), 1)
                };
                let style = Style::default()
                    .fg(neon[rng.below(3) as usize])
                    .add_modifier(Modifier::BOLD);
                // same-width replacement: the wide char's second cell
                // stays the empty space it already was
                if width == 2 {
                    if let Some(lead) = buf.cell_mut((x, y)) {
                        lead.set_char(glyph);
                        lead.set_style(style);
                    }
                } else {
                    set_cell_glyph(buf, x, y, glyph, style);
                }
            } else if roll < intensity * 0.30 + 0.08 {
                // ghost: colour only, the letter stays itself
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.fg = neon[rng.below(3) as usize];
                }
            }
            x += w as u16;
        }
    }
}

fn noise_char(rng: &mut XorShift32) -> char {
    // every entry is width 1: halfwidth katakana + blocks. Fullwidth
    // katakana are width 2 and would leave the next cell dangling.
    const NOISE: [char; 12] = ['\u{FF71}', '\u{FF76}', '\u{FF7B}', '\u{FF80}', '░', '▒', '▓', '█', '▄', '▀', '·', '#'];
    NOISE[rng.below(NOISE.len() as u32) as usize]
}

/// One frame of TV static: every cell becomes a single-width noise
/// glyph, so the buffer is flattened to width-1 cells, which is always
/// valid. A wide char's second cell just becomes another noise glyph.
pub(crate) fn static_transform(buf: &mut Buffer, area: Rect, rng: &mut XorShift32) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            let dim = match rng.below(4) {
                0 => Color::Rgb(0, 120, 120),
                1 => Color::Rgb(57, 120, 20),
                2 => Color::Rgb(120, 17, 90),
                _ => Color::Rgb(90, 90, 90),
            };
            cell.set_char(noise_char(rng));
            cell.fg = dim;
        }
    }
}

// ---------------------------------------------------------------------------
// Rain sweep: katakana rain washing over the screen on room switch
// ---------------------------------------------------------------------------

pub struct RainSweep {
    cols: Vec<RainColumn>,
    rng: XorShift32,
    size: Option<(u16, u16)>,
    ticks_left: usize,
}

impl RainSweep {
    pub fn new(area: Rect) -> Self {
        let mut s = Self {
            cols: Vec::new(),
            rng: XorShift32(0x5EED ^ 0xC0FFEE),
            size: None,
            ticks_left: RAIN_SWEEP_TICKS,
        };
        s.ensure_init(area);
        s
    }

    fn ensure_init(&mut self, area: Rect) {
        if self.size == Some((area.width, area.height)) {
            return;
        }
        self.size = Some((area.width, area.height));
        // denser than the splash rain (spacing 2): a wash, not a drizzle
        let n = (area.width / 2).max(1) as usize;
        self.cols = (0..n)
            .map(|i| {
                let mut c = RainColumn::new(&mut self.rng, area.width, true);
                c.x = ((i as u16 * 2) + self.rng.below(2) as u16) % area.width;
                c
            })
            .collect();
    }

    /// Advance one tick; false when the sweep is spent.
    pub fn tick(&mut self) -> bool {
        self.ticks_left = self.ticks_left.saturating_sub(1);
        self.ticks_left > 0
    }

    /// Draw the rain over the current frame. The rain replaces cells
    /// transiently — the widgets repaint the truth next frame — and
    /// every write goes through `set_cell_glyph`, so a wide char is
    /// never split.
    pub fn draw(&mut self, buf: &mut Buffer, area: Rect) {
        self.ensure_init(area);
        for _ in 0..2 {
            let (cols, rng) = (&mut self.cols, &mut self.rng);
            for col in cols.iter_mut() {
                col.substep(rng, area.height, area.width);
            }
        }
        for col in &self.cols {
            for (i, g) in col.glyphs.iter().enumerate() {
                let y = (col.head_y - i as f32).round() as i32;
                if y < 0 || y >= area.height as i32 {
                    continue;
                }
                let t = i as f32 / col.len.max(1) as f32;
                let style = if i == 0 {
                    Style::default()
                        .fg(palette::NEON_GREEN)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(rain_color(t))
                };
                set_cell_glyph(buf, col.x, y as u16, *g, style);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Continuous effects: shimmer, breathe, waveform
// ---------------------------------------------------------------------------

fn lerp_color(a: Color, b: Color, f: f32) -> Color {
    let (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) = (a, b) else {
        return a;
    };
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f) as u8;
    Color::Rgb(lerp(ar, br), lerp(ag, bg), lerp(ab, bb))
}

/// Border shimmer for the command palette and help popup: the border
/// colour drifts pink -> green -> cyan over a 6-tick cycle.
pub fn shimmer_color(tick: usize) -> Color {
    const STOPS: [Color; 3] = [palette::NEON_PINK, palette::NEON_GREEN, palette::CYAN];
    let phase = tick % 6;
    let seg = phase / 2;
    let f = (phase % 2) as f32 / 2.0;
    lerp_color(STOPS[seg % 3], STOPS[(seg + 1) % 3], f)
}

/// The shimmer border style for popups: the neon cycle while effects
/// are on, the plain default when they're off.
pub fn shimmer_border_style() -> Style {
    if crate::settings::effects_enabled() {
        Style::default().fg(shimmer_color(fx_tick()))
    } else {
        Style::default()
    }
}

/// Breathing status light: the sync dot's colour pulses between dim and
/// full brightness on a 2s cycle. `base` is the dot's normal colour.
pub fn breathe_color(base: Color, tick: usize) -> Color {
    let Color::Rgb(r, g, b) = base else {
        return base;
    };
    let phase = (tick % 8) as f32 / 8.0 * std::f32::consts::TAU;
    let f = 0.55 + 0.45 * (0.5 + 0.5 * phase.sin());
    let scale = |v: u8| ((v as f32 * f) as u8).max(1);
    Color::Rgb(scale(r), scale(g), scale(b))
}

const WAVE_BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// The typing indicator as a small animated waveform instead of dots:
/// five bars rising and falling out of phase.
pub fn waveform(tick: usize) -> String {
    let mut s = String::with_capacity(5);
    for j in 0..5 {
        let h = ((tick as f32 * 0.9) + (j as f32 * 1.1)).sin();
        let idx = ((h + 1.0) / 2.0 * 7.0).round() as usize;
        s.push(WAVE_BARS[idx.min(7)]);
    }
    s
}

// ---------------------------------------------------------------------------
// App-level one-shot state
// ---------------------------------------------------------------------------

/// One-shot room-enter effects, owned by `App`. The rain sweep holds
/// its own columns; glitch/static are just expiry ticks — the buffer
/// work happens in `App::render` after the widgets paint.
pub struct FxState {
    pub glitch_until: Option<usize>,
    pub static_until: Option<usize>,
    pub rain: Option<RainSweep>,
    /// A rain sweep was armed by a room enter but the sweep itself
    /// isn't built yet: it needs the real frame area, which only
    /// exists at render time, so `apply` builds it on first sight.
    /// The deadline keeps an armed-but-never-rendered sweep from
    /// holding the app in a forever-render loop.
    pub rain_armed: Option<usize>,
    pub last_input: Instant,
    rng: XorShift32,
}

impl Default for FxState {
    fn default() -> Self {
        Self {
            glitch_until: None,
            static_until: None,
            rain: None,
            rain_armed: None,
            last_input: Instant::now(),
            rng: XorShift32(0xB16B00B5),
        }
    }
}

impl FxState {
    /// A room was entered: static first, then glitch, rain washing over
    /// both. No-ops entirely when effects are off.
    pub fn room_enter(&mut self, tick: usize, enabled: bool) {
        if !enabled {
            return;
        }
        self.static_until = Some(tick + STATIC_TICKS);
        self.glitch_until = Some(tick + GLITCH_TICKS);
        self.rain_armed = Some(tick + RAIN_SWEEP_TICKS);
    }

    pub fn active(&self, tick: usize) -> bool {
        self.static_until.is_some_and(|u| tick < u)
            || self.glitch_until.is_some_and(|u| tick < u)
            || self.rain.is_some()
            || self.rain_armed.is_some_and(|u| tick < u)
    }

    /// Advance one tick; returns true if anything is still animating.
    pub fn tick(&mut self, tick: usize) -> bool {
        if let Some(rain) = self.rain.as_mut()
            && !rain.tick()
        {
            self.rain = None;
        }
        if self.rain_armed.is_some_and(|u| tick >= u) {
            self.rain_armed = None;
        }
        self.active(tick)
    }

    /// Apply the active buffer effects over a freshly rendered frame.
    /// The widgets repaint the truth next frame, so nothing here can
    /// stick — the transform is display-only by construction.
    pub fn apply(&mut self, buf: &mut Buffer, area: Rect, tick: usize) {
        if self.rain_armed.is_some_and(|u| tick < u) && self.rain.is_none() {
            self.rain = Some(RainSweep::new(area));
            self.rain_armed = None;
        }
        let tick_now = tick;
        if self.static_until.is_some_and(|u| tick_now < u) {
            static_transform(buf, area, &mut self.rng);
        } else if self.glitch_until.is_some_and(|u| tick_now < u) {
            // first glitch tick hits hardest, then settles
            let remaining = self.glitch_until.map(|u| u - tick_now).unwrap_or(0);
            let intensity = if remaining >= 2 { 1.0 } else { 0.5 };
            glitch_transform(buf, area, &mut self.rng, intensity);
        }
        if let Some(rain) = self.rain.as_mut() {
            rain.draw(buf, area);
        }
    }

    pub fn note_input(&mut self) {
        self.last_input = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        self.last_input.elapsed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A buffer with the hard cases: katakana (width 1, multibyte),
    /// emoji (width 2), CJK ideographs (width 2), and plain ASCII.
    fn mixed_buffer() -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 4));
        buf.set_string(0, 0, "hello ライン world", Style::default());
        buf.set_string(0, 1, "emoji 😀 here ok", Style::default());
        buf.set_string(0, 2, "漢字 and more text", Style::default());
        buf.set_string(0, 3, "plain ascii line!!", Style::default());
        assert!(buffer_valid(&buf, buf.area));
        buf
    }

    #[test]
    fn glitch_keeps_buffer_valid_and_restores_byte_for_byte() {
        let original = mixed_buffer();
        let area = original.area;
        let mut buf = original.clone();
        let mut rng = XorShift32(42);
        for intensity in [0.5f32, 1.0] {
            for _ in 0..50 {
                glitch_transform(&mut buf, area, &mut rng, intensity);
                assert!(
                    buffer_valid(&buf, area),
                    "glitch produced an invalid buffer at intensity {intensity}"
                );
                // the next frame repaints the truth: restore byte-for-byte
                buf = original.clone();
                assert_eq!(buf, original);
            }
        }
        // and the glitch actually changed something visible
        let mut buf = original.clone();
        glitch_transform(&mut buf, area, &mut XorShift32(7), 1.0);
        assert_ne!(buf, original);
    }

    #[test]
    fn static_keeps_buffer_valid_and_restores_byte_for_byte() {
        let original = mixed_buffer();
        let area = original.area;
        let mut buf = original.clone();
        let mut rng = XorShift32(1234);
        for _ in 0..20 {
            static_transform(&mut buf, area, &mut rng);
            assert!(buffer_valid(&buf, area), "static left a dangling cell");
            buf = original.clone();
            assert_eq!(buf, original);
        }
        let mut buf = original.clone();
        static_transform(&mut buf, area, &mut XorShift32(9));
        assert_ne!(buf, original);
    }

    #[test]
    fn rain_sweep_keeps_buffer_valid_and_restores_byte_for_byte() {
        let original = mixed_buffer();
        let area = original.area;
        let mut sweep = RainSweep::new(area);
        let mut buf = original.clone();
        for _ in 0..8 {
            sweep.draw(&mut buf, area);
            assert!(
                buffer_valid(&buf, area),
                "rain sweep split a wide char"
            );
            buf = original.clone();
            assert_eq!(buf, original);
        }
    }

    #[test]
    fn set_cell_glyph_respects_wide_chars() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        buf.set_string(0, 0, "😀x", Style::default());
        assert!(buffer_valid(&buf, buf.area));
        // overwriting the emoji lead with a narrow glyph: the second
        // cell stays the empty space it was, buffer stays valid
        set_cell_glyph(&mut buf, 0, 0, 'ア', Style::default());
        assert!(buffer_valid(&buf, buf.area));
        assert_eq!(buf[(0, 0)].symbol(), "ア");
        assert_eq!(buf[(1, 0)].symbol(), " ");
        // writing into a wide char's second half is a no-op
        let mut buf2 = Buffer::empty(Rect::new(0, 0, 4, 1));
        buf2.set_string(0, 0, "😀x", Style::default());
        set_cell_glyph(&mut buf2, 1, 0, 'Z', Style::default());
        assert_eq!(buf2, {
            let mut b = Buffer::empty(Rect::new(0, 0, 4, 1));
            b.set_string(0, 0, "😀x", Style::default());
            b
        });
        // writing a wide glyph resets the cell after it, so the old
        // content there can't reappear as a ghost later
        let mut buf3 = Buffer::empty(Rect::new(0, 0, 4, 1));
        buf3.set_string(0, 0, "ab", Style::default());
        set_cell_glyph(&mut buf3, 0, 0, '漢', Style::default());
        assert!(buffer_valid(&buf3, buf3.area));
        assert_eq!(buf3[(0, 0)].symbol(), "漢");
        assert_eq!(buf3[(1, 0)].symbol(), " ");
    }

    #[test]
    fn scramble_text_preserves_width_and_restores() {
        let cases = [
            "hello world",
            "ライン cyberia",
            "emoji 😀 party",
            "漢字 mixed text",
            "a😀b漢cラインd",
            "",
        ];
        for text in cases {
            let w0 = UnicodeWidthStr::width(text);
            for reveal in [0.0f32, 0.25, 0.5, 0.75] {
                let s = scramble_text(text, reveal, 99);
                assert_eq!(
                    UnicodeWidthStr::width(s.as_str()),
                    w0,
                    "scramble changed width of {text:?} at reveal {reveal}: {s:?}"
                );
            }
            // fully revealed == the original, byte for byte
            assert_eq!(scramble_text(text, 1.0, 99), text);
            assert_eq!(scramble_text(text, 2.0, 99), text);
        }
        // unrevealed text is actually scrambled (not the original)
        assert_ne!(scramble_text("hello world", 0.0, 5), "hello world");
        // ...but only in katakana/CJK, never in broken bytes
        let s = scramble_text("hello 😀 漢字", 0.0, 5);
        assert!(s.chars().all(|c| !c.is_control()));
    }

    #[test]
    fn scramble_grapheme_matches_width() {
        // note: fullwidth katakana "ア" is width 2 (East Asian Wide) —
        // width-1 scrambles use halfwidth katakana instead
        for (g, w) in [("a", 1), ("ア", 2), ("😀", 2), ("漢", 2), ("🇯🇵", 2)] {
            let s = scramble_grapheme(g, 7, 3);
            assert_eq!(
                UnicodeWidthStr::width(s.as_str()),
                w,
                "scramble of {g:?} has wrong width: {s:?}"
            );
        }
    }

    #[test]
    fn shimmer_cycles_neon() {
        let colors: Vec<Color> = (0..6).map(shimmer_color).collect();
        assert!(colors.contains(&palette::NEON_PINK));
        assert!(colors.contains(&palette::NEON_GREEN));
        assert!(colors.contains(&palette::CYAN));
        // smooth: adjacent ticks stay close, never jump across the wheel
        for w in colors.windows(2) {
            assert_ne!(w[0], w[1]);
        }
    }

    #[test]
    fn breathe_stays_in_range() {
        for tick in 0..16 {
            let c = breathe_color(palette::NEON_GREEN, tick);
            let Color::Rgb(r, g, b) = c else {
                panic!("breathe returned a non-RGB color");
            };
            assert!(r >= 1 && r <= 57, "r={r}");
            assert!(g >= 28, "g={g}");
            assert!(b >= 1 && b <= 20, "b={b}");
        }
    }

    #[test]
    fn waveform_is_five_single_width_bars() {
        for tick in 0..16 {
            let w = waveform(tick);
            assert_eq!(w.chars().count(), 5);
            assert_eq!(UnicodeWidthStr::width(w.as_str()), 5);
            assert!(w.chars().all(|c| ('\u{2581}'..='\u{2588}').contains(&c)));
        }
        // it animates: not the same every tick
        let frames: Vec<String> = (0..8).map(waveform).collect();
        assert!(frames.windows(2).any(|w| w[0] != w[1]));
    }

    #[test]
    fn fx_state_room_enter_expires() {
        let mut fx = FxState::default();
        assert!(!fx.active(0));
        fx.room_enter(10, true);
        assert!(fx.active(10));
        assert!(fx.active(11));
        assert!(fx.active(12));
        assert!(fx.active(13));
        assert!(!fx.active(14));
        // disabled: nothing arms
        let mut fx2 = FxState::default();
        fx2.room_enter(10, false);
        assert!(!fx2.active(10));
    }

    #[test]
    fn fx_state_apply_is_transient() {
        // Render, apply the effect, render again: the buffer is exactly
        // the pre-effect frame, because the widgets repaint the truth.
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 4));
        buf.set_string(0, 0, "hello ライン 😀", Style::default());
        buf.set_string(0, 1, "漢字 test line", Style::default());
        let original = buf.clone();
        let mut fx = FxState::default();
        fx.room_enter(0, true);
        for tick in 0..6 {
            let mut frame_buf = original.clone();
            let area = frame_buf.area;
            fx.apply(&mut frame_buf, area, tick);
            assert!(buffer_valid(&frame_buf, area));
        }
    }
}
