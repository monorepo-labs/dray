# Dray for Anthropic's OSS Scanner: builds the parts that face untrusted input,
# with debug info, and compiles every test so they run with no network.
# The desktop app itself (Tauri, CEF, WebKitGTK) is not built: see threat_model.md.
FROM debian:trixie

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl git xz-utils build-essential clang cmake pkg-config \
      python3 perl openssh-client postgresql \
    && rm -rf /var/lib/apt/lists/*

ARG NODE_VERSION=24.22.1
RUN arch="$(dpkg --print-architecture | sed 's/amd64/x64/')" \
    && curl -fsSL "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-${arch}.tar.xz" \
       | tar -xJ -C /usr/local --strip-components=1 \
    && npm install -g pnpm@11.9.0 \
    && node --version && pnpm --version

ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable \
    && rustc --version

COPY . /src
WORKDIR /src

# Every JS dependency for the site, the upload Worker and the app's frontend.
ENV NEXT_TELEMETRY_DISABLED=1 CI=1
RUN pnpm install --frozen-lockfile

# Each crate is its own cargo project with its own lockfile and target dir.
# Debug builds: debug info and overflow checks, and the tests compiled with them.
RUN cd crates/dray-proto && cargo test --locked --no-run
RUN cd crates/dray-relay && cargo test --locked --no-run
RUN cd apps/cli && cargo build --locked && cargo test --locked --no-run
RUN cd apps/relay && cargo build --locked && cargo test --locked --no-run
# dray-serve: the headless server, no Tauri, no CEF.
RUN cd apps/desktop/src-tauri \
    && cargo build --locked --no-default-features --features serve --bin dray-serve \
    && cargo test --locked --no-default-features --features serve --no-run

# The site, with placeholder secrets: nothing here talks to a real database.
RUN cd apps/web && BETTER_AUTH_SECRET=oss-scanner-placeholder DRAY_VAULT_KEY=oss-scanner-placeholder \
      GOOGLE_CLIENT_ID=x GOOGLE_CLIENT_SECRET=x pnpm build \
    || echo "WARNING: apps/web build failed"

# Cheap tests, so the image is known good. A failure warns, never fails the build.
RUN (cd crates/dray-proto && cargo test --locked -q) || echo "WARNING: dray-proto tests failed"
RUN (cd crates/dray-relay && cargo test --locked -q) || echo "WARNING: dray-relay tests failed"
RUN (cd apps/cli && cargo test --locked -q) || echo "WARNING: cli tests failed"
RUN (cd apps/relay && cargo test --locked -q) || echo "WARNING: relay tests failed"
RUN (cd apps/desktop/src-tauri && cargo test --locked -q --no-default-features --features serve) \
    || echo "WARNING: dray-serve tests failed"
RUN (cd apps/desktop && pnpm test) || echo "WARNING: frontend tests failed"
RUN (cd apps/web && pnpm test) || echo "WARNING: web tests failed"
RUN (cd apps/upload-worker && pnpm test) || echo "WARNING: upload-worker tests failed"

# The scan runs offline: cargo must never try the registry again.
ENV CARGO_NET_OFFLINE=true
