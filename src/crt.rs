//! The CRT tube: port of shaders/overlay.gdshader + Overlay.gd's power
//! animation.

use macroquad::material::{load_material, Material, MaterialParams};
use macroquad::prelude::*;

const GLITCH_FADE: f64 = 0.5;

fn expo_out(t: f64) -> f64 {
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2f64.powf(-10.0 * t)
    }
}

fn quad_in(t: f64) -> f64 {
    t * t
}

fn seg(t: f64, start: f64, dur: f64, ease: fn(f64) -> f64) -> f64 {
    ease(((t - start) / dur).clamp(0.0, 1.0))
}

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;

varying lowp vec2 uv;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    uv = texcoord;
}"#;

const FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;

uniform sampler2D Texture;
uniform float scanline_strength;
uniform float vignette_strength;
uniform float curvature;
uniform float glitch_intensity;
uniform float time_seconds;
uniform float power_x;
uniform float power_y;
uniform float power_glow;

float hash(float n) {
    return fract(sin(n) * 43758.5453123);
}

void main() {
    // Godot runs the effects in top-origin canvas coordinates. Only the
    // texture sample uses bottom-origin GL render-target coordinates.
    vec2 st = vec2(uv.x, 1.0 - uv.y);
    vec2 centered = st - 0.5;
    float dist2 = dot(centered, centered);
    st += centered * dist2 * curvature;

    vec2 open = max(vec2(power_x, power_y), vec2(0.002));
    vec2 from_mid = st - 0.5;
    vec2 outside = max(abs(from_mid) - 0.5 * open, vec2(0.0));
    bool lit = outside.x == 0.0 && outside.y == 0.0;
    st = 0.5 + from_mid / open;

#ifndef STEADY_TUBE
    if (glitch_intensity > 0.0) {
        float band = floor(st.y * 60.0);
        float jitter = hash(band + time_seconds * 37.0) - 0.5;
        if (hash(band + time_seconds * 11.0) < 0.25 * glitch_intensity) {
            st.x += jitter * 0.06 * glitch_intensity;
        }
    }

#endif
    vec2 sample_uv = vec2(st.x, 1.0 - st.y);
#ifndef STEADY_TUBE
    vec4 col;
    if (glitch_intensity > 0.05) {
        float shift = 0.004 * glitch_intensity;
        col.r = texture2D(Texture, sample_uv + vec2(shift, 0.0)).r;
        col.g = texture2D(Texture, sample_uv).g;
        col.b = texture2D(Texture, sample_uv - vec2(shift, 0.0)).b;
        col.a = texture2D(Texture, sample_uv).a;
    } else {
        col = texture2D(Texture, sample_uv);
    }
#else
    vec4 col = texture2D(Texture, sample_uv);
#endif

    float scan = sin(st.y * 800.0) * 0.5 + 0.5;
    col.rgb *= 1.0 - scanline_strength * (1.0 - scan);

    float vig = smoothstep(0.95, 0.35, length(centered));
    col.rgb *= mix(1.0 - vignette_strength, 1.0, vig);

    if (st.x < 0.0 || st.x > 1.0 || st.y < 0.0 || st.y > 1.0) {
        col.rgb = vec3(0.0);
    }

    if (!lit) {
        col.rgb = vec3(0.0);
    }
#ifndef STEADY_TUBE
    if (power_glow > 0.0) {
        col.rgb = mix(col.rgb, vec3(1.0, 0.98, 0.92), lit ? power_glow : 0.0);
        float halo = exp(-length(outside) * 70.0) * power_glow * 0.7;
        col.rgb += vec3(0.85, 0.9, 1.0) * (lit ? 0.0 : halo);
    }
#endif

    gl_FragColor = col;
}"#;

/// Measurement-only (story-6b profile): MORSE_CRT_FLAT=1 swaps the tube
/// shader for a plain texture blit through the SAME machinery (scene ->
/// render target -> material quad), separating shader ALU cost from the
/// pass machinery (FBO switch + fullscreen fetch) in the Pi A/B.
const FLAT_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;
uniform sampler2D Texture;
void main() {
    gl_FragColor = texture2D(Texture, uv);
}"#;

pub struct Crt {
    material: Material,
    steady: Option<Material>,
    /// None: steady picture. Some((start, turning_off)): tube animation.
    anim: Option<(f64, bool)>,
    width: f32,
    height: f32,
}

impl Crt {
    pub fn new(width: f32, height: f32) -> Option<Self> {
        let flat = std::env::var_os("MORSE_CRT_FLAT").is_some();
        let load = |fragment: &str| {
            load_material(
                ShaderSource::Glsl {
                    vertex: VERTEX,
                    fragment,
                },
                MaterialParams {
                    uniforms: vec![
                        UniformDesc::new("scanline_strength", UniformType::Float1),
                        UniformDesc::new("vignette_strength", UniformType::Float1),
                        UniformDesc::new("curvature", UniformType::Float1),
                        UniformDesc::new("glitch_intensity", UniformType::Float1),
                        UniformDesc::new("time_seconds", UniformType::Float1),
                        UniformDesc::new("power_x", UniformType::Float1),
                        UniformDesc::new("power_y", UniformType::Float1),
                        UniformDesc::new("power_glow", UniformType::Float1),
                    ],
                    ..Default::default()
                },
            )
        };
        let material = match load(if flat { FLAT_FRAGMENT } else { FRAGMENT }) {
            Ok(material) => material,
            Err(err) => {
                eprintln!("crt: load_material failed: {err}");
                return None;
            }
        };
        let steady = if flat {
            None
        } else {
            let source =
                FRAGMENT.replacen("#version 100", "#version 100\n#define STEADY_TUBE 1", 1);
            match load(&source) {
                Ok(material) => Some(material),
                Err(err) => {
                    eprintln!("crt: steady shader unavailable, using full shader: {err}");
                    None
                }
            }
        };
        Some(Self {
            material,
            steady,
            // The tube starts dark (a finished switch-off); power_on() opens
            // it a few frames in, like Overlay._ready holding the first
            // slow loading frames black.
            anim: Some((f64::NEG_INFINITY, true)),
            width,
            height,
        })
    }

