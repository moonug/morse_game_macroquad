# Build entrypoints. Targets: pi1 (Pi 1B), pi2 (Pi 2), pi345
# (Pi 3/4/5 64-bit), rv64 (RISC-V VisionFive 2). See docs/armv6-build.md.

default: build

# Build one target (default pi1, the kiosk build)
build target="pi1":
    ./tools/build-target.sh {{target}}

# Build all board targets
build-all:
    ./tools/build-target.sh pi1 pi2 pi345 rv64

# Build + package target/dist/morse-pi1-<target>-<version>.tar.xz (+ sha256)
package target="pi1":
    ./tools/build-target.sh {{target}}
    ./tools/package-target.sh {{target}}

# Host unit tests
test:
    cargo test --lib --bins

# QEMU/native smoke screenshot for a built target (needs xvfb-run or DISPLAY)
smoke target="pi1":
    ./tools/smoke-target.sh {{target}}
