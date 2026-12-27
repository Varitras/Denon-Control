# Denon Control

Read and control Denon AV receivers over your home network: a desktop app for Windows and Linux
and a command-line tool. Both show the receiver's live state and change its settings without the
remote control or the receiver's on-screen menu.

> **Beta:** Denon Control is still in development. Expect rough edges and changes between versions,
> and keep the remote control at hand.
>
> This is an independent project. It is not affiliated with or endorsed by Denon or Marantz. Denon,
> Marantz and other product names are trademarks of their respective owners.

![The Listen tab: what is playing and the volume in a strip at the top, below it source, sound mode and the queue](docs/images/listen.png)

*The Listen tab. All pictures show example data.*

Tested on an **AVC-X3800H** (reading and changing settings) and an **AVR-X3600H** (reading only).
Other Denon receivers of the HEOS generation may work but are not tested.
Marantz AV receivers are closely related and may work in part; none was tried yet.
If you have an untested model, [a scan of it](#other-receivers) helps.

## What you can do

- **See what the receiver does right now:** power, volume, source, sound mode, the incoming
  signal (format, sample rate, channels, resolution) and which speakers are active. Most changes
  made with the remote control show up at once.
- **Control both zones** (the main room and a second room, *zone 2*): power, volume, mute,
  source, quick select (setups stored on the receiver) and sleep timer.
- **Adjust the sound:** sound mode from the receiver's own menu, room correction (Dirac Live
  filter slot; Audyssey values are shown), bass and treble, subwoofer levels and many sound
  details such as Dialogue Enhancer or Audio Delay. The app warns when the speaker layout
  was changed and the receiver could lose its Dirac filters at the next power cut. After a new
  export from Dirac Live, opening **Dirac details** checks it again.
- **Change speaker and receiver settings:** speaker levels, distances and crossovers, speaker
  preset, HDMI output, display brightness, auto standby and the zone 2 settings.
