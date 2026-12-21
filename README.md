# rf-nav-sound
Windows 7 style folder navigation sound for rustyfiles. Event driven, no dependencies.
Build: `cargo build --release`. Options: `--exe rustyfiles.exe`, `--wav "path.wav"`.
Release: push a tag like `v0.1.0`; the workflow publishes the exe and its SHA-256.
`addons-entry.template.json` follows the schema of rustyfiles' addons.json (id, name,
version, license, source, files.x64.{url,sha256,size}).
