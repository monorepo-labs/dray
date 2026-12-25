# Where the Linux packages are built: Ubuntu 22.04, the oldest system they run
# on, as release.yml's runners are. A binary linked on a newer one asks for a
# newer glibc than the .deb declares.
FROM ubuntu:22.04
# ALSA, cmake and ninja for dictation's engine; xkbcommon, fontconfig and
# freetype for Dray Island's GPUI; squashfs-tools for the AppImage. The second
# list is what the browser's engine loads, whose own build runs it.
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      build-essential ca-certificates clang cmake curl file git jq libasound2-dev \
      libdbus-1-dev libfontconfig1-dev libfreetype6-dev libssl-dev libwayland-dev \
      libx11-xcb-dev libxkbcommon-x11-dev ninja-build patchelf pkg-config python3 squashfs-tools \
      zstd \
      libasound2 libatk-bridge2.0-0 libatk1.0-0 libcairo2 libcups2 libdbus-1-3 libdrm2 libgbm1 \
      libnspr4 libnss3 libpango-1.0-0 libxcomposite1 libxdamage1 libxfixes3 libxkbcommon0 libxrandr2 \
  && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:$PATH
# Named here so `cargo` never fetches a toolchain mid-build: rust-toolchain.toml's.
ARG RUST=1.100.1
RUN curl -fsSL https://sh.rustup.rs | CARGO_HOME=/opt/cargo sh -s -- -y --no-modify-path --profile minimal --default-toolchain "$RUST"
