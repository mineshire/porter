# Security policy

## Supported versions

Only the newest release gets security fixes. Porter updates itself when no players are connected, and `porter update` installs the newest release right away. Test builds (`porter PT0.x.y`) are not supported.

## Reporting a vulnerability

Please don't open a public issue for a security problem. Report it privately on GitHub instead: [Report a vulnerability](https://github.com/mineshire/porter/security/advisories/new).

A useful report has:

- the Porter version (`porter version`) and the role, server or client
- what an attacker can do, and what they need first (network access, a token, a local account)
- steps or a small script that reproduce it
- any logs that show it (`porter logs`), with tokens and addresses removed

You'll get an answer within 7 days. Once there's a fix, it ships in a new release, and the advisory is published after that release is out. If you'd like credit in the advisory, say so in the report.

## What counts

These are in scope:

- getting past the token check on the control port (7835), or connecting a client without a valid token
- routing a player to a tunnel that belongs to another client
- getting past protection levels, IP blocks or speed limits
- making Porter install an update that isn't signed with Porter's release key
- the installer (`install.sh`) or the systemd unit giving more access than it needs
- crashing a Porter server from the network with a few packets

These are not:

- attacks on the Minecraft server behind Porter, its plugins or its mods
- a flood that simply uses up the machine's bandwidth
- problems that need root on the machine running Porter
- missing hardening with no attack behind it