- **Play music through HEOS** (the receiver's built-in streaming): now playing with cover,
  play/pause, skip, shuffle and repeat; edit the queue; open your favourites, recently played
  stations and tracks, and playlists; browse and search music services such as TuneIn.
- **Arrange the window your way:** hide what you never use, reorder parts, collect the parts you
  use most on the Home tab, light or dark theme, your own colours, German or English.
- **Script it:** the command-line tool sets values, prints the state as text or JSON and streams
  changes as they happen.

## Requirements

- One of these systems:
  - 64-bit Windows 10 or newer with DirectX 12.
  - Linux on a 64-bit Intel or AMD PC with a graphical desktop (X11 or Wayland) and a graphics
    driver for Vulkan or OpenGL; the download needs Ubuntu 24.04, Debian 13 or newer. On X11 the
    library `libxkbcommon-x11` must be installed (`libxkbcommon-x11-0` on Debian and Ubuntu).
- The receiver in the same local network as the PC.
- To switch the receiver on from standby: set **Network Control** to **Always On** in the
  receiver's setup (the receiver then uses a little more power in standby).
- Only to build the programs yourself: a [Rust toolchain](https://rustup.rs) 1.95 or newer.

## Getting started

1. Download the package for your system from the
   [releases page](https://github.com/Varitras/Denon-Control/releases): the `.zip` for Windows or
   the `.tar.gz` for Linux.
2. Unpack it into a folder of your choice that you can write to, such as one in your home folder.
   It holds `denon-desktop` (the desktop app) and `denon` (the command-line tool); on Windows both
   end in `.exe`. Keep both in the same folder, so they share their settings.

Both are portable: they keep their files next to the program and change nothing else on the PC. To
update, replace the two programs and keep the other files.

The programs are not signed, so Windows may warn at the first start. If you downloaded them from
the releases page above, choose **More info** and then **Run anyway**.

Start `denon-desktop`. On the first start it searches the network and lists the receivers it
finds, each with a check box; **Apply** saves the checked ones and opens the dashboard.

- Windows may ask whether the program may use the network. Allow it for private networks, or the
  search finds nothing. A firewall on Linux does not ask; if it blocks the receivers' answers,
  enter the address yourself.
- Nothing found? Use **Search again** after allowing it, or **Enter address yourself** with the
  receiver's IP address or host name.

The command-line tool reads the same `config.toml` (see [Configuration](#configuration)).

## Safety

- Volume above 0 dB is refused unless you allow it: **Allow loud** in the app (only for the open
  window), `--loud` on the command line.
- The receiver search only reads; it never changes anything on a receiver.
- While a receiver cannot be reached, the app shows its last values dimmed and sends nothing.
- A change waits for the receiver's confirmation, and one the receiver ignores is reported as not
  confirmed. Two things are not checked this way: the keys of the receiver's on-screen menu, which
  the receiver does not answer (they count as done once sent), and the receiver's reset of the
  inputs, which the app lists as requested.

## Desktop app

One tab per receiver, each with a status dot (online, standby, connecting, synchronising,
unreachable). A strip at the top shows the main zone's volume, mute and power on every tab, and what is
playing: for HEOS music with cover and playback buttons, for other sources with the incoming signal.
A very low window keeps play/pause, the title, the volume, mute and power in one row. Below it are these tabs:

| Tab | Content |
|---|---|
| **Home** | The parts you use most; at first the main zone and the active speakers. |
| **Listen** | The incoming signal, the main zone's source, quick select and sleep timer, a zone 2 line, sound mode and Dirac slot, and the HEOS queue. |
| **Sound** | Sound mode, Dirac slot, tone, subwoofer and channel levels, Audyssey values and the sound details of the current mode, with Auto Lip Sync. On the AVC-X3800H, **Adjust EQ…** opens the graphic EQ with nine sliders, for all speakers, left/right pairs or single speakers; they move only while room correction (Dirac or Audyssey) is off. |
| **Signal and picture** | Input format, sample rate, channels, resolutions, HDMI and video settings, input signal and active speakers, the TV and HDMI card, and the receiver's HDMI control settings (ARC and pass-through can be changed on the AVC-X3800H only). |
| **Zone 2** | Receivers with a second zone: power, volume, mute, source, quick select, sleep timer, the zone 2 settings, the zone's fixed or variable volume, volume limit, power-on volume and mute level, and All Zone Stereo (starting it asks first). |
| **Device** | Display brightness, auto standby, Bluetooth transmitter and headphones, speaker preset, the receiver's menu language, the trigger output and what switches it (can be changed on the AVC-X3800H only), read-only device settings, and the volume and on-screen display settings of the receiver's setup menu. Most of these can be changed; the TV format is shown only, and so is the main zone's volume limit on the AVR-X3600H. |

Some controls that do not apply right now are left out, for example bass and treble while tone
control is off. Others stay visible but greyed out, for example the channel levels while Dirac is
on. Values the app cannot change on your receiver are shown without a control.

The speaker button beside the volume mutes the zone. While the zone is muted, the button is filled
and the volume is grey; you can still change it.

![The Signal and picture tab with the incoming signal, the active speakers and what the TV accepts](docs/images/signal.png)

*The Signal and picture tab: what comes in, which speakers play and what the TV accepts.*

- **Customise** (in the header): hide rows, sections or whole tabs, drag them into another order,
  use two columns, and add copies of parts from the other tabs with the **Add parts** list. It
  stands beside the cards; in a small window **+ Add** in the header opens it. Right-click a part
  to hide it, move it, put it on Home or in the other column.
- **Settings:** language, the tab to open at start, light or dark theme, zoom and all colours;
  symbols with words, or words only, on named buttons, tabs and rows; more than one column when
  there is room; the volume in dB or on the receiver's 0–98
  scale; all settings that do not apply right now shown greyed out instead of left out. The **About**
  tab shows the version of the app.
- **Two layouts** (Settings → Appearance → Layout): **With header** is the one described here. Its
  accent colour follows the cover; **Accent colour from the cover** under Colours switches that off.
  **Classic** has no strip: the Listen tab shows what is playing and the volume in cards.

  ![The Listen tab in the classic layout, with cards for the main zone, sound, what is playing and the queue](docs/images/listen-classic.png)

- **Header buttons** beside the device menu: the remote, the inputs, the speaker setup, Dirac
  details (on a receiver with Dirac), device info, the history and all settings. The ones that
  do not fit move into the device menu, all settings first; the remote always stays.
- **Remote** (in the header): a small window with the keys for the receiver's on-screen menu
  (Setup, CH Level, Info, arrows, Enter, Back, Option) and the main zone's volume and mute.
  Setup opens or closes the receiver's setup menu on the TV. Click into the window to also use the
  keyboard (arrow keys, Enter, Backspace); click outside to give the keyboard back. The keys are
  greyed while the receiver is not connected or switched off. Menu keys are not listed in the
  history, volume and mute are. The window is closed again when you restart the app.
- **Device menu:** searching for more receivers, renaming or removing a receiver, and switching
  the whole receiver off.
- **Inputs…**: per source the name, which HDMI, digital and analogue connector it
  uses, the input mode, whether it is shown in the source list, and its level. Changes are
  collected and sent with **Apply**; the receiver's factory names or connectors can be restored.
  After a name reset the window marks any name that stayed; a connector reset cannot be checked.

  ![The Inputs window with the name, connectors, input mode and level of each source](docs/images/inputs.png)

- **TV and HDMI** (Signal and picture tab): what the TV on each HDMI output accepts (HDR formats,
  features, resolutions with their frame rates), the HDMI signal in and out, and two settings of
  the playing source: the HDCP version (the copy protection the player uses) and the 4K/8K
  format; for TV Audio and CD they are only shown. Changing either asks first, because the
  picture can go black. The card reads again every 30 seconds while it is shown.
- **HDMI diagnostics…** (button in the TV and HDMI card, AVC-X3800H only): helps to find out why a
  picture is missing or worse than expected. The window shows what the player sends, what the
  receiver passes on and what the TV supports, gives hints, and lists the HDMI settings of every
  input. Four tests check the picture, the sound, the input that is playing and an HDMI cable;
  picture and sound can drop out for a moment.
  - The **cable test** asks you to plug the cable between two sockets of the receiver and tells up
    to which resolution it works. The receiver lifts a resolution limit for this test and does not
    set it back itself; the app does that. If the app is closed or the connection is lost before
    that, it offers **Put back** the next time it reaches the receiver. If that fails, **Keep as
    they are** leaves the settings as they stand. The test is not offered for TV Audio, CD and
    4K/8K formats the app cannot set again afterwards; choose another HDMI source for it.
  - **Copy report** copies everything the window shows as text, without the receiver's name,
    serial number or network address.
- **History** (in the header): the changes the receiver confirmed in this session, newest first,
  with **Undo** where the value before is known. **Ctrl+Z** takes back the newest change and
  goes one change further back with each press. When that change cannot be taken back now, a
  note says why; older changes can be taken back in the history window. Playback, favourites,
  queue changes, quick select, a running sleep timer and factory resets are listed with the
  reason they cannot be taken back. A factory reset is listed as soon as it is requested,
  because the app cannot always check the result. The list starts empty and is not kept when you
  close the app. When another receiver answers at the device's address (two receivers swapped
  their network addresses), the list is cleared and a note says so.
- **All settings…** (in the header): every setup value the receiver lists, area by area, with a
  search over names and values. The window only shows; it changes nothing. The values are read
  when you open it, which takes a few seconds, and again with **Read all again** or, for the
  shown area only, **Read this area again**. The speakers come last and can take up to 20
  seconds, because the receiver lists them once per speaker preset and Dirac filter. Names and
  values come in the language of the receiver's own menu. The window can show network addresses,
  the serial number and the name of your HEOS account, so look before you share a screenshot. It
  needs the receiver's built-in web pages (*Web Control*). Receivers with the older Web Control
  (HTTPS, such as the AVR-X3600H) do not have these pages, so the button is not shown. If a single
  page cannot be read, the window says which area is incomplete.
- **Library…** (beside the title in the strip at the top; in the classic layout or a very low window
  under Now playing on the Listen tab): your HEOS favourites, recently played stations
  and tracks, playlists, and the music sources, with a search where the source offers one. Its
  window floats over the app: move it by its title, drag its lower edge, and go on using the rest
  beside it. The receiver must be signed in to a HEOS account (in the HEOS app).

Covers of what is playing and the small pictures in the library may be loaded from the internet
services the receiver names, in the library also for stations you never played. They are kept in
memory only.

The [wiki](https://github.com/Varitras/Denon-Control/wiki) describes every part of the app.

## Command-line tool

```text
denon [-d <name>|all] [--json] [--config <path>] [-v] <command> ...
```

| Option | Meaning |
| --- | --- |
| `-d`, `--device <name>\|all` | Device from `config.toml`; defaults to the first one. `all` addresses every device and works for `status` and `watch` only. |
| `--json` | Print JSON instead of text. |
| `--config <path>` | Configuration file to read. |
| `-v` | Log at debug level (default: info). |
| `-z main\|2` | For `power`, `volume`, `mute` and `sleep`: the zone, default `main`. |

Examples (in PowerShell, write `.\denon` while the folder is not on your `PATH`):

```powershell
denon status
denon volume -30
denon volume up 3
denon -d bedroom power off
denon --json -d all status
denon watch
```

| Command | Effect |
| --- | --- |
| `power on\|off [-z 2]` | Switch one zone. |
| `system-power on\|off` | Switch the whole receiver. |
| `volume <dB> [-z 2]` | Set the volume in dB. The main zone takes steps of 0.5 dB, for example `volume -30.5`; zone 2 takes whole dB only and refuses a half step. Above 0 dB needs `--loud`. |
| `volume up\|down [count] [-z 2]` | Step the volume (main zone 0.5 dB, zone 2 1 dB per step); `count` is 1 to 255 (default 1). Without `--loud`, stepping up stops before the step that would pass 0 dB (exit code 2), and is refused while the zone's volume is unknown: before it is read, and after a quick select, switching on or a zone 2 source (each can bring its own volume) until the receiver reports the volume, at most 3 seconds after the command is confirmed. |
| `mute on\|off [-z 2]` | Mute or unmute a zone. |
| `source <token>` | Select the input of the main zone, for example `bd`, `tv`, `sat/cbl` (case-insensitive). |
| `sound-mode <token>` | Select a sound mode the receiver takes as a direct set (case-insensitive): `stereo`, `mch stereo`, `direct`, `pure direct`, `auro2dsurr`, `mono movie`, `rock arena`, `jazz club`, `matrix`, `video game`. The desktop app selects every other mode from the receiver's menu. |
| `tone on\|off` | Tone control. |
| `bass <dB>`, `treble <dB>` | Tone levels in whole dB, -6 to 6. |
| `subwoofer <1-4> <dB>` | Level of one subwoofer, -12 to 12 dB in 0.5 dB steps. |
| `subwoofer-mode on\|off` | Subwoofer output in the 2-channel modes. |
| `dirac <slot>\|off` | Select a Dirac filter slot. When the receiver refuses the slot, the command ends with exit code 1. On an AVC-X3800H that happened after a change of the speaker layout, even one that was undone: export the filters from Dirac Live again. |
| `quick <n>` | Recall a quick select slot of the main zone (the X3800H and X3600H have 4); storing a slot is not possible. |
| `sleep <minutes>\|off [-z 2]` | Sleep timer. |
| `play`, `pause`, `stop` | Control what HEOS plays (the receiver's network input `NET`, such as a streaming service or a station). Refused while the main zone plays another source. HEOS stops a station when asked to pause. |
| `next`, `previous` | Skip within the HEOS source; refused for a station, which cannot skip. |
| `repeat off\|all\|one`, `shuffle on\|off` | Play mode of the HEOS source. |
| `play favourite <n>`, `play history [stations\|tracks] <n>`, `play playlist <n>` (each with optional `--switch-to-net`) | Play entry `<n>` of the list that `read favourites`, `read history` or `read playlists` prints. Refused while the main zone plays another source; with `--switch-to-net` the main zone switches to `NET` first. |
| `play search <source> <text> <n> [--criterion <name>] [--next\|--end\|--replace] [--switch-to-net]` | Search the source again and play hit `<n>` of the list that `search` prints: at once, or with `--next` after the current title, `--end` at the end of the queue, `--replace` in place of the queue. A station always plays at once. `--switch-to-net` as above. |
| `search <source> <text> [--criterion <name>]` | Search a HEOS music source by its name as the receiver lists it, without case and spaces (`tunein`, `local music`), and print the hits numbered; up to 100 are listed and the rest counted. A source without search, or a streaming service not signed in in the HEOS app, is refused with a plain sentence. |
| `favourite add`, `favourite remove <n>` | Save the station playing now as a HEOS favourite, or remove favourite `<n>`. This changes your HEOS account. |
| `queue` | The whole HEOS queue, numbered; works on any source. |
| `queue play <n>`, `queue remove <n>`, `queue move <n> <to>`, `queue clear`, `queue save <name>` | Play, remove or move entry `<n>` of the list `queue` prints (a moved entry becomes entry `<to>`), remove every entry (playback stops), or save the queue as a HEOS playlist (a name that exists already gives a second playlist of that name). The numbers change after every move or removal, so list again first. Refused while the main zone plays another source. |
| `status` | Overview: power, volume, mute, source, sound mode, input signal, Dirac slot, zone 2. |
| `watch [--unrecognised]` | Print changes as they happen until Ctrl+C; `--unrecognised` also prints lines from the receiver this program does not know. |
| `read now-playing` | What the receiver is playing, with the HEOS music source by name. |
| `read favourites`, `read history [stations\|tracks]`, `read playlists` | Your HEOS favourites, recently played stations (or tracks) and playlists, numbered; up to 100 are listed and the rest counted. The receiver must be signed in to a HEOS account. |
| `read speaker-map` | The speaker configuration. |
| `read speaker-setup` | Configuration, level and distance per speaker (in the unit set on the receiver; feet with an unknown conversion as the raw value), crossovers of the speakers present as they take effect (in Hz, or `full_band`, also for Large speakers without a subwoofer or with the subwoofer output on LFE), the tactile transducer, and the bass, output and equaliser settings of the speakers as the receiver sends them. |
| `read dirac-slots` | Names and filter details of all Dirac slots. |
| `read setup <area> <type> [--anyway]` | Read a Web Control setup page. Receivers with the older Web Control (HTTPS, such as the AVR-X3600H) can stop their web interface for many minutes when asked for a page type they do not offer. There, every page except the menu page (`<type>` 1) of `inputs`, `audio`, `video`, `speakers`, `network` and `general` and `globals` 2 to 7 is read only after a warning and a yes to `Read it anyway? [y/N]`; the question comes before the program connects over Telnet and before it reads the page (it only checks which Web Control the receiver has); without a terminal to answer (also when error output is redirected), add `--anyway`. |
| `read app-command <command>...` | Read-only AppCommand queries; only `Get…` names are accepted. |
| `read snapshot` | A selection of the state, not all of it: it includes MAC address, firmware versions, sound details, zone and quick select names, the zone 2 settings, the values of the receiver's setup menu (with the time zone), now playing and the speaker map, but not the speaker setup (use `read speaker-setup`). It does not wait for HEOS or the speaker map: until they are read, the text leaves them out and JSON shows `null`. |
| `devices` | List the configured devices and the file they came from. |
| `discover [host]` | Without a host, search the local network for receivers and print a `config.toml` snippet (with the MAC address when the receiver reports one). With a host, find further receivers through HEOS, starting from that receiver. |

Good to know:

- Commands that set a value read only what they need, so they answer fast; `status`, `watch`,
  `read snapshot` and `read now-playing` read the full state first. A value the receiver already
  has is not sent again; the output then says `already set`.
- `<dB>` is always relative dB, also when the receiver displays absolute volume: absolute is
  dB plus 80, so an absolute display of 40 is `volume -40`.
- `watch` keeps running while the connection drops and returns, and ends on Ctrl+C or when the
  output pipe closes. With `--json` it prints one JSON object per line; with `-d all` each line
  names its device. If the output is too slow and events are skipped, it prints the current state
  afterwards.
- `--json` uses field names in `snake_case` (lower case with underscores). While Denon Control is
  in beta, a new version may rename them; the release notes say so. `status` always gives an array
  with one entry per device. `sleep_minutes` and `dirac_slot` are `null` when unknown and `0` when
  off.
- A value outside the allowed range always ends with exit code 1, and the message names the range.
  This covers volume, bass and treble, subwoofer level, slot numbers, the subwoofer number and
  sleep minutes. The range is checked before the step: `bass 6.5` is out of range.
- A value inside the range but off its step is a usage error (exit code 2). The step is 0.5 dB for
  the subwoofer level and the main zone's volume, and whole dB for bass, treble and zone 2's volume.
- The volume range is -80 to 18 dB. The receiver can report a lower limit for the main zone; the
  tool learns it only once connected, after the step was checked. A value above that limit is
  refused with exit code 1 and the lower limit.
- A malformed value is a usage error (exit code 2) too: one that is not a number, is not a whole
  one where a slot, subwoofer number or minutes are expected, a step count (`volume up <count>`)
  of 0 or above 255, or an entry number below 1 in `queue play`, `queue remove` and `queue move`.
- Without `config.toml` the tool reports a configuration error that names the expected path; it
  never creates the file.

| Exit code | Meaning |
| --- | --- |
| 0 | Success. |
| 1 | The request was refused, by the receiver or before sending, or not confirmed, for example a value out of range or volume while the zone is in standby. |
| 2 | Usage or configuration error, including a malformed value, a value off its step and a volume above 0 dB without `--loud`. |
| 3 | The receiver is not reachable within 10 seconds. |

With `-d all` every device is reported (one that cannot be reached as `unreachable`) and the exit
code is the highest of all devices.

## Configuration

Both programs read `config.toml` next to the program. The desktop app writes it for you; for the
command-line tool alone, create it by hand or copy the snippet that `denon discover` prints. The
first entry is the default device:

```toml
[[devices]]
name = "Living room"
host = "192.0.2.10"

[[devices]]
name = "Bedroom"
host = "192.0.2.11"
```

- Names must be unique and may not be `all`. They are matched without regard to case for the
  letters A to Z only: `Küche` and `KÜCHE` are two different names.
- `mac = "AA:BB:CC:DD:EE:FF"` (optional) lets the app recognise a receiver that got a new
  address. The receiver search writes it.
- `web_control_url` (optional), for example `"https://192.0.2.10:10443"`: the address of the
  receiver's built-in web setup pages (*Web Control*). Without it the programs try
  `http://<host>:11080` (2022 models) and `https://<host>:10443` (older models). It must name the
  same host as `host` and carry no path.

Files next to the programs:

| File | Purpose |
| --- | --- |
| `config.toml` | The receivers. |
| `config.toml.<seconds>.bak` | The previous `config.toml`, kept by every change the app makes to it and by **Set up again**. Never overwritten or deleted by the app. |
| `denon-desktop.log`, `denon.log` | Logs; at program start a file above 1 MB is rolled to `*.log.1`. In a folder that is not writable the programs run without a log. |
| `denon-desktop.state.toml` | The app's settings and your customisations, and after an interrupted cable test the HDMI settings still to be put back. |
| `denon-desktop.state.toml.<seconds>.bak` | A `denon-desktop.state.toml` that could not be read at all, kept before the app wrote a new one. |

## Other receivers

Is your Denon or Marantz receiver not tested yet? The scan tool reads everything the receiver tells over the
network into one file. Attached to an [issue](https://github.com/Varitras/Denon-Control/issues),
that file helps to support it.

- **Windows:** put [`tools/denon_scan.bat`](tools/denon_scan.bat) and
  [`tools/denon_scan.ps1`](tools/denon_scan.ps1) into one folder (both are needed), double-click
  `denon_scan.bat` and enter the receiver's IP address.
- **Linux:** install [PowerShell 7](https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-linux)
  and run `pwsh denon_scan.ps1 <address>`.
- Close Denon Control and other control apps first: some receivers accept only one connection.
  Switch the receiver on; in standby many values stay empty.
- The scan only reads and takes up to about ten minutes. It stops when someone switches the
  receiver or a zone on or off, or changes the main zone's source, volume or mute, and keeps what
  it has read so far.
- The file `denon_scan_<date>_<time>.json` lands in the current folder; an existing file is never
  replaced. It starts with a list of Denon Control's functions and whether the receiver told their
  values; whether it lets them be changed is not tried. A second list names what this project does
  not know yet, such as functions only your model has.
- These are replaced with `[redacted]` or a placeholder: serial numbers, MAC addresses, private IP
  addresses, e-mail addresses, the Wi-Fi name, user names of music services, HEOS player and group
  numbers, and the names of the receiver, its zones, sources, quick selects and Dirac filters.
- A name can also turn up in an answer that does not mark it as a name. The scan replaces the copies
  it recognizes, but can miss some, above all names shorter than four characters. Look through the
  file before you share it.

## For developers

The workspace has four crates:

| Crate | Purpose |
| --- | --- |
| `denon-protocol` | Pure protocol logic: parsing and encoding of Telnet lines, XML and JSON replies, typed state. No I/O. |
| `denon-core` | Connection handling, receiver state and events, auxiliary reads over HTTP and HEOS, configuration, receiver discovery, and a receiver simulator (feature `test-support`) for tests without hardware. Applications depend on this crate only. |
| `denon-cli` | The `denon` command-line tool. |
| `denon-desktop` | The `denon-desktop` window program (eframe/egui). |

The core keeps one Telnet connection per receiver, paces commands, reconnects with backoff and
synchronises the receiver state on every connect. `snapshot()` returns the state at any time;
`subscribe()` streams changes. Commands wait for the receiver's confirming line, except the
on-screen menu keys, which the receiver does not answer. Further data
comes from HTTP (device information, Web Control, Dirac Live) and the HEOS control interface on
port 1255.
The [wiki](https://github.com/Varitras/Denon-Control/wiki) documents the receivers' network
interfaces as measured on real hardware.

To build both programs from the source, into `target/release`:

```powershell
git clone https://github.com/Varitras/Denon-Control.git
cd Denon-Control
cargo build --release -p denon-desktop
cargo build --release -p denon-cli
```

`check.ps1` runs formatting, a dependency guard, clippy, the tests, `cargo audit`, the scan
tool's offline tests (with PowerShell 7 and, on Windows, Windows PowerShell) and the licence
check. It needs `rustfmt`, `clippy`, `cargo-audit` and `cargo-about`
(`cargo install --locked cargo-audit` and
`cargo install --locked --features cli cargo-about`):

```powershell
pwsh ./check.ps1
```

`-Part test` runs only the Rust tests and `-Part lint` everything else, including the tests of the
scan tool. GitHub runs both side by side.

Tests against a real receiver are ignored by default and skip themselves while
`DENON_TEST_HOST` is unset. Most only read. The ones that change a setting also need
`DENON_TEST_ALLOW_WRITES=1` and run only against an AVC-X3800H. They put back the settings and the
source they change and report what they could not put back. A test that stops midway, for example
because a read fails or the connection drops, leaves its changes in place, so check the receiver
afterwards. What was playing is not put back. They share one receiver, so run them one at a time:

```powershell
$env:DENON_TEST_HOST = "<receiver address>"
cargo test -p denon-core --test real_device -- --ignored --nocapture --test-threads=1
cargo test -p denon-cli --all-features --test real_device -- --ignored --nocapture --test-threads=1
```

## Licence

MIT, see [LICENSE](LICENSE).
