//! Godot glyph-mask atlas: the reference renderer draws this font with
//! antialiasing off (binary masks at integer positions only — see
//! fonts/terminal.ttf.import), so exporting its exact masks lets the port
//! blit pixel-identical text instead of re-rasterizing with
//! macroquad/fontdue, which antialiases and reads thinner. The sheets and
//! the manifest are produced by `tools/capture_reference.gd --export-glyphs`.

use macroquad::prelude::*;
use std::collections::HashMap;

const MANIFEST: &[u8] = include_bytes!("../assets/fonts/atlas/atlas.bin");
const SHEETS: &[(u16, &[u8])] = &[
    (13, include_bytes!("../assets/fonts/atlas/13.png")),
    (15, include_bytes!("../assets/fonts/atlas/15.png")),
    (17, include_bytes!("../assets/fonts/atlas/17.png")),
    (18, include_bytes!("../assets/fonts/atlas/18.png")),
    (19, include_bytes!("../assets/fonts/atlas/19.png")),
    (21, include_bytes!("../assets/fonts/atlas/21.png")),
    (31, include_bytes!("../assets/fonts/atlas/31.png")),
    (32, include_bytes!("../assets/fonts/atlas/32.png")),
    (34, include_bytes!("../assets/fonts/atlas/34.png")),
    (42, include_bytes!("../assets/fonts/atlas/42.png")),
    (63, include_bytes!("../assets/fonts/atlas/63.png")),
    (105, include_bytes!("../assets/fonts/atlas/105.png")),
];

pub struct SizeAtlas {
    size: u16,
    pub height: f32,
    pub ascent: f32,
    cell_w: f32,
    cell_h: f32,
    cell_cols: usize,
    /// Glyph ink origin inside its cell.
    origin: Vec2,
    texture: Texture2D,
    /// Codepoint -> cell index (row-major).
    cells: HashMap<u32, usize>,
    advances: Vec<f32>,
}

impl SizeAtlas {
    pub fn set_filter(&self, mode: FilterMode) {
        self.texture.set_filter(mode);
    }

    pub fn advance(&self, ch: char) -> Option<f32> {
        let idx = *self.cells.get(&(ch as u32))?;
        Some(self.advances[idx])
    }

    /// Blit the glyph so its ink starts at `pos` — the exact position the
    /// reference's draw_char receives (see Renderer::glyph_pos).
    pub fn draw(&self, ch: char, pos: Vec2, color: Color) {
        let Some(&idx) = self.cells.get(&(ch as u32)) else {
            return;
        };
        let cx = (idx % self.cell_cols) as f32 * self.cell_w;
        let cy = (idx / self.cell_cols) as f32 * self.cell_h;
        draw_texture_ex(
            &self.texture,
            pos.x - self.origin.x,
            pos.y - self.origin.y,
            color,
            DrawTextureParams {
                source: Some(Rect::new(cx, cy, self.cell_w, self.cell_h)),
                ..Default::default()
            },
        );
    }
}

#[derive(Default)]
pub struct GlyphAtlas {
    sizes: Vec<SizeAtlas>,
}

impl GlyphAtlas {
    pub fn load() -> Self {
        let mut out = Self::default();
        let mut cursor = MANIFEST;
        let magic = u32::from_le_bytes(take4(&mut cursor));
        assert_eq!(magic, 0x3141_474D, "glyph atlas manifest magic");
        let size_count = u32::from_le_bytes(take4(&mut cursor)) as usize;
        let mut sheet_iter = SHEETS.iter();
        for _ in 0..size_count {
            let size = u16::from_le_bytes(take2(&mut cursor));
            let _advance_m = f32::from_le_bytes(take4(&mut cursor));
            let height = f32::from_le_bytes(take4(&mut cursor));
            let ascent = f32::from_le_bytes(take4(&mut cursor));
            let cell_w = u16::from_le_bytes(take2(&mut cursor));
            let cell_h = u16::from_le_bytes(take2(&mut cursor));
            let cell_cols = u16::from_le_bytes(take2(&mut cursor));
            let count = u16::from_le_bytes(take2(&mut cursor)) as usize;
            let mut cells = HashMap::with_capacity(count);
            let mut advances = Vec::with_capacity(count);
            let mut origin = Vec2::ZERO;
            for i in 0..count {
                let cp = u32::from_le_bytes(take4(&mut cursor));
                let ox = u16::from_le_bytes(take2(&mut cursor));
                let oy = u16::from_le_bytes(take2(&mut cursor));
                let adv = f32::from_le_bytes(take4(&mut cursor));
                cells.insert(cp, i);
                advances.push(adv);
                if i == 0 {
                    origin = Vec2::new(ox as f32, oy as f32);
                }
            }
            let (sheet_size, sheet_png) = sheet_iter.next().expect("atlas sheet missing");
            assert_eq!(*sheet_size, size, "atlas sheet order");
            let texture = Texture2D::from_file_with_format(sheet_png, None);
            texture.set_filter(FilterMode::Nearest);
            out.sizes.push(SizeAtlas {
                size,
                height,
                ascent,
                cell_w: cell_w as f32,
                cell_h: cell_h as f32,
                cell_cols: cell_cols as usize,
                origin,
                texture,
                cells,
                advances,
            });
        }
        out
    }

    pub fn get(&self, size: u16) -> Option<&SizeAtlas> {
        self.sizes.iter().find(|sa| sa.size == size)
    }
}

fn take4(cursor: &mut &[u8]) -> [u8; 4] {
    let (head, tail) = cursor.split_at(4);
    *cursor = tail;
    head.try_into().unwrap()
}

fn take2(cursor: &mut &[u8]) -> [u8; 2] {
    let (head, tail) = cursor.split_at(2);
    *cursor = tail;
    head.try_into().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_matches_sheets() {
        // Texture loading needs a GPU context; this only walks the manifest
        // the same way GlyphAtlas::load does.
        let mut cursor = MANIFEST;
        let magic = u32::from_le_bytes(take4(&mut cursor));
        assert_eq!(magic, 0x3141_474D);
        let size_count = u32::from_le_bytes(take4(&mut cursor)) as usize;
        assert_eq!(size_count, SHEETS.len());
        let mut last = 0u16;
        for _ in 0..size_count {
            let size = u16::from_le_bytes(take2(&mut cursor));
            assert!(size > last, "sizes ascend");
            last = size;
            take4(&mut cursor); // advance_m
            take4(&mut cursor); // height
            take4(&mut cursor); // ascent
            let cell_w = u16::from_le_bytes(take2(&mut cursor));
            let cell_h = u16::from_le_bytes(take2(&mut cursor));
            let cell_cols = u16::from_le_bytes(take2(&mut cursor));
            let count = u16::from_le_bytes(take2(&mut cursor)) as usize;
            assert!(cell_cols > 0 && cell_w > 3 && cell_h > 3);
            let mut prev_cp = 0u32;
            for i in 0..count {
                let cp = u32::from_le_bytes(take4(&mut cursor));
                if i > 0 {
                    assert!(cp != prev_cp, "codepoints unique (export order)");
                }
                prev_cp = cp;
                take2(&mut cursor); // ox
                take2(&mut cursor); // oy
                take4(&mut cursor); // advance
            }
        }
        assert!(cursor.is_empty(), "manifest fully consumed");
    }
}
