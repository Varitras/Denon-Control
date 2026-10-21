# denon-control

A Rust library for reading and controlling Denon AV receivers over the local network.

## What it does

- Keeps one Telnet connection per receiver, paces commands, and reconnects with backoff.
- Synchronises the receiver state on every connect and keeps it current from the receiver's own
  notifications. `snapshot()` returns the state at any time; `subscribe()` streams changes,
  and `Event::StateReset` at the start of every synchronisation tells subscribers to drop the
  state they mirrored. Synchronisation reads:
  - power of the receiver and of both zones; volume, mute and sleep timer of both zones; the
    main zone's source, volume limit, volume display and quick select slot; the zone 2 source;
  - sound mode, tone control, bass, treble, subwoofer levels and mode, dynamic compression, LFE
    level, Dynamic EQ, Dynamic Volume, MultEQ, reference level, Cinema EQ, loudness management,
    and on Dirac models the active Dirac slot and the slot list;
  - input format, sample rate, channel layout, input and output resolution, and afterwards the
    speaker map;
  - source names and usage, model, MAC address and firmware versions.

  Channel volumes arrive only when the receiver reports them; HEOS now playing is kept while
  the main zone plays a HEOS source. The snapshot also carries the receiver's capabilities
  (zone count, Dirac Live, Audyssey) so applications can hide controls the model lacks.
- Sends typed commands and waits for the receiver's confirming line; a command the receiver
  ignores (for example volume while the zone is in standby) fails with an error after one second.
- Reads auxiliary data over HTTP (device information, Web Control setup pages, the Dirac slot
  list, the input signal and speaker map) and over the HEOS CLI on TCP port 1255 (now playing
  and player discovery).
- Ships a receiver simulator (feature `test-support`) for tests without hardware.

## Crates

| Crate | Purpose |
| --- | --- |
| `denon-protocol` | Pure protocol logic: parsing and encoding of Telnet lines, XML and JSON replies, typed state. No I/O. |
| `denon-core` | Connection handling, receiver state and events, auxiliary reads, configuration. Applications depend on this crate only. `Receiver::spawn_with(device, Startup::Commands)` skips the full state synchronisation (it reads only power and main volume) for one-shot commands. |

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
