extends SceneTree

var _out := ""
var _state := "main"
var _size := Vector2i(1024, 768)
var _export_assets := false
var _crt := false
# Optional seeded menu morse state "<decoded>|<sequence>" for the
# main-morse golden pair (the morse line never idles out mid-capture).
var _menu_morse := ""
var _glyphs_dir := ""
var _tape_dir := ""
var REEL_CELL := 72

# Tape mechanism: frame count for the reel/roller rotation sheets.
const TAPE_FRAMES := 48

# Sizes the port's font_metrics table carries.
const GLYPH_SIZES := [13, 15, 17, 18, 19, 21, 31, 32, 34, 42, 63, 105]
# Decimal codepoints of the non-ASCII characters the game draws through the
# font: box/line and block elements not intercepted by _draw_box_char plus
# the em dash. Printable ASCII (33..126) is added in code.
const GLYPH_EXTRA_CODES := [9474, 9484, 9488, 9492, 9496, 9500, 9508, 9516, 9524, 9532, 9600, 9604, 8212]

func _initialize() -> void:
    var args := OS.get_cmdline_user_args()
    var i := 0
    while i < args.size():
        match args[i]:
            "--out":
                i += 1
                _out = args[i]
            "--state":
                i += 1
                _state = args[i]
            "--size":
                i += 1
                var parts := args[i].split("x")
                _size = Vector2i(int(parts[0]), int(parts[1]))
            "--export-assets":
                _export_assets = true
            "--crt":
                _crt = true
            "--menu-morse":
                i += 1
                _menu_morse = args[i]
            "--export-tape":
                i += 1
                _tape_dir = args[i]
            "--export-glyphs":
                i += 1
                _glyphs_dir = args[i]
        i += 1
    if not _glyphs_dir.is_empty():
        _export_glyph_masks()
        return
    if not _tape_dir.is_empty():
        _export_tape_sprites()
        return
    if _out.is_empty():
        push_error("capture_reference: --out is required")
        quit(2)
        return
    get_root().borderless = true
    DisplayServer.window_set_size(_size)
    get_root().size = _size
    get_root().content_scale_size = _size
    var scene: PackedScene = load("res://scenes/Main.tscn")
    var root_control := scene.instantiate()
    get_root().add_child(root_control)
    await process_frame
    await process_frame
    var main := root_control.get_node("Crt/Screen/Main")
    if _crt:
        # Wait for the Overlay tween to finish before seeding the screen.
        # A fixed frame count can elapse before the first second does.
        var crt_overlay := main.get_parent().get_parent()
        var deadline := Time.get_ticks_msec() + 3000
        while crt_overlay.power_x != 1.0 or crt_overlay.power_y != 1.0 or crt_overlay.power_glow != 0.0:
            if Time.get_ticks_msec() >= deadline:
                push_error("capture_reference: tube did not open")
                quit(1)
                return
            await process_frame
    if _state != "shift_end":
        _setup_state(main)
    for frame in 90:
        await process_frame
    # Pin the tape-mechanism phase: wait to a fixed tick so reel angles
    # and paper speckles land in a stable frame window, making captures
    # reproducible run to run (the port matches it with --tape-phase).
    if _state in ["practice", "ready", "playing", "telegram", "shift_end"]:
        # 4952: safely inside a reel-frame window (104 ms wide), so the
        # +-1 frame presentation jitter cannot flip the captured reel.
        var target_ms := 4952
        while Time.get_ticks_msec() < target_ms:
            await process_frame
        print("capture_reference: captured at tick %d" % Time.get_ticks_msec())
    if get_root().size != _size:
        get_root().size = _size
        await process_frame
    if _state == "shift_end":
        # Seed after the tape wait so the shift cannot advance to GameOver.
        _setup_state(main)
    await process_frame
    await RenderingServer.frame_post_draw
    var image := get_root().get_texture().get_image()
    if image.get_size() != _size:
        push_error("capture_reference: expected %s, got %s" % [_size, image.get_size()])
        quit(1)
        return
    var error := image.save_png(_out)
    if error != OK:
        push_error("capture_reference: save_png failed: %s" % error_string(error))
        quit(1)
        return
    if _export_assets:
        _export_reference_assets(main)
    quit(0)

