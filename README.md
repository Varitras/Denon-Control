# denon-control

A Rust library for reading and controlling Denon AV receivers over the local network.

## What it does

- Keeps one Telnet connection per receiver, paces commands, and reconnects with backoff.
- Synchronises the receiver state on every connect and keeps it current from the receiver's own
  notifications. `snapshot()` returns the state at any time; `subscribe()` streams changes,
  and `Event::StateReset` at the start of every synchronisation tells subscribers to drop the
  state they mirrored. Synchronisation reads:
  - power of the receiver and of both zones; volume, mute and sleep timer of both zones; the
    main zone's source, volume limit, volume display and quick select slot; the zone 2 source and
    quick select slot;
  - sound mode and the receiver's sound mode menu (its category and entries for the current
    input signal), tone control, bass, treble, subwoofer levels and mode, dynamic compression, LFE
    level, Dynamic EQ, Dynamic Volume, MultEQ, reference level, Cinema EQ, loudness management,
    and on Dirac models the active Dirac slot and the slot list;
  - ECO mode, display dimmer and auto standby;
  - input format, sample rate, channel layout, input and output resolution (the receiver does
    not report a picture change by itself, so the resolution is read again after a source or
    channel change and every 10 seconds while the main zone is on), and afterwards the
    speaker map (read again when the input channels or active speakers change, or the speaker
    preset is switched);
  - source names and usage, model, MAC address and firmware versions; afterwards, from Web
    Control, whether Audyssey is calibrated.

  After going online the core also reads the sound details (Dialogue Enhancer, Audio Delay, Bass
  Sync, Graphic EQ, Headphone EQ, Restorer, Audyssey LFC and Containment Amount, Center Spread,
  Speaker Virtualizer, Neural:X, Dialog Control, the IMAX settings, Effect Level, Delay Time and
  the Auro-Matic settings) and, over AppCommand0300, whether each applies in the current mode;
  that is read again after a sound mode, Dirac slot, MultEQ or sound detail change. It also reads the HDMI
  output, HDMI audio output, video processing, upscaler, the current source's input mode
  (including ARC/eARC), the Bluetooth transmitter and its output, speaker preset, speaker
  selection and front speakers, and once per connection over AppCommand0300 whether AirPlay,
  Spotify Connect, the setup lock and the menu lock are on. On two-zone models it reads zone 2's
  bass, treble, front left and right level, stereo/mono, high-pass filter, HDMI audio and auto
  standby; the receiver answers these, and accepts their sets, while zone 2 is off.

  Of these values the receiver accepts sets for Dialogue Enhancer, Audio Delay, Bass Sync,
  Speaker Virtualizer, the IMAX settings, Effect Level, Delay Time and Restorer (these three
  only in the modes that offer them), Center Spread (only in Dolby Surround), Graphic EQ (only
  while the receiver offers it: measured with Dirac off, ignored with Dirac on), the zone 2
  settings, the upscaler, HDMI output, HDMI audio output, Bluetooth transmitter and speaker
  preset; a set of any other is refused
  before sending (the receiver ignored the others tried; the input mode and the Bluetooth output
  were not tried).

  Channel volumes arrive only when the receiver reports them; HEOS now playing and playback
  (play state, repeat and shuffle, position, queue) are kept while the main zone plays a HEOS
  source. The HEOS library (favourites, recently played stations and tracks, playlists) is read
  when asked, played, and favourites saved or removed. The HEOS music sources (TuneIn, Local
  Music such as a USB stick or media server, and streaming services) are browsed and searched
  when asked, and an entry is played now, next, at the end of the queue or in place of the
  queue. The whole queue can be read page by page, and an entry played, removed or moved, the
  queue cleared or saved as a HEOS playlist. The snapshot also carries the receiver's capabilities
  (zone count, Dirac Live, Audyssey) so applications can hide controls the model lacks.
- Sends typed commands and waits for the receiver's confirming line; a command the receiver
  ignores (for example volume while the zone is in standby) fails with an error after one second,
  or after three seconds for zone 2 power-on, source and quick select, which the receiver
  confirms only after about two seconds, for a main zone source switch, confirmed after up to
  1.2 seconds, for a main zone quick select (about two seconds), for a speaker preset switch, confirmed after up to two seconds, for sound mode commands (echo after about 1.1 s) and for the speaker setup
  lists.
