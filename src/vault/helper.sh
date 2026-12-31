#!/bin/sh
# Made by `mandor vault install`. The only part of Mandor that runs as root, through sudo.
# It takes no paths, only: create, open, or close, for the user who called sudo.
set -eu
umask 077
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH

user=${SUDO_USER:-}
case "$user" in
  "" | root | *[!a-z0-9_-]*) echo "the vault only works through sudo, for a normal user" >&2; exit 1 ;;
esac
# Only root can change these, so nobody can swap them for something else.
store=/var/lib/mandor-vault
image=$store/$user.img
name=mandor-vault-$user
dir=/vault/$user

# A service that started while the vault was open has its own copy of the mount. WSL does not take
# it away with ours, and the key stays in memory as long as one is left.
detach() {
  for info in /proc/[0-9]*/mountinfo; do
    if grep -qs " /dev/mapper/$name " "$info"; then
      # Never run a program from there (nsenter, or umount without -i): its owner may have put
      # another one in its place.
      umount -i -c -N "${info%mountinfo}ns/mnt" "$dir" 2>/dev/null || true
    fi
  done
}

forget() {
  if [ ! -e "/dev/mapper/$name" ]; then return; fi
  detach
  cryptsetup close "$name" && return
  echo "These programs still hold the vault, so its key is still in memory:" >&2
  for info in /proc/[0-9]*/mountinfo; do
    if grep -qs " /dev/mapper/$name " "$info"; then
      echo "  $(tr -cd '[:alnum:]._-' <"${info%mountinfo}comm")" >&2
    fi
  done
  return 1
}

unlock() {
  # Not mounted, so this key was left behind, for example when WSL was switched off. Ask again.
  forget
  cryptsetup open --type luks2 --allow-discards "$image" "$name"
}

mounted() {
  mountpoint -q "$dir"
}

attach() {
  mkdir -p "$dir"
  chmod 755 /vault
  mounted || mount -t ext4 -o nosuid,nodev,noatime,discard "/dev/mapper/$name" "$dir"
}

case "${1:-}" in
  create)
    [ ! -e "$image" ] || { echo "there is already a vault" >&2; exit 1; }
    mkdir -p "$store"
    chmod 755 "$store"
    # Nothing half-made stays behind.
    trap 'umount "$dir" 2>/dev/null; cryptsetup close "$name" 2>/dev/null; rm -f "$image.new" "$image"' EXIT
    # Takes only the space that is used.
    truncate -s 100G "$image.new"
    cryptsetup luksFormat -q --verify-passphrase --type luks2 "$image.new"
    echo "Type it once more, to open the vault for the first time."
    cryptsetup open --type luks2 --allow-discards "$image.new" "$name"
    mkfs.ext4 -q -m 0 "/dev/mapper/$name"
    mv "$image.new" "$image"
    attach
    chown "$user:" "$dir"
    chmod 700 "$dir"
    trap - EXIT
    ;;
  open)
    mounted && exit 0
    unlock
    # After a power cut. 1 means that it was repaired.
    fsck.ext4 -p "/dev/mapper/$name" >/dev/null || [ $? -le 1 ] || {
      echo "the vault is damaged, run fsck.ext4 on /dev/mapper/$name" >&2
      exit 1
    }
    attach
    ;;
  close)
    if mounted; then umount "$dir"; fi
    forget
    ;;
  *) echo "usage: create, open, or close" >&2; exit 1 ;;
esac
