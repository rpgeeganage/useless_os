FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    debootstrap debian-archive-keyring ca-certificates \
    squashfs-tools xorriso grub-common \
    mtools dosfstools parted e2fsprogs gdisk qemu-user-static kpartx udev \
    && arch=$(dpkg --print-architecture) \
    && if [ "$arch" = arm64 ]; then apt-get install -y --no-install-recommends grub-efi-arm64-bin; \
       else apt-get install -y --no-install-recommends grub-efi-amd64-bin; fi \
    && rm -rf /var/lib/apt/lists/*