func _setup_state(main: Control) -> void:
    var game_state := get_root().get_node("GameState")
    var config := get_root().get_node("Config")
    var radio := get_root().get_node("Radio")
    config.enable_crt = _crt
    var crt := main.get_parent().get_parent()
    if not _crt:
        # Flat capture: drop the tube shader so the reference sees the raw
        # screen (the --crt mode keeps it for the tube baseline).
        crt.material = null
    crt.power_x = 1.0
    crt.power_y = 1.0
    crt.power_glow = 0.0
    radio.enable_ether = false
    main.rx_glow = 0.0
    main.receptions.clear()
    main.s_meter = 0.0
    game_state.cursor_visible = true
    match _state:
        "main":
            game_state.change_state(game_state.State.MAIN_MENU)
        "difficulty":
            game_state.change_state(game_state.State.DIFFICULTY_SELECT)
            main.card_lift = [1.0, 0.0, 0.0]
            main.sample_for = game_state.selected_difficulty_index
            main.sample_start = -INF
            main.stamp_start = -1.0
            radio.stop_cw()
        "nickname":
            game_state.mode = "words"
            game_state.set_difficulty("easy")
            game_state.change_state(game_state.State.NICKNAME_INPUT)
            game_state.nickname_input = "MOONUG"
        "ready":
            game_state.nickname = "MOONUG"
            game_state.set_difficulty("easy")
            game_state.change_state(game_state.State.READY)
            game_state.connection_phase = 1
            game_state.key_check_ok = true
            game_state.key_check_text = "OK - THAT WAS A DOT (0.12s)"
        "playing", "telegram":
            game_state.nickname = "MOONUG"
            game_state.mode = "words"
            game_state.difficulty = "easy"
            game_state.current_state = game_state.State.PLAYING
            game_state.current_word = "CI"
            game_state.letter_colors.assign(["white", "white"])
            game_state.current_letter_index = 0
            game_state.words_completed = 3
            game_state.score = 3
            game_state.total_errors = 0
            game_state.streak_count = 3
            game_state.time_remaining = 60.9
            game_state.game_start_time = -1.0
            game_state.word_start_time = -1.0
            game_state.word_time_limit = 12.2
            game_state.speed_wpm = 0.0
            game_state.speed_samples.clear()
            game_state.bonus_time_received = -1.0
            game_state.bonus_total = 0.0
            game_state.transmission_log.clear()
            game_state.transmission_log.append({"word":"MAIL","sent":false,"seconds":12.2,"errors":0,"bonus":0,"wpm":0.0})
            main.log_seen = 1
            main.log_text_seen = "#001  MAIL        LOST - TIME OUT"
            main.log_typed_from = 33
            main.log_struck = 33
            main.log_typed_at = Time.get_ticks_msec() / 1000.0
            main.log_fed_at = Time.get_ticks_msec() / 1000.0 - 1.0
            if _state == "telegram":
                var words := get_root().get_node("Words")
                words.telegram = radio.HISTORIC_TRAFFIC[0]
                words.telegram_words = String(words.telegram[2]).split(" ", false)
                words.telegram_index = 1
                game_state.current_word = words.telegram_words[1]
                game_state.letter_colors.assign(["white", "white", "white", "white"])
                game_state.mode = "telegram"
                game_state.difficulty = "telegram"
        "shift_end":
            game_state.nickname = "MOONUG"
            game_state.mode = "words"
            game_state.difficulty = "easy"
            game_state.current_state = game_state.State.SHIFT_END
            game_state.shift_end_time = Time.get_unix_time_from_system() - 3.0
            game_state.current_word = "CI"
            game_state.letter_colors.assign(["white", "white"])
            game_state.current_letter_index = 0
            game_state.words_completed = 3
            game_state.score = 3
            game_state.total_errors = 0
            game_state.streak_count = 3
            game_state.time_remaining = 0.0
            game_state.game_start_time = -1.0
            game_state.word_start_time = -1.0
            game_state.word_time_limit = 12.2
            game_state.speed_wpm = 0.0
            game_state.speed_samples.clear()
            game_state.bonus_time_received = -1.0
            game_state.bonus_total = 0.0
            game_state.transmission_log.clear()
            game_state.transmission_log.append({"word":"MAIL","sent":false,"seconds":12.2,"errors":0,"bonus":0,"wpm":0.0})
            main.log_seen = 1
            main.log_text_seen = "#001  MAIL        LOST - TIME OUT"
            main.log_typed_from = 33
            main.log_struck = 33
            main.log_typed_at = Time.get_ticks_msec() / 1000.0
            main.log_fed_at = Time.get_ticks_msec() / 1000.0 - 1.0
        "practice":
            game_state.current_state = game_state.State.PRACTICE
            game_state.practice_mode = "koch"
            game_state.practice_letter = "K"
            game_state.practice_letter_color = "white"
            game_state.practice_completed = 0
            game_state.practice_errors = 0
            game_state.practice_level = 2
            game_state.practice_recent.clear()
            game_state.practice_revealed = true
            game_state.practice_new_letter_time = -1.0
            game_state.speed_change_time = -1.0
        "game_over":
            var qsl_scores := get_root().get_node("HighScores")
            qsl_scores.scores = {
                "easy": [
                    {"nickname":"OTHER","score":10,"words_completed":10,"time_taken":80.0,"errors":0,"difficulty":"easy","wpm":9.0,"telegrams":0,"date":"2026-12-04T12:00:00"},
                    {"nickname":"MOONUG","score":4,"words_completed":4,"time_taken":90.0,"errors":2,"difficulty":"easy","wpm":6.0,"telegrams":0,"date":"2026-12-05T13:00:00"}
                ],
                "hard": [],
                "telegram": []
            }
            game_state.nickname = "MOONUG"
            game_state.mode = "words"
            game_state.difficulty = "easy"
            game_state.current_state = game_state.State.GAME_OVER
            game_state.qsl_shown_time = Time.get_unix_time_from_system() - 10.0
            game_state.words_completed = 5
            game_state.total_errors = 1
            game_state.previous_best = 10
            game_state.returning = true
            game_state.speed_samples.clear()
            game_state.speed_samples.append(8.4)
            game_state.speed_samples.append(8.4)
            game_state.speed_wpm = 8.4
            game_state.transmission_log.clear()
            game_state.transmission_log.append({"word":"MAIL","sent":true,"seconds":10.0,"errors":0,"bonus":0,"wpm":8.4})
            game_state.transmission_log.append({"word":"CQ","sent":true,"seconds":8.0,"errors":1,"bonus":0,"wpm":6.0})
            game_state.transmission_log.append({"word":"TEST","sent":false,"seconds":12.0,"errors":0,"bonus":0,"wpm":0.0})
        "high_scores":
            var scores := get_root().get_node("HighScores")
            scores.scores = {
                "easy": [
                    {"nickname":"MOONUG","score":7,"words_completed":7,"time_taken":88.0,"errors":1,"difficulty":"easy","wpm":8.4,"telegrams":0,"date":"2026-12-05T14:00:00"},
                    {"nickname":"DOC","score":5,"words_completed":5,"time_taken":90.0,"errors":3,"difficulty":"easy","wpm":6.1,"telegrams":0,"date":"2026-12-05T13:00:00"}
                ],
                "hard": [],
                "telegram": []
            }
            game_state.change_state(game_state.State.HIGH_SCORES)
        _:
            push_warning("capture_reference: unknown state %s, using main" % _state)
            game_state.change_state(game_state.State.MAIN_MENU)
    if not _menu_morse.is_empty():
        # Seeded morse-line state for the main-morse golden pair. Idle clear
        # never fires: menu_last_element stays -1.0 after the state change.
        var parts := _menu_morse.split("|")
        main.menu_decoded = parts[0]
        if parts.size() > 1:
            main.menu_sequence = parts[1]

