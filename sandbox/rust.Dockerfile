# Rust sandbox image with the harness crates vendored for offline builds.
FROM rust:1.99-slim

LABEL org.fnscope.sandbox=1

RUN cargo new --quiet /prefetch \
    && cd /prefetch \
    && printf '\nserde_json = "1"\nlibc = "0.2"\n' >> Cargo.toml \
    && cargo vendor /opt/fnscope/vendor >/dev/null

# The harness writes a .cargo/config.toml pointing at this directory.
RUN test -d /opt/fnscope/vendor/serde_json && test -d /opt/fnscope/vendor/libc
