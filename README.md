<p align="center">
  <img src="assets/porter-icon.png" alt="Porter" width="128">
</p>

<p align="center">
  A self-hosted reverse proxy for Minecraft servers.
</p>

---

It is a ready-to-use infrastructure that allows you to easily set up a reverse proxy infrastructure within your own ecosystem. You can install it on a VPS or any device with a public IP address and set it up on your local device to create a bridge between them.

- **server** runs on the VPS
- **client** runs next to Minecraft. Your own local device.

## Install

Run this command on your VPS:

```sh
curl -fsSL https://mineshire.com/p/install.sh | sudo sh -s -- --server
```

Run this command on the device that runs your Minecraft server:

```sh
curl -fsSL https://mineshire.com/p/install.sh | sudo sh -s -- --client
```

If you do not add `--server` or `--client`, the installer asks you which one you want. It downloads the correct build for your processor, verifies its SHA-256, installs it to `/usr/local/bin/porter` and starts the `porter` systemd service. If ufw or firewalld is active on the server, it can open the required ports for you. If your provider has its own firewall in its panel, you need to open the ports there yourself.

You can install a specific version with `PORTER_VERSION`, for example `PORTER_VERSION=P26.1212.1`. Running the installer again on a device that already has Porter replaces only the program and keeps your settings, tokens and tunnels. If the newest version is already installed, it changes nothing.

The account that ran the installer with `sudo` can use every `porter` command except `uninstall` without `sudo`, right away. To let another account use Porter, run `sudo usermod -aG porter <name>`; it works after that account logs in again.

## Quick start

**1. Create a token on the server**

```sh
porter token new home
```

**2. Connect the client to the server**

```sh
porter connect your-vps.example.com --token <token>
```

If you do not write a port, 7835 is used.

**3. Add a tunnel on the client**

```sh
porter add java play.example.com
```

Point `play.example.com` to your VPS in your DNS settings, and players can join with that address. Traffic goes to `127.0.0.1:25565` by default. You can change it with `--to`.

Bedrock and voice chat are added in the same way:

```sh
porter add bedrock 19132
porter add udp 24454 --name voice
```

The UDP ports of Bedrock and `add udp` tunnels must also be open in the firewall of your VPS.

**4. Check the connection**

```sh
porter status
```

## Commands

Commands that work on both sides:

| Command | What it does |
|---|---|
| `porter init server\|client [--force]` | Set this machine up as the server or a client |
| `porter status` | Show the connection, tunnels and players |
| `porter logs [--follow]` | Show Porter's log |
| `porter uninstall [--keep-settings]` | Remove Porter and its settings, tokens and tunnels after asking `[y/N]`; `--keep-settings` keeps them |
| `porter run` | Run in the foreground (systemd does this) |
| `porter version` | Show the version |
| `porter help` | Show help |

Commands that work only on the server:

| Command | What it does |
|---|---|
| `porter token new <name>` | Make a token for a client machine |
| `porter token list` | Show tokens and which clients are online |
| `porter token revoke <name>` | Delete a token and disconnect its client |
| `porter clients` | Show connected clients, their ping, tunnels and players |
| `porter protect [off\|low\|medium\|high]` | Show or change the protection level |
| `porter block <ip>` | Block an IP address |
| `porter unblock <ip>` | Remove a block, including an automatic one |
| `porter blocks` | List blocked addresses |

Commands that work only on the client:

| Command | What it does |
|---|---|
| `porter connect <address> --token <token>` | Link this machine to a Porter server |
| `porter add java <hostname> [--to <address>] [--name <name>] [--limit <speed>] [--proxy-protocol]` | Send Java players who join at `<hostname>` to a server here; `*.example.com` catches every name under it |
| `porter add bedrock <port> [--to <address>] [--name <name>]` | Send Bedrock players on UDP `<port>` to a server here |
| `porter add udp <port> [--to <address>] [--name <name>]` | Forward a UDP port, such as voice chat |
| `porter remove <name>` | Remove a tunnel |
| `porter tunnels` | List tunnels with players, traffic and speed limits |
| `porter motd on\|off <tunnel>` | Turn a Java tunnel's offline message on or off |
| `porter limit <tunnel> <speed>\|off` | Limit a tunnel's speed, like `20mbit` |

Settings are stored in `/etc/porter/porter.json`.

### Protection

The server limits how many connections one IP address may open. `porter protect` shows the level, `porter protect high` changes it:

| Level | New connections per IP in 10 s | Open at once | Handshake time | Block |
|---|---|---|---|---|
| `off` | no limit | no limit | 5 s | none |
| `low` | 40 | 30 | 10 s | 5 minutes |
| `medium` (default) | 15 | 10 | 5 s | 15 minutes |
| `high` | 6 | 4 | 3 s | 60 minutes |

An address that opens more connections than allowed is blocked for the time in the last column. The limits count Java connections and new UDP flows. Players who share one address, such as on a school network, may hit `high`. `porter unblock <ip>` lifts any block early.

### Offline message

`porter motd on <tunnel>` writes `/etc/porter/motd/<tunnel>/motd.json` on the client. While the client is disconnected or the Minecraft server is stopped, players see this message in their server list, and players who join are told the server is offline. Add a 64x64 `icon.png` next to it for a server icon. Edits go live within 10 seconds.

```json
{
  "description": { "text": "This server is offline.\nTry again later.", "color": "gray" },
  "version": "Offline",
  "maxPlayers": 0
}
```

### Speed limits

`porter limit <tunnel> 20mbit` caps a tunnel's speed in each direction, shared by all of its players. Speeds are written as `kbit`, `mbit` or `gbit` (bits per second) or `kb`, `mb` or `gb` (bytes per second). Java traffic waits; UDP packets over the limit are dropped.

### About `--proxy-protocol`

This flag adds a PROXY protocol v2 header to every Java connection, so your Minecraft server receives the real IP address of each player. Your Minecraft server, or the proxy in front of it, must be configured to accept this header. Otherwise players cannot join.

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
