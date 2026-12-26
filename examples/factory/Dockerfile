# Build with the local Docker engine or the engine backing an OpenShell gateway.
FROM python:3.12-slim AS base
RUN groupadd --gid 1000 sandbox \
 && useradd --uid 1000 --gid 1000 --create-home --shell /bin/bash sandbox \
 && install -d -o sandbox -g sandbox /workspace
WORKDIR /workspace

FROM base AS make
RUN apt-get update && apt-get install -y --no-install-recommends make \
 && rm -rf /var/lib/apt/lists/*

# Optional larger validation image. Keep the default Python image small.
FROM base AS toolchains
RUN apt-get update && apt-get install -y --no-install-recommends \
      cargo rustc gcc libc6-dev golang-go nodejs make \
 && rm -rf /var/lib/apt/lists/*

FROM base AS python
