# MTunnel

A Windows desktop client for [mtunnel](https://github.com/000hen/mtunnel): host a local TCP/UDP
port behind a shareable token, or connect to someone else's token and get a `localhost` address.

This is a Rust rewrite of the original C# WinUI 3 app,
[mtunnel-winui](https://github.com/000hen/mtunnel-winui), built on
[windows-reactor](https://crates.io/crates/windows-reactor) 0.100. It keeps the same pages,
connection presets, and Microsoft Store identity.

<a href="https://apps.microsoft.com/detail/9NXQZPSGLW0G?referrer=appbadge">
	<img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200"/>
</a>

## Features

- Connect with a token, or create a host for a TCP/UDP port
- Tunnel type negotiation (WireGuard → QUIC → libp2p relay) with tier and fallback reporting
- Connection presets (Stable, Gaming, Low latency, Relay, Compatibility, Custom)
- Live throughput when diagnostic logging is on
- Log viewer with level, channel, and raw filters

## Requirements

- Windows 11
- [Windows App Runtime](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads) 2.4 or newer
- Rust 1.95+ with the MSVC toolchain
- Go (builds `tunnel.exe` from the `mtunnel` submodule)

## Build and run

```powershell
git clone --recurse-submodules <this repository>
cargo run -p mtunnel-reactor
```

`tunnel.exe` is compiled for the Cargo target architecture and placed next to the app executable.

## Microsoft Store package

```powershell
pwsh packaging/build-msix.ps1                        # x64 + x86
pwsh packaging/build-msix.ps1 -Architectures x64     # single architecture
```

The result is `target/msix/MTunnel_<version>.msixupload`, ready for Partner Center. The package
version comes from `version` in the root `Cargo.toml` (with `.0` appended) and must be higher than
the version currently published. Building arm64 needs the `aarch64-pc-windows-msvc` Rust target
and the MSVC ARM64 build tools.

## Project structure

- `crates/mtunnel-core` — backend process control, command-line configuration, log parsing,
  connection status
- `crates/mtunnel-reactor` — the windows-reactor UI (main window, pages, log window)
- `packaging` — MSIX manifest, Store assets, and the packaging script
