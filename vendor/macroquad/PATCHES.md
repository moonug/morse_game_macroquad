# Local Macroquad patch

Library sources and licenses from the crates.io release of Macroquad 0.4.16.
Examples and integration tests are omitted from this copy.

On 32-bit ARM Linux, group consecutive draw batches targeting the same
framebuffer in one render pass. End the pass on a render-target switch,
before taking a screen-texture snapshot, or at the end of the batch list.
Other targets keep the upstream pass boundaries.

The upstream per-batch pass ending unbinds the framebuffer, which is
expensive on the Pi 1B's tile renderer. When upgrading, check whether
upstream already groups passes. Run the golden screenshots and compare
warmed 1080p kiosk frame intervals on the Pi before dropping the patch.

The default pipeline now blends alpha with source-over, independently of
RGB. The upstream shared RGB factors square source alpha and make even an
opaque scene translucent wherever paper grain or faded ink is drawn. The
next cached blit then darkens those pixels again.
Before removing this patch, check the cached paper over an opaque background:
alpha must stay 255 before screenshot export, which itself forces alpha to 255.
