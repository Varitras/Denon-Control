# denon-control

A Rust library for reading and controlling Denon AV receivers over the local network.

## What it does

- Keeps one Telnet connection per receiver, paces commands, and reconnects with backoff.
- Synchronises a full receiver state on connect (power, volume, source, sound mode, audio and
  signal details, source names, Dirac slots) and keeps it current from the receiver's own
  notifications. `snapshot()` returns the state at any time; `subscribe()` streams changes.
- Sends typed commands and waits for the receiver's confirming line; a command the receiver
  ignores (for example volume while the zone is in standby) fails with an error after one second.
- Reads auxiliary data over HTTP: device information, Web Control setup pages, the Dirac slot
  list, the input signal and speaker map, and HEOS now-playing and player discovery.
- Ships a receiver simulator (feature `test-support`) for tests without hardware.

## Crates

| Crate | Purpose |
| --- | --- |
| `denon-protocol` | Pure protocol logic: parsing and encoding of Telnet lines, XML and JSON replies, typed state. No I/O. |
| `denon-core` | Connection handling, receiver state and events, auxiliary reads, configuration. Applications depend on this crate only. |

## Checks

`check.ps1` is the definition of done. It runs formatting, a dependency guard, clippy, the tests,
`cargo audit` and the licence check (`cargo about`):

```powershell
pwsh ./check.ps1
```

It needs a Rust toolchain with `rustfmt` and `clippy`, plus `cargo-audit` and `cargo-about`
(`cargo install cargo-audit cargo-about`).

## Real-device test

`crates/denon-core/tests/real_device.rs` talks to a physical receiver and only sends queries. It
is ignored by default and skips itself while `DENON_TEST_HOST` is unset:

```powershell
$env:DENON_TEST_HOST = "<receiver address>"
cargo test -p denon-core --test real_device -- --ignored --nocapture
```
