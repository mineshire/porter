<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/porter-dark.svg">
    <img src="assets/porter-light.svg" alt="Porter" width="360">
  </picture>
</p>

<p align="center">
  A self-hosted reverse proxy for Minecraft servers.
</p>

---

Got a Minecraft server at home, on a Raspberry Pi or an old PC, and a cheap VPS with a public address? Porter joins the two. Players connect to the VPS, and Porter carries their traffic down to your server. Nothing gets opened on your home router.

It's one small Rust binary. You pick its role when you install it.

- **server** runs on the VPS. Players connect here.
- **client** runs next to Minecraft. It dials out to the server and keeps that link open.

## What it handles

- **Java Edition**, routed by the address the player typed. One port 25565 on the VPS can serve several Minecraft servers, each behind its own hostname.
- **Bedrock Edition**, routed by UDP port.
- **Other UDP traffic**, such as Simple Voice Chat (24454) or Plasmo Voice.
- **PROXY protocol v2** for Java tunnels, so your server sees each player's real IP instead of Porter's.

The client keeps a few data connections open ahead of time, so a joining player doesn't wait on an extra round trip. Every player gets their own TCP stream with `TCP_NODELAY` on.

## Requirements

- Linux on x86_64 or arm64 (aarch64), with systemd
- root access on both machines
- on the VPS: ports 7835 TCP and UDP (for clients) and 25565 TCP (for Java players) reachable from outside

Windows isn't supported yet.

## Install

Run this on the VPS:

```sh
curl -fsSL https://raw.githubusercontent.com/mineshire/porter/main/install.sh | sudo sh -s -- --server
```

And this on the machine running Minecraft:

```sh
curl -fsSL https://raw.githubusercontent.com/mineshire/porter/main/install.sh | sudo sh -s -- --client
```

Leave out `--server` or `--client` and the script just asks. It downloads the right build for your processor, checks its SHA-256, installs it to `/usr/local/bin/porter` and starts a `porter` systemd service. If ufw or firewalld is active on the server, it offers to open the ports for you. Your provider's own firewall (the one in their web panel) still needs those ports opened by hand.

To pin a version, set `PORTER_VERSION`, for example `PORTER_VERSION=P26.1212.1`. Running the installer again on a machine that already has Porter updates it and keeps your settings.

## Quick start

**1. Make a token on the server**

```sh
sudo porter token new home
```

**2. Link the client**

```sh
sudo porter connect your-vps.example.com --token <token>
```

The port defaults to 7835.

**3. Add a tunnel on the client**

```sh
sudo porter add java play.example.com
```

Point `play.example.com` at your VPS in DNS and players can join with that address. By default traffic goes to `127.0.0.1:25565`; use `--to` for anything else.

Bedrock and voice chat work the same way:

```sh
sudo porter add bedrock 19132
sudo porter add udp 24454 --name voice
```

UDP ports used by Bedrock and `add udp` tunnels need opening in the VPS firewall too.

**4. Check it**

```sh
porter status
```

## Commands

Available on both roles:

| Command | What it does |
|---|---|
| `porter init server\|client [--force]` | Set this machine up as the server or a client |
| `porter status` | Show the connection, tunnels and players |
| `porter logs [--follow]` | Show Porter's log |
| `porter uninstall [--keep-settings]` | Remove Porter from this machine |
| `porter run` | Run in the foreground (systemd does this) |
| `porter version` | Show the version |
| `porter help` | Show help |

Server only:

| Command | What it does |
|---|---|
| `porter token new <name>` | Make a token for a client machine |
| `porter token list` | Show tokens and which clients are online |
| `porter token revoke <name>` | Delete a token and disconnect its client |
| `porter clients` | Show connected clients, their tunnels and players |

Client only:

| Command | What it does |
|---|---|
| `porter connect <address> --token <token>` | Link this machine to a Porter server |
| `porter add java <hostname> [--to <address>] [--name <name>] [--proxy-protocol]` | Send Java players who join at `<hostname>` to a server here |
| `porter add bedrock <port> [--to <address>] [--name <name>]` | Send Bedrock players on UDP `<port>` to a server here |
| `porter add udp <port> [--to <address>] [--name <name>]` | Forward a UDP port, such as voice chat |
| `porter remove <name>` | Remove a tunnel |
| `porter tunnels` | List tunnels with players and traffic |

Settings live in `/etc/porter/porter.json`.

### About `--proxy-protocol`

With this flag, Porter puts a PROXY protocol v2 header in front of each Java connection. Your Minecraft server (or the proxy in front of it) has to be set to accept that header. If it isn't, players won't be able to join.

## Building from source

```sh
cargo build --release
cargo test
```

Static builds, the same as the release files:

```sh
cargo build --release --target x86_64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo build --release --target aarch64-unknown-linux-musl
```

To install a binary you built yourself, drop it next to `install.sh` as `porter-linux-x86_64` or `porter-linux-aarch64` and run `sudo sh install.sh` in that folder. The script uses the local file instead of downloading one.

## License

Porter is licensed under the [Apache License 2.0](LICENSE).
