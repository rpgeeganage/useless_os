FROM rust:1-trixie AS body
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && cargo build --release --bin useless \
    && rm -rf src target/release/useless target/release/deps/useless* target/release/deps/libuseless*
COPY web ./web
COPY trusted/policy.json ./trusted/policy.json
COPY examples/factory ./examples/factory
COPY scripts ./scripts
COPY image/Dockerfile.verifier ./image/Dockerfile.verifier
COPY src ./src
RUN cargo build --release --bin useless

FROM debian:trixie AS llama
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential cmake git ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
RUN git clone https://github.com/ggml-org/llama.cpp.git
WORKDIR /src/llama.cpp
RUN git checkout e251ff1
RUN cmake -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DLLAMA_CURL=OFF -DGGML_NATIVE=OFF \
    && cmake --build build --target llama-cli llama-server -j"$(nproc)"

FROM debian:trixie
ARG TARGETARCH
ARG USELESS_PROFILE=development
ARG USELESS_REVISION=unknown
ARG USELESS_MANIFEST_DIGEST=unknown
ARG USELESS_MODEL=Qwen3-4B-Instruct-2507-Q4_K_M
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl ffmpeg libgomp1 chromium xdg-utils alsa-utils espeak-ng \
    python3 nodejs network-manager \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /usr/lib/useless/bin /usr/lib/useless/trusted/models /usr/lib/useless/trusted/skills /var/lib/useless /usr/lib/useless/profiles

COPY --from=body /src/target/release/useless /usr/local/bin/useless
COPY --from=llama /src/llama.cpp/build/bin/llama-cli /usr/lib/useless/bin/llama-cli
COPY --from=llama /src/llama.cpp/build/bin/llama-server /usr/lib/useless/bin/llama-server
COPY trusted/prompt.md /usr/lib/useless/trusted/prompt.md
COPY trusted/skills /usr/lib/useless/trusted/skills
COPY image/policy.json /usr/lib/useless/trusted/policy.json
COPY image/llm.json /usr/lib/useless/trusted/llm.json
COPY image/cache/mind.gguf /usr/lib/useless/trusted/models/mind.gguf
COPY image/entrypoint.sh /usr/local/bin/useless-entrypoint
COPY image/select-profile.sh /usr/local/bin/useless-select-profile
COPY profiles /usr/lib/useless/profiles
RUN echo "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597  /usr/lib/useless/trusted/models/mind.gguf" | sha256sum -c
RUN chmod 0755 /usr/local/bin/useless-select-profile \
    && USELESS_TRUSTED=/usr/lib/useless/trusted USELESS_PROFILE_ROOT=/usr/lib/useless/profiles \
       /usr/local/bin/useless-select-profile "$USELESS_PROFILE"

RUN chmod 0755 /usr/local/bin/useless /usr/lib/useless/bin/llama-cli /usr/lib/useless/bin/llama-server /usr/local/bin/useless-entrypoint \
    && ln -sf /usr/lib/useless/bin/llama-cli /usr/local/bin/llama-cli \
    && ln -sf /usr/lib/useless/bin/llama-server /usr/local/bin/llama-server

LABEL org.opencontainers.image.title="Useless OS" \
    org.opencontainers.image.revision="$USELESS_REVISION" \
    useless.profile="$USELESS_PROFILE" \
    useless.architecture="$TARGETARCH" \
    useless.model="$USELESS_MODEL" \
    useless.manifest.digest="$USELESS_MANIFEST_DIGEST"

ENV USELESS_HOME=/var/lib/useless
ENV USELESS_TRUSTED=/usr/lib/useless/trusted
ENV USELESS_LLAMA_BIN=/usr/lib/useless/bin/llama-cli
ENV USELESS_LLAMA_SERVER=/usr/lib/useless/bin/llama-server
ENV USELESS_WEB_LISTEN=0.0.0.0:8787
ENV USELESS_PROFILE=$USELESS_PROFILE
EXPOSE 8787

RUN useradd --system --home-dir /var/lib/useless --shell /usr/sbin/nologin --no-create-home useless \
    && chown -R useless:useless /var/lib/useless /usr/lib/useless/trusted
USER useless
WORKDIR /var/lib/useless
ENTRYPOINT ["/usr/local/bin/useless-entrypoint"]