func _export_reference_assets(main: Control) -> void:
    var dir := _out.get_base_dir()
    var grain: ImageTexture = main._make_paper_grain()
    grain.get_image().save_png(dir.path_join("paper_grain.png"))
    var qr: Texture2D = load("res://assets/donasdoshlo-qr.svg")
    qr.get_image().save_png(dir.path_join("donasdoshlo-qr.png"))
    var font: Font = main.font
    var metrics := {
        "font_size": main.font_size,
        "char_w": main.CHAR_W,
        "char_h": main.CHAR_H,
        "advance_m": font.get_char_size(ord("M"), main.font_size).x,
        "height": font.get_height(main.font_size),
        "ascent": font.get_ascent(main.font_size),
        "size_metrics": _font_size_metrics(font, [13, 15, 17, 18, 19, 21, 31, 32, 34, 42, 63, 105]),
        "viewport": [_size.x, _size.y],
        "cols": main.cols,
        "rows": main.rows,
        "offset_x": main.offset_x,
        "offset_y": main.offset_y
    }
    var file := FileAccess.open(dir.path_join("font_metrics.json"), FileAccess.WRITE)
    file.store_string(JSON.stringify(metrics, "  "))
    file.close()

func _font_size_metrics(font: Font, sizes: Array) -> Dictionary:
    var out := {}
    for size in sizes:
        out[str(size)] = {
            "height": font.get_height(size),
            "ascent": font.get_ascent(size),
            "advance_m": font.get_char_size(ord("M"), size).x
        }
    return out