- Reads auxiliary data over HTTP (device information, Web Control setup pages, the Dirac slot
  list, the input signal and speaker map) and over the HEOS CLI on TCP port 1255 (now playing,
  playback control, the HEOS library, browsing and searching music sources, and player
  discovery).
- Ships a receiver simulator (feature `test-support`) for tests without hardware.

## Crates

| Crate | Purpose |
| --- | --- |
| `denon-protocol` | Pure protocol logic: parsing and encoding of Telnet lines, XML and JSON replies, typed state. No I/O. |
| `denon-core` | Connection handling, receiver state and events, auxiliary reads, configuration. Applications depend on this crate only. `Receiver::spawn_with(device, Startup::Commands)` skips the full state synchronisation (it reads only power and the volume of each zone) and never follows HEOS, for one-shot commands. |
| `denon-cli` | The `denon` command-line program. Depends on `denon-core` only. |
| `denon-desktop` | The `denon-desktop` window program. Depends on `denon-core` only. |

## Command-line program

`denon` controls receivers from a shell or a script, and streams their changes.

### Build and set up

```powershell
cargo build --release -p denon-cli
```

This produces `target/release/denon.exe`. The program is portable: it reads `config.toml` and
writes `denon.log` next to `denon.exe`, and touches nothing else on the machine. Create
`config.toml` there (the format of the core configuration); the first entry is the default device:

```toml
[[devices]]
name = "Living room"
host = "192.0.2.10"

[[devices]]
name = "Bedroom"
host = "192.0.2.11"
```

`--config <path>` reads another file. A missing file is a configuration error that names the
expected path; the program never creates it. Device names are matched case-insensitively and must
be unique; a device may not be named `all`.

An entry may also carry `mac = "AA:BB:CC:DD:EE:FF"` (optional). Receiver discovery writes it so a
receiver that got a new address is recognised and updated instead of being added a second time.

An entry may also carry `web_control_url`, for example `"https://192.0.2.10:10443"`
(optional). Without it the program finds Web Control by itself: `http://<host>:11080` on the
2022 models, `https://<host>:10443` on older ones. The URL must name the same host as `host`
and carry no path, query or fragment; receiver discovery moves it along when the address
changes.

### Usage

```text
denon [-d <name>|all] [--json] [--config <path>] [-v] <command> ...
```

| Option | Meaning |
| --- | --- |
| `-d`, `--device <name>\|all` | Device from `config.toml`; defaults to the first one. `all` addresses every device and works for `status` and `watch` only. |
| `--json` | Print JSON instead of text. |
| `--config <path>` | Configuration file to read. |
| `-v` | Log at debug level (default: info). |
| `-z main\|2` | Per command: the zone, default `main`. |

