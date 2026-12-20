use crate::atlas::{GlyphAtlas, SizeAtlas};
use crate::config::{self, Rgba};
use crate::controller::GameController;
use crate::egg::{self, EasterEgg};
use crate::ether::{Ether, EtherFrame, PASSBAND, TAPE_LINES};
use crate::morse;
use crate::rhythm::Rhythm;
use crate::scores::{self, HighScores};
use crate::state::{GameState, State};
use crate::words::WordGenerator;
use macroquad::material::{load_material, Material, MaterialParams};
use macroquad::prelude::*;
use macroquad::text::{draw_text_ex, measure_text, Font, TextParams};
use macroquad::texture::{draw_texture_ex, DrawTextureParams, Texture2D};
use std::collections::HashMap;
use time::OffsetDateTime;

const INK: Rgba = [35, 32, 60, 255];
const INK_BLUE: Rgba = [30, 60, 140, 255];
const INK_RED: Rgba = [175, 40, 35, 255];
const INK_AMBER: Rgba = [190, 120, 20, 255];
const INK_GREEN: Rgba = [40, 120, 50, 255];
const CARD_PAPER: Rgba = [214, 200, 164, 255];
const SHADOW_OFFSET: Vec2 = vec2(5.0, 7.0);
const SHADOW_STEPS: i32 = 7;
const EDGE_SHADE: f32 = 14.0;
const STATUS_LEDS: &str = "TX  RX  CD  ";
const CARD_LIFT_PX: f32 = 10.0;
const SAMPLE_WORDS: [(&str, &str); 3] = [("easy", "MAIL"), ("hard", "SERVER"), ("telegram", "CQD")];
pub const SAMPLE_WPM: f64 = 12.0;
const STAMP_DROP_SECONDS: f64 = 0.09;

/// Difficulty-select animation state (Main's card_lift/stamp/sample view
/// state), computed by the app each frame.
#[derive(Clone, Copy)]
pub struct LicenseAnim {
    /// 0..1 per card, eased with smoothstep at draw time.
    pub card_lift: [f32; 3],
    /// Seconds since the APPROVED stamp started; <0: no stamp.
    pub stamp_elapsed: f64,
    /// Sample word letter sounding now (-1: none).
    pub sample_letter: i32,
}

impl Default for LicenseAnim {
    fn default() -> Self {
        Self {
            card_lift: [1.0, 0.0, 0.0],
            stamp_elapsed: -1.0,
            sample_letter: -1,
        }
    }
}

fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
const HINT_MORSE_UNIT: f32 = 5.0;
const HINT_GAP: f32 = 14.0;
const CHART_MORSE_UNIT: f32 = 4.0;
const WORD_SCALE: u16 = 2;
const WORD_SLOT_COLS: i32 = 7;
const GLOW_RINGS: [f32; 4] = [2.0, 4.5, 7.5, 11.0];
const GLOW_ALPHA: f32 = 0.2;
const GLOW_DIRS: i32 = 8;
const PANEL_SEPARATORS: [i32; 4] = [29, 40, 49, 59];
const PANEL_COL_SESSION: i32 = 2;
const PANEL_COL_SPEED: i32 = 31;
const PANEL_COL_SENT: i32 = 42;
const PANEL_COL_ERRORS: i32 = 51;
const PANEL_COL_STREAK: i32 = 61;
const SESSION_BAR_CELLS: i32 = 20;
const LOG_TOP_ROW: i32 = 18;
const LOG_ROWS: i32 = 7;
const LOG_ROLLER_H: f32 = 16.0;
const LOG_LINES: i32 = 6;
const EGG_RED: Rgba = [255, 70, 50, 255];
const EGG_GREEN: Rgba = [90, 255, 110, 255];
const EGG_AMBER: Rgba = [255, 190, 60, 255];
const EGG_FLUX: Rgba = [255, 250, 200, 255];
const NEON_GLOW_ORANGE: Rgba = [200, 140, 80, 255];
const NEON_GLOW_GREEN: Rgba = [80, 160, 80, 255];
const NEON_GLOW_RED: Rgba = [160, 80, 80, 255];

/// Halo blit: the cached texture holds the glow's composed ring alpha at
/// full strength; the shader recolors it with the glow color and rescales
/// the alpha to the frame's strength.
const GLOW_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;

varying lowp vec2 uv;
varying lowp vec4 color;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    uv = texcoord;
    color = color0 / 255.0;
}"#;

const GLOW_FRAGMENT: &str = r#"#version 100
precision mediump float;

varying lowp vec2 uv;
varying lowp vec4 color;

uniform sampler2D Texture;

void main() {
    // The halo atlas carries the composed ring coverage in rgb (the
    // alpha channel composes wrong inside render targets: the shared
    // color blend state squares the source alpha there).
    float a = texture2D(Texture, uv).r;
    // Approximation: the strength-scaled ring stack is
    // 1-prod(1-a_i*s), which from the stored A = 1-prod(1-a_i) alone is
    // only recoverable as 1-(1-A)^s when all a_i are equal; with the
    // decreasing ring alphas (0.20/0.15/0.10/0.05) the error stays around
    // one percentage point of coverage at the strengths used. A plain A*s
    // tint would visibly dim half-strength halos. The strength rides in
    // the vertex alpha so halos of different strengths batch into one
    // draw call (per-draw-call cost dominates on the Pi 1B).
    float scaled = 1.0 - pow(max(1.0 - a, 0.0001), color.a);
    gl_FragColor = vec4(color.rgb, scaled);
}"#;

/// One glyph's pre-rendered glow halo: a slot in the shared halo atlas
/// holding the 32-ring stack at full strength (composed coverage in rgb).
/// gx/gy are the glyph's draw position inside the slot, so the blit
/// registers pixel-exactly with the core glyph drawn at the same center.
/// glyph_w/line_height/ascent are the measured dims, cached so the frame
/// loop never re-measures a cached glyph.
#[derive(Clone, Copy)]
struct GlowHalo {
    slot: Rect,
    gx: f32,
    gy: f32,
    glyph_w: f32,
    line_height: f32,
    ascent: f32,
}

/// Screen draw position of a cached glyph, from its stored dims (same
/// rounding as glyph_draw_pos, without re-measuring).
fn halo_glyph_pos(center: Vec2, halo: &GlowHalo) -> Vec2 {
    vec2(
        (center.x - halo.glyph_w / 2.0).round(),
        (center.y - halo.line_height / 2.0 + halo.ascent).round(),
    )
}

/// All halos live in one atlas so every halo blit in a frame batches into
/// a single draw call; per-draw-call cost dominates on the Pi 1B.
const GLOW_ATLAS_SIZE: u32 = 1024;

const VGA: [Rgba; 16] = [
    [0, 0, 0, 255],
    [170, 0, 0, 255],
    [0, 170, 0, 255],
    [170, 85, 0, 255],
    [0, 0, 170, 255],
    [170, 0, 170, 255],
    [0, 170, 170, 255],
    [170, 170, 170, 255],
    [85, 85, 85, 255],
    [255, 85, 85, 255],
    [85, 255, 85, 255],
    [255, 255, 85, 255],
    [85, 85, 255, 255],
    [255, 85, 255, 255],
    [85, 255, 255, 255],
    [255, 255, 255, 255],
];

const LOGO_ROWS: [(&str, &str, &str); 13] = [
    (
        "                              ▄▄  ▄▄   ▄▄   ▄▄▄▄▄   ▄▄▄▄▄▄    ▄▄▄▄▄▄  ▄▄▄▄▄▄▄  ",
        "7777777777777777777777777777776e77bb777bb777bbbbb777bbbbbb7777bbbbbb77bbbbbbb77",
        "0000000000000000000000000000000000000000000000000000000000000000000000000000000",
    ),
    (
        "                 ▄▄▄▄▄▄▀▀▀▀▀▀▀    ███▄████▄███▄▄██▄ ███▄▄██▄ ███▄▄▄▄▄▄███▄▄▄▄▄▄",
        "77777777777777777666e66e666e667777bbbbbbb38bb388bb37bb388bb37bb3888888bb3888888",
        "0000000000000000000000060000000000000000000000330000000330000000333330000333330",
    ),
    (
        "   ▄▀▀▀▀▄        ▀                ▀▀█▀█▀▀██▀▀██ ▀▀██▀▀▀▀▀▀█▄█ ▀▀▀▀▀▄  ▀▀▀▀▀▄   ",
        "7777ffff877777777e7777777777777777bb3b3bb38bb387bb38bbbbbb3887bbbbb377bbbbb3777",
        "0000777700000000060000000000000000330703300330003300333333030003333000333330000",
    ),
    (
        "    ▀▀█▀  ▄▄▄▄▄▄▄▀                ████ ████████ ████████▀█▀▀    ▀▀███▄████▀▀▀  ",
        "777788887766e666e67777777777777777331873318331873318331833887777883318331888877",
        "0000070000000000600000000000000000000000000000000000000000300000000000000000000",
    ),
    (
        "     ██ ▄▀▀                       ████ ████▀██▀▄████████ ███▄▀█▄▄▄███████▀▄▄▄  ",
        "777777876e677777777777777777777777111871118111811118111871118111111118111811177",
        "0000000006000000000000000000000000000000000000100000000000000000000000000100000",
    ),
    (
        "▀  ▄▄▄▀▄▀ ▄▄▄▄▄▄▄▄▄                ▀▄█  ▀▄█  ▀▄▄▄▄█▀ ▀▄█  ▀▄█  ▀▄▄▄▄█▀ ▀▄▄▄▄▄▄▄",
        "677fff8f67bbbbbbbbb777777777777777718877188771888888718877188771888888718888888",
        "0000077000000000000000000000000000001000010000111100001000010000111100001111110",
    ),
    (
        "   █▄▀▄▀█▀▀▀▀▀▀▀▀▀▀▀█▄▄█▀▀▀▀▄              ██▀▀▀█▄  ██▀▀▀█▄  ▄█▀▀▀▀▀▄          ",
        "77778888bbb3333333bbbb7fffff777777777777777bbbbbbb77bbbbbbb77bbbbbbb37777777777",
        "0000777303311111113300007777000000000000000003330000003330000003333300000000000",
    ),
    (
        "   ██▀███▀▀  ▄▄   ▀▀▀▀███████▀             ██▄▀▀█▀█▄██▄▀▀█▀█▄▀█▄▀▀▀▀▀▀         ",
        "7777787881177787771138888888887777777777777bbb88bb38bbb88bb38bbb888888777777777",
        "0000070000000000000011000000000000000000000003330300003330300003333000000000000",
    ),
    (
        "   ██████    ▀█  ▄▀▀▀▄▀▀▀▀▀▀▀▀▀            ██▀▄▄██▀▀██▀▄▄██▀▀  ▀▄▄██▄          ",
        "7777777887777f8777fff8133888888777777777777333883388333883388773883317777777777",
        "0000000000000700007770011000000000000000000001330010001330010000330000000000000",
    ),
    (
        " ▄▄▄▄▄▄▀▀▄▄▄▄▀▀▄▄▄▄▀▄▄▄▄▄▄▄▄▄▄             ▀▀██ ▀▀██▀▀██ ▀▀██▄▄   ▀▀██         ",
        "7bbbbbb88bbbbf8bbbb8bbbbbbbbbb7777777777777331873318331873318117773318777777777",
        "0007777330000330000300000000000000000000000110001100110001100000001100000000000",
    ),
    (
        " ███████████████████████████████           ▀██████▄█▀██████▄█ ▀█████▄█         ",
        "7333333333333333333333333333338877777777777111111188111111188711111188777777777",
        "0000000000000000000000000000000000000000000000000010000000010000000010000000000",
    ),
    (
        " ▀▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄██             ▀▀▀▀▀▀   ▀▀▀▀▀▀    ▀▀▀▀▀          ",
        "7188888888888888888888888888888877777777777778888887778888887777888887777777777",
        "0011111111111111111111111111110000000000000000000000000000000000000000000000000",
    ),
    (
        "                                  ▀▀▀ ▀▀▀   ▀▀▀ ▀▀▀ ▀▀▀   ▀ ▀▀▀ ▀   ▀ ▀ ▀   ▀  ",
        "7777777777777777777777777777777777bbb7bbb777bbb7bbb7bbb777b7bbb7b777b7b7b777b77",
        "0000000000000000000000000000000000333033300033303330333000303330300030303000300",
    ),
];

/// The four tape-mechanism frame sheets (see --export-tape).
pub struct TapeSheets {
    pub reel: Texture2D,
    pub roller: Texture2D,
    pub stylus: Texture2D,
    pub lamp: Texture2D,
}

pub struct Renderer {
    /// Column of the status bar's modem lamps (set by draw_status_bar's
    /// text layout, read by draw_status_leds on the dynamic layer).
    status_led_col: std::cell::Cell<i32>,
    pub font: Font,
    /// Godot-exact glyph masks (see src/atlas.rs): the reference rasterizes
    /// this font with AA off, macroquad does not — blit the real masks.
    atlas: GlyphAtlas,
    pub paper_grain: Texture2D,
    tape: TapeSheets,
    pub wordmark: Texture2D,
    pub qr: Texture2D,
    pub width: f32,
    pub height: f32,
    pub font_size: u16,
    pub char_w: f32,
    pub char_h: f32,
    pub cols: i32,
    pub rows: i32,
    stamp_rt: RenderTarget,
    stamp_ready: std::cell::Cell<bool>,
    /// Shared halo atlas; slots are shelf-packed and never evicted.
    glow_atlas: RenderTarget,
    /// Cleared once before the first slot render.
    glow_atlas_ready: std::cell::Cell<bool>,
    /// Bumped when a new glow halo is baked: the incremental composite's
    /// letter key rides it, so a letter drawn halo-less (halo baked a
    /// frame later) gets redrawn with it.
    glow_generation: std::cell::Cell<u64>,
    /// Atlas exhausted (not expected: the used (char, size) set is dozens
    /// of slots); further glyphs keep the 33-draw fallback.
    glow_atlas_full: std::cell::Cell<bool>,
    /// Shelf packer cursor: x, y, current row height.
    glow_cursor: std::cell::RefCell<(f32, f32, f32)>,
    /// Neon glow halos by (char, size). Bounded by construction: only
    /// glyphs actually drawn with glow get an entry (word/callsign letters
    /// and egg text at 2-3 sizes — dozens of slots), so no eviction.
    glow_halos: std::cell::RefCell<HashMap<(char, u16), GlowHalo>>,
    /// Glyphs drawn without a cached halo this frame; rendered at the next
    /// frame's safe point (ensure_glow_halos, before any camera is set).
    glow_pending: std::cell::RefCell<Vec<(char, u16)>>,
    /// Memoized status-clock text keyed by epoch minute: the text only
    /// changes once a minute, but now_local() is a libc call per query.
    clock_cache: std::cell::RefCell<(i64, String)>,
    /// Strength-rescaling blit material; None (shader compile failed)
    /// falls back to the original 33-draw stack.
    glow_material: Option<Material>,
    /// Story-6b egg profile: measurement-only cost-center skips, env-gated
    /// and read once at startup, so a same-binary Pi A/B can attribute the
    /// egg frame time (MORSE_EGG_BLANK / _NO_NEON / _NO_TRAILS / _NO_FLUX).
    egg_profile: EggProfile,
    /// The ether monitor's static base (panel metal, dial scale, meter
    /// face, roller), baked by ensure_ether_panel_base at the
    /// frame-top safe point and blitted by draw_ether_monitor; only the
    /// live parts (pointer, marks, needle, lamps, paper lines) redraw per
    /// frame, which keeps the menu's dynamic layer in the single-digit-ms
    /// ballpark on the Pi 1B.
    ether_base_rt: RenderTarget,
    /// Invalidator for ether_base_rt: screen size + glow step.
    ether_base_key: std::cell::Cell<Option<(i32, i32, i32)>>,
    /// The teleprinter paper and ink (year + copied lines + cursor),
    /// baked by ensure_ether_paper when the printing changes — the lines
    /// are per-glyph draws, too many to redraw at the keying-driven
    /// composite rate on the Pi 1B.
    ether_paper_rt: RenderTarget,
    /// Invalidator for ether_paper_rt: the paper's content key.
    ether_paper_key: std::cell::Cell<String>,
    /// Bake the panel base into ether_base_rt (Pi/CRT paths, where the
    /// scene goes through a render target anyway) or draw it directly
    /// (flat golden path: byte-space blending inside the base RT would
    /// shift alpha-blended panel pixels against the sRGB references).
    /// Set by App once it knows the draw path.
    pub ether_panel_cached: bool,
    pub theme: crate::theme::Theme,
    pub offset_x: f32,
    pub offset_y: f32,
}

/// How the Playing abort is armed (Main.abort_by_morse + the window),
/// passed to the banner queue.
pub struct AbortState {
    pub by_morse: bool,
    pub armed_until: f64,
}

/// Identity of the egg's post-jump picture; see Renderer::egg_frame_key.
#[derive(Clone, PartialEq, Eq)]
pub struct EggFrameKey {
    scott: bool,
    roads: bool,
    prompt: bool,
    /// The exact LAST TIME DEPARTED string the frame shows.
    departed: String,
}

/// The departed-clock label, computed once per frame by the caller and
/// passed to both the frame key and the draw so they cannot drift apart
/// across a minute rollover.
pub fn egg_departed_label() -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    format!("OCT 15 2026 {:02}:{:02}", now.hour(), now.minute())
}

// The circuits-phase visibility predicates, shared by the draw and the
// frame key so the cached picture can never drift from a live draw.
fn egg_scott_on(t: f64) -> bool {
    t > 1.4 && (t * 2.5) as i64 % 4 != 3
}

fn egg_roads_on(t: f64) -> bool {
    t > 2.4
}

fn egg_prompt_on(t: f64) -> bool {
    t > egg::MIN_SHOW - egg::ACCEL && (t * 2.0) as i64 % 2 == 0
}

struct EggProfile {
    /// Draw only the egg background: isolates CRT + frame overhead.
    blank: bool,
    /// Skip all egg neon text (halo + core).
    no_neon: bool,
    /// Skip the fire trails.
    no_trails: bool,
    /// Skip the flux capacitor animation.
    no_flux: bool,
    /// Skip only the halo blits (phase 1) of neon text.
    no_halo_blit: bool,
    /// Skip only the core glyphs (phase 2) of neon text.
    no_core: bool,
}

impl Renderer {
    pub fn new(
        font: Font,
        paper_grain: Texture2D,
        tape: TapeSheets,
        wordmark: Texture2D,
        qr: Texture2D,
        width: f32,
        height: f32,
    ) -> Self {
        let mut renderer = Self {
            status_led_col: std::cell::Cell::new(-1),
            font,
            atlas: GlyphAtlas::load(),
            paper_grain,
            tape,
            wordmark,
            qr,
            width,
            height,
            font_size: 21,
            char_w: 12.0,
            char_h: 24.0,
            cols: 80,
            rows: 25,
            offset_x: 0.0,
            offset_y: 0.0,
            stamp_rt: render_target(256, 96),
            stamp_ready: std::cell::Cell::new(false),
            glow_atlas: render_target(GLOW_ATLAS_SIZE, GLOW_ATLAS_SIZE),
            glow_atlas_ready: std::cell::Cell::new(false),
            glow_generation: std::cell::Cell::new(0),
            glow_atlas_full: std::cell::Cell::new(false),
            glow_cursor: std::cell::RefCell::new((0.0, 0.0, 0.0)),
            glow_halos: std::cell::RefCell::new(HashMap::new()),
            glow_pending: std::cell::RefCell::new(Vec::new()),
            clock_cache: std::cell::RefCell::new((-1, String::new())),
            // MORSE_NO_HALO=1 forces the 33-draw fallback (A/B debugging).
            glow_material: if crate::config::env_flag("MORSE_NO_HALO") {
                None
            } else {
                load_material(
                    ShaderSource::Glsl {
                        vertex: GLOW_VERTEX,
                        fragment: GLOW_FRAGMENT,
                    },
                    MaterialParams {
                        // Same alpha blending as the default material; the
                        // default PipelineParams would disable blending and the
                        // halo quad would overwrite the scene opaquely.
                        pipeline_params: PipelineParams {
                            color_blend: Some(macroquad::miniquad::BlendState::new(
                                macroquad::miniquad::Equation::Add,
                                macroquad::miniquad::BlendFactor::Value(
                                    macroquad::miniquad::BlendValue::SourceAlpha,
                                ),
                                macroquad::miniquad::BlendFactor::OneMinusValue(
                                    macroquad::miniquad::BlendValue::SourceAlpha,
                                ),
                            )),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .map_err(|err| eprintln!("glow: load_material failed: {err}; using draw stack"))
                .ok()
            },
            ether_base_rt: render_target(2, 2),
            ether_base_key: std::cell::Cell::new(None),
            ether_paper_rt: render_target(2, 2),
            ether_paper_key: std::cell::Cell::new(String::new()),
            ether_panel_cached: false,
            theme: crate::theme::Theme::Classic,
            egg_profile: EggProfile {
                blank: crate::config::env_flag("MORSE_EGG_BLANK"),
                no_neon: crate::config::env_flag("MORSE_EGG_NO_NEON"),
                no_trails: crate::config::env_flag("MORSE_EGG_NO_TRAILS"),
                no_flux: crate::config::env_flag("MORSE_EGG_NO_FLUX"),
                no_halo_blit: crate::config::env_flag("MORSE_EGG_NO_HALO_BLIT"),
                no_core: crate::config::env_flag("MORSE_EGG_NO_CORE"),
            },
        };
        renderer.recompute(width, height);
        renderer
    }

    pub fn recompute(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
        self.cols = ((width / self.char_w) as i32).max(80);
        self.rows = ((height / self.char_h) as i32).max(25);
        self.offset_x = (width - self.cols as f32 * self.char_w) / 2.0;
        self.offset_y = (height - self.rows as f32 * self.char_h) / 2.0;
        let region = self.ether_monitor_rect();
        self.ether_base_rt = render_target(region.w.max(1.0) as u32, region.h.max(1.0) as u32);
        self.ether_base_rt.texture.set_filter(FilterMode::Nearest);
        self.ether_base_key.set(None);
        let (_, _, _, paper, roller) = self.ether_panel_geom(region);
        self.ether_paper_rt = render_target(
            paper.w.max(1.0) as u32,
            (roller.y - paper.y).max(1.0) as u32,
        );
        self.ether_paper_rt.texture.set_filter(FilterMode::Nearest);
        self.ether_paper_key.set(String::new());
    }

    pub fn palette(&self) -> &'static crate::theme::Palette {
        crate::theme::palette(self.theme)
    }

    pub fn garland_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + self.char_w,
            self.offset_y,
            (self.cols - 2) as f32 * self.char_w,
            self.char_h,
        )
    }

    /// Alternating bulb garland along the top frame border (row 0).
    /// Drawn in a single small strip at ~1.5 Hz in the incremental composite.
    pub fn draw_garland(&self, phase: u8) {
        let rect = self.garland_rect();
        let start_x = rect.x + 12.0;
        let end_x = rect.x + rect.w - 12.0;
        let step = 42.0;
        let wire_y = rect.y + self.char_h * 0.42;
        let mut x = start_x;
        let mut idx = 0usize;
        while x + step <= end_x {
            let sag = if (idx & 1) == 0 { 5.0 } else { 3.5 };
            draw_line(
                x,
                wire_y,
                x + step * 0.5,
                wire_y + sag,
                1.5,
                rgba(crate::theme::GARLAND_WIRE),
            );
            draw_line(
                x + step * 0.5,
                wire_y + sag,
                x + step,
                wire_y,
                1.5,
                rgba(crate::theme::GARLAND_WIRE),
            );
            let bulb_x = x + step * 0.5;
            let bulb_y = wire_y + sag + 3.0;
            let base = crate::theme::GARLAND_BULBS[idx % crate::theme::GARLAND_BULBS.len()];
            let lit = (idx as u8 % 2) == (phase % 2);
            if lit {
                draw_circle(bulb_x, bulb_y, 7.0, rgba(alpha(base, 0.28)));
                draw_circle(bulb_x, bulb_y, 3.8, rgba(base));
            } else {
                draw_circle(bulb_x, bulb_y, 3.2, darken(base, 0.55));
            }
            x += step;
            idx += 1;
        }
    }

    fn draw_santa_hat(&self, corner: Vec2) {
        // Small hat perched slightly tilted over the card's top-left corner.
        let brim_left = corner + vec2(-6.0, 2.0);
        let brim_right = corner + vec2(28.0, -4.0);
        let tip = corner + vec2(4.0, -24.0);
        let pom = tip + vec2(-5.0, 4.0);
        draw_triangle(brim_left, brim_right, tip, rgba(crate::theme::HAT_RED));
        draw_line(
            brim_left.x,
            brim_left.y,
            brim_right.x,
            brim_right.y,
            7.0,
            rgba(crate::theme::HAT_WHITE),
        );
        draw_circle(pom.x, pom.y, 4.5, rgba(crate::theme::HAT_WHITE));
    }

