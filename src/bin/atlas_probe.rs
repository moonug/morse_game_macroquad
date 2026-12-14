//! One-off probe: blit the atlas cell for 'K' (size 13), the full sheet,
//! and a scaled cell, save a screenshot pre-present, exit.
use macroquad::prelude::*;

fn window_conf() -> Conf {
    Conf {
        window_title: "atlas-probe".to_string(),
        window_width: 800,
        window_height: 600,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let png = include_bytes!("../../assets/fonts/atlas/13.png");
    let tex = Texture2D::from_file_with_format(png, None);
    tex.set_filter(FilterMode::Nearest);
    eprintln!("texture size: {:?}", tex.size());
    let mut frames = 0u32;
    loop {
        clear_background(Color::new(0.06, 0.06, 0.1, 1.0));
        draw_rectangle(10.0, 10.0, 20.0, 20.0, RED);
        // Whole sheet, dimmed, top half.
        draw_texture(&tex, 0.0, 40.0, Color::new(0.5, 0.5, 0.5, 1.0));
        // 'K' cell 1:1: idx 42 -> col 10 row 2, cell 10x17.
        draw_texture_ex(
            &tex,
            40.0,
            40.0,
            WHITE,
            DrawTextureParams {
                source: Some(Rect::new(100.0, 34.0, 10.0, 17.0)),
                ..Default::default()
            },
        );
        // Same cell scaled 8x.
        draw_texture_ex(
            &tex,
            60.0,
            40.0,
            Color::new(1.0, 0.9, 0.6, 1.0),
            DrawTextureParams {
                source: Some(Rect::new(100.0, 34.0, 10.0, 17.0)),
                dest_size: Some(vec2(80.0, 136.0)),
                ..Default::default()
            },
        );
        frames += 1;
        if frames == 5 {
            let mut image = get_screen_data();
            for pixel in image.bytes.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
            image.export_png("target/atlas_probe.png");
        }
        if frames >= 6 {
            break;
        }
        next_frame().await;
    }
}
