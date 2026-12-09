# Contributing to CachyBoost-RS

Contributions, bug reports, and hardware telemetry fixes are welcome!

## Development Prerequisites

- Linux (CachyOS, Arch Linux, or any modern Wayland/X11 distro) **or** Windows 10/11 (x64 MSVC)
- Rust toolchain (`1.78+`, `cargo`, `clippy`, `rustfmt`)
- System TrueType font (`ttf-opensans` / `ttf-dejavu` on Linux; Segoe UI is built into Windows)

## Local Build & Verification

```bash
# Format check
cargo fmt --check

# Lints (must pass with zero warnings)
cargo clippy --all-targets -- -D warnings

# Run unit & security tests
cargo test --release

# Build optimized release binary
cargo build --release
```

## Design & Security Guidelines

- Keep direct crate dependencies minimal (no Qt, GTK, Electron, WebView, or heavy OpenGL/Vulkan stacks).
- Never shell out via `sh -c`; always resolve binaries via `security::resolve_trusted_bin` and run with `security::run_cmd_timeout`.
- Never write temporary files to predictable `/tmp` paths; use `security::secure_cache_dir` + `security::create_private_file` or `security::write_private_file_atomic`.
- Keep all system/AUR/display integrations strictly on-demand (0% background polling overhead).
