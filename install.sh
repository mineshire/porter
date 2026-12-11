#!/bin/sh
set -eu

DIR="/usr/local/lib/porter"
BIN="$DIR/porter"
LINK="/usr/local/bin/porter"
UNIT="/etc/systemd/system/porter.service"
CONFIG="/etc/porter/porter.json"

say() { printf '%s\n' "$*"; }
fail() { printf 'porter: %s\n' "$*" >&2; exit 1; }

role=""
for arg in "$@"; do
  case "$arg" in
    --server) role=server ;;
    --client) role=client ;;
    *) fail "unknown option $arg (use --server or --client)" ;;
  esac
done

[ "$(uname -s)" = "Linux" ] || fail "this installer is for Linux"
[ "$(id -u)" -eq 0 ] || fail "run it as root: curl -fsSL https://mineshire.com/p/install.sh | sudo sh -s -- --server"
command -v systemctl >/dev/null 2>&1 || fail "systemd is required"
command -v sha256sum >/dev/null 2>&1 || fail "sha256sum is required"

case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) fail "unsupported processor: $(uname -m)" ;;
esac

current=""
if [ -f "$CONFIG" ]; then
  current="$(sed -n 's/.*"role" *: *"\([a-z]*\)".*/\1/p' "$CONFIG" | head -n 1)"
fi
if [ -n "$current" ]; then
  if [ -n "$role" ] && [ "$role" != "$current" ]; then
    fail "this machine is already the Porter $current; to switch roles remove it first with: sudo porter uninstall"
  fi
  role=keep
fi
if [ -z "$role" ] && [ -r /dev/tty ]; then
  printf 'Install Porter as the server or a client? [server/client] '
  read -r role </dev/tty || true
fi
case "$role" in
  server | client | keep) ;;
  *) fail "choose a role: --server (the machine players connect to) or --client (the machine running Minecraft)" ;;
esac

version="${PORTER_VERSION:-latest}"
version="${version#P}"
if [ "$version" = latest ]; then
  base="https://cargo.mineshire.com/porter"
else
  base="https://cargo.mineshire.com/porter/P$version"
fi
file="porter-linux-$arch"

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    fail "curl or wget is required"
  fi
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

case "$0" in
  install.sh | */install.sh)
    if [ -z "${PORTER_FILE:-}" ] && [ -f "./$file" ]; then
      PORTER_FILE="./$file"
    fi
    ;;
esac
installed=""
if [ "$role" = keep ] && [ -x "$BIN" ] && [ "$(readlink "$LINK" 2>/dev/null)" = "$BIN" ]; then
  installed="$("$BIN" version 2>/dev/null | cut -d ' ' -f 2)"