    fn draw_mini_tree(&self, center_x: f32, bottom_y: f32, height: f32) {
        let h = height.max(64.0);
        let trunk_w = (h * 0.12).max(6.0);
        let trunk_h = (h * 0.16).max(8.0);
        draw_rectangle(
            center_x - trunk_w / 2.0,
            bottom_y - trunk_h,
            trunk_w,
            trunk_h,
            rgba(crate::theme::TRUNK),
        );
        let tiers = [
            (0.14, 0.50, 0.42, crate::theme::PINE_DARK),
            (0.36, 0.72, 0.34, crate::theme::PINE_MID),
            (0.58, 0.90, 0.25, crate::theme::PINE_LIGHT),
        ];
        for (low, high, half_w, color) in tiers {
            let y0 = bottom_y - h * low;
            let y1 = bottom_y - h * high;
            let hw = h * half_w;
            draw_triangle(
                vec2(center_x - hw, y0),
                vec2(center_x + hw, y0),
                vec2(center_x, y1),
                rgba(color),
            );
        }
        let ornaments = [
            (-0.18, 0.28, crate::theme::GARLAND_BULBS[0]),
            (0.16, 0.24, crate::theme::GARLAND_BULBS[1]),
            (0.02, 0.36, crate::theme::GARLAND_BULBS[3]),
            (-0.12, 0.50, crate::theme::GARLAND_BULBS[1]),
            (0.11, 0.48, crate::theme::GARLAND_BULBS[0]),
            (0.0, 0.68, crate::theme::GARLAND_BULBS[3]),
        ];
        for (ox, oy, color) in ornaments {
            draw_circle(
                center_x + h * ox,
                bottom_y - h * oy,
                (h * 0.036).max(2.5),
                rgba(color),
            );
        }
        // Star topper.
        let star = vec2(center_x, bottom_y - h * 0.93);
        let r = (h * 0.075).max(5.0);
        draw_circle(star.x, star.y, r * 1.4, rgba(alpha(crate::theme::GOLD_STAR, 0.28)));
        draw_line(
            star.x - r,
            star.y,
            star.x + r,
            star.y,
            2.0,
            rgba(crate::theme::GOLD_STAR),
        );
        draw_line(
            star.x,
            star.y - r,
            star.x,
            star.y + r,
            2.0,
            rgba(crate::theme::GOLD_STAR),
        );
        let d = r * 0.7;
        draw_line(
            star.x - d,
            star.y - d,
            star.x + d,
            star.y + d,
            1.5,
            rgba(crate::theme::GOLD_STAR),
        );
        draw_line(
            star.x - d,
            star.y + d,
            star.x + d,
            star.y - d,
            1.5,
            rgba(crate::theme::GOLD_STAR),
        );
    }

    fn draw_snowflake(&self, center: Vec2, radius: f32, color: Color) {
        for k in 0..3 {
            let angle = k as f32 * std::f32::consts::PI / 3.0;
            let dir = Vec2::from_angle(angle) * radius;
            draw_line(
                center.x - dir.x,
                center.y - dir.y,
                center.x + dir.x,
                center.y + dir.y,
                1.6,
                color,
            );
            for sign in [-1.0f32, 1.0] {
                let tick_base = center + dir * (0.6 * sign);
                for side in [-0.55f32, 0.55] {
                    let branch = Vec2::from_angle(angle + side) * (radius * 0.34 * sign);
                    draw_line(
                        tick_base.x,
                        tick_base.y,
                        tick_base.x + branch.x,
                        tick_base.y + branch.y,
                        1.2,
                        color,
                    );
                }
            }
        }
        draw_circle(center.x, center.y, radius * 0.16, color);
    }

    /// The ether monitor's rect on screen (receiver panel + teleprinter
    /// paper): the dynamic layer's redraw region and the base cache's
    /// geometry.
    pub fn ether_monitor_rect(&self) -> Rect {
        let top = self.offset_y + 25.0 * self.char_h + 3.0;
        let h = (self.rows - 3 - 25) as f32 * self.char_h - 8.0;
        Rect::new(
            self.offset_x + 2.0 * self.char_w,
            top,
            (self.cols - 4) as f32 * self.char_w,
            h,
        )
    }

    /// The complete menu (static layer + living ether monitor). The
    /// direct screenshot/golden path uses this: it has no cache and must
    /// draw the whole picture in one pass. The interactive path bakes
    /// only draw_main_menu_static into the cache and draws
    /// draw_menu_dynamic over it each time the ether's frame key changes.
    pub fn draw_main_menu(
        &self,
        state: &GameState,
        scores: &HighScores,
        key_online: bool,
        ether: &Ether,
        menu_decoded: &str,
        menu_sequence: &str,
    ) {
        self.draw_main_menu_static(scores, key_online);
        let frame = ether.frame(macroquad::time::get_time() as f64);
        self.draw_menu_dynamic(ether, &frame, false, menu_decoded, menu_sequence);
        self.draw_menu_selection(state);
        if self.theme.is_new_year() {
            self.draw_garland(0);
        }
    }

    /// The menu without the ether monitor panel: cacheable, changes only
    /// on bridge and minute-rollover events (the selection lines are
    /// composite overlays).
    pub fn draw_main_menu_static(&self, scores: &HighScores, key_online: bool) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        self.draw_row(
            1,
            &self.fmt("MORSE CODE TERMINAL V1.0 - ESTABLISHED CONNECTION"),
            self.palette().title,
        );
        let node = "NODE 1 - CP/M 2.2 - 64KB";
        self.draw_text_at(
            self.cols - 2 - node.len() as i32,
            1,
            node,
            self.palette().hint,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);

