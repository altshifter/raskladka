# Development image only: build, test, cross-compile. The program itself runs natively.
FROM rust:1.100-slim-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends \
      curl bzip2 zip ca-certificates gcc-mingw-w64-x86-64 \
      xvfb xterm x11-xkb-utils x11-utils x11-xserver-utils xdotool libx11-6 libxtst6 procps \
 && rm -rf /var/lib/apt/lists/*
RUN rustup target add x86_64-pc-windows-gnu aarch64-apple-darwin x86_64-apple-darwin \
 && rustup component add clippy rustfmt
WORKDIR /src
