#!/bin/bash
set -euo pipefail

ROOTFS=/work/rootfs
if [ "${USELESS_CORE:-0}" = 1 ]; then
  OUT_IMG=/out/useless-os-core-pi-arm64.img
else
  OUT_IMG=/out/useless-os-pi-arm64.img
fi
MODEL_HASH=3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597

export DEBIAN_FRONTEND=noninteractive

rm -rf "$ROOTFS"
mkdir -p "$ROOTFS" /out

DEB_CACHE="/out/debootstrap-cache-pi"
mkdir -p "$DEB_CACHE"
debootstrap --cache-dir="$DEB_CACHE" --arch=arm64 --variant=minbase trixie "$ROOTFS" http://deb.debian.org/debian

mount -t proc proc "$ROOTFS/proc"
mount -t sysfs sysfs "$ROOTFS/sys"
mount --bind /dev "$ROOTFS/dev"
mount --bind /dev/pts "$ROOTFS/dev/pts"

APT_CACHE="/out/apt-archives-pi"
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
deb http://deb.debian.org/debian trixie main contrib non-free-firmware
deb http://deb.debian.org/debian-security trixie-security main contrib non-free-firmware
EOF

chroot "$ROOTFS" apt-get update
chroot "$ROOTFS" apt-get install -y --no-install-recommends \
  linux-image-arm64 systemd-sysv dbus ca-certificates curl ffmpeg libgomp1 chromium xdg-utils alsa-utils espeak-ng network-manager python3 nodejs apt kmod \
  initramfs-tools dosfstools raspi-firmware passwd sudo

install -d "$ROOTFS/usr/lib/useless/bin" \
  "$ROOTFS/usr/lib/useless/trusted/models" \
  "$ROOTFS/usr/lib/useless/trusted/skills" \
  "$ROOTFS/var/lib/useless" \
  "$ROOTFS/usr/local/bin" \
  "$ROOTFS/boot/firmware"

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
cat > "$ROOTFS/etc/hosts" <<'EOF'
127.0.0.1 localhost
127.0.1.1 useless-os
EOF

if [ -d "$ROOTFS/usr/lib/raspi-firmware" ]; then
  cp -a "$ROOTFS/usr/lib/raspi-firmware/." "$ROOTFS/boot/firmware/"
elif [ -d "$ROOTFS/boot" ]; then
  cp -a "$ROOTFS/boot/." "$ROOTFS/boot/firmware/" || true
fi

chroot "$ROOTFS" update-initramfs -u -k all || true

KERNEL=$(basename "$ROOTFS"/boot/vmlinuz-* 2>/dev/null || true)
INITRD=$(basename "$ROOTFS"/boot/initrd.img-* 2>/dev/null || true)
if [ -n "$KERNEL" ]; then
  cp "$ROOTFS/boot/$KERNEL" "$ROOTFS/boot/firmware/kernel8.img"
  cp "$ROOTFS/boot/$KERNEL" "$ROOTFS/boot/firmware/$KERNEL"
fi
if [ -n "$INITRD" ]; then
  cp "$ROOTFS/boot/$INITRD" "$ROOTFS/boot/firmware/initrd.img"
  cp "$ROOTFS/boot/$INITRD" "$ROOTFS/boot/firmware/$INITRD"
fi

write_pi_boot() {
  dest="$1"
  cat > "$dest/config.txt" <<'EOF'
arm_64bit=1
enable_uart=1
kernel=kernel8.img
initramfs initrd.img followkernel
EOF
  cat > "$dest/cmdline.txt" <<'EOF'
console=serial0,115200 console=tty1 root=/dev/mmcblk0p2 rootfstype=ext4 fsck.repair=yes rootwait
EOF
}

write_pi_boot "$ROOTFS/boot/firmware"

cleanup
trap - EXIT

ROOT_MB=$(du -sm "$ROOTFS" | awk '{print $1}')
DISK_MB=$((ROOT_MB + 1280))
if [ "$DISK_MB" -lt 4096 ]; then
  DISK_MB=4096
fi

truncate -s "${DISK_MB}M" "$OUT_IMG"
parted -s "$OUT_IMG" mklabel msdos
parted -s "$OUT_IMG" mkpart primary fat32 1MiB 257MiB
parted -s "$OUT_IMG" set 1 boot on
parted -s "$OUT_IMG" mkpart primary ext4 257MiB 100%

LOOP=$(losetup --show -fP "$OUT_IMG")
kpartx -avs "$LOOP" >/dev/null
PART=/dev/mapper/$(basename "$LOOP")
sleep 1
mkfs.vfat "${PART}p1"
mkfs.ext4 -F "${PART}p2"
mkdir -p /work/pi-boot /work/pi-root
mount "${PART}p1" /work/pi-boot
mount "${PART}p2" /work/pi-root
cp -a "$ROOTFS"/. /work/pi-root/
cp -a "$ROOTFS"/boot/firmware/. /work/pi-boot/
write_pi_boot /work/pi-boot
cat > /work/pi-root/etc/fstab <<'EOF'
/dev/mmcblk0p2 / ext4 defaults 0 1
/dev/mmcblk0p1 /boot/firmware vfat defaults 0 2
EOF
umount /work/pi-boot /work/pi-root
kpartx -d "$LOOP" || true
losetup -d "$LOOP"

sha256sum "$OUT_IMG" | tee /out/SHA256SUMS.pi
ls -lh "$OUT_IMG"
