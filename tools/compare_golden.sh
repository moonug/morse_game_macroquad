#!/usr/bin/env bash
set -euo pipefail

ref="$1"
actual="$2"
diff_out="$3"
fuzz="${4:-2%}"

width=$(identify -format '%w' "$ref")
height=$(identify -format '%h' "$ref")
actual_width=$(identify -format '%w' "$actual")
actual_height=$(identify -format '%h' "$actual")
if [[ "$width" != "$actual_width" || "$height" != "$actual_height" ]]; then
  echo "size mismatch: $ref ${width}x${height}, $actual ${actual_width}x${actual_height}" >&2
  exit 2
fi

status_y=$((height - 48))
name=$(basename "$ref")
mask_args=(
  -fill black
  -draw "rectangle $((width - 80)),${status_y} $((width - 8)),$((status_y + 23))"
  -draw "rectangle $((width - 190)),${status_y} $((width - 95)),$((status_y + 23))"
)
if [[ "$name" == main-* ]]; then
  duty_top=410
  mask_args+=(-draw "rectangle $((width - 150)),$((duty_top + 6)) $((width - 25)),$((duty_top + 25))")
fi
if [[ "$name" == nickname-* ]]; then
  mask_args+=(-draw "rectangle $((width - 380)),200 $((width - 40)),232")
fi
if [[ "$name" == game_over-* ]]; then
  cols=$((width / 12))
  if (( cols < 80 )); then cols=80; fi
  offset_x=$(((width - cols * 12) / 2))
  card_end=$((offset_x + (cols - 6) * 12))
  mask_args+=(-draw "rectangle $((card_end - 450)),88 $((card_end + 10)),220")
fi
if [[ "$name" == ready-* || "$name" == practice-* || "$name" == playing-* || "$name" == shift_end-* ]]; then
  cols=$((width / 12))
  if (( cols < 80 )); then cols=80; fi
  offset_x=$(((width - cols * 12) / 2))
  tape_top=288
  if [[ "$name" == playing-* ]]; then tape_top=312; fi
  mask_args+=(-draw "rectangle $((offset_x + 24)),$((tape_top - 16)) $((offset_x + 24 + (cols - 4) * 12)),$((tape_top + 88))")
fi

tmp_ref="${TMPDIR:-/tmp}/golden-ref-masked.png"
tmp_actual="${TMPDIR:-/tmp}/golden-actual-masked.png"
magick "$ref" "${mask_args[@]}" "$tmp_ref"
magick "$actual" "${mask_args[@]}" "$tmp_actual"

printf 'RMSE '
compare -metric RMSE "$tmp_ref" "$tmp_actual" null: 2>&1 || true
printf 'AE(%s) ' "$fuzz"
compare -metric AE -fuzz "$fuzz" "$tmp_ref" "$tmp_actual" "$diff_out" 2>&1 || true