| Command | Effect |
| --- | --- |
| `power on\|off [-z 2]` | Switch one zone. |
| `system-power on\|off` | Switch the whole receiver. |
| `volume <dB>` | Set the volume in dB on the 0.5 dB grid, for example `volume -30.5`. Above 0 dB needs `--loud`. |
| `volume up\|down [count]` | Step the volume (main zone 0.5 dB, zone 2 1 dB per step); `count` is at least 1 (default 1). Without `--loud`, stepping up stops before the step that would pass 0 dB (exit code 2), and is refused while the zone's volume is unknown. |
| `mute on\|off [-z 2]` | Mute or unmute a zone. |
| `source <token>` | Select the input of the main zone, for example `bd`, `tv`, `sat/cbl` (case-insensitive). |
| `sound-mode <token>` | Select a sound mode the receiver takes as a direct set (case-insensitive): `stereo`, `mch stereo`, `direct`, `pure direct`, `auro2dsurr`, `mono movie`, `rock arena`, `jazz club`, `matrix`, `video game`. The receiver ignores the other modes as a set or lands on another one; the desktop app selects those from the receiver's menu. |
| `tone on\|off` | Tone control. |
| `bass <dB>`, `treble <dB>` | Tone levels in whole dB. |
| `subwoofer <1-4> <dB>` | Level of one subwoofer. |
| `subwoofer-mode on\|off` | Subwoofer output in the 2-channel modes. |
| `dirac <slot>\|off` | Select a Dirac filter slot. |
| `quick <n>` | Recall a quick select slot (the X3800H and X3600H have 4; a higher slot is refused); storing a slot is not possible. |
| `sleep <minutes>\|off [-z 2]` | Sleep timer. |
| `play`, `pause`, `stop` | Control what HEOS plays (network audio, source `NET`, such as a streaming service or a station); HEOS confirms each command. Refused while the main zone plays another source. HEOS stops a station when asked to pause. |
| `next`, `previous` | Skip within the HEOS source; refused for a station, which cannot skip. |
| `repeat off\|all\|one`, `shuffle on\|off` | Play mode of the HEOS source. |
| `play favourite <n>`, `play history [stations\|tracks] <n>`, `play playlist <n>` | Play entry `<n>` of the list that `read favourites`, `read history` or `read playlists` prints. Refused while the main zone plays another source; with `--switch-to-net` the main zone switches to `NET` first. |
| `play search <source> <text> <n> [--criterion <name>] [--next\|--end\|--replace]` | Search the source again and play hit `<n>` of the list that `search` prints: at once, or with `--next` after the current title, `--end` at the end of the queue, `--replace` in place of the queue. A station always plays at once. Refused while the main zone plays another source; with `--switch-to-net` the main zone switches to `NET` first. |
| `search <source> <text> [--criterion <name>]` | Search a HEOS music source by its name as the receiver lists it, without case and spaces (`tunein`, `local music`), and print the hits numbered; up to 100 are listed and the rest counted. A source that offers no search, or a streaming service not signed in in the HEOS app, is refused with a plain sentence. |
| `favourite add`, `favourite remove <n>` | Save the station playing now as a HEOS favourite, or remove favourite `<n>`. This changes your HEOS account. |
| `queue` | The whole HEOS queue, numbered; works on any source. |
| `queue play <n>`, `queue remove <n>`, `queue move <n> <to>`, `queue clear`, `queue save <name>` | Play, remove or move entry `<n>` of the list `queue` prints (a moved entry becomes entry `<to>`), remove every entry (playback stops), or save the queue as a HEOS playlist (a name that exists already gives a second playlist of that name). The numbers change after every move or removal, so list again first. Refused while the main zone plays another source. |
| `status` | Overview: power, volume, mute, source, sound mode, input signal, Dirac slot, zone 2. |
| `watch [--unrecognised]` | Stream changes until Ctrl+C. |
| `read setup <area> <type>` | Read a setup page. |
| `read dirac-slots` | Names and filter details of all Dirac slots. |
| `read app-command <command>...` | Read-only AppCommand queries; only `Get…` names are accepted. |
| `read now-playing` | What the receiver is playing, with the HEOS music source by name. |
| `read favourites`, `read history [stations\|tracks]`, `read playlists` | Your HEOS favourites, recently played stations (or tracks) and playlists, numbered; up to 100 are listed and the rest counted. The receiver must be signed in to a HEOS account (in the HEOS app). |
| `read speaker-map` | The speaker configuration. |
| `read speaker-setup` | The speaker setup: configuration, level and distance per speaker (with the unit of the receiver's Web Control setting), crossovers (in Hz, or `full_band`) and the tactile transducer. |
| `read snapshot` | Complete state and capabilities, including MAC address, firmware versions, the sound details with their availability, the device details and services, the zone and quick select names with each slot's source, the zone 2 settings, and the serial number (known only once the receiver has sent it on its own). |
| `devices` | List the configured devices and the file they came from. |
| `discover [host]` | Without a host, search the local network for receivers (sent from every active IPv4 network interface) and print a `config.toml` snippet (MAC address included when the receiver reports one). With a host, find further receivers through HEOS, starting from that known host. |

Slot numbers and indices outside what the receiver supports are refused (exit code 1).

```powershell
denon volume -30
denon volume up 3
denon -d bedroom power off
denon --json status
denon -d all status
```

One-shot commands use a quick start that reads only what is needed to check the command, including
the current value of what it sets, which is much faster than a full synchronisation. `status`, `watch`, `read snapshot` and `read now-playing`
synchronise fully. A value the receiver already has is not sent again; the output then says
`already set`.

`<dB>` is always relative dB, also when the receiver displays absolute volume: absolute is dB plus
80, so an absolute display of 40 is `volume -40`.

`read snapshot` does not wait for HEOS or the speaker map. Now playing and the speaker map appear
once they have been read (until then the text leaves them out and JSON shows `null`); use
`read now-playing`, `read speaker-map` or `watch` for them.

### Watching

`watch` prints changes as they happen, one line each, or one JSON object per line with `--json`
(JSON Lines). With `-d all` every device is watched and each line names its device. It keeps
running while the connection is lost and re-established, and ends on Ctrl+C or when the output
pipe closes. If it has to skip events because the output is too slow, it prints the current state
afterwards.

### JSON

`--json` uses stable snake_case field names. `status` always gives an array with one entry per
device, also for a single device.
`sleep_minutes` and `dirac_slot` use `null` for unknown and `0` for off.

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. |
| 1 | The receiver or the core refused or did not confirm the request, for example volume while the zone is in standby. |
| 2 | Usage or configuration error. |
| 3 | The receiver is not reachable within 10 seconds. |

With `-d all` every device is reported (an unreachable one as `unreachable`) and the exit code is
the highest of all devices.

### Log file

`denon.log` is appended to. When the program starts, a log above 1 MB is first rolled to
`denon.log.1`; during a run the file keeps growing.

## Desktop app

`denon-desktop` is a window for the same receivers: one tab per device in `config.toml`, each tab
with a status dot (online, standby, connecting, synchronising, unreachable), live values and the
controls.

```powershell
cargo build --release -p denon-desktop
```

This produces `target/release/denon-desktop.exe`. Like the command-line program it is portable
and keeps its files next to the executable:

| File | Purpose |
| --- | --- |
| `config.toml` | The receivers, in the format shown above. Read at start; written by the setup screen and by the device menu (see below). |
| `config.toml.<seconds>.bak` | The previous `config.toml`, kept by every change the app makes to it and by **Set up again**. Never overwritten or deleted by the app. |
| `denon-desktop.log` | Log; when the app starts, a file above 1 MB is first rolled to `denon-desktop.log.1`. |
| `denon-desktop.state.toml` | The chosen language, whether names from the receiver are shown, the dashboard tab shown last, the tab to open at start, the appearance, and what you hid, put on Home or reordered (per receiver model). |

The app needs no file editing, and the setup and message screens have a **DE | EN** language
switch. Without a `config.toml` it opens the setup screen, which searches the local network by
itself and lists the receivers found with check boxes (all checked); **Apply** creates
`config.toml` from the checked ones and starts the dashboard. When nothing is found, the screen
offers **Search again**, reminds you to allow the firewall request Windows may have shown, and
has a collapsed section **Enter address yourself**; an address typed there is checked like a
found receiver.

If `config.toml` is unreadable or invalid (including duplicate device names), or the connection
of a configured device cannot even be started, the window says that the saved settings could not
be read; the reason is written to the log only. A receiver that is merely unreachable is shown in
its tab as connecting or waiting, and the app keeps trying. **Set up again** moves the old file aside as a
`config.toml.<seconds>.bak` backup and opens the setup screen.

Each device's dashboard has tabs; the app opens the one chosen in **Settings** (see below). Values that cannot be
changed appear as rows with the value only (no control), and controls that do not apply right
now are left out (bass and treble while tone control is off, the Audyssey values without a
calibration, the sound details the current mode does not offer, zone 2's volume, mute, source,
quick select and timer while zone 2 is off).

- **Listen:** what arrives (input format, sample rate, channel layout and output resolution in
  one line across the tab, above the sections or, with **Move down** in its menu, below them); power, volume (slider and steps), mute, source, quick select and sleep timer of the
  main zone (the source list ends with the sources hidden on the receiver); a zone 2 line with
  its switch and, while it is on, its source and volume; the sound mode and Dirac slot; and what
  is playing, with the playback controls and **Library…** (both described under Sound). In a
  narrow window the parts are stacked.
- **Sound:** sound mode — on receivers that report their sound mode menu, the picker shows that
  menu in the receiver's categories Movie, Music, Game and Pure (grouped into stereo, Dolby, DTS,
  multi-channel input and other modes) and selects an entry directly: the basic modes with
  their Telnet set, every other entry with the Web Control app's own request; when Web Control is
  not reachable or the receiver does not confirm, by stepping through the receiver's modes from
  the nearest basic mode before it, which takes a few seconds (when the receiver's own step
  order does not lead to the entry, the app says so) —
  otherwise a fixed list of the basic modes the receiver takes as a direct set —, Dirac slot (with the active slot's filter), tone control, subwoofer
  levels, LFE and the channel levels the receiver has reported (in steps within its range), and,
  shown only because the receiver does not accept them over the network, Dynamic EQ, Dynamic
  Volume, MultEQ, reference level, Cinema EQ, dynamic compression and loudness management (one
  note instead when Audyssey is not calibrated); the sound details the current mode offers (shown
  only where the receiver says they cannot be adjusted now), with Dialogue Enhancer, Audio Delay, Bass Sync, Speaker
  Virtualizer, the IMAX settings, Effect Level, Delay Time, Restorer, Center Spread and Graphic
  EQ (while the receiver offers it) changeable
  and the others shown only. On the Listen tab: what is playing, in two groups (track details
  and playback) whose parts you can hide and move one by one when customising. Track details
  show the cover beside the title in large bold type, then the artist in normal type and the
  album, station and music source in dimmer type; long texts wrap. A placeholder shows while a cover
  the receiver names is loading or could not be loaded; when the receiver names none, there is
  no cover. While HEOS
  plays, Playback has a row of six icon buttons (previous, play/pause, stop, next, shuffle and
  repeat), a progress bar with the time played on the left and the time left on the right (a
  station shows the time played only), and **Library…**. Previous and next are greyed out for
  a station; shuffle and repeat are in the accent colour while on, and repeat one shows a
  "1". Covers may be loaded from the internet services the receiver names. While HEOS reports a player, the
  **Queue** card below it lists the whole queue, five entries at a time with a scroll bar (more
  entries load as you scroll), marks the title playing now with ▶ and plays an entry on a double click. Drag an
  entry by its handle to move it; its **…** button offers **Play**, **Play next**, **Move to
  end** and **Remove**. **Save…** saves the queue as a HEOS playlist, **Clear** empties it
  after asking. The card waits while a change is on its way, because the receiver renumbers
  the entries after every change. **Library…** there, also while another source
  plays, opens your HEOS favourites, recently played stations and tracks, and playlists: clicking
  an entry plays it, and while the main zone plays another source the app first asks whether to
  switch to NET. A favourite is removed there after a confirmation. Its **Sources** tab lists
  the HEOS music sources: a source or folder opens on click, **Back** returns one level, **Load
  more** reads the next 100 entries, and a source that offers search gets a search field.
  Clicking a station or title plays it; an album or folder opens. The **…** button next to
  anything playable that is not a station offers **Play next**, **Add to queue** and
  **Replace queue**. A streaming service needs a
  sign-in in the HEOS app; until then the tab says so. **Save as favourite** appears
  while a station plays on NET. The receiver must be signed in to a HEOS account (in the HEOS
  app).
- **Signal and picture:** input format, sample rate, channel layout, input and output
  resolution (a value the receiver reports as "no signal" is left out), video processing and
  input mode (shown only), HDMI output, HDMI audio output and upscaler (changeable), and the
  input signal and active speakers.
- **Zone 2** (receivers with a second zone): power, volume, mute, source (changeable while zone 2
  is on, can also follow the main zone), quick select and sleep timer; bass, treble and front
  left and right level in 1 dB steps, and stereo/mono, high-pass filter, HDMI audio and auto
  standby, even while zone 2 is off.
- **Device:** front display brightness, auto standby, Bluetooth transmitter and speaker preset
  (changeable; switching the preset asks first, because it loads that preset's whole speaker
  setup, possibly without the Dirac filter), and the ECO mode, Bluetooth output, speaker
  selection, front speakers, AirPlay, Spotify Connect, setup lock and menu lock (shown only).

You can hide what you never need: a row or a group of rows that belong together (such as volume
with its slider, or the Audyssey values), a section or a whole tab. Right-click
anywhere on it, also on its buttons, and choose **Hide**, or press **Customise** in the header:
every row, section and tab then gets a check box (ticked means shown; a section of one row has
one check box, unless that row is hidden), hidden parts appear faint and come back when you tick
them again, and a click on a row that only shows a value hides or shows it. The boxes in the zone
2 line go with that line. The sound mode and Dirac slot on Listen and on Sound are hidden separately. **Done**
ends this mode and remembers the tab you opened meanwhile; **Reset** under **Default** shows
everything again. What you hide applies to every receiver of the same model and is remembered.
**Customise** is available once the receiver has reported its model, also while it reconnects;
the last visible part cannot be hidden.

The first tab, **Home**, gathers the parts you use most. At first it holds the main zone and the
speaker view (the active speakers), and the window opens on it. Right-click a row or a section
and choose **Add to Home** to add more: Home shows the part under the name of its
section, and the part stays where it was, too. A section brings all its rows, also rows the
receiver adds later. On Home, or on a row of a section that is on Home, **Remove from Home**
takes it off again; Home goes away when it is empty and stays away. What is on Home applies to
every receiver of the same model, and **Default** sets it up again together with what you hid.

**Settings** opens a window with the settings that are remembered between runs, in three tabs:
**General**, **Appearance** and **Colours**. **General** has the language (also switchable with
**DE** | **EN** in the header). **Open at start** there chooses the tab the window opens with: **Home** (the default), **Last used** or one
of the other tabs. If that tab is missing on the receiver shown, the first tab opens.

The window opens at the size and place where you closed it, maximized if it was; on a smaller or
changed screen it is fitted into the free area.

You can change the order, too. Right-click a row, a section or a tab and choose
**Move up** or **Move down** (**Move left** or **Move right** for tabs), or press **Customise**
and drag a row or section by the dots beside its check box, a row that only shows a value or a
tab itself, to its new place; a line shows where it will land. Rows stay in their section (rows
that only show a value stay together), sections in their tab, tabs in the tab bar;
Home stays first. Home has its own order of sections, while the rows of a section look the same
everywhere. The order applies to every receiver of the same model, and **Default** resets it
together with the rest.

Every tab has two columns, so two sections can sit side by side, for example the main zone and
the signal on Home. While you customise, an empty right column shows **Drag here**: drag a
section onto it. A part inside a section, such as Audyssey or the channel levels, can be dragged
out too and then stands as a section of its own. Without dragging, right-click a section or such
a part and choose **To the other column**; **Back into the card** puts such a part back into
its section. On a narrow window the right column moves below the left one. Home has its own columns,
and **Default** resets them with the rest.

Sections are at most about 460 points wide, so controls stay close to their labels. When the
window has room for two sections side by side and a tab has all its sections in the left column,
the app spreads them over both columns, keeping their order (also while you customise); a tab
with a single large section shows its later parts, such as the speaker grids, as sections of their
own in the right column. A tab
where you put sections in the right column keeps your arrangement. **Settings** → **Appearance**
→ **Two columns when there is room** switches this off.

While you customise, a panel **Add parts** beside the tab lists everything your receiver model
can show, grouped by tab and section, with a search field. A click puts a copy of the part on the
tab you are looking at; it stays at its usual place too. Parts already on the tab are greyed out,
and parts that do not apply right now are marked and appear once the receiver offers them. A copy
has no check box (hiding it would hide the original too); right-click it and choose **Remove from
tab** to take it off, together with anything else added into the same copied section. On Home the panel adds to Home. On a narrow window the panel moves below the
tab. **Default** removes the copies with the rest.

**Settings** → **Appearance** changes how the whole window looks: **As Windows** (follows the
Windows light or dark mode, as before), **Light** or **Dark**; the zoom from 80 % to 150 % (Ctrl +
Plus and Ctrl + Minus work too and are remembered); and **Two columns when there is room** (on at
first). **Default** there resets the appearance, colours included. The spacing is compact for
everyone.

**Settings** → **Colours** changes the colours: the accent colour for the highlighted tab and
selected entries (the text on it turns black or white so it stays readable), the status colours
for success, warning and error (the same in both themes), and the base colours of the light and
the dark theme (background, card, card border, field, field border, hover, pressed and three text
shades). Click a colour's swatch and change it with the colour wheel and brightness slider at the
top, or type a hex code such as `#a3a0d8`. **Default colour** brings the blue accent back,
**Default colours** all other colours.

The device menu shows **Device info…** (model, MAC address, serial number, firmware versions,
volume limit and volume display), **Dirac details…** on Dirac models (every slot with its filter
type and the gain and delay per channel, read when opened), **Speaker setup…** (read when opened:
the speaker configuration, and for every present speaker the level in 0.5 dB steps and the
distance in the unit set on the receiver, the crossover per speaker group and the tactile
transducer's level and low-pass; all changeable, also while a Dirac filter is active, with a
warning that the Dirac calibration then no longer matches; a group set to Full Band is shown,
not changeable) and switches the whole receiver off after a confirmation.
**Rename…** asks for a new
name for the shown device (not empty, not used by another device, not `all`; Enter confirms) and
**Remove** removes it from the list after a confirmation; removing the last device opens the
setup screen. Both edit `config.toml` the same careful way as the search below (comments and order
of the other entries stay, the previous file is kept as a `.bak` backup, nothing invalid is
written, a file that changed since the dialog opened is refused) and then reconnect.
**Search for receivers…** looks for receivers on the local network while the dashboard keeps
running and lists them: new receivers and receivers that now have another address ("now 192.0.2.52") with a check
box, receivers that are configured already without one. `config.toml` is edited only when you
press **Apply**, and only with the checked entries: comments and order of the existing entries
stay, the previous file is kept as a `.bak` backup next to it, and nothing invalid is written.
After a successful **Apply** the app reloads the file and reconnects to all receivers; the tab
you were looking at stays selected. **Apply** compares the file with what the search saw: if it
changed meanwhile, a notice asks you to search again, and if the edit is refused for another
reason, a notice says why; in both cases the file and the running dashboard stay as they were.
If `config.toml` cannot be read when the search opens, the search shows why and does not run.
The search only reads from the receivers; it never sends a Telnet command. While a receiver is not
reachable its tab shows a grey status dot (hover it for the status), its last values stay
visible but dimmed with the note "Reconnecting…", and nothing is sent until the connection returns.

Volume above 0 dB is refused unless **Allow loud** is on. The switch applies to the open window
only and is never stored. **Settings** → **Language** changes the language at once and
remembers it; the first start follows the Windows display language. **Settings** →
**Show names from the receiver** (on unless switched off, remembered like the language) shows
the names given on the receiver: a renamed zone titles its card ("Living room (Main zone)"), a
renamed main zone quick select slot labels its button, and hovering a slot shows its name and
source. Factory names keep the app's own labels. Dragging the volume
slider sends at most one command per 100 ms and ends on the value where it was released.

If the folder is not writable, no log file is written and the app runs without one. Closing the
window, or applying a change in the receiver search, can take up to 5 seconds while a receiver
does not answer.

## Checks

`check.ps1` is the definition of done. It runs formatting, a dependency guard, clippy, the tests,
`cargo audit` and the licence check (`cargo about`):

```powershell
pwsh ./check.ps1
```

It needs a Rust toolchain with `rustfmt` and `clippy`, plus `cargo-audit` and `cargo-about`
(`cargo install cargo-audit cargo-about`).

## Real-device tests

`crates/denon-core/tests/real_device.rs` and `crates/denon-cli/tests/real_device.rs` talk to a
physical receiver. They are ignored by default and skip themselves while `DENON_TEST_HOST` is
unset. Most only read: they send queries. The checks that send a set (the CLI latency check sets
the volume the receiver already has) also need `DENON_TEST_ALLOW_WRITES=1` and run only against an
AVC-X3800H, the model they check the receiver reports before the first write. Each returns every
value it changes to the value it read at the start, also after a failed step. They share one
receiver, so they run one at a time (`--test-threads=1`); side by side they fail to read it:

```powershell
$env:DENON_TEST_HOST = "<receiver address>"
cargo test -p denon-core --test real_device -- --ignored --nocapture --test-threads=1
cargo test -p denon-cli --all-features --test real_device -- --ignored --nocapture --test-threads=1
```

## Licence

MIT, see [LICENSE](LICENSE).