## Godot renders this font with antialiasing=0, hinting=none and subpixel
## positioning disabled (fonts/terminal.ttf.import), so every glyph is a
## binary mask drawn at integer positions only. Export those exact masks as
## per-size contact sheets (white RGB, alpha = mask) plus a binary manifest,
## so the port can blit pixel-identical text instead of re-rasterizing with
## a different engine (macroquad/fontdue antialiases and reads thinner).
func _export_glyph_masks() -> void:
    var font: Font = load("res://fonts/terminal.ttf")
    if font == null:
        push_error("capture_reference: terminal.ttf not found")
        quit(2)
        return
    DirAccess.make_dir_recursive_absolute(_glyphs_dir)
    # macOS clamps oversized windows; 1024x768 (the golden capture size)
    # already fits 16 columns x 7 rows of the largest cell (62x109).
    DisplayServer.window_set_size(Vector2i(1024, 768))
    # Draw onto a dedicated RenderingServer canvas parented to the root
    # viewport: the root Window itself exposes no canvas item, and an
    # empty scene leaves no Control to draw through.
    var canvas := RenderingServer.canvas_create()
    RenderingServer.viewport_attach_canvas(get_root().get_viewport_rid(), canvas)
    var ci := RenderingServer.canvas_item_create()
    RenderingServer.canvas_item_set_parent(ci, canvas)
    var chars := []
    for code in range(33, 127):
        chars.append(char(code))
    for code in GLYPH_EXTRA_CODES:
        chars.append(char(code))
    var cell_cols := 16
    var manifest := FileAccess.open(_glyphs_dir.path_join("atlas.bin"), FileAccess.WRITE)
    manifest.store_32(0x3141474D)  # "MGA1" little-endian
    manifest.store_32(GLYPH_SIZES.size())
    for size in GLYPH_SIZES:
        var adv_m: float = font.get_char_size(ord("M"), size).x
        var height: float = font.get_height(size)
        var ascent: float = font.get_ascent(size)
        var cell_w := int(adv_m) + 3
        var cell_h := int(height) + 3
        var rows := int(ceil(float(chars.size()) / cell_cols))
        for idx in chars.size():
            var col := idx % cell_cols
            var row := idx / cell_cols
        RenderingServer.canvas_item_clear(ci)
        RenderingServer.canvas_item_add_rect(ci, Rect2(0, 0, 1024, 768), Color.BLACK)
        for idx in chars.size():
            var col := idx % cell_cols
            var row := idx / cell_cols
            font.draw_char(ci, Vector2(col * cell_w + 2, row * cell_h + int(ascent) + 2), chars[idx].unicode_at(0), size, Color.WHITE)
        await process_frame
        await process_frame
        var page: Image = get_root().get_texture().get_image()
        page.convert(Image.FORMAT_RGBA8)
        if page.get_width() < cell_cols * cell_w or page.get_height() < rows * cell_h:
            push_error("capture_reference: page %dx%d smaller than glyph grid %dx%d" % [page.get_width(), page.get_height(), cell_cols * cell_w, rows * cell_h])
            quit(2)
            return
        # White RGB + alpha = mask: a straight-alpha mask sheet the
        # port tints directly (draw_texture_ex multiplies color in).
        var sheet := Image.create(page.get_width(), page.get_height(), false, Image.FORMAT_RGBA8)
        for yy2 in page.get_height():
            for xx2 in page.get_width():
                var m := page.get_pixel(xx2, yy2).r
                if m > 0.0:
                    sheet.set_pixel(xx2, yy2, Color(1, 1, 1, m))
        sheet.save_png(_glyphs_dir.path_join("%d.png" % size))
        manifest.store_16(size)
        manifest.store_float(adv_m)
        manifest.store_float(height)
        manifest.store_float(ascent)
        manifest.store_16(cell_w)
        manifest.store_16(cell_h)
        manifest.store_16(cell_cols)
        manifest.store_16(chars.size())
        for idx3 in chars.size():
            manifest.store_32(chars[idx3].unicode_at(0))
            manifest.store_16(2)
            manifest.store_16(int(ascent) + 2)
            manifest.store_float(font.get_char_size(chars[idx3].unicode_at(0), size).x)
    manifest.close()
    print("capture_reference: glyph masks in %s (%d chars x %d sizes)" % [_glyphs_dir, chars.size(), GLYPH_SIZES.size()])
    quit(0)


