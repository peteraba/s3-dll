# s3dll

A 32-bit Windows DLL for Visual FoxPro 9 that uploads, lists, downloads and deletes documents (with descriptions) in S3 or R2.
Usage for VFP developers: [vfp/USAGE.md](vfp/USAGE.md) (this file is for building the DLL). Terms: [GLOSSARY.md](GLOSSARY.md). Decisions: [docs/adr](docs/adr).

Needs Docker and Rust. Everything Windows-side runs in Docker (cross-compile with `cargo-xwin`, tests under Wine).

| Command | Does |
|---|---|
| `make ci` | lint + tests + Wine end-to-end test |
| `make test` | unit and integration tests against a local S3 fake (RustFS, started on port 9000) |
| `make e2e` | builds `s3dll.dll` and calls its exports under 32-bit Wine |
| `make dist` | puts `s3dll.dll`, `s3dll.prg` and the VFP README in `dist/` |
# s3-dll
