# The system the Linux release is built in (README.md). A program needs the C library of the system
# it was built on, or a newer one: built here, it runs on Ubuntu 22.04, Debian 12, Fedora 36 and
# anything newer.
FROM ubuntu:22.04
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    build-essential cmake ninja-build git curl ca-certificates python3 pkg-config file ruby bison clang libclang-dev \
    xz-utils zstd rsync \
    libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev libx11-xcb-dev \
    libxcb1-dev libxcb-randr0-dev libxcb-xkb-dev libxcb-cursor-dev \
    libfontconfig-dev libfreetype-dev libssl-dev libasound2-dev libdbus-1-dev libgl-dev libegl-dev libvulkan-dev \
    desktop-file-utils shared-mime-info xdg-utils libglib2.0-bin
# /build is the folder the checkout is in, with Open CASCADE beside it
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo RUSTUP_TOOLCHAIN=1.99.1 HOME=/build/home \
    PATH=/opt/cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y -q --no-modify-path --profile minimal --default-toolchain 1.99.1 -c rustfmt -c clippy \
    && chmod -R a+rwX /opt