    /// Skip the power animation: tube fully open, steady picture (static
    /// screenshot capture).
    pub fn force_open(&mut self) {
        self.anim = None;
    }

    /// Switch-on: a beat of black, a dot stretches into a glowing line, the
    /// line opens to the full picture and the glow fades.
    pub fn power_on(&mut self, now: f64) {
        self.anim = Some((now, false));
    }

    /// Switch-off: the picture collapses to a line, then a dot that fades.
    pub fn power_off(&mut self, now: f64) {
        self.anim = Some((now, true));
    }

    /// Total length of the switch-off animation (quit when it ends).
    pub const POWER_OFF_SECONDS: f64 = 1.1;

    fn power_levels(&self, now: f64) -> (f32, f32, f32) {
        let Some((start, off)) = self.anim else {
            return (1.0, 1.0, 0.0);
        };
        let t = now - start;
        if off {
            let y = 1.0 - seg(t, 0.0, 0.22, quad_in) * (1.0 - 0.004);
            let glow_up = seg(t, 0.0, 0.22, quad_in);
            let x = 1.0 - seg(t, 0.22, 0.16, quad_in) * (1.0 - 0.01);
            let glow_down = seg(t, 0.38, 0.35, quad_in);
            let glow = glow_up * (1.0 - glow_down);
            if t >= Self::POWER_OFF_SECONDS {
                (0.01, 0.004, 0.0)
            } else {
                (x as f32, y as f32, glow as f32)
            }
        } else {
            let x = seg(t, 0.15, 0.18, expo_out);
            let y = 0.004 + seg(t, 0.33, 0.35, expo_out) * (1.0 - 0.004);
            let glow = 1.0 - seg(t, 0.33, 0.5, quad_in);
            if t >= 0.83 {
                (1.0, 1.0, 0.0)
            } else {
                (x as f32, y as f32, glow as f32)
            }
        }
    }

    pub fn finished_off(&self, now: f64) -> bool {
        matches!(self.anim, Some((start, true)) if now - start >= Self::POWER_OFF_SECONDS)
    }

    /// The tube is in its steady state: no power animation, no glitch —
    /// the output pixel depends only on the source texture, so a rect of
    /// the picture can be re-shaded without touching the rest.
    pub fn steady(&self, now: f64, error_time: f64) -> bool {
        let glitch = if error_time >= 0.0 && now - error_time < GLITCH_FADE {
            (1.0 - (now - error_time) / GLITCH_FADE) as f32
        } else {
            0.0
        };
        self.anim.is_none() && glitch == 0.0
    }

    fn apply_uniforms(&self, now: f64, error_time: f64) -> &Material {
        let (power_x, power_y, power_glow) = self.power_levels(now);
        let glitch = if error_time >= 0.0 && now - error_time < GLITCH_FADE {
            (1.0 - (now - error_time) / GLITCH_FADE) as f32
        } else {
            0.0
        };
        // Keep the expensive effect branches out of normal frames on the Pi.
        let material = if self.anim.is_none() && glitch == 0.0 {
            self.steady.as_ref().unwrap_or(&self.material)
        } else {
            &self.material
        };
        material.set_uniform("scanline_strength", 0.15f32);
        material.set_uniform("vignette_strength", 0.35f32);
        material.set_uniform("curvature", 0.06f32);
        material.set_uniform("glitch_intensity", glitch);
        material.set_uniform("time_seconds", now as f32);
        material.set_uniform("power_x", power_x);
        material.set_uniform("power_y", power_y);
        material.set_uniform("power_glow", power_glow);
        material
    }

    /// Draw the scene texture through the tube. A fresh error_time
    /// (<0.5s old) drives the RGB-split glitch.
    pub fn draw(&mut self, texture: &Texture2D, now: f64, error_time: f64) {
        let (power_x, _power_y, power_glow) = self.power_levels(now);
        if self.anim.is_some() && !self.finished_off(now) && power_x >= 1.0 && power_glow <= 0.0 {
            self.anim = None;
        }
        let material = self.apply_uniforms(now, error_time);
        gl_use_material(material);
        draw_texture_ex(
            texture,
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(self.width, self.height)),
                flip_y: true,
                ..Default::default()
            },
        );
        gl_use_default_material();
    }

    /// Re-shade one rect of the scene texture through the tube. The quad
    /// covers `dest` (screen pixels) and samples the matching sub-rect of
    /// the source, so the fragment formula sees the same full-screen
    /// normalized uv as a full pass and produces identical pixels; only
    /// the rasterized area shrinks. Steady state only (see steady()).
    pub fn draw_rect(
        &mut self,
        texture: &Texture2D,
        dest: Rect,
        source: Rect,
        now: f64,
        error_time: f64,
    ) {
        let material = self.apply_uniforms(now, error_time);
        gl_use_material(material);
        draw_texture_ex(
            texture,
            dest.x,
            dest.y,
            WHITE,
            DrawTextureParams {
                source: Some(source),
                dest_size: Some(vec2(dest.w, dest.h)),
                flip_y: true,
                ..Default::default()
            },
        );
        gl_use_default_material();
    }
}
