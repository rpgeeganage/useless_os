#!/bin/bash
set -euo pipefail

ARCH="${USELESS_ARCH:-arm64}"
case "$ARCH" in
  arm64|aarch64)
    ARCH=arm64
    DEB_ARCH=arm64
    KERNEL_PKG=linux-image-arm64
    GRUB_TARGET=arm64-efi
    EFI_NAME=BOOTAA64.EFI
    ;;
  amd64|x86_64)
    ARCH=amd64
    DEB_ARCH=amd64
    KERNEL_PKG=linux-image-amd64
    GRUB_TARGET=x86_64-efi
    EFI_NAME=BOOTX64.EFI
    ;;
  *)
    echo "unsupported arch $ARCH" >&2
    exit 1
    ;;
esac

ROOTFS=/work/rootfs
ISO=/work/iso
if [ "${USELESS_CORE:-0}" = 1 ]; then
  OUT_ISO=/out/useless-os-core-${ARCH}.iso
  OUT_IMG=/out/useless-os-core-${ARCH}.img
else
  OUT_ISO=/out/useless-os-${ARCH}.iso
  OUT_IMG=/out/useless-os-${ARCH}.img
fi
MODEL_HASH=3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597

export DEBIAN_FRONTEND=noninteractive

rm -rf "$ROOTFS" "$ISO" /work/efi
mkdir -p "$ROOTFS" "$ISO/live" "$ISO/boot/grub" "$ISO/EFI/BOOT" /out

DEB_CACHE="/out/debootstrap-cache-${ARCH}"
mkdir -p "$DEB_CACHE"
debootstrap --cache-dir="$DEB_CACHE" --arch="$DEB_ARCH" --variant=minbase trixie "$ROOTFS" http://deb.debian.org/debian

mount -t proc proc "$ROOTFS/proc"
mount -t sysfs sysfs "$ROOTFS/sys"
mount --bind /dev "$ROOTFS/dev"
mount --bind /dev/pts "$ROOTFS/dev/pts"

APT_CACHE="/out/apt-archives-${ARCH}"
if [ -d "$APT_CACHE" ]; then
  mkdir -p "$ROOTFS/var/cache/apt/archives/partial"
  mount --bind "$APT_CACHE" "$ROOTFS/var/cache/apt/archives"
  printf 'APT::Keep-Downloaded-Packages "true";\n' > "$ROOTFS/etc/apt/apt.conf.d/99keep-cache"
fi

cleanup() {
  if [ -d "$APT_CACHE" ]; then
    umount "$ROOTFS/var/cache/apt/archives" || true
  fi
  umount "$ROOTFS/dev/pts" || true
  umount "$ROOTFS/dev" || true
  umount "$ROOTFS/sys" || true
  umount "$ROOTFS/proc" || true
}
trap cleanup EXIT

cat > "$ROOTFS/etc/apt/sources.list" <<'EOF'
deb http://deb.debian.org/debian trixie main
deb http://deb.debian.org/debian-security trixie-security main
EOF

chroot "$ROOTFS" apt-get update
chroot "$ROOTFS" apt-get install -y --no-install-recommends \
  "$KERNEL_PKG" live-boot systemd-sysv dbus \
  ca-certificates curl ffmpeg libgomp1 chromium xdg-utils alsa-utils espeak-ng apt kmod \
  python3 nodejs network-manager passwd sudo \
  initramfs-tools grub-efi-"${DEB_ARCH}" grub2-common

install -d "$ROOTFS/usr/lib/useless/bin" \
  "$ROOTFS/usr/lib/useless/trusted/models" \
  "$ROOTFS/usr/lib/useless/trusted/skills" \
  "$ROOTFS/var/lib/useless" \
  "$ROOTFS/usr/local/bin"

install -m 0755 /payload/useless "$ROOTFS/usr/local/bin/useless"
if [ "${USELESS_CORE:-0}" != 1 ]; then
  install -m 0755 /payload/llama-cli "$ROOTFS/usr/lib/useless/bin/llama-cli"
  install -m 0755 /payload/llama-server "$ROOTFS/usr/lib/useless/bin/llama-server"
  ln -sf /usr/lib/useless/bin/llama-cli "$ROOTFS/usr/local/bin/llama-cli"
  ln -sf /usr/lib/useless/bin/llama-server "$ROOTFS/usr/local/bin/llama-server"
