#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 3 ]]; then
  echo "usage: compare_golden.sh <reference.png> <actual.png> <diff.png> [--exact]" >&2
  exit 2
fi

ref="$1"
actual="$2"
diff_out="$3"
fuzz="${4:-2%}"
if [[ "$fuzz" != "2%" && "$fuzz" != "--exact" ]]; then
  echo "custom fuzz '$fuzz' unsupported: thresholds are calibrated for AE(2%) only" >&2
  exit 2
fi
num_re='^[0-9]+([.][0-9]+)?$'

width=$(identify -format '%w' "$ref") || { echo "identify failed: $ref" >&2; exit 2; }
height=$(identify -format '%h' "$ref") || { echo "identify failed: $ref" >&2; exit 2; }
actual_width=$(identify -format '%w' "$actual") || { echo "identify failed: $actual" >&2; exit 2; }
actual_height=$(identify -format '%h' "$actual") || { echo "identify failed: $actual" >&2; exit 2; }
for dim in "$width" "$height" "$actual_width" "$actual_height"; do
  if [[ ! "$dim" =~ ^[0-9]+$ ]]; then
    echo "non-numeric image geometry (multi-frame image?): $ref / $actual" >&2
    exit 2
  fi
done
if [[ "$width" != "$actual_width" || "$height" != "$actual_height" ]]; then
  echo "size mismatch: $ref ${width}x${height}, $actual ${actual_width}x${actual_height}" >&2
  exit 2
fi
if [[ "$fuzz" == "--exact" ]]; then
  exec magick compare -metric AE -fuzz 0% "$ref" "$actual" "$diff_out"
fi

name=$(basename "$ref")
key="${name%.png}"
size="${key##*-}"
screen="${key%-"$size"}"
if [[ "$size" != "${width}x${height}" ]]; then
  echo "filename size mismatch: $name says $size, measured ${width}x${height}" >&2
  exit 2
fi

status_y=$((height - 48))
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
if [[ "$name" == shift_end-* ]]; then
  # The QSL-card progress bar fills with real elapsed time
  # (draw_shift_end: fill = t / SHIFT_END_SECONDS), so the lit cells vary
  # between captures; the rest of the row stays gated. Row 18, cells from
  # col c0+26 to c0+48 (draw_segment_bar), c0 = (cols - 52) / 2.
  rows=$((height / 24))
  if (( rows < 25 )); then rows=25; fi
  offset_y=$(((height - rows * 24) / 2))
  c0=$(( (cols - 52) / 2 ))
  bar_x0=$((offset_x + (c0 + 26) * 12))
  bar_x1=$((offset_x + (c0 + 48) * 12))
  bar_y0=$((offset_y + 18 * 24 + 3))
  mask_args+=(-draw "rectangle ${bar_x0},${bar_y0} ${bar_x1},$((bar_y0 + 20))")
fi

tmp_ref="$(mktemp "${TMPDIR:-/tmp}/golden-ref-masked.XXXXXX").png"
tmp_actual="$(mktemp "${TMPDIR:-/tmp}/golden-actual-masked.XXXXXX").png"
trap 'rm -f "$tmp_ref" "$tmp_actual"' EXIT
magick "$ref" "${mask_args[@]}" "$tmp_ref" || { echo "magick mask failed: $ref" >&2; exit 2; }
magick "$actual" "${mask_args[@]}" "$tmp_actual" || { echo "magick mask failed: $actual" >&2; exit 2; }

rmse_out=$(compare -metric RMSE "$tmp_ref" "$tmp_actual" null: 2>&1 || true)
printf 'RMSE %s\n' "$rmse_out"
ae_out=$(compare -metric AE -fuzz "$fuzz" "$tmp_ref" "$tmp_actual" "$diff_out" 2>&1 || true)
printf 'AE(%s) %s\n' "$fuzz" "$ae_out"

thresholds="${GOLDEN_TSV:-$(cd "$(dirname "$0")" && pwd)/../golden/thresholds.tsv}"
if [[ ! -r "$thresholds" ]]; then
  echo "thresholds file missing or unreadable: $thresholds" >&2
  exit 2
fi
bad_line=$(awk -F '\t' '
  /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
  NF != 4 || $3 !~ /^[0-9]+([.][0-9]+)?$/ || ($4 != "-" && $4 !~ /^[0-9]+([.][0-9]+)?$/) { print NR; exit }
' "$thresholds")
if [[ -n "$bad_line" ]]; then
  echo "malformed thresholds file $thresholds at line $bad_line" >&2
  exit 2
fi
lookup=$(awk -F '\t' -v s="$screen" -v z="$size" '
  $1 == s && $2 == z { n++; row = $3 "\t" $4 }
  END { print n + 0 "\t" row }
' "$thresholds")
count="${lookup%%$'\t'*}"
row="${lookup#*$'\t'}"
if [[ "$count" == "0" ]]; then
  echo "no threshold row for $key in $thresholds" >&2
  exit 2
fi
if [[ "$count" -gt 1 ]]; then
  echo "duplicate threshold rows for $key in $thresholds" >&2
  exit 2
fi
rmse_max="${row%%$'\t'*}"
ae_max="${row##*$'\t'}"

rmse_val="$(printf '%s\n' "$rmse_out" | tail -n 1)"
rmse_val="${rmse_val%% *}"
ae_val="$(printf '%s\n' "$ae_out" | tail -n 1)"
ae_val="${ae_val%% *}"
if [[ ! "$rmse_val" =~ $num_re || ! "$ae_val" =~ $num_re ]]; then
  echo "metric parse failure: RMSE='$rmse_out' AE='$ae_out'" >&2
  exit 2
fi
breaches=""
if awk -v v="$rmse_val" -v m="$rmse_max" 'BEGIN { exit !(v + 0 > m + 0) }'; then
  breaches="RMSE $rmse_val > $rmse_max"
fi
# ae_max "-": AE not gated for this row (CRT pairs, where AE(2%) saturates
# on scanline micro-phase); the AE metric line above still prints.
if [[ "$ae_max" != "-" ]] && awk -v v="$ae_val" -v m="$ae_max" 'BEGIN { exit !(v + 0 > m + 0) }'; then
  breaches="${breaches:+$breaches; }AE($fuzz) $ae_val > $ae_max"
fi
if [[ -n "$breaches" ]]; then
  echo "threshold breach for $key: $breaches" >&2
  exit 1
fi
exit 0
