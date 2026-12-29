# The image the server runs. Built by CI on every merge to main.
#
# Two stages: the first compiles the program, the second holds only the
# compiled program, so the compiler and the source code are not on the server.

# This image supplies rustup and a C compiler; the Rust version itself is the
# one pinned in rust-toolchain.toml, installed by the step below.
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
# Whisper (the speech model's program) is C++ and is compiled here, as part
# of building the backend: it needs a C++ compiler, cmake and make to drive it, and
# libclang to read its headers.
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake make g++ libclang-dev \
    && rm -rf /var/lib/apt/lists/*
# By default Whisper is compiled for the exact processor of the machine that
# compiles it, which is CI's, not the server's. Name the processor features
# instead: the ones every x86-64 server of the last ten years has. Without
# them a transcription takes several times longer.
ENV GGML_NATIVE=OFF GGML_AVX=ON GGML_AVX2=ON GGML_FMA=ON GGML_F16C=ON
COPY rust-toolchain.toml .
RUN rustup toolchain install
# The libraries first, Whisper among them, with an empty program in place of
# ours. Compiling them takes minutes and they change rarely: Docker keeps the
# result of this step and reuses it for as long as the two files copied here
# stay the same (ADR 0034).
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -r src
# Check the SQL against the records in .sqlx instead of a live database.
ENV SQLX_OFFLINE=true
COPY . .
# The commit being built, compiled into the program and reported by /health.
ARG OM_VERSION=dev
ENV OM_VERSION=$OM_VERSION
# Now our own code, on top of the libraries already compiled. The `touch`
# makes sure it is seen as newer than the empty program above.
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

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
