# Contributing to QuotaLeaf

Thanks for your interest in QuotaLeaf — a Windows 10/11 x64 system-tray
quota widget (Rust + Win32, MIT) that shows remaining quota and reset
countdowns for AI coding tools such as Codex, Antigravity, Claude Code,
Gemini CLI, Copilot, and Cursor.

## Reporting bugs

Please open an issue with the bug-report template. Include your Windows
version, the QuotaLeaf version, which service/account type is affected, and
what you expected vs. what happened. **Never paste tokens, `auth.json`
contents, or other credentials into an issue** — redact account identifiers
from screenshots.

## Suggesting features

Use the feature-request template and describe the workflow you are trying to
support, not just the UI change you have in mind.

## Building from source

You need a stable Rust toolchain on Windows:

```bat
cargo test --release --locked
cargo build --release --locked
```

or simply run `build.cmd`. The result is a single unsigned
`QuotaLeaf.exe`. Note the legacy C# sources (`Leaf.cs`, `Sources.cs`) are
kept for reference only and are not part of the Rust build.

## Pull requests

- Keep changes focused; one fix or feature per PR.
- Run `cargo test --release --locked` before submitting.
- QuotaLeaf reads local client credentials only to query quota; PRs must not
  add telemetry, uploads, or new network endpoints beyond the official
  service APIs already used.
- UI text is primarily Chinese; English contributions to docs are welcome.

## License

By contributing you agree that your contributions are licensed under the
MIT License.