## Tape mechanism sprites: reel, roller, stylus and TX lamp frame sheets
## drawn with the exact PaperTape.gd primitives (colors, widths, antialias
## flags), so the port blits pixel-identical moving parts instead of
## re-rasterizing arcs. Frame k is the mechanism angle -k*TAU/TAPE_FRAMES;
## PaperTape.gd derives reel_angle = -scroll/REEL_R and roll_angle =
## -scroll/5 from the same scroll, so one frame index serves both.
## Sheets: reel.png (48 frames, 72 px cell), roller.png (48, 24 px),
## stylus.png (2 frames: idle, inking, 56x48), lamp.png (2 frames: off,
## lit, 24x24). Background is transparent; the game composites them over
## its cached tape strip.
func _export_tape_sprites() -> void:
    DirAccess.make_dir_recursive_absolute(_tape_dir)
    DisplayServer.window_set_size(Vector2i(1024, 768))
    get_root().content_scale_mode = Window.CONTENT_SCALE_MODE_DISABLED
    get_root().transparent_bg = true
    var ctrl := Control.new()
    ctrl.mouse_filter = Control.MOUSE_FILTER_IGNORE
    ctrl.position = Vector2(60, 60)
    ctrl.size = Vector2(220, 220)
    get_root().add_child(ctrl)
    ctrl.draw.connect(func():
        const REEL_R := 28.0
        const ROLL_R := 6.0
        const PAPER := Color8(196, 182, 148)
        const PAPER_EDGE := Color8(150, 136, 104)
        const INK := Color8(40, 36, 70)
        const METAL := Color8(78, 80, 90)
        const METAL_LIGHT := Color8(150, 152, 162)
        const SHADOW := Color(0, 0, 0, 0.4)
        var angle := -float(ctrl.get_meta("frame", 0)) * TAU / float(TAPE_FRAMES)
        # Reel centered at (36,36) in its 72 px cell.
        var c := Vector2(36.0, 36.0)
        ctrl.draw_circle(c + Vector2(2, 4), REEL_R, SHADOW, true, -1.0, true)
        ctrl.draw_circle(c, REEL_R, METAL, true, -1.0, true)
        ctrl.draw_arc(c, REEL_R - 1.0, 0, TAU, 40, METAL_LIGHT, 1.5, true)
        ctrl.draw_circle(c, REEL_R * 0.78, PAPER, true, -1.0, true)
        for i in 4:
            var r := REEL_R * (0.42 + 0.09 * i)
            var a0 := angle + i * 1.7
            ctrl.draw_arc(c, r, a0, a0 + TAU * 0.8, 24, Color(PAPER_EDGE, 0.7), 1.0, true)
        ctrl.draw_circle(c, REEL_R * 0.3, METAL, true, -1.0, true)
        ctrl.draw_arc(c, REEL_R * 0.3, 0, TAU, 16, METAL_LIGHT, 1.0, true)
        for k in 3:
            ctrl.draw_circle(c + Vector2.from_angle(angle + k * TAU / 3.0) * REEL_R * 0.16, 2.2, Color8(30, 30, 36), true, -1.0, true)
        # Roller centered at (110,36) in the same pass (cropped later).
        var rc := Vector2(110.0, 36.0)
        ctrl.draw_circle(rc + Vector2(1, 2), ROLL_R, SHADOW, true, -1.0, true)
        ctrl.draw_circle(rc, ROLL_R, METAL, true, -1.0, true)
        ctrl.draw_arc(rc, ROLL_R - 0.5, 0, TAU, 16, METAL_LIGHT, 1.0, true)
        ctrl.draw_circle(rc + Vector2.from_angle(angle) * 3.0, 1.2, METAL_LIGHT, true, -1.0, true)
        # Stylus arm anchored so its tip sits at (156,36): idle or inking.
        var tip := Vector2(156.0, 36.0)
        ctrl.draw_line(tip + Vector2(-18, -26) + Vector2(1, 3), tip + Vector2(1, 3), SHADOW, 4.0, true)
        ctrl.draw_line(tip + Vector2(-18, -26), tip, METAL_LIGHT, 3.0, true)
        ctrl.draw_circle(tip + Vector2(-18, -26), 4.0, METAL, true, -1.0, true)
        if ctrl.get_meta("inking", false):
            ctrl.draw_circle(tip, 2.5, INK, true, -1.0, true)
        else:
            ctrl.draw_circle(tip, 2.0, METAL_LIGHT, true, -1.0, true)
        # TX lamp at (100,100): lit while the key is down.
        var lamp_c := Vector2(100.0, 100.0)
        if ctrl.get_meta("lamp_state", 0) == 1:
            ctrl.draw_circle(lamp_c, 12.0, Color(1.0, 0.2, 0.15, 0.25), true, -1.0, true)
            ctrl.draw_circle(lamp_c, 7.0, Color8(255, 70, 50), true, -1.0, true)
        else:
            ctrl.draw_circle(lamp_c, 7.0, Color8(70, 20, 18), true, -1.0, true)
        ctrl.draw_arc(lamp_c, 7.5, 0, TAU, 20, METAL, 1.5, true)
    )
    var reel := Image.create(12 * 72, 4 * 72, false, Image.FORMAT_RGBA8)
    var roller := Image.create(12 * 24, 4 * 24, false, Image.FORMAT_RGBA8)
    var stylus := Image.create(2 * 56, 48, false, Image.FORMAT_RGBA8)
    for k in TAPE_FRAMES:
        ctrl.set_meta("frame", k)
        ctrl.set_meta("inking", k == 1)
        ctrl.set_meta("lamp_state", 0)
        ctrl.queue_redraw()
        await process_frame
        await RenderingServer.frame_post_draw
        var page := get_root().get_texture().get_image()
        page.convert(Image.FORMAT_RGBA8)
        reel.blit_rect(page, Rect2i(60, 60, 72, 72), Vector2i((k % 12) * 72, (k / 12) * 72))
        roller.blit_rect(page, Rect2i(60 + 110 - 12, 60 + 36 - 12, 24, 24), Vector2i((k % 12) * 24, (k / 12) * 24))
        if k < 2:
            stylus.blit_rect(page, Rect2i(60 + 156 - 18 - 6, 60 + 36 - 40, 56, 48), Vector2i(k * 56, 0))
    # Speckle hashes: PaperTape.gd scatters paper fibers with
    # absi(hash(k)); the port indexes the same values from this table.
    # 65536 entries cover scroll = 6.087 * k px/speed -> about 3 h of
    # continuous tape, then the port wraps (documented shortcut).
    var speckles := FileAccess.open(_tape_dir.path_join("speckles.bin"), FileAccess.WRITE)
    for k in 65536:
        speckles.store_32(absi(hash(k)))
    speckles.close()
    reel.save_png(_tape_dir.path_join("reel.png"))
    roller.save_png(_tape_dir.path_join("roller.png"))
    stylus.save_png(_tape_dir.path_join("stylus.png"))
    # TX lamp: two states through the same draw callback.
    var lamp := Image.create(2 * 24, 24, false, Image.FORMAT_RGBA8)
    for st in 2:
        ctrl.set_meta("lamp_state", st)
        ctrl.set_meta("inking", false)
        ctrl.queue_redraw()
        await process_frame
        await RenderingServer.frame_post_draw
        var page2 := get_root().get_texture().get_image()
        page2.convert(Image.FORMAT_RGBA8)
        lamp.blit_rect(page2, Rect2i(60 + 100 - 12, 60 + 100 - 12, 24, 24), Vector2i(st * 24, 0))
    var idle := lamp.get_pixel(12, 12)
    var lit := lamp.get_pixel(36, 12)
    if idle.a == 0.0 or lit.a == 0.0 or lit.r <= idle.r:
        push_error("capture_reference: TX lamp did not render both states")
        quit(2)
        return
    lamp.save_png(_tape_dir.path_join("lamp.png"))
    print("capture_reference: tape sprites in %s" % _tape_dir)
    quit(0)
