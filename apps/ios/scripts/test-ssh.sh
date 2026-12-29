#!/bin/sh
# Essaie le tunnel SSH de l'iPhone face à un vrai sshd et au vrai agent publié, installé dans un home jetable.
# À lancer en root dans un conteneur ou un chroot jetable, jamais sur une machine partagée. Il faut swift, openssh-server,
# curl, git et node. L'agent y est installé comme sur un vrai serveur, sans systemd.
set -eu
[ -n "${MERJA_JETABLE:-}" ] || { echo "Posez MERJA_JETABLE=1 pour confirmer que cette machine est jetable" >&2; exit 2; }
cd "$(dirname "$0")/../MerjaSSH"
lab="$(mktemp -d)"
user=merja-essai
trap 'kill $(cat "$lab"/*.pid 2>/dev/null) 2>/dev/null || true; pkill -u "$user" 2>/dev/null || true; userdel -r "$user" 2>/dev/null || true; rm -rf "$lab"' EXIT
useradd -m -s /bin/sh "$user"
MERJA_SSH_PASSWORD="$(head -c 12 /dev/urandom | base64)"
echo "$user:$MERJA_SSH_PASSWORD" | chpasswd

ssh-keygen -q -t ed25519 -N '' -f "$lab/host"
# La clé de l'essai : 32 octets, et sa forme OpenSSH tirée par node.
MERJA_SSH_SEED="$(head -c 32 /dev/urandom | base64)"
line="$(node -e '
  const { createPrivateKey, createPublicKey } = require("node:crypto");
  const der = Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.from(process.argv[1], "base64")]);
  const raw = createPublicKey(createPrivateKey({ key: der, format: "der", type: "pkcs8" })).export({ format: "der", type: "spki" }).subarray(-32);
  const part = (data) => { const size = Buffer.alloc(4); size.writeUInt32BE(data.length); return Buffer.concat([size, data]); };
  console.log("ssh-ed25519 " + Buffer.concat([part(Buffer.from("ssh-ed25519")), part(raw)]).toString("base64") + " essai");
' "$MERJA_SSH_SEED")"
home="$(getent passwd "$user" | cut -d: -f6)"
install -d -m 700 -o "$user" "$home/.ssh"
# Sans retour à la ligne final, comme un fichier modifié à la main.
printf %s "$line" > "$home/.ssh/authorized_keys"
chown "$user" "$home/.ssh/authorized_keys"; chmod 600 "$home/.ssh/authorized_keys"

mkdir -p /run/sshd
MERJA_SSH_PORT=22022
MERJA_STRICT_PORT=22023
serve() { # port, puis ses réglages
  port="$1"; shift
  "$(command -v sshd)" -f /dev/null -h "$lab/host" -p "$port" -E "$lab/sshd.log" -o ListenAddress=127.0.0.1 \
    -o KbdInteractiveAuthentication=no -o UsePAM=no -o MaxStartups=50 -o PidFile="$lab/sshd-$port.pid" "$@" || { cat "$lab/sshd.log" >&2; exit 1; }
}
serve "$MERJA_SSH_PORT" -o PasswordAuthentication=no
serve "$MERJA_STRICT_PORT" -o PasswordAuthentication=yes -o AllowTcpForwarding=no
# Rend ce qu'on lui envoie, pour vérifier qu'un gros volume arrive intact.
node -e 'require("node:http").createServer((q, r) => q.pipe(r)).listen(22080, "127.0.0.1")' & echo $! > "$lab/echo.pid"
export MERJA_STRICT_PORT MERJA_SSH_PASSWORD MERJA_SSH_PORT MERJA_SSH_SEED MERJA_SSH_USER="$user" MERJA_ECHO_PORT=22080
MERJA_SSH_PRINT="$(ssh-keygen -lf "$lab/host.pub" | cut -d' ' -f2)"
export MERJA_SSH_PRINT
swift test "$@" || { status=$?; tail -30 "$lab/sshd.log"; exit "$status"; }