        let art_top_row = 3;
        let art_top = self.offset_y + art_top_row as f32 * self.char_h;
        let art_height = (16 - art_top_row) as f32 * self.char_h;
        let art_left = self.draw_podcast_card(
            self.offset_x + 2.0 * self.char_w + 4.0,
            art_top + art_height / 2.0,
        ) + 2.0 * self.char_w;
        let art_right = self.offset_x + (self.cols - 2) as f32 * self.char_w;
        self.draw_logo(Rect::new(
            art_left,
            art_top,
            art_right - art_left,
            art_height,
        ));
        if self.theme.is_new_year() {
            let tree_h = (art_height * 0.52).min(126.0);
            let logo_w = LOGO_ROWS[0].0.chars().count() as f32 * self.char_w;
            let scale = ((art_right - art_left) / logo_w)
                .min(art_height / (LOGO_ROWS.len() as f32 * self.char_h))
                .min(1.0);
            let logo_right = (art_left + (art_right - art_left) / 2.0 + logo_w * scale / 2.0).round();
            let tree_x = if art_right - logo_right >= tree_h * 0.75 {
                (logo_right + art_right) / 2.0
            } else {
                // Tucked into the trailing empty columns of the logo art on 1024x768.
                art_right - tree_h * 0.42
            };
            self.draw_mini_tree(tree_x, art_top + art_height - 10.0, tree_h);
        }
        self.draw_row(16, &self.sep_light(), self.palette().border);
        self.draw_row(24, &self.fmt(""), self.palette().border);
        // The MORSE INPUT label stays out of the cache: Godot draws it in
        // the per-frame menu layer, AFTER the duty sheet's shadow rects,
        // which would otherwise darken its top (the "shadow" bug).
        self.draw_status_bar("HH ........ CLEAR INPUT   AS .-... ETHER", key_online);
        self.draw_duty_sheet(scores);
    }

    /// Port of Main._draw_menu_dynamic: the ether monitor (receiver panel
    /// and teleprinter paper) plus the menu's Morse line and the
    /// status-bar modem lamps. Drawn over the cached static layer.
    pub fn draw_menu_dynamic(
        &self,
        ether: &Ether,
        frame: &EtherFrame,
        tx: bool,
        menu_decoded: &str,
        menu_sequence: &str,
    ) {
        let now = macroquad::time::get_time() as f64;
        self.draw_ether_monitor(ether, frame, now);
        self.draw_menu_morse(24, menu_decoded, menu_sequence);
        self.draw_status_leds(tx, frame.rx_active());
    }

    /// Port of Main._draw_menu_morse: the decoded letters so far and the
    /// pending key marks on the MORSE INPUT line (whose static label lives
    /// in the cached screen), drawn over the cache.
    pub fn draw_menu_morse(&self, row: i32, menu_decoded: &str, menu_sequence: &str) {
        self.draw_text_at(3, row, "MORSE INPUT:", self.palette().hint);
        let text_col = 3 + "MORSE INPUT:".len() as i32 + 2;
        self.draw_text_at(text_col, row, menu_decoded, self.palette().text);
        let marks_col =
            text_col + menu_decoded.len() as i32 + if menu_decoded.is_empty() { 0 } else { 2 };
        self.draw_command_marks(marks_col, row, menu_sequence);
    }

    /// Port of Main._draw_command_marks.
    pub fn draw_command_marks(&self, col: i32, row: i32, pattern: &str) {
        const HINT_MORSE_UNIT: f32 = 5.0;
        let x = self.offset_x + col as f32 * self.char_w;
        let y = self.offset_y + row as f32 * self.char_h + self.char_h / 2.0;
        // Budget for a dash and its gap per mark so even a stuck key burst fits.
        let max_marks =
            ((self.cols - 2 - col) as f32 * self.char_w / (4.0 * HINT_MORSE_UNIT)) as usize;
        let pattern: String = pattern.chars().take(max_marks).collect();
        self.draw_morse(x, y, &pattern, HINT_MORSE_UNIT, self.palette().morse);
    }

    pub fn draw_difficulty_select(&self, state: &GameState, anim: &LicenseAnim) {
        self.draw_difficulty_static();
        self.draw_difficulty_dynamic(state, anim);
    }

    /// The license-select frame and labels: cacheable; never changes (the
    /// cards are a composite overlay).
    pub fn draw_difficulty_static(&self) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        self.draw_row(
            1,
            &self.fmt("START SHIFT - CHOOSE YOUR LICENSE CLASS"),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        self.draw_row(
            self.rows - 4,
            &self.fmt("KEY: -. NOVICE  -..- EXTRA  - TELEGRAPHER  ...-.- / -... MENU"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);
        self.draw_text_at(3, self.rows - 5, "MORSE INPUT:", self.palette().hint);
    }

    /// The three license cards (lift, selection, sample letter, stamp):
    /// animated and selection-dependent; drawn on the composite every
    /// frame while the license animation runs.
    pub fn draw_difficulty_dynamic(&self, state: &GameState, anim: &LicenseAnim) {
        let card_cols = (self.cols - 10) / 3;
        for i in 0..3 {
            let Some(option) = state.difficulty_options.get(i) else {
                continue;
            };
            let cls = option.action;
            let selected = i == state.selected_difficulty_index;
            let lift = smoothstep(anim.card_lift[i]);
            let mut rect = Rect::new(
                self.offset_x + (3 + i as i32 * (card_cols + 2)) as f32 * self.char_w,
                self.offset_y + 4.0 * self.char_h,
                card_cols as f32 * self.char_w,
                18.0 * self.char_h,
            );
            rect.y -= CARD_LIFT_PX * lift;
            let playing = if selected { anim.sample_letter } else { -1 };
            self.draw_license_card(rect, cls, selected, playing, anim.stamp_elapsed >= 0.0);
            if lift < 1.0 {
                draw_rectangle(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    Color::new(
                        self.palette().background[0] as f32 / 255.0,
                        self.palette().background[1] as f32 / 255.0,
                        self.palette().background[2] as f32 / 255.0,
                        0.45 * (1.0 - lift),
                    ),
                );
            }
            if selected && anim.stamp_elapsed >= 0.0 {
                self.draw_stamp(
                    vec2(rect.x + rect.w / 2.0, rect.y + rect.h * 0.8),
                    anim.stamp_elapsed,
                );
            }
        }
    }

    /// A rubber stamp coming down on the card (Main._draw_stamp): big and
    /// faint as it drops, then pressed in red at a slant. The stamp face is
    /// pre-rendered in white (render_stamp_face); here it is only blitted
    /// rotated and scaled with the animated ink tint, so no camera switch
    /// disturbs the enclosing (CRT) camera.
    fn draw_stamp(&self, center: Vec2, elapsed: f64) {
        // The face is baked only at frame-top safe points (main.rs); a
        // camera switch here would corrupt the enclosing CRT scene.
        debug_assert!(self.stamp_ready.get(), "stamp face not baked at a safe point");
        let t = (elapsed / STAMP_DROP_SECONDS).clamp(0.0, 1.0) as f32;
        let k = 1.8 + (1.0 - 1.8) * (t * t);
        let ink = alpha(INK_RED, 0.25 + 0.6 * t);
        let (box_w, box_h) = self.stamp_box_size();
        draw_texture_ex(
            &self.stamp_rt.texture,
            center.x - box_w * k / 2.0,
            center.y - box_h * k / 2.0,
            rgba(ink),
            DrawTextureParams {
                dest_size: Some(vec2(box_w * k, box_h * k)),
                rotation: -12f32.to_radians(),
                pivot: Some(center),
                flip_y: true,
                ..Default::default()
            },
        );
    }

    /// Rendered lazily on the first stamp: drawing text into the target
    /// before the first frame corrupts the font atlas. The app calls this
    /// before the CRT camera is set, so the camera switch inside is safe.
    pub fn ensure_stamp_face(&self) {
        if !self.stamp_ready.get() {
            self.render_stamp_face();
            self.stamp_ready.set(true);
        }
    }

    fn stamp_box_size(&self) -> (f32, f32) {
        let big = (self.font_size as f32 * 1.6).round() as u16;
        (
            "APPROVED".len() as f32 * self.advance(big) + 24.0,
            big as f32 * 1.6,
        )
    }

    /// The APPROVED stamp face in white on transparent, rendered once.
    fn render_stamp_face(&self) {
        let big = (self.font_size as f32 * 1.6).round() as u16;
        let (box_w, box_h) = self.stamp_box_size();
        let (rt_w, rt_h) = (
            self.stamp_rt.texture.width(),
            self.stamp_rt.texture.height(),
        );
        set_camera(&Camera2D {
            render_target: Some(self.stamp_rt.clone()),
            zoom: vec2(2.0 / rt_w, -2.0 / rt_h),
            target: vec2(rt_w / 2.0, rt_h / 2.0),
            ..Default::default()
        });
        clear_background(Color::new(0.0, 0.0, 0.0, 0.0));
        let c = vec2(rt_w / 2.0, rt_h / 2.0);
        let bx = c.x - box_w / 2.0;
        let by = c.y - box_h / 2.0;
        draw_rectangle_lines(bx, by, box_w, box_h, 3.0, WHITE);
        draw_rectangle_lines(bx + 5.0, by + 5.0, box_w - 10.0, box_h - 10.0, 1.0, WHITE);
        self.ink_text_centered(c.x, c.y, "APPROVED", big, WHITE);
        set_default_camera();
    }

    pub fn draw_shift_end(&self, state: &GameState, words: &WordGenerator, t: f64) {
        self.draw_playing(state, words);
        self.draw_shift_end_overlay(state, t);
    }

    /// The count-up card over the (frozen) playing screen: the interactive
    /// path bakes draw_playing_static into the cache and composites only
    /// this overlay per frame (see main.rs draw).
    pub fn draw_shift_end_overlay(&self, state: &GameState, t: f64) {
        draw_rectangle(
            0.0,
            0.0,
            self.width,
            self.height,
            Color::new(0.0, 0.0, 0.0, 0.55),
        );
        let w = 52;
        let h = 14;
        let c0 = (self.cols - w) / 2;
        let r0 = 7;
        draw_rectangle(
            self.offset_x + c0 as f32 * self.char_w,
            self.offset_y + r0 as f32 * self.char_h,
            w as f32 * self.char_w,
            h as f32 * self.char_h,
            rgba(self.palette().background),
        );
        self.draw_text_at(
            c0,
            r0,
            &format!("╔{}╗", "═".repeat((w - 2) as usize)),
            self.palette().border,
        );
        for i in 1..h - 1 {
            self.draw_char_at(c0, r0 + i, '║', self.palette().border);
            self.draw_char_at(c0 + w - 1, r0 + i, '║', self.palette().border);
        }
        self.draw_text_at(
            c0,
            r0 + h - 1,
            &format!("╚{}╝", "═".repeat((w - 2) as usize)),
            self.palette().border,
        );
        let cx = self.offset_x + (c0 as f32 + w as f32 / 2.0) * self.char_w;
        let blink = (t * 4.0) as i64 % 2 == 0 || t > 2.0;
        if blink {
            self.draw_neon_text(
                vec2(cx, self.offset_y + (r0 + 2) as f32 * self.char_h),
                "END OF SHIFT",
                self.font_size * 2,
                (self.palette().morse, NEON_GLOW_ORANGE, 1.0),
            );
        }
        for (i, line) in [
            "TIME IS UP - THE LINE IS CLOSED",
            "QRT: THE STATION GOES OFF THE AIR",
        ]
        .iter()
        .enumerate()
        {
            self.draw_text_at(
                c0 + (w - line.len() as i32) / 2,
                r0 + 4 + i as i32,
                line,
                self.palette().text,
            );
        }
        let shown = ((t * 12.0) as i64).min(30) as f64 / 30.0;
        let mut stats = vec![
            (
                "WORDS SENT",
                (state.words_completed as f64 * shown).round() as i64,
                self.palette().correct,
            ),
            (
                "ERRORS",
                (state.total_errors as f64 * shown).round() as i64,
                if state.total_errors > 0 {
                    self.palette().wrong
                } else {
                    self.palette().correct
                },
            ),
        ];
        if state.mode == "telegram" {
            stats.push((
                "TELEGRAMS DELIVERED",
                (state.telegrams_delivered() as f64 * shown).round() as i64,
                self.palette().correct,
            ));
        }
        for (i, (label, value, color)) in stats.iter().enumerate() {
            let row = r0 + 7 + i as i32;
            self.draw_text_at(c0 + 10, row, label, self.palette().hint);
            self.draw_text_at(c0 + 36, row, &format!("{:3}", value), *color);
        }
        let fill = (t / config::SHIFT_END_SECONDS).clamp(0.0, 1.0) as f32;
        let bar_row = r0 + h - 3;
        self.draw_text_at(
            c0 + 3,
            bar_row,
            "WRITING YOUR QSL CARD",
            self.palette().hint,
        );
        self.draw_segment_bar(c0 + 26, bar_row, w - 30, fill, self.palette().morse);
        if t >= config::SHIFT_END_SKIP_AFTER {
            let hint = "ENTER / KEY : SHOW IT NOW";
            self.draw_text_at(
                c0 + (w - hint.len() as i32) / 2,
                r0 + h - 2,
                hint,
                self.palette().hint,
            );
        }
    }

    fn draw_neon_text(&self, center: Vec2, text: &str, size: u16, style: (Rgba, Rgba, f32)) {
        let advance = self.advance(size);
        let left = center.x - text.chars().count() as f32 * advance / 2.0;
        let pos = |i: usize| vec2(left + (i as f32 + 0.5) * advance, center.y);
        // The no_halo_blit/no_core skips are story-6b measurement toggles;
        // they only bite in profile runs (env unset in normal play).
        if let Some(material) = &self.glow_material {
            if !self.egg_profile.no_halo_blit {
                gl_use_material(material);
                for (i, ch) in text.chars().enumerate() {
                    if ch != ' ' {
                        self.neon_halo(pos(i), ch, size, style);
                    }
                }
                gl_use_default_material();
            }
        }
        if self.egg_profile.no_core {
            return;
        }
        for (i, ch) in text.chars().enumerate() {
            if ch != ' ' {
                self.neon_core(pos(i), ch, size, style);
            }
        }
    }

    /// The egg picture during the post-jump window is a pure function of
    /// this key (blink phases, one-way reveals, the departed-clock minute):
    /// while the key holds, the cached frame is pixel-identical to a live
    /// draw, so main.rs re-shades the cached texture instead of re-drawing
    /// the scene (textured fills into a render target run ~7x slower than
    /// into the window on the Pi 1B's V3D stack — the egg's real cost).
    /// None while the frame is genuinely animated (accel, flash, trails)
    /// or while halos the scene needs are still unrendered.
    pub fn egg_frame_key(&self, egg: &EasterEgg, now: f64, departed: &str) -> Option<EggFrameKey> {
        let t = egg.t(now) - egg::ACCEL;
        if t < egg::TRAILS || !self.glow_pending.borrow().is_empty() {
            return None;
        }
        Some(EggFrameKey {
            scott: egg_scott_on(t),
            roads: egg_roads_on(t),
            prompt: egg_prompt_on(t),
            departed: departed.to_string(),
        })
    }

    /// Port of EasterEgg.gd _draw: opaque over the menu — acceleration,
    /// then time circuits + fire trails + the white jump flash. `departed`
    /// is the caller-computed egg_departed_label() for this frame (the
    /// same value the frame key holds).
    pub fn draw_easter_egg(&self, egg: &EasterEgg, now: f64, departed: &str) {
        draw_rectangle(
            0.0,
            0.0,
            self.width,
            self.height,
            rgba(self.palette().background),
        );
        if self.egg_profile.blank {
            return;
        }
        let t = egg.t(now);
        if t < egg::ACCEL {
            self.egg_acceleration(egg, t);
        } else {
            self.egg_time_circuits(t - egg::ACCEL, departed);
            self.egg_trails(t - egg::ACCEL);
            let flash = 1.0 - (t - egg::ACCEL) / egg::FLASH;
            if flash > 0.0 {
                draw_rectangle(
                    0.0,
                    0.0,
                    self.width,
                    self.height,
                    Color::new(1.0, 1.0, 1.0, flash as f32),
                );
            }
        }
    }

    fn egg_row_y(&self, row: f32) -> f32 {
        self.offset_y + row * self.char_h + self.char_h / 2.0
    }

    fn egg_cx(&self) -> f32 {
        self.offset_x + self.cols as f32 * self.char_w / 2.0
    }

    fn egg_text(&self, row: f32, text: &str, scale: u16, color: Rgba, glow: Rgba, strength: f32) {
        if self.egg_profile.no_neon {
            return;
        }
        self.draw_neon_text(
            vec2(self.egg_cx(), self.egg_row_y(row)),
            text,
            self.font_size * scale,
            (color, glow, strength),
        );
    }

    fn egg_acceleration(&self, egg: &EasterEgg, t: f64) {
        let k = t / egg::ACCEL;
        let mph = (88.0 * k * k) as i64;
        let title = if egg.trigger == "OUTATIME" {
            "[ PLATE: OUTATIME ]"
        } else {
            "[ FLUX CAPACITOR ENGAGED ]"
        };
        self.egg_text(2.0, title, 1, self.palette().title, NEON_GLOW_ORANGE, 0.6);
        self.egg_text(
            6.0,
            &format!("{mph:2} MPH"),
            3,
            EGG_AMBER,
            NEON_GLOW_ORANGE,
            1.0,
        );
        if !self.egg_profile.no_flux {
            self.egg_flux_capacitor(
                vec2(self.egg_cx(), self.egg_row_y(17.0)),
                self.char_h * 6.0,
                t,
                k,
            );
        }
        if (t * 3.0) as i64 % 2 == 0 {
            self.egg_text(
                26.0,
                "1.21 GIGAWATTS",
                1,
                self.palette().hint,
                NEON_GLOW_ORANGE,
                0.4,
            );
        }
    }

    /// Three arms in a Y meeting in the middle, light pulses running inward
    /// faster and faster as the speed climbs.
    fn egg_flux_capacitor(&self, center: Vec2, arm: f32, t: f64, k: f64) {
        let dirs = [vec2(-0.87, -0.5), vec2(0.87, -0.5), vec2(0.0, 1.0)];
        draw_rectangle_lines(
            center.x - arm * 1.15,
            center.y - arm * 1.15,
            arm * 2.3,
            arm * 2.3,
            2.0,
            rgba(alpha(EGG_FLUX, 0.25)),
        );
        let phase = t * (1.0 + 8.0 * k * k);
        for d in dirs {
            let tip = center + d * arm;
            draw_line(
                center.x,
                center.y,
                tip.x,
                tip.y,
                10.0,
                rgba(alpha(EGG_FLUX, 0.18)),
            );
            for p in 0..4 {
                let f = ((phase + p as f64 * 0.25) % 1.0) as f32;
                let pos = tip + (center - tip) * f;
                for r in [10.0, 6.0] {
                    draw_circle(
                        pos.x,
                        pos.y,
                        r,
                        rgba(alpha(EGG_FLUX, (0.12 + 0.25 * k) as f32)),
                    );
                }
                draw_circle(pos.x, pos.y, 3.5, rgba(EGG_FLUX));
            }
        }
        let core = 0.4 + 0.6 * k * (0.5 + 0.5 * (t * 40.0).sin());
        for r in [22.0, 14.0, 8.0] {
            draw_circle(
                center.x,
                center.y,
                r,
                rgba(alpha(EGG_FLUX, (0.15 * core) as f32)),
            );
        }
        draw_circle(center.x, center.y, 5.0, rgba(EGG_FLUX));
    }

    /// The DeLorean dash display: we've just left 15.10.2026 for 26.10.1985.
    /// INVARIANT: every time-varying element in this phase must have a
    /// field in EggFrameKey (and egg_frame_key must derive it from the
    /// same inputs) — main.rs serves cached frames while the key holds,
    /// so an unkeyed variation would freeze on screen. The departed
    /// clock therefore arrives preformatted from the caller.
    fn egg_time_circuits(&self, t: f64, departed: &str) {
        let left_at = departed.to_string();
        let circuits = [
            (
                "DESTINATION TIME",
                "OCT 26 1985 01:21".to_string(),
                EGG_RED,
                NEON_GLOW_RED,
            ),
            (
                "PRESENT TIME",
                "OCT 26 1985 01:21".to_string(),
                EGG_GREEN,
                NEON_GLOW_GREEN,
            ),
            ("LAST TIME DEPARTED", left_at, EGG_AMBER, NEON_GLOW_ORANGE),
        ];
        for (i, (label, value, color, glow)) in circuits.iter().enumerate() {
            let row = 3.0 + i as f32 * 4.0;
            if t > 0.3 * i as f64 {
                self.egg_text(row, value, 2, *color, *glow, 1.0);
                self.egg_text(row + 1.6, label, 1, self.palette().hint, *glow, 0.3);
            }
        }
        if egg_scott_on(t) {
            self.egg_text(18.0, "GREAT SCOTT!", 3, EGG_AMBER, NEON_GLOW_ORANGE, 1.0);
        }
        if egg_roads_on(t) {
            self.egg_text(
                22.0,
                "ROADS? WHERE WE'RE GOING, WE DON'T NEED ROADS.",
                1,
                self.palette().text,
                NEON_GLOW_ORANGE,
                0.4,
            );
        }
        if egg_prompt_on(t) {
            self.egg_text(
                self.rows as f32 - 3.0,
                "PRESS ANY KEY TO RETURN TO 2026",
                1,
                self.palette().hint,
                NEON_GLOW_ORANGE,
                0.2,
            );
        }
    }

    /// Two fire trails burning across the screen where the DeLorean vanished.
    fn egg_trails(&self, t: f64) {
        let fade = 1.0 - t / egg::TRAILS;
        if fade <= 0.0 || self.egg_profile.no_trails {
            return;
        }
        for y in [self.egg_row_y(25.0), self.egg_row_y(27.0)] {
            let mut x = 0.0;
            while x < self.width {
                let seg: f32 = macroquad::rand::gen_range(8.0, 30.0);
                let flick: f32 = macroquad::rand::gen_range(0.5, 1.0);
                draw_rectangle(
                    x,
                    y - 6.0,
                    seg,
                    12.0,
                    Color::new(1.0, 0.45, 0.1, 0.35 * fade as f32 * flick),
                );
                draw_rectangle(
                    x,
                    y - 2.0,
                    seg,
                    4.0,
                    Color::new(1.0, 0.85, 0.4, fade as f32 * flick),
                );
                x += seg;
            }
        }
    }

    pub fn draw_game_over(&self, state: &GameState, scores: &HighScores) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        self.draw_row(
            1,
            &self.fmt("SHIFT OVER - YOUR QSL CARD FROM LINKMEETUP#9"),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        self.draw_row(
            self.rows - 5,
            &self.fmt(&format!(
                "DOT / ENTER : NEW SHIFT AS {}     DASH / ESC : MENU",
                state.nickname
            )),
            self.palette().hint,
        );
        self.draw_row(
            self.rows - 4,
            &self.fmt("HOLD KEY 2 SEC AND RELEASE (OR L) : STATION LOG"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);
        // Godot composites the card's own viewport at a whole-pixel origin.
        let rect = Rect::new(
            (self.offset_x + 6.0 * self.char_w).round(),
            (self.offset_y + 3.0 * self.char_h + 6.0).round(),
            (self.cols - 12) as f32 * self.char_w,
            22.0 * self.char_h,
        );
        self.draw_qsl_card(rect, state, scores);
    }

    fn draw_qsl_card(&self, rect: Rect, state: &GameState, scores: &HighScores) {
        let small = self.font_size;
        let advance = self.advance(small);
        self.draw_paper(rect);
        let inset = 7.0;
        let dash = 22.0;
        let mut x = rect.x + inset;
        let mut k = 0;
        let new_year = self.theme.is_new_year();
        while x < rect.x + rect.w - inset - dash {
            let color = if k % 2 == 0 {
                INK_RED
            } else if new_year {
                INK_GREEN
            } else {
                INK_BLUE
            };
            draw_rectangle(x, rect.y + inset, dash - 6.0, 5.0, rgba(color));
            draw_rectangle(
                x,
                rect.y + rect.h - inset - 5.0,
                dash - 6.0,
                5.0,
                rgba(color),
            );
            x += dash;
            k += 1;
        }
        let mut y = rect.y + inset + dash;
        k = 1;
        while y < rect.y + rect.h - inset - dash {
            let color = if k % 2 == 0 {
                INK_RED
            } else if new_year {
                INK_GREEN
            } else {
                INK_BLUE
            };
            draw_rectangle(rect.x + inset, y, 5.0, dash - 6.0, rgba(color));
            draw_rectangle(
                rect.x + rect.w - inset - 5.0,
                y,
                5.0,
                dash - 6.0,
                rgba(color),
            );
            y += dash;
            k += 1;
        }

        let left = rect.x + 36.0;
        let width = rect.w - 72.0;
        let y0 = rect.y + 40.0;
        let mut hx = self.ink_text(
            left,
            y0,
            "QSL",
            (small as f32 * 1.5).round() as u16,
            INK_RED,
        );
        hx = self.ink_text(hx + advance, y0, "LINKMEETUP#9 > ", small, INK);
        self.ink_text(hx, y0, &state.nickname, small, INK_BLUE);
        let when = format!("{}  {}  CW", local_date(), local_time());
        let postage = Rect::new(rect.x + rect.w - 34.0 - 78.0, rect.y + 22.0, 78.0, 94.0);
        self.ink_text(
            postage.x - 52.0 - when.len() as f32 * advance,
            y0,
            &when,
            small,
            alpha(INK, 0.6),
        );
        draw_rectangle(left, y0 + 22.0, width, 2.0, rgba(alpha(INK, 0.4)));
        self.draw_postage(postage);

        let session = state.session();
        let pts = scores::points(&session);
        let rank = scores.get_rank(&state.nickname, &session, &state.difficulty);
        let of = scores.operator_count(&state.nickname, &state.difficulty);
        let verdict = self.qsl_verdict(state, scores, rank, of);
        let col_w = 230.0;
        self.ink_text_centered(
            left + col_w / 2.0,
            y0 + 92.0,
            &pts.to_string(),
            small * 5,
            rgba(verdict.2),
        );
        self.ink_text_centered(
            left + col_w / 2.0,
            y0 + 158.0,
            if state.mode == "telegram" {
                "TELEGRAMS"
            } else {
                "WORDS SENT"
            },
            small,
            rgba(INK),
        );
        let vx = left + col_w + 24.0;
        self.ink_text(vx, y0 + 70.0, verdict.0, small * 2, verdict.2);
        self.ink_text(vx, y0 + 108.0, &verdict.1, small, INK);
        let mut line_y = y0 + 138.0;
        if state.words_completed > 0 && verdict.3 != "NEW RECORD" {
            let unit = if state.mode == "telegram" {
                "TELEGRAM"
            } else {
                "WORD"
            };
            let mut place = format!(
                "#{} OF {} OPERATORS IN {} CLASS",
                rank,
                of,
                config::class_name(&state.difficulty)
            );
            if rank > 1 {
                if let Some(above) =
                    scores.operator_at(&state.nickname, rank - 1, &state.difficulty)
                {
                    let need = (scores::points(above) - pts).max(0) + 1;
                    place = format!(
                        "#{} OF {} - {} MORE {}{} FOR #{}",
                        rank,
                        of,
                        need,
                        unit,
                        if need == 1 { "" } else { "S" },
                        rank - 1
                    );
                }
            }
            self.ink_text(vx, line_y, &place, small, INK);
            line_y += 26.0;
        }
        if let Some(best_word) = state.best_word() {
            let mut bx = self.ink_text(vx, line_y, "BEST WORD: ", small, alpha(INK, 0.6));
            bx = self.ink_text(bx, line_y, &best_word.word, small, INK_BLUE);
            self.ink_text(
                bx,
                line_y,
                &format!(" - {} WPM, CLEAN", best_word.wpm.round() as i64),
                small,
                alpha(INK, 0.6),
            );
        }
        draw_rectangle(left, y0 + 184.0, width, 1.0, rgba(alpha(INK, 0.3)));

        let accuracy = state.accuracy();
        let stats = [
            (
                "SPEED",
                if state.average_speed() > 0.0 {
                    format!("{} WPM", state.average_speed().round() as i64)
                } else {
                    "-".to_string()
                },
                INK_BLUE,
            ),
            (
                "ACCURACY",
                if state.words_completed + state.total_errors > 0 {
                    format!("{}%", accuracy.round() as i64)
                } else {
                    "-".to_string()
                },
                INK_BLUE,
            ),
            (
                "ERRORS",
                state.total_errors.to_string(),
                if state.total_errors > 0 {
                    INK_RED
                } else {
                    INK_GREEN
                },
            ),
            (
                "CLASS",
                config::class_name(&state.difficulty).to_string(),
                INK,
            ),
        ];
        for (i, (label, value, color)) in stats.iter().enumerate() {
            let sx = left + i as f32 * width / stats.len() as f32;
            self.ink_text(sx, y0 + 210.0, label, small, alpha(INK, 0.55));
            self.ink_text(
                sx,
                y0 + 238.0,
                value,
                (small as f32 * 1.5).round() as u16,
                *color,
            );
        }

        let strip_y = y0 + 284.0;
        let mut qx = self.ink_text(left, strip_y, "YOUR WORDS: ", small, INK);
        let sq = 14.0;
        for entry in &state.transmission_log {
            if qx + sq > left + width {
                break;
            }
            let color = if entry.sent {
                if entry.errors == 0 {
                    INK_GREEN
                } else {
                    INK_AMBER
                }
            } else {
                INK_RED
            };
            draw_rectangle(qx, strip_y - sq / 2.0, sq, sq, rgba(color));
            if !entry.sent {
                draw_line(
                    qx + 3.0,
                    strip_y - 4.0,
                    qx + sq - 3.0,
                    strip_y + 4.0,
                    2.0,
                    rgba(CARD_PAPER),
                );
                draw_line(
                    qx + 3.0,
                    strip_y + 4.0,
                    qx + sq - 3.0,
                    strip_y - 4.0,
                    2.0,
                    rgba(CARD_PAPER),
                );
            }
            qx += sq + 5.0;
        }
        if state.transmission_log.is_empty() {
            self.ink_text(qx, strip_y, "NONE", small, alpha(INK, 0.5));
        } else {
            let mut lx = left + 12.0 * advance;
            for (color, label) in [
                (INK_GREEN, "SENT CLEAN"),
                (INK_AMBER, "SENT WITH ERRORS"),
                (INK_RED, "LOST (TIME OUT)"),
            ] {
                draw_rectangle(lx, strip_y + 22.0 - 5.0, 10.0, 10.0, rgba(color));
                lx = self.ink_text(lx + 16.0, strip_y + 22.0, label, small, alpha(INK, 0.7)) + 24.0;
            }
        }

        let readability: usize = if accuracy >= 95.0 {
            5
        } else if accuracy >= 85.0 {
            4
        } else if accuracy >= 70.0 {
            3
        } else if accuracy >= 50.0 {
            2
        } else {
            1
        };
        let strength = (1 + state.words_completed / 2).clamp(1, 9);
        let read_words = [
            "UNREADABLE",
            "HARD TO READ",
            "READABLE",
            "EASY TO READ",
            "PERFECT COPY",
        ][readability - 1];
        let strength_words = if strength <= 3 {
            "FAINT"
        } else if strength <= 6 {
            "GOOD"
        } else {
            "STRONG"
        };
        let rst_y = y0 + 340.0;
        let mut rx = self.ink_text(left, rst_y, "RST ", small, INK);
        rx = self.ink_text(
            rx,
            rst_y,
            &format!("{}{}9", readability, strength),
            (small as f32 * 1.5).round() as u16,
            INK_BLUE,
        );
        self.ink_text(
            rx + advance,
            rst_y,
            &format!("SIGNAL REPORT: {read_words}, {strength_words} SIGNAL"),
            small,
            alpha(INK, 0.75),
        );
        self.ink_text(
            left,
            rect.y + rect.h - 60.0,
            "PS: TIME TRAVELERS KEY 88 ON THE MENU",
            small - 2,
            alpha(INK, 0.28),
        );
        if self.theme.is_new_year() {
            self.ink_text(
                left,
                rect.y + rect.h - 34.0,
                "73 AND HAPPY NEW YEAR 2027 FROM LINKMEETUP#9",
                small,
                alpha(INK_GREEN, 0.85),
            );
            self.draw_snowflake(
                vec2(rect.x + rect.w - 48.0, rect.y + rect.h - 44.0),
                16.0,
                rgba(alpha(INK_BLUE, 0.65)),
            );
        } else {
            self.ink_text(
                left,
                rect.y + rect.h - 34.0,
                "73 = BEST REGARDS FROM LINKMEETUP#9",
                small,
                alpha(INK, 0.6),
            );
        }
    }

    fn qsl_verdict(
        &self,
        state: &GameState,
        _scores: &HighScores,
        rank: usize,
        of: usize,
    ) -> (&'static str, String, Rgba, &'static str) {
        let session = state.session();
        let pts = scores::points(&session);
        let unit = if state.mode == "telegram" {
            "TELEGRAM"
        } else {
            "WORD"
        };
        let prev = state.previous_best;
        if state.words_completed == 0 {
            return (
                "NO WORDS SENT",
                "TAP = DOT, HOLD = DASH. TRY AGAIN!".to_string(),
                INK_RED,
                "NO QSO",
            );
        }
        if pts == 0 {
            return (
                "NO TELEGRAM DELIVERED",
                format!(
                    "KEY ONE WHOLE, WITH {} ERRORS AT MOST",
                    GameController::TELEGRAM_MAX_ERRORS
                ),
                INK_AMBER,
                "",
            );
        }
        if rank == 1 && pts > prev {
            return (
                "NEW STATION RECORD!",
                format!("BEST OF ALL {} OPERATORS IN THIS CLASS", of),
                INK_RED,
                "NEW RECORD",
            );
        }
        if prev >= 0 && pts > prev {
            return (
                "NEW PERSONAL BEST!",
                format!(
                    "+{} ABOVE YOUR PREVIOUS BEST OF {} {}S",
                    pts - prev,
                    prev,
                    unit
                ),
                INK_GREEN,
                "PERSONAL BEST",
            );
        }
        if prev >= 0 {
            let need = prev - pts + 1;
            return (
                if need <= 2 {
                    "SO CLOSE!"
                } else {
                    "SHIFT LOGGED"
                },
                format!(
                    "{} MORE {}{} TO BEAT YOUR BEST OF {}",
                    need,
                    unit,
                    if need == 1 { "" } else { "S" },
                    prev
                ),
                INK_BLUE,
                "",
            );
        }
        if state.returning {
            return (
                "FIRST SHIFT DONE!",
                format!(
                    "FIRST {} SHIFT. NOW BEAT IT!",
                    config::class_name(&state.difficulty)
                ),
                INK_BLUE,
                "",
            );
        }
        (
            "FIRST SHIFT DONE!",
            "WELCOME TO THE LINE. NOW BEAT YOUR SCORE!".to_string(),
            INK_BLUE,
            "",
        )
    }

    fn draw_postage(&self, ps: Rect) {
        let small = self.font_size;
        draw_rectangle(ps.x, ps.y, ps.w, ps.h, Color::new(1.0, 1.0, 1.0, 0.3));
        let hole = 2.8;
        let step = 9.0;
        let mut x = ps.x + step / 2.0;
        while x < ps.x + ps.w {
            draw_circle(x, ps.y, hole, rgba(CARD_PAPER));
            draw_circle(x, ps.y + ps.h, hole, rgba(CARD_PAPER));
            x += step;
        }
        let mut y = ps.y + step / 2.0;
        while y < ps.y + ps.h {
            draw_circle(ps.x, y, hole, rgba(CARD_PAPER));
            draw_circle(ps.x + ps.w, y, hole, rgba(CARD_PAPER));
            y += step;
        }
        let inner = Rect::new(ps.x + 7.0, ps.y + 7.0, ps.w - 14.0, ps.h - 14.0);
        draw_rectangle(
            inner.x,
            inner.y,
            inner.w,
            inner.h,
            rgba(alpha(INK_BLUE, 0.14)),
        );
        // Macroquad insets half the given thickness; center the 1.5 px rule on the edge.
        draw_rectangle_lines(
            inner.x - 0.75,
            inner.y - 0.75,
            inner.w + 1.5,
            inner.h + 1.5,
            3.0,
            rgba(alpha(INK_BLUE, 0.7)),
        );
        self.ink_text_centered(
            inner.x + inner.w / 2.0,
            inner.y + 11.0,
            "LM#9",
            small - 3,
            rgba(INK_BLUE),
        );
        let c = vec2(inner.x + inner.w / 2.0, inner.y + inner.h / 2.0 - 2.0);
        draw_rectangle(c.x - 22.0, c.y + 7.0, 44.0, 6.0, rgba(INK_RED));
        draw_rectangle(c.x + 12.0, c.y - 2.0, 6.0, 9.0, rgba(INK));
        draw_line(c.x + 18.0, c.y - 1.0, c.x - 16.0, c.y - 4.0, 2.5, rgba(INK));
        draw_rectangle(c.x - 22.0, c.y - 9.0, 12.0, 6.0, rgba(INK));
        self.ink_text_centered(
            inner.x + inner.w / 2.0,
            inner.y + inner.h - 11.0,
            "73",
            small,
            rgba(INK_RED),
        );
        let pm = vec2(ps.x - 6.0, ps.y + 30.0);
        let ink = alpha(INK, 0.6);
        for (radius, width) in [(34.0, 2.0), (28.0, 1.0)] {
            let ring = (0..=56).map(|i| {
                let angle = (i % 56) as f32 * std::f32::consts::TAU / 56.0;
                let normal = Vec2::from_angle(angle);
                (pm + normal * radius, normal)
            });
            Self::draw_postmark_stroke(ring, width, rgba(ink));
        }
        let date = local_date();
        let day = date.get(0..2).unwrap_or("");
        let month = date.get(3..5).unwrap_or("");
        let year = date.get(6..10).unwrap_or("");
        let months = [
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ];
        let month_name = months[month.parse::<usize>().unwrap_or(1).saturating_sub(1)];
        // Rotate the glyphs with their baselines, without switching the compositor's camera.
        // Linear filtering for the rotated blits only: nearest-sampling a
        // rotated binary mask thickens diagonal strokes ~1.5x vs the
        // reference's rotated rasterization; bilinear approximates its
        // coverage. Restored to Nearest right after (all other text).
        for size in [small - 4, small - 3] {
            if let Some(atlas) = self.atlas.get(size) {
                atlas.set_filter(FilterMode::Linear);
            }
        }
        let tilt = Mat4::from_translation(pm.extend(0.0)) * Mat4::from_rotation_z(-0.2);
        unsafe { get_internal_gl().quad_gl.push_model_matrix(tilt) };
        self.ink_text_centered(0.0, -13.0, "LM#9", small - 4, rgba(ink));
        self.ink_text_centered(
            0.0,
            1.0,
            &format!("{day} {month_name}"),
            small - 3,
            rgba(ink),
        );
        self.ink_text_centered(0.0, 14.0, year, small - 4, rgba(ink));
        unsafe { get_internal_gl().quad_gl.pop_model_matrix() };
        // Texture filter is sampled when the batch flushes, not when the
        // quad is queued — flush now so Linear applies to these glyphs
        // before Nearest is restored below.
        unsafe { get_internal_gl().flush() };
        for size in [small - 4, small - 3] {
            if let Some(atlas) = self.atlas.get(size) {
                atlas.set_filter(FilterMode::Nearest);
            }
        }
        for i in 0..4 {
            let y = pm.y - 30.0 + i as f32 * 9.0;
            let wave = (0..)
                .map(|step| pm.x + 36.0 + step as f32 * 3.0)
                .take_while(|&x| x < ps.x + ps.w + 18.0)
                .map(|x| {
                    let (sin, cos) = ((x - pm.x) * 0.22).sin_cos();
                    (vec2(x, y + sin * 3.0), vec2(-0.66 * cos, 1.0).normalize())
                });
            Self::draw_postmark_stroke(wave, 1.5, rgba(ink));
        }
    }

    fn draw_postmark_stroke(samples: impl Iterator<Item = (Vec2, Vec2)>, width: f32, ink: Color) {
        // Shared cross-sections close gaps at bends; a one-pixel alpha ramp softens the ink edge.
        let half = width / 2.0;
        let clear = Color { a: 0.0, ..ink };
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (point, normal) in samples {
            let start = vertices.len() as u16;
            for (offset, color) in [
                (-half - 0.5, clear),
                (0.5 - half, ink),
                (half - 0.5, ink),
                (half + 0.5, clear),
            ] {
                let p = point + normal * offset;
                vertices.push(Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, color));
            }
            if start != 0 {
                for right in start..start + 3 {
                    let left = right - 4;
                    indices.extend([left, right, right + 1, left, right + 1, left + 1]);
                }
            }
        }
        draw_mesh(&Mesh {
            vertices,
            indices,
            texture: None,
        });
    }

    pub fn draw_high_scores(&self, state: &GameState, scores: &HighScores) {
        self.draw_high_scores_static();
        self.draw_high_scores_dynamic(state, scores);
    }

    /// The station-log paper, headers, column labels and ruling lines:
    /// cacheable; changes never (the records table is a composite overlay).
    pub fn draw_high_scores_static(&self) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        self.draw_row(
            1,
            &self.fmt("LAST CALLERS - STATION LOG OF LINKMEETUP#9"),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        self.draw_row(
            self.rows - 4,
            &self.fmt("- / TAB NEXT TABLE   ...-.- / -... / ESC MENU"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);

        let rect = Rect::new(
            self.offset_x + 3.0 * self.char_w,
            self.offset_y + 3.0 * self.char_h + 6.0,
            (self.cols - 6) as f32 * self.char_w,
            (self.rows - 8) as f32 * self.char_h,
        );
        self.draw_paper(rect);
        self.draw_coffee_ring(
            vec2(
                rect.x + rect.w - 0.13 * rect.w,
                rect.y + rect.h - 0.2 * rect.h,
            ),
            rect.w.min(rect.h) * 0.085,
        );

        let small = self.font_size;
        let advance = self.advance(small);
        let line_h = self.char_h;
        let left = rect.x + 44.0;
        let mut y = rect.y + 26.0;
        self.ink_text(
            left,
            y,
            "STATION LOG",
            (small as f32 * 1.5).round() as u16,
            INK_RED,
        );
        let cols_x = [
            ("date", 0),
            ("time", 7),
            ("call", 14),
            ("class", 30),
            ("words", 42),
            ("err", 47),
        ];
        let best_x = left + 54.0 * advance;
        y += 34.0;
        for (key, label) in [
            ("date", "DATE"),
            ("time", "TIME"),
            ("call", "CALLSIGN"),
            ("class", "CLASS"),
            ("words", "WRDS"),
            ("err", "ERR"),
        ] {
            let offset = cols_x.iter().find(|(name, _)| *name == key).unwrap().1;
            self.ink_text(
                left + offset as f32 * advance,
                y,
                label,
                small,
                alpha(INK, 0.7),
            );
        }
        let first_line = y + line_h / 2.0;
        let n_lines = ((rect.y + rect.h - 16.0 - first_line) / line_h) as i32;
        for i in 0..=n_lines {
            draw_rectangle(
                rect.x + 10.0,
                first_line + i as f32 * line_h,
                rect.w - 20.0,
                1.0,
                rgba(alpha(INK_BLUE, 0.25)),
            );
        }
        draw_rectangle(
            left - 14.0,
            rect.y + 8.0,
            2.0,
            rect.h - 16.0,
            rgba(alpha(INK_RED, 0.5)),
        );
        draw_rectangle(
            best_x - 18.0,
            first_line,
            1.0,
            n_lines as f32 * line_h,
            rgba(alpha(INK, 0.3)),
        );

        self.draw_dog_ear(rect, 34.0);
        self.draw_text_at(3, self.rows - 5, "MORSE INPUT:", self.palette().hint);
    }

    /// The records table (sessions + the selected class's best) and the
    /// BEST column label: change per TAB; drawn on the composite over the
    /// cached static sheet.
    pub fn draw_high_scores_dynamic(&self, state: &GameState, scores: &HighScores) {
        let rect = Rect::new(
            self.offset_x + 3.0 * self.char_w,
            self.offset_y + 3.0 * self.char_h + 6.0,
            (self.cols - 6) as f32 * self.char_w,
            (self.rows - 8) as f32 * self.char_h,
        );
        let small = self.font_size;
        let advance = self.advance(small);
        let line_h = self.char_h;
        let left = rect.x + 44.0;
        let y = rect.y + 26.0 + 34.0;
        let best_x = left + 54.0 * advance;
        let first_line = y + line_h / 2.0;
        let n_lines = ((rect.y + rect.h - 16.0 - first_line) / line_h) as i32;
        self.ink_text(
            best_x,
            y,
            &format!("BEST {}", config::class_name(&state.high_score_difficulty)),
            small,
            alpha(INK, 0.7),
        );
        let sessions = scores.all_sessions();
        if sessions.is_empty() {
            self.ink_text(
                left,
                first_line + line_h / 2.0,
                "NO CALLS LOGGED YET",
                small,
                alpha(INK, 0.5),
            );
        }
        for (i, session) in sessions.iter().take(n_lines.max(0) as usize).enumerate() {
            let ly = first_line + (i as f32 + 0.5) * line_h;
            let date = &session.date;
            let day = date.get(8..10).unwrap_or("");
            let month = date.get(5..7).unwrap_or("");
            let time = date.get(11..16).unwrap_or("");
            self.ink_text(left, ly, &format!("{day}.{month}"), small, INK);
            self.ink_text(left + 7.0 * advance, ly, time, small, INK);
            let call: String = session.nickname.to_uppercase().chars().take(15).collect();
            self.ink_text(left + 14.0 * advance, ly, &call, small, INK_BLUE);
            self.ink_text(
                left + 30.0 * advance,
                ly,
                config::class_name(&session.difficulty),
                small,
                INK,
            );
            self.ink_text(
                left + 42.0 * advance,
                ly,
                &format!("{:3}", session.words_completed),
                small,
                INK,
            );
            self.ink_text(
                left + 47.0 * advance,
                ly,
                &format!("{:3}", session.errors),
                small,
                if session.errors > 0 { INK_RED } else { INK },
            );
        }

        let best =
            scores.best_per_operator(&state.high_score_difficulty, Some(n_lines.max(0) as usize));
        if best.is_empty() {
            self.ink_text(
                best_x,
                first_line + line_h / 2.0,
                "NOBODY YET",
                small,
                alpha(INK, 0.5),
            );
        }
        for (i, entry) in best.iter().enumerate() {
            let ly = first_line + (i as f32 + 0.5) * line_h;
            let color = if i == 0 { INK_RED } else { INK };
            let name: String = entry.nickname.to_uppercase().chars().take(10).collect();
            self.ink_text(best_x, ly, &format!("{:2} {name}", i + 1), small, color);
            self.ink_text(
                best_x + 14.0 * advance,
                ly,
                &format!("{:3}", scores::points(entry)),
                small,
                color,
            );
        }
    }

    pub fn draw_settings(
        &self,
        state: &GameState,
        settings: &crate::settings::Settings,
        ether_on: bool,
    ) {
        self.draw_settings_static();
        self.draw_settings_dynamic(state, settings, ether_on);
    }

    /// Settings sheet (the P screen): same paper as the station log;
    /// the rows themselves are the composite overlay (values + selection
    /// change per toggle, never per frame).
    pub fn draw_settings_static(&self) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        self.draw_row(
            1,
            &self.fmt("SETTINGS - STATION PREFS"),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        self.draw_row(
            self.rows - 4,
            &self.fmt(". NEXT  - PREV  .-.-. APPLY  ...-.- MENU"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);

        let rect = self.settings_rect();
        self.draw_paper(rect);
        self.draw_coffee_ring(
            vec2(
                rect.x + rect.w - 0.13 * rect.w,
                rect.y + rect.h - 0.2 * rect.h,
            ),
            rect.w.min(rect.h) * 0.085,
        );
        self.ink_text(
            rect.x + 44.0,
            rect.y + 26.0,
            "SETTINGS",
            (self.font_size as f32 * 1.5).round() as u16,
            INK_RED,
        );
        self.draw_dog_ear(rect, 34.0);
        self.draw_text_at(3, self.rows - 5, "MORSE INPUT:", self.palette().hint);
    }

    /// The settings paper (shared by the static bake and the dynamic
    /// restore blit, same geometry as the station-log sheet).
    pub fn settings_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 3.0 * self.char_w,
            self.offset_y + 3.0 * self.char_h + 6.0,
            (self.cols - 6) as f32 * self.char_w,
            (self.rows - 8) as f32 * self.char_h,
        )
    }

    /// One row per setting: label left, ON/OFF right; the selected row
    /// carries the blue ruling band. The ETHER row reads the live
    /// `ether_on` (the AS prosign toggles the same flag).
    pub fn draw_settings_dynamic(
        &self,
        state: &GameState,
        settings: &crate::settings::Settings,
        ether_on: bool,
    ) {
        let rect = self.settings_rect();
        let small = self.font_size;
        let advance = self.advance(small);
        let left = rect.x + 44.0;
        let value_x = rect.x + rect.w - 44.0 - 8.0 * advance;
        let first_y = rect.y + 26.0 + 34.0 + self.char_h * 0.75;
        // Label + subtitle per row: 3 char rows per setting.
        let step = 3.0 * self.char_h;
        for row in 0..crate::settings::ROW_COUNT {
            let y = first_y + row as f32 * step;
            if state.settings_index == row {
                draw_rectangle(
                    rect.x + 10.0,
                    y - self.char_h * 0.75,
                    rect.w - 20.0,
                    self.char_h * 2.4,
                    rgba(alpha(INK_BLUE, 0.18)),
                );
            }
            let on = if row == 2 {
                ether_on
            } else {
                settings.value(row)
            };
            let ink = if on { INK } else { alpha(INK, 0.45) };
            self.ink_text(
                left,
                y,
                crate::settings::ROW_LABELS[row],
                small,
                ink,
            );
            self.ink_text(
                value_x,
                y,
                if on { "ON" } else { "OFF" },
                small,
                if on { INK_GREEN } else { INK_RED },
            );
            self.ink_text(
                left,
                y + self.char_h * 0.95,
                crate::settings::ROW_SUBTITLES[row],
                small,
                alpha(INK, 0.5),
            );
        }
    }

    /// The blinking callsign cursor, drawn over the cached static layer
    /// (same layout math as draw_nickname_input).
    pub fn draw_nickname_cursor(&self, state: &GameState) {
        if !state.cursor_visible {
            return;
        }
        let small = self.font_size;
        let advance = self.advance(small);
        let left = self.offset_x + 10.0 * self.char_w + 36.0;
        let y = self.offset_y + 4.0 * self.char_h + 176.0;
        let after = left + advance * "CALLSIGN: ".len() as f32;
        let end_x = after + 8.0 + self.advance(small * 2) * state.nickname_input.len() as f32;
        let cursor_w = self.advance(small * 2) * 0.6;
        draw_rectangle(
            end_x + 4.0,
            y - 16.0,
            cursor_w,
            32.0,
            rgba(alpha(INK_BLUE, 0.8)),
        );
    }

    pub fn draw_nickname_input(&self, state: &GameState, scores: &HighScores) {
        self.draw_nickname_static(state);
        self.draw_nickname_dynamic(state, scores);
    }

    /// The license card frame, class/date lines, callsign label and the
    /// callsign table: cacheable; changes only per screen entry.
    pub fn draw_nickname_static(&self, state: &GameState) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        self.draw_row(
            1,
            &self.fmt("OPERATOR LICENSE - ENTER YOUR CALLSIGN"),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        self.draw_row(
            self.rows - 5,
            &self.fmt("KEY OR TYPE YOUR CALLSIGN - UP TO 15 CHARACTERS"),
            self.palette().hint,
        );
        self.draw_row(
            self.rows - 4,
            &self.fmt("AR .-.-. CONFIRM   HH ........ DELETE LAST   SK ...-.- MENU"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);

        let rect = Rect::new(
            self.offset_x + 10.0 * self.char_w,
            self.offset_y + 4.0 * self.char_h,
            (self.cols - 20) as f32 * self.char_w,
            15.0 * self.char_h,
        );
        self.draw_paper(rect);
        let small = self.font_size;
        let advance = self.advance(small);
        let left = rect.x + 36.0;
        let cx = rect.x + rect.w / 2.0;
        let mut y = rect.y + 36.0;
        self.ink_text_centered(
            cx,
            y,
            "AMATEUR RADIO OPERATOR LICENSE",
            (small as f32 * 1.5).round() as u16,
            rgba(INK_RED),
        );
        y += 30.0;
        self.ink_text_centered(
            cx,
            y,
            "ISSUED BY LINKMEETUP#9 BBS - TELEGRAPH LINE 1",
            small,
            rgba(alpha(INK, 0.7)),
        );
        y += 26.0;
        draw_rectangle(left, y, rect.w - 72.0, 2.0, rgba(alpha(INK, 0.4)));
        y += 30.0;
        self.ink_text(
            left,
            y,
            &format!("CLASS: {}", config::class_name(&state.difficulty)),
            small,
            INK,
        );
        self.ink_text(
            rect.x + rect.w - 36.0 - 18.0 * advance,
            y,
            &format!("DATE: {}", local_date()),
            small,
            INK,
        );
        y += 54.0;
        let after = self.ink_text(left, y, "CALLSIGN: ", small, INK);
        let field_w = rect.x + rect.w - 36.0 - after;
        draw_rectangle(after, y + 22.0, field_w, 2.0, rgba(alpha(INK, 0.6)));
        self.draw_callsign_table(left, y + 39.0, rect.w - 72.0);
        let sig_y = rect.y + rect.h - 12.0;
        let sig_x = self.ink_text(
            left,
            sig_y,
            "SIGNATURE OF EXAMINER:  ",
            small,
            alpha(INK, 0.5),
        );
        self.ink_text(sig_x, sig_y, "____________________", small, alpha(INK, 0.5));
        self.draw_text_at(3, self.rows - 6, "MORSE INPUT:", self.palette().hint);
    }

    /// The keyed callsign and the renewal/best line: change per keyed
    /// letter; drawn on the composite over the cached static card.
    pub fn draw_nickname_dynamic(&self, state: &GameState, scores: &HighScores) {
        let rect = Rect::new(
            self.offset_x + 10.0 * self.char_w,
            self.offset_y + 4.0 * self.char_h,
            (self.cols - 20) as f32 * self.char_w,
            15.0 * self.char_h,
        );
        let small = self.font_size;
        let advance = self.advance(small);
        let left = rect.x + 36.0;
        // Same layout math as draw_nickname_static: title 36, issuer +30,
        // divider +26, class/date +30, callsign line +54.
        let y = rect.y + 36.0 + 30.0 + 26.0 + 30.0 + 54.0;
        let after = left + "CALLSIGN: ".len() as f32 * advance;
        let typed = &state.nickname_input;
        self.ink_text(after + 8.0, y, typed, small * 2, INK_BLUE);
        let ry = y + 35.0 + 4.0 * (small as f32 - 2.0);
        let call = typed.trim();
        if !call.is_empty() && scores.has_played(call) {
            self.ink_text(
                left,
                ry,
                &format!("RENEWAL - WELCOME BACK, {call}"),
                small - 4,
                INK_GREEN,
            );
            if let Some(best) = scores.best_for(call, &state.difficulty) {
                self.ink_text(
                    left,
                    ry + 19.0,
                    &format!(
                        "YOUR BEST IN THIS CLASS: {} {}. BEAT IT!",
                        scores::points(best),
                        if state.mode == "telegram" {
                            "TELEGRAMS"
                        } else {
                            "WORDS"
                        }
                    ),
                    small - 4,
                    INK_GREEN,
                );
            } else {
                self.ink_text(
                    left,
                    ry + 19.0,
                    &format!(
                        "FIRST SHIFT IN {} CLASS - GOOD LUCK!",
                        config::class_name(&state.difficulty)
                    ),
                    small - 4,
                    INK_GREEN,
                );
            }
        }
    }

    /// Where the examiner's signature starts and its scale, same layout
    /// math as the signature line in draw_nickname_input.
    fn signature_anchor(&self) -> (Vec2, Vec2) {
        let small = self.font_size;
        let advance = self.advance(small);
        let rect = Rect::new(
            self.offset_x + 10.0 * self.char_w,
            self.offset_y + 4.0 * self.char_h,
            (self.cols - 20) as f32 * self.char_w,
            15.0 * self.char_h,
        );
        let sig_x = rect.x + 36.0 + advance * "SIGNATURE OF EXAMINER:  ".len() as f32;
        let origin = vec2(sig_x, rect.y + rect.h - 12.0 + small as f32 * 0.35);
        let size = vec2(21.0 * advance, small as f32 * 0.75);
        (origin, size)
    }

    /// Port of Main._draw_signature: the first `revealed` path samples.
    pub fn draw_signature(&self, path: &[[f32; 3]], revealed: usize) {
        let (origin, size) = self.signature_anchor();
        let n = revealed.min(path.len());
        for i in 1..n {
            let (a, b) = (path[i - 1], path[i]);
            if a[2] > 0.0 && b[2] > 0.0 {
                draw_line(
                    origin.x + a[0] * size.x,
                    origin.y + a[1] * size.y,
                    origin.x + b[0] * size.x,
                    origin.y + b[1] * size.y,
                    2.0,
                    rgba(alpha(INK_BLUE, 0.9)),
                );
            }
        }
    }

    pub fn draw_practice(&self, state: &GameState, rhythm: &Rhythm, now: f64) {
        self.draw_practice_static(state);
        self.draw_practice_dynamic(state, rhythm, now);
    }

    /// Frame, hints, lesson table and the static tape: cacheable; changes
    /// only with the practice mode or the koch lesson level.
    pub fn draw_practice_static(&self, state: &GameState) {
        self.draw_static_frame();
        let mode = state.practice_mode.as_str();
        let free = mode != "koch";
        self.draw_row(0, &self.border_top(), self.palette().border);
        let name = match mode {
            "free" => "FREE PRACTICE",
            "ear" => "BY EAR",
            _ => "KOCH METHOD",
        };
        let title = format!("RADIO SCHOOL - {name}");
        let mut key_hint = "KEY: ...-.- MENU  -...- NEXT".to_string();
        if mode == "ear" {
            key_hint.push_str("  .-.-. REPLAY");
        }
        let spaces = (self.cols - 4 - title.len() as i32 - key_hint.len() as i32).max(1);
        self.draw_row(
            1,
            &self.fmt(&format!("{title}{}{key_hint}", " ".repeat(spaces as usize))),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        self.draw_row(4, &self.sep_light(), self.palette().border);
        let prompt = match mode {
            "free" => "KEY THIS ONE - THEN THE NEXT:",
            "ear" => "LISTEN AND KEY WHAT YOU HEARD:",
            _ => "LISTEN, THEN KEY IT BACK:",
        };
        self.draw_row(5, &self.fmt(prompt), self.palette().text);
        self.draw_row(10, &self.sep_light(), self.palette().border);
        self.draw_row(11, &self.fmt("RECEIVER TAPE:"), self.palette().text);
        self.draw_paper_tape(self.tape_rect(12));
        self.draw_row(15, &self.sep_light(), self.palette().border);
        if free {
            self.draw_alphabet_chart(16, state);
        } else {
            let learned = &GameController::KOCH_ORDER[..state.practice_level];
            self.draw_row(
                16,
                &self.fmt(&format!(
                    "LESSON {}: {}",
                    state.practice_level - 1,
                    learned
                        .chars()
                        .map(|c| c.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                )),
                self.palette().menu_header,
            );
            self.draw_row(17, &self.sep_light(), self.palette().border);
            self.draw_alphabet_chart(18, state);
        }
        self.draw_row(24, &self.sep_light(), self.palette().border);
        if mode == "ear" {
            self.draw_row(
                25,
                &self.fmt(&format!(
                    "ENTER : HEAR IT AGAIN   AFTER {} MISSES THE ANSWER IS SHOWN",
                    GameController::EAR_MISSES_TO_SHOW
                )),
                self.palette().hint,
            );
        } else if free {
            self.draw_row(
                25,
                &self.fmt("RANDOM LETTERS AND DIGITS FROM THE WHOLE CODE - NO LESSONS"),
                self.palette().hint,
            );
        } else {
            self.draw_row(
                25,
                &self.fmt(&format!(
                    "A NEW CHARACTER IS ADDED WHEN YOU KEY THE LAST {} WITH {}% RIGHT",
                    GameController::KOCH_WINDOW,
                    (GameController::KOCH_PASS * 100.0).round() as i64
                )),
                self.palette().hint,
            );
        }
        self.draw_row(
            self.rows - 4,
            &self.fmt("........ / C CLEAR   .-... / M ETHER   TAB NEXT MODE   ESC MENU"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);
    }

    /// Counters, the current letter and the transient banner: change on
    /// key presses; drawn on the composite every frame.
    /// The School counters row text, shared by the full composite and the
    /// incremental region redraw so both lay down identical pixels.
    pub fn practice_counters_text(&self, state: &GameState) -> String {
        if state.practice_mode == "koch" {
            let progress = state.practice_recent.iter().filter(|&&ok| ok).count();
            self.fmt(&format!(
                "COMPLETED: {}   ERRORS: {}   NEXT LETTER: {}/{} RIGHT",
                state.practice_completed,
                state.practice_errors,
                progress,
                GameController::KOCH_WINDOW
            ))
        } else {
            self.fmt(&format!(
                "COMPLETED: {}   ERRORS: {}",
                state.practice_completed, state.practice_errors
            ))
        }
    }

    pub fn draw_practice_dynamic(&self, state: &GameState, rhythm: &Rhythm, now: f64) {
        self.draw_row(3, &self.practice_counters_text(state), self.palette().text);
        self.draw_practice_letter(6, state);
        // The transient banner is composite-only: the Practice cache holds
        // the static layer, so a banner window opening or expiring just
        // changes the composite (the reference rebuilds its dynamic layer
        // on the same predicates).
        if let Some((text, color)) = self.practice_banner(state, rhythm, now) {
            self.draw_banner(&text, color);
        }
    }

    pub fn draw_practice_letter(&self, top_row: i32, state: &GameState) {
        if state.practice_letter.is_empty() {
            return;
        }
        if !state.practice_revealed && state.practice_mode == "ear" {
            let style = self.letter_style(
                if state.practice_letter_color == "red" {
                    "red"
                } else {
                    "white"
                },
                true,
            );
            self.draw_big_letters(top_row, "?", &[style], -1);
            return;
        }
        let style = self.letter_style(&state.practice_letter_color, true);
        self.draw_big_letters(top_row, &state.practice_letter, &[style], 0);
    }

    fn draw_alphabet_chart(&self, start_row: i32, state: &GameState) {
        let free = state.practice_mode != "koch";
        let order = if free {
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
        } else {
            GameController::KOCH_ORDER
        };
        let learned = if free {
            order.len() + 1
        } else {
            state.practice_level
        };
        let per_row = 6;
        let entry_cols = 13;
        // The labels and their marks never overlap. Draw by texture so the
        // Pi doesn't switch between the glyph atlas and shapes at each cell.
        for labels in [true, false] {
            for (idx, letter) in order.chars().enumerate() {
                let row = start_row + idx as i32 / per_row;
                let col = 2 + idx as i32 % per_row * entry_cols;
                let color = match (idx + 1).cmp(&learned) {
                    std::cmp::Ordering::Equal => self.palette().amber,
                    std::cmp::Ordering::Greater => {
                        alpha(self.palette().hint, if labels { 0.3 } else { 0.2 })
                    }
                    _ if labels => self.palette().text,
                    _ => self.palette().hint,
                };
                if labels {
                    self.draw_char_at(col, row, letter, color);
                } else {
                    self.draw_morse(
                        self.offset_x + (col + 2) as f32 * self.char_w,
                        self.offset_y + row as f32 * self.char_h + self.char_h / 2.0,
                        morse::encode_char(letter).unwrap(),
                        CHART_MORSE_UNIT,
                        color,
                    );
                }
            }
        }
    }

    pub fn draw_playing(&self, state: &GameState, words: &WordGenerator) {
        self.draw_playing_static(state);
        self.draw_playing_dynamic(state, words, macroquad::time::get_time() as f64);
    }

    /// Everything except the two draining bars: cacheable, changes only on
    /// key/decode events.
    pub fn draw_playing_static(&self, state: &GameState) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        let left = "TELEGRAPH LINE 1 - LINKMEETUP#9";
        let right = format!(
            "OPERATOR {} - {}",
            state.nickname.to_uppercase(),
            config::class_name(&state.difficulty)
        );
        let spaces = (self.cols - 4 - left.len() as i32 - right.len() as i32).max(1);
        self.draw_row(
            1,
            &self.fmt(&format!("{left}{}{right}", " ".repeat(spaces as usize))),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        let settings = config::difficulty_settings(&state.difficulty);
        self.draw_text_at(PANEL_COL_SESSION, 3, "SHIFT TIME", self.palette().hint);
        self.draw_text_at(PANEL_COL_SPEED, 3, "SPEED", self.palette().hint);
        self.draw_text_at(PANEL_COL_SENT, 3, "SENT", self.palette().hint);
        self.draw_text_at(PANEL_COL_ERRORS, 3, "ERRORS", self.palette().hint);
        self.draw_text_at(
            PANEL_COL_STREAK,
            3,
            &format!(
                "STREAK {} = +{}s",
                settings.streak_bonus_every_words, settings.streak_bonus_amount as i64
            ),
            self.palette().hint,
        );
        for c in PANEL_SEPARATORS {
            let x = self.offset_x + c as f32 * self.char_w + self.char_w / 2.0;
            draw_rectangle(
                x - 1.0,
                self.offset_y + 3.0 * self.char_h + 2.0,
                2.0,
                2.0 * self.char_h - 4.0,
                rgba(alpha(self.palette().border, 0.5)),
            );
        }
        self.draw_row(5, &self.sep_light(), self.palette().border);
        self.draw_row(11, &self.sep_light(), self.palette().border);
        self.draw_row(12, &self.fmt("RECEIVER TAPE:"), self.palette().text);
        if state.current_state == State::Playing {
            self.draw_paper_tape(self.tape_rect(13));
        }
        self.draw_row(16, &self.sep_light(), self.palette().border);
        self.draw_row(17, &self.fmt("TRANSMISSION LOG:"), self.palette().text);
        let log_rect = Rect::new(
            self.offset_x + 2.0 * self.char_w + 4.0,
            self.offset_y + LOG_TOP_ROW as f32 * self.char_h + 2.0,
            (self.cols - 4) as f32 * self.char_w - 8.0,
            LOG_ROWS as f32 * self.char_h - LOG_ROLLER_H,
        );
        self.draw_log_sheet(log_rect);
        self.draw_row(
            self.rows - 4,
            &self.fmt("........ / C CLEAR   .-... / M ETHER   ...-.- TWICE / ESC ESC ABORT"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);
    }

    /// The two bars that drain continuously: session time and the word fuse.
    /// Drawn over the cached static layer every frame.
    /// The transient one-line banner (Main._banner): a strip tinted at 15%
    /// across row rows-6 with centered text.
    pub fn draw_banner(&self, text: &str, color: Rgba) {
        let row = self.rows - 6;
        let y = self.offset_y + row as f32 * self.char_h;
        draw_rectangle(
            self.offset_x,
            y,
            self.cols as f32 * self.char_w,
            self.char_h,
            Color::new(
                color[0] as f32 / 255.0,
                color[1] as f32 / 255.0,
                color[2] as f32 / 255.0,
                0.15,
            ),
        );
        let col = ((self.cols - text.chars().count() as i32) / 2).max(0);
        self.draw_text_at(col, row, text, color);
    }

    /// The Playing banner queue, most important first (Main._draw_game_screen
    /// "banners, most important first"). The state timestamps the controller
    /// already sets; this only picks what to show.
    pub fn playing_banner(
        &self,
        state: &GameState,
        rhythm: &Rhythm,
        now: f64,
        abort: &AbortState,
        scores: &HighScores,
        words: &WordGenerator,
    ) -> Option<(String, Rgba)> {
        if now < abort.armed_until {
            let text = if abort.by_morse {
                "SEND SK ...-.- AGAIN TO ABORT (NOT SAVED)".to_string()
            } else {
                "PRESS ESC AGAIN TO ABORT THE SHIFT (NOT SAVED)".to_string()
            };
            return Some((text, self.palette().wrong));
        }
        if state.level_change_time >= 0.0
            && now - state.level_change_time < config::LEVEL_BANNER_SECONDS
        {
            let text = if state.level_up {
                format!(
                    "GOOD KEYING - LONGER WORDS ON THE LINE NOW ({} LETTERS)",
                    4 + words.novice_level
                )
            } else {
                "BACK TO SHORTER WORDS - KEEP GOING".to_string()
            };
            let color = if state.level_up {
                self.palette().amber
            } else {
                self.palette().warning
            };
            return Some((text, color));
        }
        if state.speed_change_time >= 0.0
            && now - state.speed_change_time < config::SPEED_BANNER_SECONDS
        {
            let pause = format!("LETTER PAUSE NOW {:.2}s", rhythm.letter_gap());
            let text = if state.speed_change_faster {
                format!("QRQ - THE LINE SPEEDS UP TO YOUR HAND - {pause}")
            } else {
                format!("QRS - THE LINE SLOWS DOWN FOR YOU - {pause}")
            };
            return Some((text, self.palette().morse));
        }
        if state.telegram_banner_time >= 0.0
            && now - state.telegram_banner_time < config::TELEGRAM_BANNER_SECONDS
        {
            let tg = state.telegrams.last()?;
            let text;
            let color;
            if tg.new {
                text = format!(
                    "DELIVERED: {} {} - NEW IN YOUR ARCHIVE ({}/{})",
                    tg.year,
                    tg.source,
                    words.collected_telegram_count(scores, &state.nickname),
                    words.telegram_count()
                );
                color = self.palette().amber;
            } else if tg.delivered {
                text = format!("TELEGRAM DELIVERED: {} {}", tg.year, tg.source);
                color = self.palette().correct;
            } else if tg.sent == tg.total {
                text = format!(
                    "TELEGRAM REJECTED: {} ERRORS, {} ALLOWED - {} {}",
                    tg.errors,
                    GameController::TELEGRAM_MAX_ERRORS,
                    tg.year,
                    tg.source
                );
                color = self.palette().warning;
            } else {
                text = format!(
                    "TELEGRAM {}/{} WORDS: {} {} - NOT FOR THE ARCHIVE",
                    tg.sent, tg.total, tg.year, tg.source
                );
                color = self.palette().warning;
            }
            return Some((text, color));
        }
        let word_left = state.word_time_remaining(now);
        if word_left <= 10.0 {
            let critical = word_left <= 5.0;
            let text = if critical {
                format!("*** TIME CRITICAL: {}s ***", word_left as i64)
            } else {
                format!("** TIME LOW: {}s **", word_left as i64)
            };
            return Some((
                text,
                if critical {
                    self.palette().wrong
                } else {
                    self.palette().warning
                },
            ));
        }
        None
    }

    /// The Practice banner (Main._draw_practice_dynamic): the new-letter
    /// banner wins over the speed banner in koch; other modes show only the
    /// speed banner.
    pub fn practice_banner(
        &self,
        state: &GameState,
        rhythm: &Rhythm,
        now: f64,
    ) -> Option<(String, Rgba)> {
        let speed = (state.speed_change_time >= 0.0
            && now - state.speed_change_time < config::SPEED_BANNER_SECONDS)
            .then(|| {
                (
                    if state.speed_change_faster {
                        format!(
                            "QRQ - THE LINE SPEEDS UP TO YOUR HAND - LETTER PAUSE NOW {:.2}s",
                            rhythm.letter_gap()
                        )
                    } else {
                        format!(
                            "QRS - THE LINE SLOWS DOWN FOR YOU - LETTER PAUSE NOW {:.2}s",
                            rhythm.letter_gap()
                        )
                    },
                    self.palette().morse,
                )
            });
        if state.practice_mode == "koch" {
            if state.practice_new_letter_time >= 0.0
                && now - state.practice_new_letter_time < config::NEW_LETTER_BANNER_SECONDS
                && state.practice_level >= 1
            {
                let letter = GameController::KOCH_ORDER
                    .chars()
                    .nth(state.practice_level - 1)
                    .unwrap();
                return Some((
                    format!("NEW CHARACTER LEARNED: {letter} - IT IS IN THE LESSON NOW"),
                    self.palette().amber,
                ));
            }
            return speed;
        }
        speed
    }

    pub fn draw_playing_dynamic(&self, state: &GameState, words: &WordGenerator, now: f64) {
        self.draw_playing_panel(state);
        self.draw_playing_fuse(state, now);
        self.draw_playing_header(state, words);
        self.draw_playing_word(state);
        self.draw_playing_log(state, words);
    }

    /// Row 4 band: session bar, time, wpm, sent, errors, streak lamps.
    /// Time-driven - the incremental composite redraws it every frame.
    pub fn draw_playing_panel(&self, state: &GameState) {
        let settings = config::difficulty_settings(&state.difficulty);
        let t = state.time_remaining;
        let t_color = self.time_color(t, [60.0, 30.0, 10.0]);
        let full = settings.game_duration.max(t);
        self.draw_segment_bar(
            PANEL_COL_SESSION,
            4,
            SESSION_BAR_CELLS,
            (t / full) as f32,
            t_color,
        );
        self.draw_text_at(
            PANEL_COL_SESSION + SESSION_BAR_CELLS + 1,
            4,
            &format!("{:3}s", t as i64),
            t_color,
        );
        let wpm = state.speed_wpm.round() as i64;
        self.draw_text_at(
            PANEL_COL_SPEED,
            4,
            &if wpm > 0 {
                format!("{:2} WPM", wpm)
            } else {
                "-- WPM".to_string()
            },
            if wpm > 0 {
                self.palette().title
            } else {
                alpha(self.palette().hint, 0.5)
            },
        );
        self.draw_text_at(
            PANEL_COL_SENT,
            4,
            &format!("{:03}", state.words_completed),
            self.palette().title,
        );
        self.draw_text_at(
            PANEL_COL_ERRORS,
            4,
            &format!("{:02}", state.total_errors),
            if state.total_errors > 0 {
                self.palette().wrong
            } else {
                self.palette().title
            },
        );
        let every = settings.streak_bonus_every_words as i32;
        let lit = if state.bonus_time_received >= 0.0 {
            every
        } else {
            state.streak_count as i32 % every
        };
        for i in 0..every {
            let c = vec2(
                self.offset_x + (PANEL_COL_STREAK + i * 3) as f32 * self.char_w + self.char_w / 2.0,
                self.offset_y + 4.5 * self.char_h,
            );
            if i < lit {
                draw_circle(c.x, c.y, 9.0, rgba(alpha(self.palette().correct, 0.25)));
                draw_circle(c.x, c.y, 6.0, rgba(self.palette().correct));
            } else {
                draw_circle(c.x, c.y, 6.0, rgba(alpha(self.palette().border, 0.15)));
            }
        }
    }

    /// Row 10 band: the word fuse bar and its seconds text. Time-driven.
    pub fn draw_playing_fuse(&self, state: &GameState, now: f64) {
        let word_left = state.word_time_remaining(now);
        let f_color = self.time_color(word_left, [10.0, 5.0, 2.0]);
        let n = state.current_word.len() as i32;
        let fuse_cells = (n * WORD_SLOT_COLS - 8).max(8);
        let fuse_col = (self.cols - fuse_cells) / 2;
        self.draw_segment_bar(
            fuse_col,
            10,
            fuse_cells,
            (word_left / state.word_time_limit.max(0.1)) as f32,
            f_color,
        );
        self.draw_text_at(
            fuse_col + fuse_cells + 1,
            10,
            &format!("{word_left:.1}s"),
            f_color,
        );
    }

    /// Row 6: the telegram header. Changes per word.
    pub fn draw_playing_header(&self, state: &GameState, words: &WordGenerator) {
        if state.mode == "telegram" {
            if let Some(telegram) = &words.telegram {
                if !words.telegram_words.is_empty() {
                    self.draw_telegram_strip(&telegram.year, words);
                }
            }
            return;
        }
        self.draw_text_at(
            2,
            6,
            &format!(
                "TELEGRAM #{:03} - KEY THIS WORD:",
                state.transmission_log.len() + 1
            ),
            self.palette().text,
        );
    }

    fn draw_telegram_strip(&self, year: &str, words: &WordGenerator) {
        let rect = Rect::new(
            self.offset_x + 2.0 * self.char_w,
            self.offset_y + 6.0 * self.char_h + 1.0,
            (self.cols - 4) as f32 * self.char_w,
            self.char_h - 2.0,
        );
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, rgba(CARD_PAPER));
        self.draw_tiled_texture(&self.paper_grain, rect);
        let size = self.font_size;
        let y = rect.center().y;
        let faded = alpha(INK, 0.3);
        let advance = self.advance(size);
        let mut x = self.ink_text(rect.x + 6.0, y, year, size, INK_RED) + 2.0 * advance;
        for (i, word) in words.telegram_words.iter().enumerate() {
            use std::cmp::Ordering::*;
            let position = (i as isize).cmp(&words.telegram_index);
            let ink = match position {
                Less => INK,
                Equal => INK_BLUE,
                Greater => faded,
            };
            if x + word.chars().count() as f32 * advance > rect.right() - 6.0 {
                self.ink_text(x, y, "...", size, faded);
                break;
            }
            let end = self.ink_text(x, y, word, size, ink);
            if position == Equal {
                draw_rectangle(x, rect.bottom() - 3.0, end - x, 2.0, rgba(INK_BLUE));
            }
            x = end + advance;
        }
    }

    /// Rows 7..9: the keyed word letters, hints and halos. Per letter.
    pub fn draw_playing_word(&self, state: &GameState) {
        self.draw_word(7, state);
    }

    /// Rows 18..25: the transmission log. Per word.
    pub fn draw_playing_log(&self, state: &GameState, words: &WordGenerator) {
        let log_rect = Rect::new(
            self.offset_x + 2.0 * self.char_w + 4.0,
            self.offset_y + LOG_TOP_ROW as f32 * self.char_h + 2.0,
            (self.cols - 4) as f32 * self.char_w - 8.0,
            LOG_ROWS as f32 * self.char_h - LOG_ROLLER_H,
        );
        self.draw_log_lines(state, words, log_rect);
    }

    // ---- Playing region rects + content keys (incremental composite) ----

    pub fn playing_panel_rect(&self) -> Rect {
        Rect::new(
            self.offset_x,
            self.offset_y + 4.0 * self.char_h - 2.0,
            self.cols as f32 * self.char_w,
            2.0 * self.char_h,
        )
    }

    pub fn playing_header_rect(&self) -> Rect {
        Rect::new(
            0.0,
            self.offset_y + 6.0 * self.char_h - 2.0,
            self.width,
            self.char_h + 4.0,
        )
    }

    pub fn playing_word_rect(&self) -> Rect {
        Rect::new(
            self.offset_x,
            self.offset_y + 7.0 * self.char_h - 2.0,
            self.cols as f32 * self.char_w,
            2.7 * self.char_h,
        )
    }

    pub fn playing_fuse_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + self.char_w,
            self.offset_y + 10.0 * self.char_h - 2.0,
            (self.cols - 2) as f32 * self.char_w,
            self.char_h + 4.0,
        )
    }

    pub fn playing_log_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 2.0 * self.char_w,
            self.offset_y + LOG_TOP_ROW as f32 * self.char_h,
            (self.cols - 4) as f32 * self.char_w,
            LOG_ROWS as f32 * self.char_h,
        )
    }

    pub fn playing_header_key(&self, state: &GameState, words: &WordGenerator) -> String {
        if state.mode == "telegram" {
            return words
                .telegram
                .as_ref()
                .map_or_else(String::new, |telegram| {
                    format!(
                        "{}|{}|{}",
                        telegram.year, telegram.text, words.telegram_index
                    )
                });
        }
        format!("{}", state.transmission_log.len())
    }

    pub fn playing_word_key(&self, state: &GameState) -> String {
        format!(
            "{}|{}|{:?}|{}",
            state.current_word,
            state.current_letter_index,
            state.letter_colors,
            self.glow_generation()
        )
    }

    pub fn playing_log_key(&self, state: &GameState) -> String {
        let last = state
            .transmission_log
            .last()
            .map(|entry| entry.word.as_str())
            .unwrap_or("");
        format!(
            "{}|{}|{}",
            state.transmission_log.len(),
            last,
            state.total_errors
        )
    }

    /// The panel changes when its displayed text, bar cells, color or pips change.
    pub fn playing_panel_key(&self, state: &GameState) -> String {
        let settings = config::difficulty_settings(&state.difficulty);
        let t = state.time_remaining;
        let full = settings.game_duration.max(t);
        let cells = ((t / full) as f32).clamp(0.0, 1.0) * SESSION_BAR_CELLS as f32;
        let every = settings.streak_bonus_every_words as i32;
        let lit = if state.bonus_time_received >= 0.0 {
            every
        } else {
            state.streak_count as i32 % every
        };
        format!(
            "{}|{}|{:?}|{}|{}|{}|{}",
            t as i64,
            cells.round() as i32,
            self.time_color(t, [60.0, 30.0, 10.0]),
            state.speed_wpm.round() as i64,
            state.words_completed,
            state.total_errors,
            lit,
        )
    }

    /// Rows 25..29: the living ether monitor (panel + teleprinter paper).
    pub fn ether_region_rect(&self) -> Rect {
        let region = self.ether_monitor_rect();
        Rect::new(
            region.x - 2.0,
            region.y - 2.0,
            region.w + 4.0,
            region.h + 4.0,
        )
    }

    /// A full-width morse input row (label + decoded + pending marks).
    pub fn morse_row_rect(&self, row: i32) -> Rect {
        Rect::new(
            self.offset_x + self.char_w,
            self.offset_y + row as f32 * self.char_h - 3.0,
            (self.cols - 2) as f32 * self.char_w,
            self.char_h + 6.0,
        )
    }

    /// Row 8: the key-check verdict line.
    pub fn ready_keycheck_rect(&self) -> Rect {
        Rect::new(
            self.offset_x,
            self.offset_y + 8.0 * self.char_h - 2.0,
            self.cols as f32 * self.char_w,
            self.char_h + 4.0,
        )
    }

    /// The records table overlay (draw_high_scores_dynamic's extent).
    pub fn high_scores_table_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 3.0 * self.char_w,
            self.offset_y + 3.0 * self.char_h + 6.0,
            (self.cols - 6) as f32 * self.char_w,
            (self.rows - 8) as f32 * self.char_h,
        )
    }

    /// The three license cards band (lift offset and stamp included).
    pub fn difficulty_cards_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 2.0 * self.char_w,
            self.offset_y + 4.0 * self.char_h - CARD_LIFT_PX - 6.0,
            (self.cols - 5) as f32 * self.char_w,
            18.0 * self.char_h + CARD_LIFT_PX + 60.0,
        )
    }

    /// The license card interior: typed callsign, renewal lines, cursor
    /// and the examiner signature all live inside it.
    pub fn nickname_card_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 10.0 * self.char_w,
            self.offset_y + 4.0 * self.char_h,
            (self.cols - 20) as f32 * self.char_w,
            15.0 * self.char_h,
        )
    }

    /// The menu selection lines band (draw_menu_selection's overlay).
    pub fn menu_selection_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 2.0 * self.char_w,
            self.offset_y + 17.0 * self.char_h,
            62.0 * self.char_w,
            6.8 * self.char_h,
        )
    }

    /// The pending command marks row under the callsign card.
    pub fn nickname_marks_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 16.0 * self.char_w,
            self.offset_y + (self.rows - 6) as f32 * self.char_h - 3.0,
            (self.cols - 18) as f32 * self.char_w,
            self.char_h + 6.0,
        )
    }

    fn letter_style(&self, state: &str, is_current: bool) -> (Rgba, Rgba, f32) {
        if state == "green" {
            (self.palette().correct, NEON_GLOW_GREEN, 1.0)
        } else if state == "red" {
            (self.palette().wrong, NEON_GLOW_RED, 1.0)
        } else if is_current {
            (self.palette().title, NEON_GLOW_ORANGE, 1.0)
        } else {
            (self.palette().text, NEON_GLOW_ORANGE, 0.6)
        }
    }

    /// Phase 1 of a neon glyph: blit the cached halo. No-op when the halo
    /// is not cached yet (queued for ensure_glow_halos) — neon_core then
    /// draws the full stack instead. Callers wrap runs in the glow
    /// material so consecutive blits from the shared atlas batch into one
    /// draw call (per-draw-call cost dominates on the Pi 1B).
    fn neon_halo(&self, center: Vec2, ch: char, size: u16, style: (Rgba, Rgba, f32)) {
        let (_, glow, strength) = style;
        let Some(halo) = self.glow_halos.borrow().get(&(ch, size)).copied() else {
            if !self.glow_atlas_full.get() {
                let mut pending = self.glow_pending.borrow_mut();
                if !pending.contains(&(ch, size)) {
                    pending.push((ch, size));
                }
            }
            return;
        };
        let pos = halo_glyph_pos(center, &halo);
        draw_texture_ex(
            &self.glow_atlas.texture,
            pos.x - halo.gx,
            pos.y - halo.gy,
            Color::new(
                glow[0] as f32 / 255.0,
                glow[1] as f32 / 255.0,
                glow[2] as f32 / 255.0,
                strength,
            ),
            DrawTextureParams {
                dest_size: Some(vec2(halo.slot.w, halo.slot.h)),
                // Render-target rows are stored bottom-up (hence flip_y);
                // the slot's stored row is atlas_h - y - h, not y.
                source: Some(Rect::new(
                    halo.slot.x,
                    GLOW_ATLAS_SIZE as f32 - halo.slot.y - halo.slot.h,
                    halo.slot.w,
                    halo.slot.h,
                )),
                flip_y: true,
                ..Default::default()
            },
        );
    }

    /// Phase 2 of a neon glyph: the core glyph, preceded by the full
    /// 33-draw stack when no halo was blitted (first frame a glyph is
    /// seen, atlas full, or the glow material failed to compile).
    fn neon_core(&self, center: Vec2, ch: char, size: u16, style: (Rgba, Rgba, f32)) {
        let (color, glow, strength) = style;
        // Measurement (story 6b): cores-only runs draw the bare glyph —
        // halos are never queued then, so the uncached fallback stack
        // would otherwise pollute the profile.
        if self.egg_profile.no_halo_blit {
            self.draw_glyph_centered(center, ch, size, color);
            return;
        }
        if self.glow_material.is_none() || !self.glow_halos.borrow().contains_key(&(ch, size)) {
            self.draw_glow_stack(center, ch, size, glow, strength);
        }
        self.draw_glyph_centered(center, ch, size, color);
    }

    /// Render the halos queued by the last frame's neon draws into the
    /// shared atlas. Called once per frame before any camera is set (the
    /// mid-scene camera-switch pitfall); an empty queue returns without
    /// touching the target at all, so nothing — not even the one-time
    /// clear — happens until in-frame draws have queued a glyph (the
    /// font-atlas pitfall rules out text in targets before frame 1).
    /// Returns true when new halos were rendered (callers holding derived
    /// caches — the egg frame cache — must invalidate them).
    pub fn ensure_glow_halos(&self, trace: bool) -> bool {
        if self.glow_material.is_none() {
            // Fallback path caches nothing (MORSE_NO_HALO / shader failure).
            return false;
        }
        let pending = std::mem::take(&mut *self.glow_pending.borrow_mut());
        if pending.is_empty() {
            return false;
        }
        let size = GLOW_ATLAS_SIZE as f32;
        set_camera(&Camera2D {
            render_target: Some(self.glow_atlas.clone()),
            zoom: vec2(2.0 / size, -2.0 / size),
            target: vec2(size / 2.0, size / 2.0),
            ..Default::default()
        });
        if !self.glow_atlas_ready.get() {
            clear_background(Color::new(0.0, 0.0, 0.0, 0.0));
            self.glow_atlas_ready.set(true);
        }
        let mut rendered = 0;
        let mut deferred = Vec::new();
        for (ch, size) in pending {
            if self.glow_halos.borrow().contains_key(&(ch, size)) {
                continue;
            }
            match self.render_glow_halo(ch, size) {
                Some(halo) => {
                    self.glow_halos.borrow_mut().insert((ch, size), halo);
                    rendered += 1;
                }
                // No room on this shelf (a tall glyph near the atlas
                // bottom): defer this one and keep trying smaller glyphs
                // later in the batch instead of dropping the whole tail.
                None => deferred.push((ch, size)),
            }
        }
        if !deferred.is_empty() && !self.glow_atlas_full.get() {
            self.glow_pending.borrow_mut().extend(deferred);
        }
        set_default_camera();
        if rendered > 0 {
            self.glow_generation.set(self.glow_generation.get() + 1);
        }
        if rendered > 0 && trace {
            eprintln!(
                "trace: rendered {rendered} glow halos, cache {}",
                self.glow_halos.borrow().len()
            );
        }
        rendered > 0
    }

    /// The 32-ring glow of one glyph at full strength, shelf-packed into
    /// the halo atlas (the camera is already on the atlas). The ring
    /// copies draw white on black so the RGB channel accumulates the
    /// composed coverage A = 1-prod(1-a_i); the blit shader recolors it
    /// and rescales to the frame's strength. (The alpha channel is
    /// unusable: the shared color blend state squares the source alpha
    /// when composing inside a render target.)
    fn render_glow_halo(&self, ch: char, size: u16) -> Option<GlowHalo> {
        const PAD: f32 = 13.0; // widest ring (11) + AA/rounding slack
        let (glyph_w, line_height, ascent) = self
            .atlas
            .get(size)
            .and_then(|sa| Some((sa.advance(ch)?, sa.height, sa.ascent)))
            .unwrap_or_else(|| {
                let width = measure_text(ch.to_string(), Some(&self.font), size, 1.0).width;
                let (height, ascent) = self.line_metrics(size);
                (width, height, ascent)
            });
        let w = (glyph_w + 2.0 * PAD).ceil().max(1.0);
        let h = (line_height + 2.0 * PAD).ceil().max(1.0);
        let mut cursor = self.glow_cursor.borrow_mut();
        if cursor.0 + w > GLOW_ATLAS_SIZE as f32 {
            cursor.0 = 0.0;
            cursor.1 += cursor.2;
            cursor.2 = 0.0;
        }
        if cursor.1 + h > GLOW_ATLAS_SIZE as f32 {
            // This glyph does not fit a fresh row; smaller glyphs may
            // still fit, so declare the atlas full only when not even a
            // minimal slot fits (the glow padding alone is 26 tall).
            if cursor.1 + 32.0 > GLOW_ATLAS_SIZE as f32 {
                self.glow_atlas_full.set(true);
            }
            return None;
        }
        let slot = Rect::new(cursor.0, cursor.1, w, h);
        cursor.0 += w;
        cursor.2 = cursor.2.max(h);
        drop(cursor);
        let center = vec2(slot.x + w / 2.0, slot.y + h / 2.0);
        self.draw_glow_stack(center, ch, size, [255, 255, 255, 255], 1.0);
        Some(GlowHalo {
            slot,
            gx: (center.x - glyph_w / 2.0).round() - slot.x,
            gy: (center.y - line_height / 2.0 + ascent).round() - slot.y,
            glyph_w,
            line_height,
            ascent,
        })
    }

    /// The original glow geometry: GLOW_RINGS x GLOW_DIRS offset copies.
    fn draw_glow_stack(&self, center: Vec2, ch: char, size: u16, glow: Rgba, strength: f32) {
        for (ri, radius) in GLOW_RINGS.iter().enumerate() {
            let a = GLOW_ALPHA * strength * (1.0 - ri as f32 / GLOW_RINGS.len() as f32);
            for k in 0..GLOW_DIRS {
                let ang = std::f32::consts::TAU * (k as f32 + 0.5 * (ri as i32 % 2) as f32)
                    / GLOW_DIRS as f32;
                self.draw_glyph_centered(
                    center + vec2(ang.cos(), ang.sin()) * *radius,
                    ch,
                    size,
                    alpha(glow, a),
                );
            }
        }
    }

    fn draw_big_letters(
        &self,
        top_row: i32,
        letters: &str,
        styles: &[(Rgba, Rgba, f32)],
        show_hint_upto: i32,
    ) {
        let n = letters.chars().count();
        let mut widest_units: f32 = 0.0;
        for ch in letters.chars() {
            let code = morse::encode_char(ch).unwrap();
            widest_units = widest_units.max(self.morse_width(code, 1.0));
        }
        let grid_w = self.cols as f32 * self.char_w;
        let fit_w = (self.cols - 6) as f32 * self.char_w / (n.max(1) as f32);
        let slot_w = (widest_units * HINT_MORSE_UNIT + HINT_GAP).clamp(
            WORD_SLOT_COLS as f32 * self.char_w,
            fit_w.max(WORD_SLOT_COLS as f32 * self.char_w),
        );
        let u = HINT_MORSE_UNIT.min((slot_w - HINT_GAP) / widest_units.max(1.0));
        let start_x = self.offset_x + ((grid_w - n as f32 * slot_w) / 2.0).round();
        let big = self.font_size * WORD_SCALE;
        let letter_center_y = self.offset_y + (top_row + 1) as f32 * self.char_h;
        let hint_center_y = self.offset_y + (top_row + 2) as f32 * self.char_h + self.char_h / 2.0;
        if let Some(material) = &self.glow_material {
            gl_use_material(material);
            for (i, ch) in letters.chars().enumerate() {
                if ch == ' ' {
                    continue;
                }
                let cx = start_x + (i as f32 + 0.5) * slot_w;
                let style = styles
                    .get(i)
                    .copied()
                    .unwrap_or((self.palette().text, NEON_GLOW_ORANGE, 0.6));
                self.neon_halo(vec2(cx, letter_center_y), ch, big, style);
            }
            gl_use_default_material();
        }
        for (i, ch) in letters.chars().enumerate() {
            let cx = start_x + (i as f32 + 0.5) * slot_w;
            let style = styles
                .get(i)
                .copied()
                .unwrap_or((self.palette().text, NEON_GLOW_ORANGE, 0.6));
            self.neon_core(vec2(cx, letter_center_y), ch, big, style);
            if i as i32 <= show_hint_upto {
                let code = morse::encode_char(ch).unwrap();
                self.draw_morse(
                    cx - self.morse_width(code, u) / 2.0,
                    hint_center_y,
                    code,
                    u,
                    self.palette().hint,
                );
            }
        }
    }

    fn draw_word(&self, top_row: i32, state: &GameState) {
        let word = &state.current_word;
        if word.is_empty() {
            return;
        }
        let idx = state.current_letter_index;
        let styles: Vec<(Rgba, Rgba, f32)> = word
            .chars()
            .enumerate()
            .map(|(i, _)| {
                let color = state
                    .letter_colors
                    .get(i)
                    .map(String::as_str)
                    .unwrap_or("white");
                self.letter_style(color, i == idx)
            })
            .collect();
        self.draw_big_letters(top_row, word, &styles, idx as i32);
    }

    fn draw_segment_bar(&self, col: i32, row: i32, cells: i32, fill: f32, color: Rgba) {
        let lit = (fill.clamp(0.0, 1.0) * cells as f32).round() as i32;
        let y = self.offset_y + row as f32 * self.char_h + 5.0;
        for i in 0..cells {
            let x = self.offset_x + (col + i) as f32 * self.char_w + 1.0;
            let c = if i < lit {
                color
            } else {
                alpha(self.palette().border, 0.12)
            };
            draw_rectangle(x, y, self.char_w - 3.0, self.char_h - 10.0, rgba(c));
        }
    }

    fn time_color(&self, seconds: f64, thresholds: [f64; 3]) -> Rgba {
        if seconds > thresholds[0] {
            self.palette().correct
        } else if seconds > thresholds[1] {
            self.palette().highlight
        } else if seconds > thresholds[2] {
            self.palette().wrong
        } else {
            self.palette().critical
        }
    }

    fn draw_log_sheet(&self, paper: Rect) {
        draw_rectangle(paper.x, paper.y, paper.w, paper.h, rgba(CARD_PAPER));
        self.draw_tiled_texture(&self.paper_grain, paper);
        let roller = Rect::new(
            paper.x - 10.0,
            paper.y + paper.h - 4.0,
            paper.w + 20.0,
            LOG_ROLLER_H,
        );
        draw_rectangle(
            roller.x,
            roller.y,
            roller.w,
            roller.h,
            rgba([28, 28, 32, 255]),
        );
        draw_rectangle(
            roller.x,
            roller.y + 2.0,
            roller.w,
            2.0,
            rgba([90, 92, 100, 255]),
        );
        draw_rectangle(
            roller.x,
            roller.y + roller.h - 3.0,
            roller.w,
            3.0,
            Color::new(0.0, 0.0, 0.0, 0.6),
        );
        for kx in [roller.x - 6.0, roller.x + roller.w - 2.0] {
            draw_rectangle(
                kx,
                roller.y - 3.0,
                8.0,
                roller.h + 6.0,
                rgba([58, 60, 66, 255]),
            );
            draw_rectangle(
                kx + 1.0,
                roller.y - 2.0,
                2.0,
                roller.h + 4.0,
                rgba([110, 112, 120, 255]),
            );
        }
        let plate = "TELEPRINTER - STATION LOG";
        let pc = vec2(roller.x + roller.w / 2.0, roller.y + roller.h / 2.0 + 1.0);
        self.ink_text_centered(
            pc.x + 1.0,
            pc.y + 1.0,
            plate,
            self.font_size - 4,
            Color::new(0.0, 0.0, 0.0, 0.7),
        );
        self.ink_text_centered(
            pc.x,
            pc.y,
            plate,
            self.font_size - 4,
            rgba([150, 152, 160, 255]),
        );
    }

    fn word_log_lines(&self, state: &GameState) -> Vec<Vec<(i32, String, Rgba)>> {
        let mut out = Vec::new();
        for (n, entry) in state.transmission_log.iter().enumerate() {
            let mut parts = vec![
                (0, format!("#{:03}", n + 1), INK_RED),
                (6, entry.word.clone(), INK),
                (
                    18,
                    if entry.sent {
                        "SENT"
                    } else {
                        "LOST - TIME OUT"
                    }
                    .to_string(),
                    if entry.sent { INK_GREEN } else { INK_RED },
                ),
            ];
            if entry.sent {
                parts.push((25, format!("{:4.1}s", entry.seconds), alpha(INK, 0.6)));
                parts.push((
                    33,
                    if entry.errors == 0 {
                        "CLEAN".to_string()
                    } else {
                        format!("{} ERR", entry.errors)
                    },
                    if entry.errors == 0 {
                        INK_GREEN
                    } else {
                        INK_RED
                    },
                ));
            }
            if entry.bonus > 0 {
                parts.push((41, format!("+{}s BONUS", entry.bonus), INK_BLUE));
            }
            out.push(parts);
        }
        out
    }

    fn telegram_log_lines(
        &self,
        state: &GameState,
        words: &WordGenerator,
        width: i32,
    ) -> Vec<Vec<(i32, String, Rgba)>> {
        const TEXT_COL: i32 = 6;
        let entries = &state.transmission_log;
        let completed = state
            .telegrams
            .iter()
            .map(|tg| (&tg.year, &tg.source, tg.total, Some(tg)));
        let current = words
            .telegram
            .iter()
            .map(|tg| (&tg.year, &tg.source, entries.len(), None));
        let mut lines = Vec::new();
        let mut start = 0;
        for (year, source, total, result) in completed.chain(current) {
            let end = (start + total).min(entries.len());
            if start == end && result.is_none() {
                break;
            }
            let mut parts = vec![(0, year.clone(), INK_RED)];
            let mut col = TEXT_COL;
            for entry in &entries[start..end] {
                let len = entry.word.chars().count() as i32;
                if col > TEXT_COL && col + len > width {
                    lines.push(std::mem::take(&mut parts));
                    col = TEXT_COL;
                }
                let ink = if entry.sent {
                    INK
                } else {
                    alpha(INK_RED, 0.55)
                };
                parts.push((col, entry.word.clone(), ink));
                col += len + 1;
            }
            start = end;
            if let Some(tg) = result {
                let (status, ink) = if tg.delivered {
                    (
                        if tg.new {
                            "NEW! DELIVERED"
                        } else {
                            "DELIVERED"
                        }
                        .to_owned(),
                        INK_GREEN,
                    )
                } else if tg.sent == tg.total {
                    (format!("{} ERRORS - REJECTED", tg.errors), INK_RED)
                } else {
                    (
                        format!("{}/{} WORDS - INCOMPLETE", tg.sent, tg.total),
                        INK_AMBER,
                    )
                };
                let status_col = width - status.len() as i32;
                let sender = format!("- {source}");
                let sender_len = sender.chars().count() as i32;
                if col + sender_len > status_col - 2 && col > status_col - 1 {
                    lines.push(std::mem::take(&mut parts));
                    col = TEXT_COL;
                }
                if col + sender_len <= status_col - 2 {
                    parts.push((col, sender, alpha(INK, 0.35)));
                }
                parts.push((status_col, status, ink));
            }
            lines.push(parts);
        }
        lines
    }

    fn draw_log_lines(&self, state: &GameState, words: &WordGenerator, paper: Rect) {
        let small = self.font_size;
        let advance = self.advance(small);
        let line_h = paper.h / LOG_LINES as f32;
        let pl = paper.x + 12.0;
        let lines = if state.mode == "telegram" {
            self.telegram_log_lines(state, words, ((paper.w - 24.0) / advance) as i32)
        } else {
            self.word_log_lines(state)
        };
        if lines.is_empty() {
            let y = paper.y + 2.0 + (line_h - 2.0) * (LOG_LINES as f32 - 1.0 + 0.45);
            self.ink_text(
                pl,
                y,
                "... AWAITING FIRST TRANSMISSION",
                small,
                alpha(INK, 0.4),
            );
            return;
        }
        let shown = lines.len().min(LOG_LINES as usize);
        for i in 0..shown {
            let n = lines.len() - shown + i;
            let y = paper.y
                + 2.0
                + (line_h - 2.0) * (LOG_LINES as f32 - shown as f32 + i as f32 + 0.45);
            if y > paper.y + paper.h - 4.0 {
                continue;
            }
            for (col, text, color) in &lines[n] {
                self.ink_text(pl + *col as f32 * advance, y, text, small, *color);
            }
        }
    }

    pub fn draw_ready(&self, state: &GameState) {
        self.draw_ready_static(state);
        self.draw_ready_dynamic(state);
    }

    /// The key-check frame, phase steps and the static tape: cacheable;
    /// changes only when the connection phase advances.
    pub fn draw_ready_static(&self, state: &GameState) {
        self.draw_static_frame();
        self.draw_row(0, &self.border_top(), self.palette().border);
        let left = "KEY CHECK - BEFORE THE SHIFT";
        let right = format!(
            "OPERATOR {} - {}",
            state.nickname,
            config::class_name(&state.difficulty)
        );
        let spaces = (self.cols - 4 - left.len() as i32 - right.len() as i32).max(1);
        self.draw_row(
            1,
            &self.fmt(&format!("{left}{}{right}", " ".repeat(spaces as usize))),
            self.palette().title,
        );
        self.draw_row(2, &self.sep_heavy(), self.palette().border);
        let phase = state.connection_phase;
        self.draw_row(
            3,
            &self.fmt("CHECK YOUR TELEGRAPH KEY (THE SPACE BAR WORKS TOO):"),
            self.palette().text,
        );
        let steps = [
            ("[1] TAP THE KEY BRIEFLY", "= DOT", "."),
            ("[2] HOLD IT DOWN A LITTLE LONGER", "= DASH", "-"),
        ];
        for (i, step) in steps.iter().enumerate() {
            let row = 5 + i as i32;
            let done = phase > i;
            let current = phase == i;
            let color = if done {
                self.palette().correct
            } else if current {
                self.palette().title
            } else {
                alpha(self.palette().hint, 0.5)
            };
            self.draw_text_at(2, row, step.0, color);
            self.draw_text_at(37, row, step.1, color);
            self.draw_morse(
                self.offset_x + 45.0 * self.char_w,
                self.offset_y + row as f32 * self.char_h + self.char_h / 2.0,
                step.2,
                HINT_MORSE_UNIT,
                color,
            );
            if done {
                self.draw_text_at(52, row, "OK", self.palette().correct);
            } else if current {
                self.draw_text_at(52, row, "<", self.palette().title);
            }
        }
        self.draw_row(10, &self.sep_light(), self.palette().border);
        self.draw_row(11, &self.fmt("RECEIVER TAPE:"), self.palette().text);
        self.draw_paper_tape(self.tape_rect(12));
        self.draw_row(15, &self.sep_light(), self.palette().border);
        self.draw_row(
            16,
            &self.fmt("HOW MORSE WORKS:"),
            self.palette().menu_header,
        );
        self.draw_row(
            17,
            &self.fmt("EVERY LETTER IS A SHORT PATTERN OF DOTS AND DASHES:"),
            self.palette().text,
        );
        let mut col = 4;
        for letter in ["E", "T", "A", "N", "S", "O"] {
            self.draw_char_at(
                col,
                18,
                letter.chars().next().unwrap(),
                self.palette().title,
            );
            let code = morse::encode_char(letter.chars().next().unwrap()).unwrap();
            self.draw_morse(
                self.offset_x + (col + 2) as f32 * self.char_w,
                self.offset_y + 18.0 * self.char_h + self.char_h / 2.0,
                code,
                HINT_MORSE_UNIT,
                self.palette().morse,
            );
            col += 10;
        }
        self.draw_row(
            19,
            &self.fmt("AFTER A LETTER, PAUSE FOR ABOUT A SECOND - THAT ENDS THE LETTER."),
            self.palette().text,
        );
        self.draw_row(
            20,
            &self.fmt("THE CODE TO SEND IS SHOWN UNDER EACH LETTER. MISSED? JUST KEY IT AGAIN."),
            self.palette().text,
        );
        self.draw_key_picture(21, self.rows - 6, false);
        self.draw_row(
            self.rows - 4,
            &self.fmt("HOLD KEY 2 SEC AND RELEASE (OR ESC) : MENU"),
            self.palette().hint,
        );
        self.draw_status_bar("", false);
    }

    /// The live key-check verdict line (row 8): changes per key press;
    /// drawn on the composite over the cached static layer.
    pub fn draw_ready_dynamic(&self, state: &GameState) {
        if !state.key_check_text.is_empty() {
            self.draw_row(
                8,
                &self.fmt(&state.key_check_text),
                if state.key_check_ok {
                    self.palette().correct
                } else {
                    self.palette().amber
                },
            );
        }
    }

    /// The tape's rect: TAPE_ROWS rows starting at the screen's tape row
    /// (Playing 13, Practice/Ready 12), 2 columns in from each side.
    pub fn tape_rect(&self, top_row: i32) -> Rect {
        Rect::new(
            self.offset_x + 2.0 * self.char_w,
            self.offset_y + top_row as f32 * self.char_h,
            (self.cols - 4) as f32 * self.char_w,
            3.0 * self.char_h,
        )
    }

    // Dynamic-region rects for the incremental CRT composite (App::draw).
    // Generous by construction: each restore blit must cover every pixel
    // that region's redraw can lay down (glow halos, the lamp, labels).

    /// The School counters row (draw_row 3, padded to the layout width).
    pub fn practice_counters_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + 2.0 * self.char_w,
            self.offset_y + 3.0 * self.char_h - 2.0,
            (self.cols - 4) as f32 * self.char_w,
            self.char_h + 4.0,
        )
    }

    /// Rows 5..9: the big letters, their morse hints and the glow halos.
    pub fn practice_letter_rect(&self) -> Rect {
        Rect::new(
            self.offset_x,
            self.offset_y + 5.0 * self.char_h,
            self.cols as f32 * self.char_w,
            4.5 * self.char_h,
        )
    }

    /// The full-width transient banner row.
    pub fn banner_rect(&self) -> Rect {
        Rect::new(
            self.offset_x,
            self.offset_y + (self.rows - 6) as f32 * self.char_h - 2.0,
            self.cols as f32 * self.char_w,
            self.char_h + 4.0,
        )
    }

    /// tape_rect inflated for what rides outside it: the TX lamp above
    /// the top edge, the decoded labels below the bottom one.
    pub fn tape_region_rect(&self, top_row: i32) -> Rect {
        let rect = self.tape_rect(top_row);
        Rect::new(
            rect.x - 4.0,
            rect.y - 1.5 * self.char_h,
            rect.w + 8.0,
            rect.h + 2.0 * self.char_h,
        )
    }

    /// The three status lamps; None before the status bar recorded its
    /// layout (the draw call no-ops on the same condition).
    pub fn status_leds_rect(&self) -> Option<Rect> {
        let col = self.status_led_col.get();
        if col < 0 {
            return None;
        }
        Some(Rect::new(
            self.offset_x + (col - 2) as f32 * self.char_w,
            self.offset_y + (self.rows - 2) as f32 * self.char_h,
            16.0 * self.char_w,
            2.0 * self.char_h,
        ))
    }

    /// Leave the rightmost modem lamp outside the clock's restore rect.
    pub fn status_clock_rect(&self) -> Rect {
        Rect::new(
            self.offset_x + (self.cols - 8) as f32 * self.char_w,
            self.offset_y + (self.rows - 2) as f32 * self.char_h,
            8.0 * self.char_w,
            2.0 * self.char_h,
        )
    }

    fn draw_paper_tape(&self, rect: Rect) {
        let paper_top = 12.0;
        let paper_h = 30.0;
        let reel_r = 28.0;
        let head_gap = 46.0;
        let paper = [196, 182, 148, 255];
        let paper_edge = [150, 136, 104, 255];
        let metal_light = [150, 152, 162, 255];
        let shadow = Color::new(0.0, 0.0, 0.0, 0.4);
        let mid = rect.y + paper_top + paper_h / 2.0;
        let left_reel = vec2(rect.x + reel_r + 6.0, mid);
        let right_reel = vec2(rect.x + rect.w - reel_r - 6.0, mid);
        let head_x = right_reel.x - reel_r - head_gap;
        let x0 = left_reel.x;
        let x1 = right_reel.x;
        draw_rectangle(x0, rect.y + paper_top + 4.0, x1 - x0, paper_h, shadow);
        draw_rectangle(x0, rect.y + paper_top, x1 - x0, paper_h, rgba(paper));
        draw_rectangle(
            x0,
            rect.y + paper_top,
            x1 - x0,
            2.0,
            Color::new(1.0, 1.1, 1.0, 0.22),
        );
        draw_rectangle(
            x0,
            rect.y + paper_top + paper_h - 3.0,
            x1 - x0,
            3.0,
            Color::new(0.0, 0.0, 0.0, 0.18),
        );
        draw_rectangle(
            x0,
            rect.y + paper_top + paper_h - 1.0,
            x1 - x0,
            1.0,
            rgba(paper_edge),
        );
        // TX label: static glyphs beside the lamp sprite (the lamp itself
        // changes with the key and rides the live layer).
        let lamp = vec2(rect.x + rect.w - 24.0, rect.y - self.char_h / 2.0);
        let lamp_text = alpha(metal_light, 0.9);
        self.draw_glyph_centered(lamp - vec2(30.0, 0.0), 'T', self.font_size, lamp_text);
        self.draw_glyph_centered(lamp - vec2(18.0, 0.0), 'X', self.font_size, lamp_text);
        let _ = (head_x,);
    }

    /// The moving layer of the morse register: ink marks, decoded labels
    /// and the TX lamp, drawn over the cached rest picture (draw_paper_tape)
    /// while the tape is active. The rest of the mechanism (paper, reels,
    /// rollers, stylus arm, lamp bezel) stays on the static layer: its
    /// moving parts need per-frame arc redraws, which is the Pi 1B's slow
    /// path, so the port animates only what carries the feed — the ink.
    pub fn draw_paper_tape_live(&self, rect: Rect, tape: &crate::tape::PaperTape, now: f64) {
        let paper_top = crate::tape::PAPER_TOP;
        let paper_h = crate::tape::PAPER_H;
        let reel_r = crate::tape::REEL_R;
        let head_gap = crate::tape::HEAD_GAP;
        let ink = [40, 36, 70, 255];
        let mid = rect.y + paper_top + paper_h / 2.0;
        let left_reel = vec2(rect.x + reel_r + 6.0, mid);
        let right_reel = vec2(rect.x + rect.w - reel_r - 6.0, mid);
        let head_x = right_reel.x - reel_r - head_gap;
        let x0 = left_reel.x;
        let x1 = right_reel.x;

        // Fibre specks travelling with the paper (PaperTape.gd's specks:
        // hash table exported from the reference, see tape::speckle_hash).
        let scroll = now * crate::tape::SPEED;
        let speck_spacing = 23.0_f64;
        let k0 = (scroll / speck_spacing).floor();
        let count = ((head_x - x0) as f64 / speck_spacing) as i64 + 3;
        let speck_edge = [150, 136, 104, 255];
        for k in k0 as i64..k0 as i64 + count {
            let k = k.max(0) as usize;
            let x = head_x as f64 - (scroll - k as f64 * speck_spacing);
            if x < x0 as f64 || x > x1 as f64 {
                continue;
            }
            let h = crate::tape::speckle_hash(k);
            let y = rect.y + paper_top + 3.0 + (h % 24) as f32;
            let w = 1.0 + ((h >> 8) % 2) as f32;
            draw_rectangle(x as f32, y, w, 1.0, rgba(alpha(speck_edge, 0.5)));
        }

        // Ink marks: x of an instant t is where that bit of paper is now.
        // Clipped at the take-up reel's edge; the reference draws the reels
        // over the strip ends for the same effect.
        let reel_edge = left_reel.x + reel_r;
        for &(t_down, t_up) in tape.marks() {
            let t_up = if t_up >= 0.0 { t_up } else { now };
            let mx0 = (head_x as f64 - (now - t_down) * crate::tape::SPEED).max(reel_edge as f64);
            let mx1 = head_x as f64 - (now - t_up) * crate::tape::SPEED;
            if mx1 > reel_edge as f64 {
                draw_rectangle(
                    mx0 as f32,
                    mid - crate::tape::MARK_H / 2.0,
                    ((mx1 - mx0) as f32).max(2.0),
                    crate::tape::MARK_H,
                    rgba(ink),
                );
            }
        }

        // Decoded letters under the paper (or DOT / DASH on the key check),
        // centered on their letter's marks.
        let adv = self.advance(self.font_size);
        for (t, text, color) in tape.labels() {
            let x = head_x as f64 - (now - t) * crate::tape::SPEED;
            if x > (left_reel.x + reel_r) as f64 {
                let len = text.chars().count() as f64;
                for (i, ch) in text.chars().enumerate() {
                    let cx = x as f32 + (i as f32 - (len as f32 - 1.0) / 2.0) * adv;
                    self.draw_glyph_centered(
                        vec2(cx, rect.y + paper_top + paper_h + 16.0),
                        ch,
                        self.font_size,
                        *color,
                    );
                }
            }
        }

        // The moving mechanism: Godot-drawn frame sheets (see
        // tools/capture_reference.gd --export-tape), one frame index per
        // rotation rate. Blitting avoids re-rasterizing the arcs per
        // frame and matches the reference pixels exactly.
        const TAU_F: f64 = std::f32::consts::TAU as f64;
        let reel_frame = ((scroll / crate::tape::REEL_R as f64)
            * (crate::tape::TAPE_FRAMES as f64 / TAU_F))
            .round() as i64
            % crate::tape::TAPE_FRAMES as i64;
        let roll_frame = ((scroll / 5.0) * (crate::tape::TAPE_FRAMES as f64 / TAU_F)).round()
            as i64
            % crate::tape::TAPE_FRAMES as i64;
        let inking = tape.inking();
        self.draw_sheet_frame(
            &self.tape.reel,
            (72, 72),
            12,
            reel_frame as usize,
            vec2(36.0, 36.0),
            left_reel,
        );
        self.draw_sheet_frame(
            &self.tape.reel,
            (72, 72),
            12,
            reel_frame as usize,
            vec2(36.0, 36.0),
            right_reel,
        );
        for y in [rect.y + paper_top - 5.0, rect.y + paper_top + paper_h + 5.0] {
            let c = vec2(head_x + 18.0, y);
            self.draw_sheet_frame(
                &self.tape.roller,
                (24, 24),
                12,
                roll_frame as usize,
                vec2(12.0, 12.0),
                c,
            );
        }
        let tip = vec2(head_x, mid);
        self.draw_sheet_frame(
            &self.tape.stylus,
            (56, 48),
            2,
            if inking { 1 } else { 0 },
            vec2(24.0, 40.0),
            tip,
        );
        let lamp = vec2(rect.x + rect.w - 24.0, rect.y - self.char_h / 2.0);
        self.draw_sheet_frame(
            &self.tape.lamp,
            (24, 24),
            2,
            if inking { 1 } else { 0 },
            vec2(12.0, 12.0),
            lamp,
        );
        let _ = ink;
    }

    /// Blit one sprite-sheet cell so the cell's anchor
    /// point lands on at (integer-aligned like the reference).
    fn draw_sheet_frame(
        &self,
        sheet: &Texture2D,
        (width, height): (u32, u32),
        cols: u32,
        frame: usize,
        anchor: Vec2,
        at: Vec2,
    ) {
        let col = (frame % cols as usize) as f32 * width as f32;
        let row = (frame / cols as usize) as f32 * height as f32;
        draw_texture_ex(
            sheet,
            (at.x - anchor.x).round(),
            (at.y - anchor.y).round(),
            WHITE,
            DrawTextureParams {
                source: Some(Rect::new(col, row, width as f32, height as f32)),
                ..Default::default()
            },
        );
    }

    fn draw_key_picture(&self, top: i32, bottom: i32, key_is_down: bool) {
        let h = (bottom - top - 2) as f32 * self.char_h;
        if h < 3.0 * self.char_h {
            return;
        }
        let s = (h / 75.0).clamp(0.7, 1.8);
        let base_y = self.offset_y + bottom as f32 * self.char_h - 24.0 * s;
        let cx = self.offset_x + self.cols as f32 * self.char_w * 0.5;
        let brass = [240, 200, 60, 255];
        let wood = [150, 75, 20, 255];
        let steel = [170, 170, 175, 255];
        let dark = [60, 60, 66, 255];
        let p = |x: f32, y: f32| vec2(cx + x * s, base_y + y * s);
        let board = p(-130.0, 0.0);
        draw_rectangle(board.x, board.y, 260.0 * s, 18.0 * s, rgba(wood));
        draw_rectangle(board.x, board.y, 260.0 * s, 4.0 * s, rgba(brass));
        draw_rectangle(
            board.x + 10.0 * s,
            board.y + 18.0 * s,
            240.0 * s,
            4.0 * s,
            Color::new(0.0, 0.0, 0.0, 0.35),
        );
        let trunnion = p(55.0, -38.0);
        draw_rectangle(trunnion.x, trunnion.y, 22.0 * s, 38.0 * s, rgba(steel));
        let post = p(-62.0, -12.0);
        draw_rectangle(post.x, post.y, 12.0 * s, 12.0 * s, rgba(steel));
        let pivot = p(66.0, -32.0);
        let dip = if key_is_down {
            7.0_f32.to_radians()
        } else {
            0.0
        };
        let arm = vec2(-150.0 * dip.cos(), 150.0 * dip.sin()) * s;
        let front = pivot + arm;
        let back = pivot + vec2(28.0 * dip.cos(), -28.0 * dip.sin()) * s;
        draw_line(back.x, back.y, front.x, front.y, 7.0 * s, rgba(steel));
        draw_circle(pivot.x, pivot.y, 6.0 * s, rgba(dark));
        let knob = Rect::new(front.x - 20.0 * s, front.y - 16.0 * s, 40.0 * s, 16.0 * s);
        draw_rectangle(knob.x, knob.y, knob.w, knob.h, rgba(dark));
        draw_rectangle(knob.x, knob.y, knob.w, 4.0 * s, rgba([110, 110, 120, 255]));
        let contact = p(-56.0, -12.0);
        let lever_y = pivot.y + (contact.x - pivot.x) * dip.tan();
        if key_is_down {
            for a in 0..6 {
                let d = vec2(
                    (a as f32 * std::f32::consts::TAU / 6.0 + 0.3).cos(),
                    (a as f32 * std::f32::consts::TAU / 6.0 + 0.3).sin(),
                ) * 7.0
                    * s;
                draw_line(
                    contact.x,
                    contact.y - 3.0 * s,
                    contact.x + d.x,
                    contact.y - 3.0 * s + d.y,
                    2.0,
                    rgba([255, 240, 150, 255]),
                );
            }
        } else {
            draw_line(
                contact.x,
                lever_y + 4.0 * s,
                contact.x,
                contact.y,
                1.0,
                rgba(alpha(self.palette().hint, 0.4)),
            );
        }
        let cable = [
            p(130.0, 10.0),
            p(160.0, 10.0),
            p(160.0, -20.0),
            p(200.0, -20.0),
        ];
        for pair in cable.windows(2) {
            draw_line(
                pair[0].x,
                pair[0].y,
                pair[1].x,
                pair[1].y,
                3.0 * s,
                rgba([60, 200, 210, 255]),
            );
        }
        let label = if key_is_down {
            "THAT'S IT!"
        } else {
            "THIS IS YOUR KEY - PRESS THE KNOB"
        };
        self.draw_text_at(
            (self.cols - label.len() as i32) / 2,
            top + 1,
            label,
            alpha(self.palette().hint, 0.8),
        );
    }

    fn draw_callsign_table(&self, x: f32, y: f32, width: f32) {
        let small = self.font_size - 4;
        let advance = self.advance(small);
        let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-";
        let per_row = [10, 10, 10, 7];
        let mut i = 0;
        for (row, count) in per_row.iter().enumerate() {
            let col_w = width / *count as f32;
            for col in 0..*count {
                let c = letters.chars().nth(i).unwrap();
                i += 1;
                let ex = x + col as f32 * col_w;
                let ey = y + row as f32 * (small as f32 + 2.0);
                self.ink_text(ex, ey, &c.to_string(), small, INK);
                let code = morse::encode_char(c).unwrap();
                self.ink_text(ex + advance * 1.6, ey, code, small, alpha(INK, 0.65));
            }
        }
    }

    fn draw_coffee_ring(&self, center: Vec2, radius: f32) {
        let coffee = Color::new(0.45, 0.27, 0.1, 1.0);
        self.draw_arc_segment(
            center,
            radius,
            0.4,
            std::f32::consts::TAU - 0.15,
            3.0,
            Color::new(coffee.r, coffee.g, coffee.b, 0.16),
        );
        self.draw_arc_segment(
            center,
            radius - 3.0,
            0.0,
            std::f32::consts::TAU,
            4.0,
            Color::new(coffee.r, coffee.g, coffee.b, 0.06),
        );
        self.draw_arc_segment(
            center + vec2(2.0, 1.0),
            radius + 1.5,
            2.2,
            4.6,
            1.5,
            Color::new(coffee.r, coffee.g, coffee.b, 0.2),
        );
        self.draw_arc_segment(
            center + vec2(radius * 0.55, -radius * 0.3),
            radius * 0.98,
            3.6,
            5.6,
            2.0,
            Color::new(coffee.r, coffee.g, coffee.b, 0.1),
        );
    }

    fn draw_arc_segment(
        &self,
        center: Vec2,
        radius: f32,
        start: f32,
        end: f32,
        width: f32,
        color: Color,
    ) {
        let steps = 64;
        let mut prev = center + vec2(start.cos(), start.sin()) * (radius - width / 2.0);
        for i in 1..=steps {
            let t = start + (end - start) * i as f32 / steps as f32;
            let next = center + vec2(t.cos(), t.sin()) * (radius - width / 2.0);
            draw_line(prev.x, prev.y, next.x, next.y, width, color);
            prev = next;
        }
    }

    fn draw_dog_ear(&self, rect: Rect, fold: f32) {
        let tr = vec2(rect.x + rect.w, rect.y);
        let a = tr + vec2(-fold, 0.0);
        let b = tr + vec2(0.0, fold);
        draw_triangle(a, tr, b, rgba(self.palette().background));
        let corner = tr + vec2(-fold, fold);
        draw_triangle(
            a + vec2(2.0, 3.0),
            b + vec2(2.0, 3.0),
            corner + vec2(3.0, 4.0),
            Color::new(0.0, 0.0, 0.0, 0.18),
        );
        draw_triangle(a, b, corner, darken(CARD_PAPER, 0.14));
        draw_line(a.x, a.y, b.x, b.y, 1.0, Color::new(0.0, 0.0, 0.0, 0.25));
    }

    fn draw_license_card(
        &self,
        rect: Rect,
        cls: &str,
        selected: bool,
        playing: i32,
        stamping: bool,
    ) {
        let settings = config::difficulty_settings(cls);
        let small = self.font_size;
        let advance = self.advance(small);
        self.draw_paper(rect);
        if selected {
            // Godot centers the two-pixel outline on the expanded card edge.
            draw_rectangle_lines(
                rect.x - 4.0,
                rect.y - 4.0,
                rect.w + 8.0,
                rect.h + 8.0,
                4.0,
                rgba(self.palette().border),
            );
        }
        let left = rect.x + 18.0;
        let cx = rect.x + rect.w / 2.0;
        let mut y = rect.y + 30.0;
        self.ink_text(
            left,
            y,
            config::class_name(cls),
            (small as f32 * 1.5).round() as u16,
            INK_RED,
        );
        let hk = match cls {
            "easy" => "[N]",
            "hard" => "[X]",
            _ => "[T]",
        };
        self.ink_text(
            rect.x + rect.w - 18.0 - hk.len() as f32 * advance,
            y,
            hk,
            small,
            INK_RED,
        );
        y += 28.0;
        let sub = match cls {
            "easy" => "NEVER TRIED MORSE?",
            "hard" => "KNOW THE CODE?",
            _ => "LOVE HISTORY?",
        };
        self.ink_text(left, y, sub, small, alpha(INK, 0.75));
        let class_letter = hk.chars().nth(1).unwrap();
        let class_code = morse::encode_char(class_letter).unwrap();
        self.ink_text(
            rect.x + rect.w - 18.0 - class_code.len() as f32 * advance,
            y,
            class_code,
            small,
            alpha(INK, 0.55),
        );
        draw_rectangle(left, y + 14.0, rect.w - 36.0, 1.0, rgba(alpha(INK, 0.4)));

        let mut wy = y + 52.0;
        if cls == "telegram" {
            self.ink_text_centered(cx, wy - 22.0, "1912  TITANIC", small, rgba(INK_RED));
            wy += 6.0;
        }
        let word = sample_word(cls);
        let mut slot: f32 = 40.0;
        if cls != "hard" {
            for ch in word.chars() {
                let code = morse::encode_char(ch).unwrap();
                slot = slot.max(self.morse_width(code, 4.0) + 14.0);
            }
            slot = slot.min((rect.w - 36.0) / word.len() as f32);
        }
        let start = cx - word.len() as f32 * slot / 2.0;
        for (k, ch) in word.chars().enumerate() {
            let lx = start + (k as f32 + 0.5) * slot;
            let ink = if k as i32 == playing { INK_RED } else { INK };
            self.draw_glyph_centered(vec2(lx, wy), ch, small * 2, ink);
            if cls != "hard" {
                let code = morse::encode_char(ch).unwrap();
                self.draw_morse(
                    lx - self.morse_width(code, 4.0) / 2.0,
                    wy + 26.0,
                    code,
                    4.0,
                    if k as i32 == playing {
                        INK_RED
                    } else {
                        INK_BLUE
                    },
                );
            }
        }

        y = wy + 64.0;
        let label_w = 8.0 * advance;
        let rules: [(&str, String, Rgba); 5] = [
            (
                "HINTS",
                if cls == "hard" {
                    "AFTER A MISS"
                } else {
                    "ALWAYS"
                }
                .to_string(),
                if cls == "hard" { INK_AMBER } else { INK_GREEN },
            ),
            (
                "YOU KEY",
                match cls {
                    "easy" => "SHORT WORDS",
                    "hard" => "WORDS UP TO 6",
                    _ => "WHOLE MESSAGES",
                }
                .to_string(),
                INK,
            ),
            ("SHIFT", format!("{}s", settings.game_duration as i64), INK),
            (
                "BONUS",
                format!(
                    "{} CLEAN +{}s",
                    settings.streak_bonus_every_words, settings.streak_bonus_amount as i64
                ),
                INK,
            ),
            (
                "SCORE",
                if cls == "telegram" {
                    "TELEGRAMS"
                } else {
                    "WORDS"
                }
                .to_string(),
                INK,
            ),
        ];
        for (label, value, color) in rules {
            self.ink_text(left, y, label, small, alpha(INK, 0.5));
            self.ink_text(left + label_w, y, &value, small, color);
            y += self.char_h;
        }
        if cls == "telegram" {
            self.ink_text(
                left + label_w,
                y - 4.0,
                "2 ERRORS MAX EACH",
                small - 3,
                alpha(INK, 0.55),
            );
        }
        if selected && !stamping {
            self.ink_text_centered(
                cx,
                rect.y + rect.h - 30.0,
                "ENTER TO SIGN IN",
                small,
                rgba(INK_GREEN),
            );
        }
    }

    fn morse_width(&self, seq: &str, u: f32) -> f32 {
        if seq.is_empty() {
            return 0.0;
        }
        let mut width = u * (seq.len() as f32 - 1.0);
        for ch in seq.chars() {
            width += if ch == '-' { u * 3.0 } else { u };
        }
        width
    }

    fn draw_morse(&self, left_x: f32, center_y: f32, seq: &str, u: f32, color: Rgba) {
        let mut x = left_x.round();
        let y = (center_y - u / 2.0).round();
        for ch in seq.chars() {
            let w = if ch == '-' { u * 3.0 } else { u };
            draw_rectangle(x, y, w, u, rgba(color));
            x += w + u;
        }
    }

    fn draw_static_frame(&self) {
        clear_background(rgba(self.palette().background));
        for row in 1..self.rows - 1 {
            self.draw_row(row, &self.empty_row_str(), self.palette().border);
        }
    }

    fn draw_duty_sheet(&self, scores: &HighScores) {
        let top = self.offset_y + 17.0 * self.char_h + 2.0;
        let rect = Rect::new(
            self.offset_x + 2.0 * self.char_w + 4.0,
            top,
            (self.cols - 4) as f32 * self.char_w - 8.0,
            7.0 * self.char_h - 4.0,
        );
        self.draw_paper(rect);
        let small = self.font_size;
        let advance = self.advance(small);
        let left = rect.x + 18.0;
        let right = rect.x + rect.w - 18.0;
        let mid = rect.x + 42.0 * advance;
        let row_y = |i: i32| top + (i as f32 + 0.5) * self.char_h - 1.0;

        let mut y = row_y(0);
        let hx = self.ink_text(left, y, "LINKMEETUP#9", small, INK_RED);
        let sheet_title = if self.theme.is_new_year() {
            "TELEGRAPH STATION - HAPPY NEW YEAR 2027"
        } else {
            "TELEGRAPH STATION - DUTY SHEET"
        };
        self.ink_text(
            hx + advance,
            y,
            sheet_title,
            small,
            if self.theme.is_new_year() {
                INK_GREEN
            } else {
                INK
            },
        );
        let date = local_date();
        self.ink_text(
            right - date.len() as f32 * advance,
            y,
            &date,
            small,
            alpha(INK, 0.6),
        );
        draw_rectangle(left, y + 11.0, right - left, 1.0, rgba(alpha(INK, 0.45)));

        y = row_y(1);
        self.ink_text(left, y, "ORDERS", small, alpha(INK, 0.55));
        self.ink_text(mid + advance, y, "RECORDS", small, alpha(INK, 0.55));
        draw_rectangle(
            mid - advance / 2.0,
            y - self.char_h / 2.0 + 2.0,
            1.0,
            5.0 * self.char_h - 4.0,
            rgba(alpha(INK, 0.35)),
        );

        for (i, class) in scores::TABLES.iter().enumerate() {
            let ly = row_y(i as i32 + 2);
            let cx = mid + advance;
            self.ink_text(cx, ly, config::class_name(class), small, alpha(INK, 0.6));
            let best = scores.best_per_operator(class, Some(1));
            if best.is_empty() {
                self.ink_text(cx + 13.0 * advance, ly, "- OPEN -", small, alpha(INK, 0.4));
                continue;
            }
            let entry = best[0];
            let name: String = entry.nickname.to_uppercase().chars().take(10).collect();
            self.ink_text(cx + 13.0 * advance, ly, &name, small, INK_BLUE);
            let words = if *class == "telegram" {
                format!("{} TELEGR.", scores::points(entry))
            } else {
                format!("{} WORDS", scores::points(entry))
            };
            self.ink_text(right - words.len() as f32 * advance, ly, &words, small, INK);
        }

        y = row_y(6);
        draw_rectangle(left, y - 12.0, right - left, 1.0, rgba(alpha(INK, 0.45)));
        let key_hint = "KEY: ... START  .-. SCHOOL  .-.. LOG  .--. SETTINGS";
        self.ink_text(
            right - key_hint.len() as f32 * advance,
            y,
            key_hint,
            small,
            alpha(INK, 0.5),
        );
    }

    /// The duty sheet's ORDERS lines and the selected item's note: the
    /// selection changes per menu key, so these are composite-only,
    /// redrawn over the cached static sheet.
    pub fn draw_menu_selection(&self, state: &GameState) {
        let small = self.font_size;
        let advance = self.advance(small);
        let sheet_x = self.offset_x + 2.0 * self.char_w + 4.0;
        let left = sheet_x + 18.0;
        let mid = sheet_x + 42.0 * advance;
        let top = self.offset_y + 17.0 * self.char_h + 2.0;
        let row_y = |i: i32| top + (i as f32 + 0.5) * self.char_h - 1.0;
        for (i, option) in state.menu_options.iter().enumerate() {
            let ly = row_y(i as i32 + 2);
            let selected = i == state.selected_menu_index;
            let ink = if selected { INK } else { alpha(INK, 0.6) };
            let mut x = self.ink_text(left, ly, "[", small, ink);
            x = self.ink_text(x, ly, if selected { "X" } else { " " }, small, INK_RED);
            x = self.ink_text(x, ly, "] ", small, ink);
            let label_end = self.ink_text(x, ly, option.text, small, ink);
            let key_x = mid - 3.0 * advance;
            let dots = ((key_x - label_end - advance) / advance).max(0.0) as usize;
            self.ink_text(
                label_end + advance / 2.0,
                ly,
                &".".repeat(dots),
                small,
                alpha(INK, 0.3),
            );
            let code = crate::morse::encode_char(option.key.chars().next().unwrap()).unwrap_or("");
            self.ink_text(
                key_x - code.len() as f32 * advance - advance,
                ly,
                code,
                small,
                alpha(INK, 0.5),
            );
            self.ink_text(key_x, ly, option.key, small, INK_RED);
        }
        let y = row_y(6);
        let selected_note = state
            .menu_options
            .get(state.selected_menu_index)
            .map_or("", |option| option.note);
        self.ink_text(
            left,
            y,
            &format!("> {}", selected_note),
            small,
            alpha(INK, 0.65),
        );
    }

    fn draw_podcast_card(&self, left: f32, center_y: f32) -> f32 {
        let padding = 16.0;
        let gap = 8.0;
        let qr_size = vec2(self.qr.width(), self.qr.height());
        let title_height = (qr_size.x * self.wordmark.height() / self.wordmark.width()).round();
        let card_size =
            vec2(qr_size.x, title_height + gap + qr_size.y) + vec2(padding * 2.0, padding * 2.0);
        let card = Rect::new(
            left,
            (center_y - card_size.y / 2.0).round(),
            card_size.x,
            card_size.y,
        );
        self.draw_paper(card);
        if self.theme.is_new_year() {
            self.draw_santa_hat(card.point());
        }
        let content = card.point() + vec2(padding, padding);
        draw_texture_ex(
            &self.wordmark,
            content.x,
            content.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(qr_size.x, title_height)),
                ..Default::default()
            },
        );
        draw_texture_ex(
            &self.qr,
            content.x,
            content.y + title_height + gap,
            WHITE,
            DrawTextureParams {
                dest_size: Some(qr_size),
                ..Default::default()
            },
        );
        card.x + card.w
    }

    fn draw_logo(&self, area: Rect) {
        let art_width = LOGO_ROWS[0].0.chars().count() as f32 * self.char_w;
        let art_height = LOGO_ROWS.len() as f32 * self.char_h;
        let scale = (area.w / art_width).min(area.h / art_height).min(1.0);
        let origin = vec2(
            (area.x + area.w / 2.0 - art_width * scale / 2.0).round(),
            (area.y + area.h / 2.0 - art_height * scale / 2.0).round(),
        );
        for (row, (glyphs, fg, bg)) in LOGO_ROWS.iter().enumerate() {
            for (i, glyph) in glyphs.chars().enumerate() {
                let cell = vec2(
                    origin.x + i as f32 * self.char_w * scale,
                    origin.y + row as f32 * self.char_h * scale,
                );
                let cell_size = vec2(self.char_w * scale, self.char_h * scale);
                let bg_index = bg.as_bytes()[i] as char;
                let bg_value = hex_value(bg_index);
                if bg_value != 0 {
                    draw_rectangle(
                        cell.x,
                        cell.y,
                        cell_size.x,
                        cell_size.y,
                        rgba(VGA[bg_value]),
                    );
                }
                let fg_value = hex_value(fg.as_bytes()[i] as char);
                let color = if fg_value == 0 {
                    rgba(self.palette().background)
                } else {
                    rgba(VGA[fg_value])
                };
                match glyph {
                    '█' => draw_rectangle(cell.x, cell.y, cell_size.x, cell_size.y, color),
                    '▀' => draw_rectangle(cell.x, cell.y, cell_size.x, cell_size.y / 2.0, color),
                    '▄' => draw_rectangle(
                        cell.x,
                        cell.y + cell_size.y / 2.0,
                        cell_size.x,
                        cell_size.y - cell_size.y / 2.0,
                        color,
                    ),
                    _ => {}
                }
            }
        }
    }

    fn draw_status_bar(&self, footer: &str, key_online: bool) {
        let status_row = self.rows - 2;
        let time_str = local_time();
        let key_str = if key_online {
            "KEY ONLINE"
        } else {
            "KEY OFFLINE"
        };
        let prefix = format!("MORSE BBS | CONNECTED | ANSI-BBS | 9600 BAUD | {key_str} |");
        // The clock is NOT baked: its cells keep their place in the layout
        // math, but the time text is a composite overlay (draw_status_clock)
        // so the cache does not go stale every minute.
        let avail = self.cols - 4 - prefix.len() as i32 - time_str.len() as i32;
        let mut content = format!("{prefix}{}", " ".repeat(avail.max(0) as usize));
        let pad = avail - STATUS_LEDS.len() as i32 - 2;
        let mut status_led_col = -1;
        if pad >= 1 {
            content = format!("{prefix}{}{STATUS_LEDS}  ", " ".repeat(pad as usize));
            status_led_col = 2 + prefix.len() as i32 + pad;
        }
        if footer.is_empty() {
            self.draw_row(status_row - 1, &self.sep_heavy(), self.palette().border);
        } else {
            self.draw_row(status_row - 1, &self.fmt(footer), self.palette().hint);
        }
        draw_rectangle(
            self.offset_x,
            self.offset_y + status_row as f32 * self.char_h,
            self.cols as f32 * self.char_w,
            self.char_h,
            rgba(self.palette().status_bg),
        );
        self.draw_row(status_row, &self.fmt(&content), self.palette().status_text);
        // The modem lamps themselves are dynamic (draw_status_leds); the
        // static bar only reserves their place and records the column.
        self.status_led_col.set(status_led_col);
        self.draw_row(
            status_row + 1,
            &self.border_bottom(),
            self.palette().border,
        );
    }

    /// Port of Main._draw_status_leds: TX while the key is down, RX while
    /// a station keys in the passband, CD always — we're connected. The
    /// bar's text is static; only the circles are drawn on the dynamic
    /// layer (over the cached bar, so the unlit bases are redrawn each
    /// composite).
    pub fn draw_status_leds(&self, tx: bool, rx: bool) {
        let status_led_col = self.status_led_col.get();
        if status_led_col < 0 {
            return;
        }
        let y = self.offset_y + (self.rows - 2) as f32 * self.char_h + self.char_h / 2.0;
        let lamps = [tx, rx, true];
        let colors = [
            Color::new(1.0, 0.85, 0.3, 1.0),
            Color::new(0.45, 1.0, 0.45, 1.0),
            Color::new(0.45, 1.0, 0.45, 1.0),
        ];
        for i in 0..3 {
            let c = vec2(
                self.offset_x + (status_led_col + i * 4) as f32 * self.char_w + 2.5 * self.char_w,
                y,
            );
            draw_circle(
                c.x,
                c.y,
                self.char_h * 0.24,
                Color::new(0.0, 0.0, 0.0, 0.45),
            );
            if lamps[i as usize] {
                let color = colors[i as usize];
                draw_circle(
                    c.x,
                    c.y,
                    self.char_h * 0.34,
                    Color::new(color.r, color.g, color.b, 0.3),
                );
                draw_circle(c.x, c.y, self.char_h * 0.18, color);
            }
        }
    }

    /// The ether monitor's sub-rects, shared by the base bake and the
    /// live draw.
    fn ether_panel_geom(&self, region: Rect) -> (Rect, Rect, Rect, Rect, Rect) {
        let top = region.y;
        let h = region.h;
        let panel = Rect::new(region.x, top, 30.0 * self.char_w, h);
        let dial = Rect::new(panel.x + 14.0, panel.y + 8.0, panel.w - 28.0, h * 0.42);
        let meter = Rect::new(
            panel.x + 14.0,
            dial.y + dial.h + 6.0,
            120.0,
            panel.y + panel.h - dial.y - dial.h - 12.0,
        );
        let paper = Rect::new(
            panel.x + panel.w + 18.0,
            top,
            self.offset_x + (self.cols - 2) as f32 * self.char_w - panel.x - panel.w - 26.0,
            h - 16.0 + 2.0,
        );
        let roller = Rect::new(
            paper.x - 10.0,
            paper.y + paper.h - 4.0,
            paper.w + 20.0,
            16.0,
        );
        (panel, dial, meter, paper, roller)
    }

    /// Bakes the ether monitor's static base (everything that only changes
    /// with the screen size or the dial's glow step) into its own target.
    /// Call at the frame-top safe point, before any camera is set — a
    /// mid-scene camera switch drops the rest of the scene to the wrong
    /// target. Returns true when it (re)baked so the caller forces one
    /// composite with the fresh base.
    pub fn ensure_ether_panel_base(&self, glow: f64) -> bool {
        if !self.ether_panel_cached {
            return false;
        }
        let region = self.ether_monitor_rect();
        let key = Some((
            region.w as i32,
            region.h as i32,
            (glow * 30.0).round() as i32,
        ));
        if self.ether_base_key.get() == key {
            return false;
        }
        self.ether_base_key.set(key);
        set_camera(&Camera2D {
            render_target: Some(self.ether_base_rt.clone()),
            zoom: vec2(2.0 / region.w, -2.0 / region.h),
            target: region.point().floor() + region.size() / 2.0,
            ..Default::default()
        });
        clear_background(BLANK);
        self.draw_ether_panel_base(glow as f32);
        set_default_camera();
        true
    }

    /// Bakes ink over the opaque paper when the
    /// printing changes (a character copied, the cursor blink, the
    /// receiver toggled). Same safe-point contract as
    /// ensure_ether_panel_base. The lines are per-glyph draws — too many
    /// to redraw at the keying-driven composite rate on the Pi 1B — while
    /// a bake happens only when a new character lands (a few per second
    /// at station WPM). Returns true when it (re)baked.
    pub fn ensure_ether_paper(&self, ether: &Ether, frame: &EtherFrame, now: f64) -> bool {
        if !self.ether_panel_cached {
            return false;
        }
        let region = self.ether_monitor_rect();
        let (_, _, _, paper, roller) = self.ether_panel_geom(region);
        let exposed_height = roller.y - paper.y;
        let lines = &frame.lines;
        let blink = lines.iter().any(|line| line.receiving) && (now * 1000.0) as i64 % 1000 < 500;
        let texts = lines
            .iter()
            .map(|line| {
                format!(
                    "{}:{}:{}:{}",
                    line.year, line.text, line.receiving, line.source
                )
            })
            .collect::<Vec<_>>()
            .join("|");
        let key = format!(
            "{}:{}:{}x{}:{texts}",
            ether.enabled, blink, paper.w as i32, exposed_height as i32
        );
        let old = self.ether_paper_key.take();
        if old == key {
            self.ether_paper_key.set(old);
            return false;
        }
        self.ether_paper_key.set(key);
        // Bake and blit at the same integer origin. A half-pixel origin on
        // the odd-width widescreen canvas can drop strokes from glyph masks.
        set_camera(&Camera2D {
            render_target: Some(self.ether_paper_rt.clone()),
            zoom: vec2(2.0 / paper.w, -2.0 / exposed_height),
            target: paper.point().floor() + vec2(paper.w, exposed_height) / 2.0,
            ..Default::default()
        });
        clear_background(rgba(CARD_PAPER));
        self.draw_tiled_texture(&self.paper_grain, paper);
        self.draw_ether_paper(ether.enabled, frame, now);
        set_default_camera();
        true
    }

    /// The base bake's content, drawn at absolute scene coords under the
    /// ensure_ether_panel_base camera: receiver panel, lit dial scale,
    /// S-meter face and roller. The glow tint is
    /// constant between the key's 1/30 glow steps.
    fn draw_ether_panel_base(&self, g: f32) {
        let region = self.ether_monitor_rect();
        let (panel, dial, meter, paper, roller) = self.ether_panel_geom(region);
        let small = self.font_size - 4;
        let panel_metal = rgba([36, 38, 44, 255]);
        let panel_edge = rgba([88, 90, 100, 255]);
        draw_rectangle(panel.x, panel.y, panel.w, panel.h, panel_metal);
        draw_rectangle(panel.x, panel.y, panel.w, 2.0, panel_edge);
        draw_rectangle(panel.x, panel.y, 2.0, panel.h, panel_edge);
        draw_rectangle(
            panel.x,
            panel.y + panel.h - 2.0,
            panel.w,
            2.0,
            Color::new(0.0, 0.0, 0.0, 0.6),
        );
        for corner in [
            vec2(panel.x + 6.0, panel.y + 6.0),
            vec2(panel.x + panel.w - 6.0, panel.y + 6.0),
            vec2(panel.x + 6.0, panel.y + panel.h - 6.0),
            vec2(panel.x + panel.w - 6.0, panel.y + panel.h - 6.0),
        ] {
            draw_circle(corner.x, corner.y, 2.5, panel_edge);
        }

        // Tuning dial: lit glass and scale.
        let dial_glass = darken([46, 30, 8, 255], 0.5 * (1.0 - g));
        draw_rectangle(dial.x, dial.y, dial.w, dial.h, dial_glass);
        draw_rectangle(
            dial.x,
            dial.y,
            dial.w,
            dial.h,
            Color::new(
                self.palette().morse[0] as f32 / 255.0,
                self.palette().morse[1] as f32 / 255.0,
                self.palette().morse[2] as f32 / 255.0,
                0.18 * g,
            ),
        );
        // glow = Color(HINT, 0.4).lerp(MORSE, g)
        let lerp_g = |a: f32, b: f32| a + (b - a) * g;
        let glow = Color::new(
            lerp_g(
                self.palette().hint[0] as f32 / 255.0,
                self.palette().morse[0] as f32 / 255.0,
            ),
            lerp_g(
                self.palette().hint[1] as f32 / 255.0,
                self.palette().morse[1] as f32 / 255.0,
            ),
            lerp_g(
                self.palette().hint[2] as f32 / 255.0,
                self.palette().morse[2] as f32 / 255.0,
            ),
            lerp_g(0.4, 1.0),
        );
        let margin = 26.0;
        for k in 0..=40 {
            let x = dial.x + margin + (dial.w - 2.0 * margin) * k as f32 / 40.0;
            let tall = k % 10 == 0;
            draw_rectangle(
                // At a half-pixel origin, match Godot's left pixel, not the GPU's tie.
                (x - 0.5).ceil(),
                dial.y + dial.h - if tall { 9.0 } else { 4.0 },
                1.0,
                if tall { 9.0 } else { 4.0 },
                Color::new(glow.r, glow.g, glow.b, 0.8),
            );
            if tall {
                let label = if k == 0 {
                    "7.000".to_string()
                } else {
                    format!(".{k:03}")
                };
                self.ink_text_centered(
                    x,
                    dial.y + dial.h * 0.38,
                    &label,
                    small,
                    Color::new(glow.r, glow.g, glow.b, 0.9),
                );
            }
        }
        draw_rectangle_lines(
            dial.x - 1.5,
            dial.y - 1.5,
            dial.w + 3.0,
            dial.h + 3.0,
            2.0,
            Color::new(0.0, 0.0, 0.0, 0.7),
        );

        // S-meter face with its arc scale.
        draw_rectangle(meter.x, meter.y, meter.w, meter.h, rgba(CARD_PAPER));
        let pivot = vec2(meter.x + meter.w / 2.0, meter.y + meter.h - 3.0);
        let radius = (meter.w * 0.46).min(meter.h - 6.0);
        for k in 0..10 {
            let t = k as f32 / 9.0;
            let angle = std::f32::consts::PI * (1.15 + 0.7 * t);
            let dir = vec2(angle.cos(), angle.sin());
            let color = if k >= 7 { rgba(INK_RED) } else { rgba(INK) };
            draw_line(
                pivot.x + dir.x * (radius - 5.0),
                pivot.y + dir.y * (radius - 5.0),
                pivot.x + dir.x * radius,
                pivot.y + dir.y * radius,
                1.5,
                color,
            );
        }
        self.ink_text(meter.x + 3.0, meter.y + 7.0, "S", small - 2, INK);
        draw_circle(pivot.x, pivot.y, 2.5, rgba(INK));
        // RX lamp base circle and label (the lit color is live).
        let lamp = vec2(meter.x + meter.w + 22.0, meter.y + meter.h / 2.0 - 2.0);
        draw_circle(lamp.x, lamp.y, 5.0, rgba([30, 50, 34, 255]));
        self.ink_text(
            lamp.x + 10.0,
            lamp.y,
            "RX",
            small,
            alpha(self.palette().hint, 0.8),
        );

        // Teleprinter paper and platen roller.
        if !self.ether_panel_cached {
            draw_rectangle(paper.x, paper.y, paper.w, paper.h, rgba(CARD_PAPER));
            self.draw_tiled_texture(&self.paper_grain, paper);
        }
        draw_rectangle(
            roller.x,
            roller.y,
            roller.w,
            roller.h,
            rgba([28, 28, 32, 255]),
        );
        draw_rectangle(
            roller.x,
            roller.y + 2.0,
            roller.w,
            2.0,
            rgba([90, 92, 100, 255]),
        );
        draw_rectangle(
            roller.x,
            roller.y + roller.h - 3.0,
            roller.w,
            3.0,
            Color::new(0.0, 0.0, 0.0, 0.6),
        );
        for knob_x in [roller.x - 6.0, roller.x + roller.w - 2.0] {
            draw_rectangle(
                knob_x,
                roller.y - 3.0,
                8.0,
                roller.h + 6.0,
                rgba([58, 60, 66, 255]),
            );
            draw_rectangle(
                knob_x + 1.0,
                roller.y - 2.0,
                2.0,
                roller.h + 4.0,
                rgba([110, 112, 120, 255]),
            );
        }
        let plate = "TELEPRINTER - HISTORIC TRAFFIC";
        let plate_size = small - 4;
        let pcx = roller.x + roller.w / 2.0;
        let pcy = roller.y + roller.h / 2.0 + 1.0;
        self.ink_text_centered(
            pcx + 1.0,
            pcy + 1.0,
            plate,
            plate_size,
            Color::new(0.0, 0.0, 0.0, 0.7),
        );
        self.ink_text_centered(pcx, pcy, plate, plate_size, rgba([150, 152, 160, 255]));
    }

    /// Port of Main._draw_ether_monitor's live layer: blits the cached
    /// base, then everything that moves — the passband and station marks
    /// around the drifting pointer, the S-meter needle, the RX lamp, the
    /// mute key label and the teleprinter's copied lines.
    pub fn draw_ether_monitor(&self, ether: &Ether, frame: &EtherFrame, now: f64) {
        let region = self.ether_monitor_rect();
        let (panel, dial, meter, paper, roller) = self.ether_panel_geom(region);
        let on = ether.enabled;
        let g = ether.glow as f32; // 0 = cold, 1 = fully lit
        if !self.ether_panel_cached {
            // Flat path: draw the base directly (sRGB blending, golden-safe).
            self.draw_ether_panel_base(g);
        } else {
            draw_texture_ex(
                &self.ether_base_rt.texture,
                region.x.floor(),
                region.y.floor(),
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(region.w, region.h)),
                    flip_y: true,
                    ..Default::default()
                },
            );
        }
        let small = self.font_size - 4;
        let advance = self.advance(small);
        let margin = 26.0;
        let scale_w = dial.w - 2.0 * margin;
        let px = dial.x + margin + scale_w * ether.dial_pos as f32;
        let morse_col = (
            self.palette().morse[0] as f32 / 255.0,
            self.palette().morse[1] as f32 / 255.0,
            self.palette().morse[2] as f32 / 255.0,
        );
        if g > 0.0 {
            // Passband: what the receiver hears, a lighter band at the pointer.
            draw_rectangle(
                px - scale_w * PASSBAND as f32 / 2.0,
                dial.y + 2.0,
                scale_w * PASSBAND as f32,
                dial.h - 4.0,
                Color::new(morse_col.0, morse_col.1, morse_col.2, 0.12 * g),
            );
            // Each station on the air: a mark at its pitch, bright while
            // its key is down.
            for &(place, down) in &frame.stations {
                let mx = px + scale_w * PASSBAND as f32 * (place - 0.5);
                if down {
                    draw_rectangle(
                        mx - 2.0,
                        dial.y + dial.h * 0.55,
                        4.0,
                        dial.h * 0.3,
                        Color::new(1.0, 240.0 / 255.0, 180.0 / 255.0, g),
                    );
                    draw_rectangle(
                        mx - 4.0,
                        dial.y + dial.h * 0.5,
                        8.0,
                        dial.h * 0.4,
                        Color::new(morse_col.0, morse_col.1, morse_col.2, 0.25),
                    );
                } else {
                    draw_rectangle(
                        mx - 2.0,
                        dial.y + dial.h * 0.55,
                        4.0,
                        dial.h * 0.3,
                        Color::new(morse_col.0, morse_col.1, morse_col.2, 0.35 * g),
                    );
                }
            }
        }
        // The pointer, in front of the passband and marks.
        draw_rectangle(
            (px - 1.5).ceil(),
            dial.y + 2.0,
            2.0,
            dial.h - 4.0,
            rgba([230, 60, 40, 255]),
        );

        // S-meter needle (fast attack, slow release — the value is sampled
        // in Ether::update).
        let pivot = vec2(meter.x + meter.w / 2.0, meter.y + meter.h - 3.0);
        let radius = (meter.w * 0.46).min(meter.h - 6.0);
        let needle_t = (ether.s_meter as f32 / 9.0).clamp(0.0, 1.0) * g;
        let needle_angle = std::f32::consts::PI * (1.15 + 0.7 * needle_t);
        draw_line(
            pivot.x,
            pivot.y,
            pivot.x + needle_angle.cos() * (radius - 2.0),
            pivot.y + needle_angle.sin() * (radius - 2.0),
            1.5,
            rgba([20, 18, 30, 255]),
        );
        // RX lamp, lit while the teleprinter is copying something.
        let lines = ether.ether_lines(now);
        let receiving = lines.iter().any(|line| line.receiving);
        let lamp = vec2(meter.x + meter.w + 22.0, meter.y + meter.h / 2.0 - 2.0);
        let accent = self.palette().accent;
        let lamp_lit = if receiving { g } else { 0.0 };
        if receiving {
            let base = [30.0f32, 50.0, 34.0];
            draw_circle(
                lamp.x,
                lamp.y,
                5.0,
                Color::new(
                    base[0] / 255.0 + (accent[0] as f32 / 255.0 - base[0] / 255.0) * lamp_lit,
                    base[1] / 255.0 + (accent[1] as f32 / 255.0 - base[1] / 255.0) * lamp_lit,
                    base[2] / 255.0 + (accent[2] as f32 / 255.0 - base[2] / 255.0) * lamp_lit,
                    1.0,
                ),
            );
            draw_circle(
                lamp.x,
                lamp.y,
                9.0,
                Color::new(
                    accent[0] as f32 / 255.0,
                    accent[1] as f32 / 255.0,
                    accent[2] as f32 / 255.0,
                    0.25 * lamp_lit,
                ),
            );
        }
        let key_label = if on { "[M] MUTE" } else { "[M] ON" };
        self.ink_text(
            panel.x + panel.w - 10.0 - key_label.len() as f32 * advance,
            meter.y + meter.h - 6.0,
            key_label,
            small,
            alpha(self.palette().hint, 0.7),
        );

        // The copied traffic, line by line (Main._ether_lines): blit the
        // baked paper, or draw it directly on the flat golden path.
        if !self.ether_panel_cached {
            self.draw_ether_paper(ether.enabled, frame, now);
        } else {
            draw_texture_ex(
                &self.ether_paper_rt.texture,
                paper.x.floor(),
                paper.y.floor(),
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(paper.w, roller.y - paper.y)),
                    flip_y: true,
                    ..Default::default()
                },
            );
        }
    }

    /// The teleprinter paper's content: RECEIVER OFF when the ether is
    /// muted, else the copied lines with the years, the receiving line's
    /// blinking cursor and the finished lines' sources. Drawn at absolute
    /// scene coords (directly on the flat path, under the bake camera
    /// otherwise).
    fn draw_ether_paper(&self, enabled: bool, frame: &EtherFrame, now: f64) {
        let region = self.ether_monitor_rect();
        let (_, _, _, paper, _) = self.ether_panel_geom(region);
        let small = self.font_size - 4;
        let advance = self.advance(small);
        let line_h = paper.h / TAPE_LINES as f32;
        let pl = paper.x + 10.0;
        if !enabled {
            self.ink_text(
                pl,
                paper.y + line_h * 0.55,
                "RECEIVER OFF",
                small,
                alpha(INK, 0.5),
            );
            return;
        }
        let max_chars = ((paper.x + paper.w - pl - 6.0 * advance) / advance) as i32 - 1;
        let blink = (now * 1000.0) as i64 % 1000 < 500;
        let lines = &frame.lines;
        for (i, line) in lines.iter().enumerate() {
            let y = paper.y + 2.0 + (line_h - 2.0) * (i as f32 + 0.45);
            if y > paper.y + paper.h - 4.0 {
                continue;
            }
            self.ink_text(pl, y, line.year, small, INK_RED);
            // The paper fits the tail of a long message.
            let text: String = line
                .text
                .chars()
                .rev()
                .take(max_chars.max(0) as usize)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let tx = pl + 6.0 * advance;
            let color = if line.receiving { INK } else { alpha(INK, 0.6) };
            let end = self.ink_text(tx, y, &text, small, color);
            if line.receiving {
                if blink {
                    draw_rectangle(
                        end + 1.0,
                        y - small as f32 * 0.45,
                        advance * 0.8,
                        small as f32 * 0.9,
                        rgba(INK),
                    );
                }
            } else {
                let src = format!(" - {}", line.source);
                if text.chars().count() + src.chars().count() <= max_chars.max(0) as usize {
                    self.ink_text(end, y, &src, small, alpha(INK, 0.35));
                }
            }
        }
    }

    fn ink_text_centered(
        &self,
        center_x: f32,
        y: f32,
        text: &str,
        size: u16,
        color: impl Into<Color>,
    ) {
        let advance = self.advance(size);
        let width = text.chars().count() as f32 * advance;
        let color: Color = color.into();
        for (i, ch) in text.chars().enumerate() {
            self.draw_glyph_centered_color(
                vec2(center_x - width / 2.0 + (i as f32 + 0.5) * advance, y),
                ch,
                size,
                color,
            );
        }
    }

    /// The status-bar clock: composite-only, so the cached bar never goes
    /// stale on a minute rollover. Same cell layout as draw_status_bar.
    pub fn glow_generation(&self) -> u64 {
        self.glow_generation.get()
    }

    pub fn status_clock_text(&self) -> String {
        let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
        let minute = now.unix_timestamp() / 60;
        let mut cache = self.clock_cache.borrow_mut();
        if cache.0 != minute {
            let format = time::macros::format_description!("[hour]:[minute]");
            cache.1 = now.format(format).unwrap_or_default();
            cache.0 = minute;
        }
        cache.1.clone()
    }

    /// The duty-sheet/license-card date at the current minute (see the
    /// cache-key fields in main.rs).
    pub fn local_date_text(&self) -> String {
        local_date()
    }

    pub fn draw_status_clock(&self) {
        let time_str = self.status_clock_text();
        let col = self.cols - 2 - time_str.len() as i32;
        self.draw_text_at(col, self.rows - 2, &time_str, self.palette().status_text);
    }

    fn draw_glyph_centered_color(&self, center: Vec2, ch: char, size: u16, color: Color) {
        if ch == ' ' {
            return;
        }
        if let Some((pos, sa)) = self.glyph_pos(center, ch, size) {
            sa.draw(ch, pos, color);
            return;
        }
        let pos = self.legacy_glyph_pos(center, ch, size);
        draw_text_ex(
            ch.to_string(),
            pos.x,
            pos.y,
            TextParams {
                font: Some(&self.font),
                font_size: size,
                color,
                ..Default::default()
            },
        );
    }

    fn draw_paper(&self, rect: Rect) {
        for i in 0..SHADOW_STEPS {
            let grow = (SHADOW_STEPS - i) as f32;
            draw_rectangle(
                rect.x + SHADOW_OFFSET.x - grow,
                rect.y + SHADOW_OFFSET.y - grow,
                rect.w + grow * 2.0,
                rect.h + grow * 2.0,
                Color::new(0.0, 0.0, 0.0, 0.07),
            );
        }
        draw_rectangle(
            rect.x + 1.0,
            rect.y + 2.0,
            rect.w,
            rect.h,
            Color::new(0.0, 0.0, 0.0, 0.35),
        );
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, rgba(CARD_PAPER));
        self.draw_tiled_texture(&self.paper_grain, rect);
        self.draw_quad_gradient(
            [
                vec2(rect.x, rect.y),
                vec2(rect.x + rect.w, rect.y),
                vec2(rect.x + rect.w, rect.y + rect.h),
                vec2(rect.x, rect.y + rect.h),
            ],
            [
                Color::new(1.0, 1.0, 1.0, 0.07),
                Color::new(0.5, 0.5, 0.5, 0.0),
                Color::new(0.0, 0.0, 0.0, 0.09),
                Color::new(0.5, 0.5, 0.5, 0.0),
            ],
        );
        let edge = EDGE_SHADE.min(rect.w.min(rect.h) / 4.0);
        let edge_color = Color::new(0.35, 0.25, 0.1, 0.16);
        let fade = Color::new(0.35, 0.25, 0.1, 0.0);
        let tl = vec2(rect.x, rect.y);
        let br = vec2(rect.x + rect.w, rect.y + rect.h);
        let strips = [
            [
                tl,
                vec2(br.x, tl.y),
                vec2(br.x - edge, tl.y + edge),
                tl + vec2(edge, edge),
            ],
            [
                vec2(br.x, tl.y),
                br,
                br - vec2(edge, edge),
                vec2(br.x - edge, tl.y + edge),
            ],
            [
                br,
                vec2(tl.x, br.y),
                vec2(tl.x + edge, br.y - edge),
                br - vec2(edge, edge),
            ],
            [
                vec2(tl.x, br.y),
                tl,
                tl + vec2(edge, edge),
                vec2(tl.x + edge, br.y - edge),
            ],
        ];
        for strip in strips {
            self.draw_quad_gradient(strip, [edge_color, edge_color, fade, fade]);
        }
    }

    fn draw_tiled_texture(&self, texture: &Texture2D, rect: Rect) {
        let tile: f32 = 256.0;
        let mut y = rect.y;
        while y < rect.y + rect.h {
            let mut x = rect.x;
            let h = tile.min(rect.y + rect.h - y);
            while x < rect.x + rect.w {
                let w = tile.min(rect.x + rect.w - x);
                draw_texture_ex(
                    texture,
                    x,
                    y,
                    WHITE,
                    DrawTextureParams {
                        dest_size: Some(vec2(w, h)),
                        source: Some(Rect::new(0.0, 0.0, w, h)),
                        ..Default::default()
                    },
                );
                x += tile;
            }
            y += tile;
        }
    }

    fn draw_quad_gradient(&self, points: [Vec2; 4], colors: [Color; 4]) {
        // Godot triangulates the quad along tr->bl (Geometry2D ear
        // clipping picks the other diagonal); matching the split keeps
        // the interpolated field pixel-equal.
        let vertices = points
            .iter()
            .zip(colors.iter())
            .map(|(point, color)| Vertex::new(point.x, point.y, 0.0, 0.0, 0.0, *color))
            .collect();
        draw_mesh(&Mesh {
            vertices,
            indices: vec![1, 2, 3, 1, 3, 0],
            texture: None,
        });
    }

    pub fn draw_row(&self, row: i32, text: &str, color: Rgba) {
        for (i, ch) in text.chars().enumerate() {
            self.draw_char_at(i as i32, row, ch, color);
        }
    }

    fn draw_text_at(&self, col: i32, row: i32, text: &str, color: Rgba) {
        for (i, ch) in text.chars().enumerate() {
            self.draw_char_at(col + i as i32, row, ch, color);
        }
    }

    fn draw_char_at(&self, col: i32, row: i32, ch: char, color: Rgba) {
        if ch == ' ' {
            return;
        }
        let cell = vec2(
            self.offset_x + col as f32 * self.char_w,
            self.offset_y + row as f32 * self.char_h,
        );
        if self.draw_box_char(cell, ch, color) {
            return;
        }
        self.draw_glyph_centered(
            cell + vec2(self.char_w, self.char_h) / 2.0,
            ch,
            self.font_size,
            color,
        );
    }

    /// The glyph/size combos the UI uses; the first draw at a new size
    /// rasterizes into the font atlas on the spot (~1-2s on the Pi 1B).
    /// main.rs spreads these over the first frames, drawn off-screen.
    pub fn font_atlas_warmup_list() -> Vec<(char, u16)> {
        const ALNUM: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        const UI: &str = "╔╗╚╝║═─│┌┐└┘├┤┬┴┼.-/:=+%#@[]()<>!?*',;— ";
        let mut list = Vec::new();
        // 42: big word/practice letters and callsign; 32: card class names
        // and QSL stats; 63: easter egg titles. A hitch there lands
        // mid-game or mid-animation, so warm them up front. 21 is the base
        // UI size: box drawing and punctuation appear on every screen.
        // The rarer sizes (QSL points at 105) pay a one-off ~0.1-0.2s on
        // first use instead.
        for size in [32u16, 42, 63] {
            list.extend(ALNUM.chars().map(|ch| (ch, size)));
        }
        list.extend(UI.chars().map(|ch| (ch, 21)));
        // 17: the callsign table on the license card.
        list.extend(ALNUM.chars().map(|ch| (ch, 17)));
        // 18: postage/postmark stamp text and the telegram license card.
        list.extend(ALNUM.chars().map(|ch| (ch, 18)));
        list.extend("!".chars().map(|ch| (ch, 63)));
        list
    }

    /// Draw one glyph off-screen; the atlas rasterizes it even though the
    /// viewport clips the quad.
    pub fn warm_glyph(&self, ch: char, size: u16) {
        self.draw_glyph_centered(vec2(-100.0, -100.0), ch, size, [255, 255, 255, 255]);
    }

    /// Where the reference puts a glyph drawn centered on center (ink top
    /// x): Godot's exact placement math with the atlas metrics —
    /// measure_text (fontdue) advances differ and would shift the layout.
    fn glyph_pos(&self, center: Vec2, ch: char, size: u16) -> Option<(Vec2, &SizeAtlas)> {
        let sa = self.atlas.get(size)?;
        let adv = sa.advance(ch)?;
        let pos = vec2(
            (center.x - adv / 2.0).round(),
            (center.y - sa.height / 2.0 + sa.ascent).round(),
        );
        Some((pos, sa))
    }

    fn draw_glyph_centered(&self, center: Vec2, ch: char, size: u16, color: Rgba) {
        // A space has no ink, but the fallback font queues a quad on a
        // different texture and splits the atlas batch at every word.
        if ch == ' ' {
            return;
        }
        if let Some((pos, sa)) = self.glyph_pos(center, ch, size) {
            sa.draw(ch, pos, rgba(color));
            return;
        }
        // Off-atlas character: rasterize with the engine font so the text
        // still shows; screen parity for it is not guaranteed.
        draw_text_ex(
            ch.to_string(),
            self.legacy_glyph_pos(center, ch, size).x,
            self.legacy_glyph_pos(center, ch, size).y,
            TextParams {
                font: Some(&self.font),
                font_size: size,
                color: rgba(color),
                ..Default::default()
            },
        );
    }

    /// Pre-atlas placement (fontdue): kept only for off-atlas fallback.
    fn legacy_glyph_pos(&self, center: Vec2, ch: char, size: u16) -> Vec2 {
        let dims = measure_text(ch.to_string(), Some(&self.font), size, 1.0);
        let (line_height, ascent) = self.line_metrics(size);
        vec2(
            (center.x - dims.width / 2.0).round(),
            (center.y - line_height / 2.0 + ascent).round(),
        )
    }

    fn ink_text(&self, x: f32, y: f32, text: &str, size: u16, color: Rgba) -> f32 {
        let advance = self.advance(size);
        for (i, ch) in text.chars().enumerate() {
            self.draw_glyph_centered(vec2(x + (i as f32 + 0.5) * advance, y), ch, size, color);
        }
        x + text.chars().count() as f32 * advance
    }

    fn advance(&self, size: u16) -> f32 {
        font_metrics(size).0
    }

    fn line_metrics(&self, size: u16) -> (f32, f32) {
        let (_, height, ascent) = font_metrics(size);
        (height, ascent)
    }

    fn draw_box_char(&self, cell: Vec2, ch: char, color: Rgba) -> bool {
        if ch == '█' {
            draw_rectangle(
                cell.x + 1.0,
                cell.y + 2.0,
                self.char_w - 2.0,
                self.char_h - 4.0,
                rgba(color),
            );
            return true;
        }
        let arms = match ch {
            '═' => [2, 2, 0, 0],
            '║' => [0, 0, 2, 2],
            '─' => [1, 1, 0, 0],
            '╔' => [0, 2, 0, 2],
            '╗' => [2, 0, 0, 2],
            '╚' => [0, 2, 2, 0],
            '╝' => [2, 0, 2, 0],
            '╠' => [0, 2, 2, 2],
            '╣' => [2, 0, 2, 2],
            _ => return false,
        };
        let c = (cell + vec2(self.char_w, self.char_h) / 2.0).floor();
        let x0 = cell.x;
        let x1 = cell.x + self.char_w;
        let y0 = cell.y;
        let y1 = cell.y + self.char_h;
        let d = 3.0;
        let left = arms[0];
        let right = arms[1];
        let up = arms[2];
        let down = arms[3];
        if left == 1 || right == 1 {
            self.hline(
                if left == 1 { x0 } else { c.x },
                if right == 1 { x1 } else { c.x },
                c.y,
                color,
            );
        }
        if up == 0 && down == 0 {
            if left == 2 || right == 2 {
                self.hline(x0, x1, c.y - d, color);
                self.hline(x0, x1, c.y + d, color);
            }
            return true;
        }
        if left == 0 && right == 0 {
            self.vline(c.x - d, y0, y1, color);
            self.vline(c.x + d, y0, y1, color);
            return true;
        }
        let h = if right != 0 { 1.0 } else { -1.0 };
        if up != 0 && down != 0 {
            self.vline(c.x - h * d, y0, y1, color);
            self.vline(c.x + h * d, y0, c.y - d, color);
            self.vline(c.x + h * d, c.y + d, y1, color);
            let hx_end = if right != 0 { x1 } else { x0 };
            self.hline(c.x + h * d, hx_end, c.y - d, color);
            self.hline(c.x + h * d, hx_end, c.y + d, color);
            return true;
        }
        let v = if down != 0 { 1.0 } else { -1.0 };
        let hx = if right != 0 { x1 } else { x0 };
        let vy = if down != 0 { y1 } else { y0 };
        self.hline(c.x - h * d, hx, c.y - v * d, color);
        self.hline(c.x + h * d, hx, c.y + v * d, color);
        self.vline(c.x - h * d, c.y - v * d, vy, color);
        self.vline(c.x + h * d, c.y + v * d, vy, color);
        true
    }

    fn hline(&self, xa: f32, xb: f32, y: f32, color: Rgba) {
        let x = xa.min(xb) - 1.0;
        draw_rectangle(x, y - 1.0, (xb - xa).abs() + 2.0, 2.0, rgba(color));
    }

    fn vline(&self, x: f32, ya: f32, yb: f32, color: Rgba) {
        let y = ya.min(yb) - 1.0;
        draw_rectangle(x - 1.0, y, 2.0, (yb - ya).abs() + 2.0, rgba(color));
    }

    fn fmt(&self, content: &str) -> String {
        let width = (self.cols - 3).max(0) as usize;
        let mut text: String = content.chars().take(width).collect();
        while text.chars().count() < width {
            text.push(' ');
        }
        format!("║ {text}║")
    }

    fn empty_row_str(&self) -> String {
        self.fmt("")
    }

    fn border_top(&self) -> String {
        format!("╔{}╗", "═".repeat((self.cols - 2) as usize))
    }

    fn border_bottom(&self) -> String {
        format!("╚{}╝", "═".repeat((self.cols - 2) as usize))
    }

    fn sep_heavy(&self) -> String {
        format!("╠{}╣", "═".repeat((self.cols - 2) as usize))
    }

    fn sep_light(&self) -> String {
        format!("╠{}╣", "─".repeat((self.cols - 2) as usize))
    }
}