fi
cp /payload/prompt.md "$ROOTFS/usr/lib/useless/trusted/prompt.md"
cp /payload/policy.json "$ROOTFS/usr/lib/useless/trusted/policy.json"
cp /payload/llm.json "$ROOTFS/usr/lib/useless/trusted/llm.json"
cp -a /payload/skills/. "$ROOTFS/usr/lib/useless/trusted/skills/"
if [ "${USELESS_CORE:-0}" != 1 ]; then
  cp /payload/mind.gguf "$ROOTFS/usr/lib/useless/trusted/models/mind.gguf"
  echo "$MODEL_HASH  $ROOTFS/usr/lib/useless/trusted/models/mind.gguf" | sha256sum -c
fi
chroot "$ROOTFS" useradd --system --home-dir /var/lib/useless --shell /usr/sbin/nologin --no-create-home useless
chroot "$ROOTFS" useradd --create-home --shell /bin/bash -g operator operator
chroot "$ROOTFS" passwd -l operator
chroot "$ROOTFS" chown -R useless:useless /var/lib/useless /usr/lib/useless/trusted
install -d -m 0755 "$ROOTFS/etc/sudoers.d" "$ROOTFS/etc/systemd/system/serial-getty@.service.d"
cat > "$ROOTFS/etc/sudoers.d/useless-operator" <<'EOF'
Defaults:operator env_keep += "USELESS_AUTH_PASSPHRASE"
operator ALL=(useless) NOPASSWD:SETENV: /usr/local/bin/useless
EOF
chmod 0440 "$ROOTFS/etc/sudoers.d/useless-operator"
cat > "$ROOTFS/usr/local/bin/useless-serial-setup" <<'EOF'
#!/bin/sh
set -eu
dev="$1"
term="${2:-vt100}"
exec <"/dev/$dev" >"/dev/$dev" 2>&1 || true
state=$(passwd -S operator 2>/dev/null | awk '{print $2}')
if [ "$state" = "L" ] || [ "$state" = "NP" ]; then
  printf '\nLocal operator console.\nSet a password for operator. This is not a caller passphrase.\n'
  until passwd operator; do
    printf 'Password was not set.\n'
  done
fi
exec /sbin/agetty --noclear --keep-baud 115200,57600,38400,9600 "$dev" "$term"
EOF
chmod 0755 "$ROOTFS/usr/local/bin/useless-serial-setup"
cat > "$ROOTFS/etc/systemd/system/serial-getty@.service.d/operator.conf" <<'EOF'
[Service]
ExecStart=
ExecStart=-/usr/local/bin/useless-serial-setup %I $TERM
EOF
cat > "$ROOTFS/etc/motd" <<'EOF'
Local operator console. There is no factory caller passphrase.
Store a caller passphrase with: sudo -u useless /usr/local/bin/useless --home /var/lib/useless do secret.ask auth
Then enroll with: sudo -u useless /usr/local/bin/useless --home /var/lib/useless enroll NAME
EOF

cat > "$ROOTFS/usr/local/bin/useless-session" <<'EOF'
#!/bin/sh
set -eu
export USELESS_HOME=/var/lib/useless
export USELESS_TRUSTED=/usr/lib/useless/trusted
if [ -x /usr/lib/useless/bin/llama-cli ]; then
  export USELESS_LLAMA_BIN=/usr/lib/useless/bin/llama-cli
  export USELESS_LLAMA_SERVER=/usr/lib/useless/bin/llama-server
fi
until [ -f "$USELESS_HOME/owner.port" ]; do
  sleep 1
done
exec useless --home "$USELESS_HOME" console
EOF
chmod 0755 "$ROOTFS/usr/local/bin/useless-session"

