FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    debootstrap debian-archive-keyring ca-certificates curl gnupg \
    parted dosfstools e2fsprogs gdisk kpartx qemu-user-static udev \
    && rm -rf /var/lib/apt/lists/*