pub fn sample_word(cls: &str) -> &'static str {
    SAMPLE_WORDS
        .iter()
        .find(|(key, _)| *key == cls)
        .map(|(_, word)| *word)
        .unwrap_or("MAIL")
}

/// Godot's exact per-size font metrics, dumped from the reference by
/// tools/capture_reference.gd into golden/reference/font_metrics.json:
/// size -> (advance of 'M', line height, ascent). Godot rasterizes and
/// rounds per size, so this is not exactly linear; the fallback only
/// covers sizes the UI never uses.
fn font_metrics(size: u16) -> (f32, f32, f32) {
    const TABLE: &[(u16, f32, f32, f32)] = &[
        (13, 7.0, 14.0, 10.0),
        (15, 8.0, 16.0, 12.0),
        (17, 10.0, 18.0, 13.0),
        (18, 10.0, 19.0, 14.0),
        (19, 11.0, 20.0, 15.0),
        (21, 12.0, 22.0, 16.0),
        (31, 17.0, 32.0, 24.0),
        (32, 18.0, 32.0, 24.0),
        (34, 19.0, 35.0, 26.0),
        (42, 24.0, 43.0, 32.0),
        (63, 35.0, 64.0, 48.0),
        (105, 59.0, 106.0, 79.0),
    ];
    if let Some(&(_, advance, height, ascent)) = TABLE.iter().find(|&&(s, ..)| s == size) {
        return (advance, height, ascent);
    }
    let k = size as f32 / 21.0;
    (12.0 * k, 22.0 * k, 16.0 * k)
}

fn rgba(color: Rgba) -> Color {
    Color::new(
        color[0] as f32 / 255.0,
        color[1] as f32 / 255.0,
        color[2] as f32 / 255.0,
        color[3] as f32 / 255.0,
    )
}

fn alpha(mut color: Rgba, a: f32) -> Rgba {
    color[3] = (color[3] as f32 * a).round() as u8;
    color
}

fn darken(color: Rgba, amount: f32) -> Color {
    let keep = 1.0 - amount;
    Color::new(
        color[0] as f32 / 255.0 * keep,
        color[1] as f32 / 255.0 * keep,
        color[2] as f32 / 255.0 * keep,
        color[3] as f32 / 255.0,
    )
}

fn hex_value(ch: char) -> usize {
    ch.to_digit(16).unwrap_or(0) as usize
}

fn local_time() -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let format = time::macros::format_description!("[hour]:[minute]");
    now.format(format).unwrap_or_default()
}

fn local_date() -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let format = time::macros::format_description!("[day].[month].[year]");
    now.format(format).unwrap_or_default()
}