cat > "$ROOTFS/etc/systemd/system/useless-console.service" <<'EOF'
[Unit]
Description=Useless OS agent console
After=useless-owner.service systemd-user-sessions.service
Requires=useless-owner.service
Conflicts=getty@tty1.service

[Service]
User=useless
Group=useless
ExecStart=/usr/local/bin/useless-session
StandardInput=tty
StandardOutput=tty
TTYPath=/dev/tty1
TTYReset=yes
TTYVHangup=yes
TimeoutStartSec=900
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
EOF

cat > "$ROOTFS/etc/systemd/system/useless-web.service" <<'EOF'
[Unit]
Description=Useless OS agent web console
After=useless-owner.service network-online.target
Requires=useless-owner.service
Wants=network-online.target

[Service]
Environment=USELESS_HOME=/var/lib/useless
Environment=USELESS_TRUSTED=/usr/lib/useless/trusted
Environment=USELESS_WEB_LISTEN=0.0.0.0:8787
User=useless
Group=useless
ExecStartPre=/bin/sh -c 'until useless --home /var/lib/useless status >/dev/null 2>&1; do sleep 1; done'
ExecStart=/usr/local/bin/useless --home /var/lib/useless web
TimeoutStartSec=900
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
EOF

cat > "$ROOTFS/etc/systemd/system/useless-owner.service" <<'EOF'
[Unit]
Description=Useless OS resident owning agent
After=local-fs.target

[Service]
Environment=USELESS_HOME=/var/lib/useless
Environment=USELESS_TRUSTED=/usr/lib/useless/trusted
User=useless
Group=useless
ExecStartPre=/bin/sh -c 'mkdir -p /var/lib/useless; if [ ! -f /var/lib/useless/config.json ]; then useless --home /var/lib/useless --trusted /usr/lib/useless/trusted init; fi; useless --home /var/lib/useless boot'
ExecStart=/usr/local/bin/useless --home /var/lib/useless owner
TimeoutStartSec=900
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
EOF

chroot "$ROOTFS" systemctl enable useless-owner.service
chroot "$ROOTFS" systemctl enable useless-console.service
chroot "$ROOTFS" systemctl enable useless-web.service
chroot "$ROOTFS" systemctl mask getty@tty1.service
echo useless-os > "$ROOTFS/etc/hostname"
printf 'useless-os\n' > "$ROOTFS/etc/hostname"
cat > "$ROOTFS/etc/hosts" <<'EOF'
127.0.0.1 localhost
127.0.1.1 useless-os
EOF

chroot "$ROOTFS" update-initramfs -u -k all
if [ -d "$APT_CACHE" ]; then
  umount "$ROOTFS/var/cache/apt/archives" || true
fi
chroot "$ROOTFS" apt-get clean
rm -rf "$ROOTFS/var/lib/apt/lists/"* "$ROOTFS/var/cache/apt/archives/"*

KERNEL=$(basename "$ROOTFS"/boot/vmlinuz-*)
INITRD=$(basename "$ROOTFS"/boot/initrd.img-*)
cp "$ROOTFS/boot/$KERNEL" "$ISO/live/vmlinuz"
cp "$ROOTFS/boot/$INITRD" "$ISO/live/initrd.img"

cleanup
trap - EXIT

mksquashfs "$ROOTFS" "$ISO/live/filesystem.squashfs" -comp xz -noappend

cat > "$ISO/boot/grub/grub.cfg" <<'EOF'
set timeout=3
set default=0
insmod iso9660
insmod part_gpt
insmod part_msdos
search --no-floppy --file --set=root /live/vmlinuz
menuentry "Useless OS" {
  linux /live/vmlinuz boot=live components hostname=useless-os console=tty0 console=ttyAMA0
  initrd /live/initrd.img
}
EOF
if [ "$ARCH" = amd64 ]; then
  sed -i 's/console=ttyAMA0/console=ttyS0/' "$ISO/boot/grub/grub.cfg"
fi

grub-mkstandalone \
  --format="$GRUB_TARGET" \
  --output="$ISO/EFI/BOOT/$EFI_NAME" \
  --locales="" \
  --fonts="" \
  --modules="part_gpt part_msdos iso9660 fat search search_fs_file linux echo normal configfile" \
  "boot/grub/grub.cfg=$ISO/boot/grub/grub.cfg"

