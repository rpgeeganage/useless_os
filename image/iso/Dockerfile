FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    debootstrap debian-archive-keyring ca-certificates \
    squashfs-tools xorriso grub-efi-arm64-bin grub-common \
    mtools dosfstools parted e2fsprogs gdisk qemu-user-static kpartx udev \
    && rm -rf /var/lib/apt/lists/*
