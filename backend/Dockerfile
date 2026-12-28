# The image the server runs. Built by CI on every merge to main.
#
# Two stages: the first compiles the program, the second holds only the
# compiled program, so the compiler and the source code are not on the server.

# This image supplies rustup and a C compiler; the Rust version itself is the
# one pinned in rust-toolchain.toml, installed by the step below.
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
# Check the SQL against the records in .sqlx instead of a live database.
ENV SQLX_OFFLINE=true
COPY . .
# The commit being built, compiled into the program and reported by /health.
ARG OM_VERSION=dev
ENV OM_VERSION=$OM_VERSION
RUN cargo build --release --locked

FROM debian:13-slim
# The certificate authorities the program trusts when it calls the database
# and the file store over TLS.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
# The program runs as an ordinary user, not as root.
RUN useradd --system --uid 10001 --no-create-home om
COPY --from=build /src/target/release/om-backend /usr/local/bin/om-backend
USER om
# Ties the published image to this repository on GitHub.
LABEL org.opencontainers.image.source=https://github.com/devia-co/om
ENTRYPOINT ["om-backend"]
