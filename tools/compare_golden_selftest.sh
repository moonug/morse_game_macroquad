#!/usr/bin/env bash
# Self-test for compare_golden.sh exit-code contract (0 pass / 1 breach / 2 error).
# Uses synthetic PNGs and a scratch copy of thresholds.tsv via GOLDEN_TSV;
# the tracked golden/thresholds.tsv is never touched.
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
compare="$here/compare_golden.sh"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/compare-golden-selftest.XXXXXX")"
mkdir -p "$tmp/bin"
trap 'rm -rf "$tmp"' EXIT

tsv="$tmp/thresholds.tsv"
cp "$here/../golden/thresholds.tsv" "$tsv"
printf 'selftest\t256x64\t100\t100\n' >> "$tsv"
printf 'selftest_ae\t256x64\t999999999\t1\n' >> "$tsv"
printf 'selftest_rmse\t256x64\t1\t999999999\n' >> "$tsv"
printf 'selftest-crt\t256x64\t10000\t-\n' >> "$tsv"
export GOLDEN_TSV="$tsv"

# 256x64 keeps every mask rectangle in-bounds; "selftest*" matches no special-case mask.
# The reference basename must be exactly <screen>-<size>.png - the script
# parses the threshold key from it.
magick -size 256x64 xc:black "$tmp/selftest-256x64.png"
magick -size 256x64 xc:black "$tmp/selftest_ae-256x64.png"
magick -size 256x64 xc:black "$tmp/selftest_rmse-256x64.png"
magick -size 256x64 xc:black "$tmp/selftest-crt-256x64.png"
magick -size 256x64 xc:black "$tmp/actual-same.png"
magick -size 256x64 xc:white "$tmp/actual-white.png"
magick -size 256x64 xc:black -fill white -draw "rectangle 0,0 9,9" "$tmp/actual-slightly.png"
magick -size 256x64 xc:black -fill '#010000' -draw 'point 240,20' "$tmp/actual-one-pixel.png"
magick -size 128x64 xc:black "$tmp/actual-small.png"
cp "$tmp/selftest-256x64.png" "$tmp/unknown-256x64.png"
cp "$tmp/selftest-256x64.png" "$tmp/selftest-128x64.png" # misnamed: 256x64 pixels

for f in selftest-256x64.png actual-same.png actual-white.png actual-small.png; do
  [[ -s "$tmp/$f" ]] || { echo "FAIL fixture generation: $f missing" >&2; exit 2; }
done

fails=0
run() { # name expected_code cmd...
  local name="$1" want="$2" rc=0
  shift 2
  "$@" >/dev/null 2>&1 || rc=$?
  if [[ "$want" == "$rc" ]]; then echo "ok   $name (exit $rc)"; else echo "FAIL $name (want $want, got $rc)"; fails=1; fi
}

run "missing args" 2 "$compare"
run "pass on identical" 0 "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-same.png" "$tmp/d1.png"
run "breach on black-vs-white" 1 "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-white.png" "$tmp/d2.png"
run "AE-only breach" 1 "$compare" "$tmp/selftest_ae-256x64.png" "$tmp/actual-slightly.png" "$tmp/d3.png"
run "RMSE-only breach" 1 "$compare" "$tmp/selftest_rmse-256x64.png" "$tmp/actual-slightly.png" "$tmp/d4.png"
# dashed <screen>-crt key parses; '-' ae_max skips the AE check (actual-slightly
# has AE > 0 and would breach any small numeric ae_max) while RMSE decides
run "crt row: '-' AE sentinel, dashed key" 0 "$compare" "$tmp/selftest-crt-256x64.png" "$tmp/actual-slightly.png" "$tmp/d4b.png"
run "unknown key with valid images" 2 "$compare" "$tmp/unknown-256x64.png" "$tmp/actual-same.png" "$tmp/d5.png"
run "missing thresholds file" 2 env GOLDEN_TSV="$tmp/no-such.tsv" "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-same.png" "$tmp/d6.png"
run "misnamed image size" 2 "$compare" "$tmp/selftest-128x64.png" "$tmp/actual-same.png" "$tmp/d7.png"
run "ref/actual size mismatch" 2 "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-small.png" "$tmp/d8.png"
run "exact accepts identical pixels" 0 "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-same.png" "$tmp/exact-same.png" --exact
run "exact rejects a 1-bit change inside the old clock mask" 1 "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-one-pixel.png" "$tmp/exact-diff.png" --exact
run "exact rejects unequal size without cropping" 2 "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-small.png" "$tmp/exact-size.png" --exact

# compare stub that prints garbage instead of a metric value
printf '#!/usr/bin/env bash\necho garbage\n' > "$tmp/bin/compare"
chmod +x "$tmp/bin/compare"
run "garbage compare output" 2 env PATH="$tmp/bin:$PATH" "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-same.png" "$tmp/d9.png"

# malformed row (non-numeric max) in a separate copy, so other cases keep the clean TSV
tsv_bad="$tmp/thresholds-bad.tsv"
cp "$tsv" "$tsv_bad"
printf 'badrow\t256x64\tabc\t100\n' >> "$tsv_bad"
run "malformed threshold row" 2 env GOLDEN_TSV="$tsv_bad" "$compare" "$tmp/selftest-256x64.png" "$tmp/actual-same.png" "$tmp/d10.png"

if [[ $fails -eq 0 ]]; then echo "selftest: all checks passed"; else echo "selftest: FAILURES"; fi
exit $fails