fi
wanted=""
if [ -n "$installed" ] && [ -z "${PORTER_FILE:-}" ]; then
  if [ "$version" != latest ]; then
    wanted="$version"
  elif fetch "$base/latest.json" "$tmp/latest.json"; then
    wanted="$(sed -n 's/.*"version" *: *"\([^"]*\)".*/\1/p' "$tmp/latest.json" | head -n 1)"
  fi
fi
uptodate=no
if [ -n "$wanted" ] && [ "$installed" = "P$wanted" ]; then
  uptodate=yes
fi

if [ "$uptodate" = yes ]; then
  :
elif [ -n "${PORTER_FILE:-}" ]; then
  [ -f "$PORTER_FILE" ] || fail "PORTER_FILE does not exist: $PORTER_FILE"
  say "Using $PORTER_FILE..."
  cp "$PORTER_FILE" "$tmp/porter"
else
  say "Downloading Porter for $arch..."
  fetch "$base/$file" "$tmp/porter" || fail "download failed: $base/$file"
  fetch "$base/$file.sha256" "$tmp/porter.sha256" || fail "download failed: $base/$file.sha256"
  expected="$(cut -d ' ' -f 1 <"$tmp/porter.sha256")"
  actual="$(sha256sum "$tmp/porter" | cut -d ' ' -f 1)"
  [ "$expected" = "$actual" ] || fail "the download is damaged (checksum mismatch), try again"
fi
if [ "$uptodate" = no ]; then
  chmod 0755 "$tmp/porter"
  "$tmp/porter" version >/dev/null 2>&1 || fail "this Porter build does not run on this machine ($arch)"
  mkdir -p "$DIR"
  install -m 0755 "$tmp/porter" "$BIN.new"
  mv -f "$BIN.new" "$BIN"
  ln -sfn "$BIN" "$LINK"
fi

if [ "$role" != keep ]; then
  "$BIN" init "$role"
fi

if ! getent group porter >/dev/null 2>&1; then
  groupadd --system porter 2>/dev/null || addgroup --system porter >/dev/null 2>&1 || fail "can't create the porter group"
fi
CONFIG_DIR="$(dirname "$CONFIG")"
chown root:porter "$CONFIG_DIR"
chmod 2770 "$CONFIG_DIR"
for settings in "$CONFIG_DIR"/*; do
  [ -f "$settings" ] || continue
  chgrp porter "$settings"
  chmod 0660 "$settings"
done
member="${SUDO_USER:-}"
joined=no
if [ -n "$member" ] && [ "$member" != root ]; then
  if id -nG "$member" | tr ' ' '\n' | grep -qx porter; then
    joined=already
  else
    usermod -aG porter "$member" 2>/dev/null || adduser "$member" porter >/dev/null 2>&1 || fail "can't add $member to the porter group"
    joined=yes
  fi
  if getent group systemd-journal >/dev/null 2>&1 && ! id -nG "$member" | tr ' ' '\n' | grep -qxE 'systemd-journal|adm|wheel'; then
    usermod -aG systemd-journal "$member" 2>/dev/null || true
  fi
fi

cat >"$UNIT" <<'EOF'
[Unit]
Description=Porter, a reverse proxy for Minecraft servers
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/lib/porter/porter run
Restart=always
RestartSec=2
RuntimeDirectory=porter
LimitNOFILE=65535
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/usr/local/lib/porter
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF

ask() {
  [ -r /dev/tty ] || return 1
  printf '%s [Y/n] ' "$1"
  read -r answer </dev/tty || return 1
  case "$answer" in
    "" | y | Y | yes | Yes) return 0 ;;
    *) return 1 ;;
  esac
}

firewall=none
if [ "$role" = server ]; then
  if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q "Status: active"; then
    if ask "ufw is on. Open 7835/tcp, 7835/udp and 25565/tcp for Porter?"; then
      ufw allow 7835/tcp >/dev/null && ufw allow 7835/udp >/dev/null && ufw allow 25565/tcp >/dev/null
      firewall=opened
    else
      firewall=closed
    fi
  elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
    if ask "firewalld is on. Open 7835/tcp, 7835/udp and 25565/tcp for Porter?"; then
      firewall-cmd --permanent --add-port=7835/tcp --add-port=7835/udp --add-port=25565/tcp >/dev/null
      firewall-cmd --reload >/dev/null
      firewall=opened
    else
      firewall=closed
    fi
  fi
fi

systemctl daemon-reload
systemctl enable porter >/dev/null 2>&1
if [ "$uptodate" = yes ]; then
  systemctl start porter
else
  systemctl restart porter
fi

case "$role" in
  server)
    say ""
    say "Porter server $("$BIN" version | cut -d ' ' -f 2) is running."
    case "$firewall" in
      opened) say "Opened 7835 TCP and UDP and 25565 TCP in this machine's firewall." ;;
      closed) say "The firewall was left as it is. Porter needs 7835 TCP and UDP and 25565 TCP open." ;;
      none) say "Porter needs 7835 TCP and UDP (clients) and 25565 TCP (Java players) open." ;;
    esac
    say "If your provider has a firewall in its panel, open them there too."
    say "Bedrock tunnels need their own UDP port opened as well."
    say "Next, make a token for each client machine: porter token new <name>"
    ;;
  client)
    say ""
    say "Porter client $("$BIN" version | cut -d ' ' -f 2) is running."
    say "Next, link it to your server: porter connect <server address> --token <token>"
    ;;
  keep)
    now="$("$BIN" version | cut -d ' ' -f 2)"
    if [ "$uptodate" = yes ]; then
      say "Porter $now is already the newest version. Settings, tokens and tunnels are unchanged."
    elif [ -n "$installed" ] && [ "$installed" != "$now" ]; then
      say "Porter is updated from $installed to $now. Settings, tokens and tunnels are kept."
    else
      say "Porter $now is installed. Settings, tokens and tunnels are kept."
    fi
    ;;
esac

if [ "$joined" = yes ]; then
  say ""
  say "$member is now in the porter group, so porter commands work without sudo."
  say "Log out and back in once (or run: newgrp porter) for it to take effect."
fi
