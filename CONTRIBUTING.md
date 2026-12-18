# Contributing to Porter

Thanks for helping out. Bug reports, fixes and new ideas are all welcome.

## Before you start

- **Bugs:** open an issue with the bug report template. Include `porter version`, the role (server or client) and the output of `porter logs`.
- **Features:** open an issue first and describe the problem you want to solve. A short talk up front saves you from writing a pull request that can't be merged.
- **Security problems:** don't open an issue. Follow [SECURITY.md](SECURITY.md).

## Building and testing

Porter runs on Linux only for now. You need a recent stable Rust.

```sh
cargo build --release
cargo test
cargo clippy --all-targets
```

`cargo test` also runs `tests/flow.rs`, which starts a real server and client on your machine. All three commands must pass before a pull request is merged.

## How the code is written

Porter puts latency first, and the rules below come from that:

- **Few dependencies.** Porter uses tokio, serde, serde_json, hmac, sha2, getrandom and ed25519-compact. A new crate needs a good reason, so explain it in the issue before you add one. Web frameworks, TLS libraries and proxy frameworks don't belong in the data path.
- **No comments or doc comments in code.** Pick names that say what a thing does.
- **Small files.** One concern per file. Split a file once it passes about 300 lines.
- **No new CLI library.** Commands are a hand-written switch in `src/cli/mod.rs`. The help text for each command lives in `src/cli/help/<command>.txt`.
- **Clear errors.** Every error message says what went wrong and which command fixes it.
- **Old and new versions must talk to each other.** New fields in wire messages are optional. Never add a new message type without first checking the version on the other side, since an unknown message ends the session.
- **Facts only.** Don't guess Minecraft ports, packets or mod settings. If you can't check something, leave it out.

## Pull requests

- Work from `main` in your fork and keep each pull request about one change.
- Write a commit message that says what changed and why.
- Fill in the template: what changed, and how you tested it. If you tested with a real Minecraft client, Bedrock or a voice chat mod, mention it.
- If you change a command, update its help file and the README in the same pull request.

## License

Porter is licensed under Apache 2.0. Anything you contribute is released under the same license, as section 5 of the [LICENSE](LICENSE) says.

## Conduct

Everyone who takes part follows the [code of conduct](CODE_OF_CONDUCT.md).
