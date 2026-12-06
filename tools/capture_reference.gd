extends SceneTree

var _out := ""
var _state := "main"
var _size := Vector2i(1024, 768)
var _export_assets := false
var _crt := false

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
        i += 1
    if _out.is_empty():
        push_error("capture_reference: --out is required")
        quit(2)
        return
    DisplayServer.window_set_size(_size)
    get_root().size = _size
    get_root().content_scale_size = _size
    var scene: PackedScene = load("res://scenes/Main.tscn")
    var root_control := scene.instantiate()
    get_root().add_child(root_control)
    await process_frame
    await process_frame
    var main := root_control.get_node("Crt/Screen/Main")
    _setup_state(main)
    for frame in 90:
        await process_frame
    if _crt:
        # The Overlay power-on tween owns power_x/y/glow while it runs; pin
        # the tube fully open and give Overlay._process two frames to push
        # the values into the shader before the capture.
        var crt_overlay := main.get_parent().get_parent()
        crt_overlay.power_x = 1.0
        crt_overlay.power_y = 1.0
        crt_overlay.power_glow = 0.0
        await process_frame
        await process_frame
    var image := get_root().get_texture().get_image()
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
        "playing":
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
        "size_metrics": _font_size_metrics(font, [13, 15, 17, 19, 21, 31, 32, 34, 42, 63, 105]),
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