mkdir -p /work/efi
dd if=/dev/zero of=/work/efi/efi.img bs=1M count=8
mkfs.vfat /work/efi/efi.img
mmd -i /work/efi/efi.img ::/EFI ::/EFI/BOOT
mcopy -i /work/efi/efi.img "$ISO/EFI/BOOT/$EFI_NAME" ::/EFI/BOOT/"$EFI_NAME"
cp /work/efi/efi.img "$ISO/efi.img"

df -h /out /work
ISO_MB=$(du -sm "$ISO" | awk '{print $1}')
FREE_MB=$(df -Pm /out | awk 'NR==2 {print $4}')
if [ "$FREE_MB" -lt $((ISO_MB + 256)) ]; then
  echo "not enough disk for the ISO: ${FREE_MB}M free, need about $((ISO_MB + 256))M" >&2
  exit 1
fi

xorriso -as mkisofs \
  -r -V USELESS_OS \
  -o "$OUT_ISO" \
  -e efi.img -no-emul-boot \
  -append_partition 2 0xef /work/efi/efi.img \
  -appended_part_as_gpt \
  "$ISO"

rm -f "$ISO/live/filesystem.squashfs"

ROOT_MB=$(du -sm "$ROOTFS" | awk '{print $1}')
DISK_MB=$((ROOT_MB + 1024))
if [ "$DISK_MB" -lt 4096 ]; then
  DISK_MB=4096
fi

df -h /out
FREE_MB=$(df -Pm /out | awk 'NR==2 {print $4}')
if [ "$FREE_MB" -lt $((DISK_MB + 256)) ]; then
  echo "not enough disk for the VM image: ${FREE_MB}M free, need about $((DISK_MB + 256))M" >&2
  exit 1
fi

truncate -s "${DISK_MB}M" "$OUT_IMG"
parted -s "$OUT_IMG" mklabel gpt
parted -s "$OUT_IMG" mkpart ESP fat32 1MiB 101MiB
parted -s "$OUT_IMG" set 1 esp on
parted -s "$OUT_IMG" mkpart root ext4 101MiB 100%

LOOP=$(losetup --show -fP "$OUT_IMG")
kpartx -avs "$LOOP" >/dev/null
PART=/dev/mapper/$(basename "$LOOP")
mkfs.vfat "${PART}p1"
mkfs.ext4 -F "${PART}p2"
mkdir -p /work/disk
mount "${PART}p2" /work/disk
cp -a "$ROOTFS"/. /work/disk/
mkdir -p /work/disk/boot/efi
mount "${PART}p1" /work/disk/boot/efi
if [ "$ARCH" = amd64 ]; then
  ROOTDEV=/dev/vda2
else
  ROOTDEV=/dev/vda2
fi
cat > /work/disk/etc/fstab <<EOF
$ROOTDEV / ext4 defaults 0 1
/dev/vda1 /boot/efi vfat defaults 0 2
EOF

mount -t proc proc /work/disk/proc
mount -t sysfs sysfs /work/disk/sys
mount --bind /dev /work/disk/dev
chroot /work/disk grub-install --target="$GRUB_TARGET" --efi-directory=/boot/efi --boot-directory=/boot --removable --no-nvram
if [ "$ARCH" = amd64 ]; then
  CONSOLE=ttyS0
else
  CONSOLE=ttyAMA0
fi
cat > /work/disk/boot/grub/grub.cfg <<EOF
set timeout=3
set default=0
menuentry "Useless OS" {
  linux /boot/$KERNEL root=/dev/vda2 rw console=tty0 console=$CONSOLE
  initrd /boot/$INITRD
}
EOF
umount /work/disk/dev /work/disk/sys /work/disk/proc /work/disk/boot/efi /work/disk
kpartx -d "$LOOP" || true
losetup -d "$LOOP"

sha256sum "$OUT_ISO" "$OUT_IMG" | tee /out/SHA256SUMS
ls -lh "$OUT_ISO" "$OUT_IMG"
