- source_spec: `spec-macroquad-1080p.md`
  summary: Investigate atlas growth during queued draws and duplicate uploads separately from steady presentation.
  evidence: `vendor/macroquad/src/text/atlas.rs` deletes the old texture and uploads twice on resize. Queued glyph corruption remains unverified; reproduce with forced growth mid-batch.
- source_spec: `spec-macroquad-1080p.md`
  summary: Include dynamic menu content if using MORSE_NO_CACHE for menu comparisons.
  evidence: `src/main.rs` interactive draw_scene only draws the static menu; the dynamic overlay lives on the cache path.
