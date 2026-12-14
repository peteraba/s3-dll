FROM messense/cargo-xwin
RUN apt-get update && apt-get install -y --no-install-recommends nasm && rm -rf /var/lib/apt/lists/* \
 && rustup target add i686-pc-windows-msvc && rustup component add clippy rustfmt
