//! The simulated receiver at the ports of a real one, for an app that cannot be given others:
//! `fixed-port-simulator [address] [x3800h|x3600h]`. `address` is the one the app reaches this
//! computer by; from the Android emulator that is 10.0.2.2, the default. Listens on this computer
//! only.
//!
//! Port 18100 takes one command per line and answers each with `ok` and a result, so a test can
//! change what the receiver does:
//!
//! - `line <text>`: the receiver sends this line and keeps its value, as after its remote
//! - `resolution <input> <output>`, `layout <channels>`: what it answers when asked
//! - `scene film|game|television|music|turntable|off`: changes to that source with a signal that goes
//!   with it, `off` to a player that sends none, as also happens when the app chooses the source
//! - `song <cover> <title>`, `station <cover> <title>`: what it plays; `lake.png`, `dunes.png`,
//!   `night.png`, `-` for none, and with `slow-` before the name the picture takes 3 seconds
//! - `queue <title>|<title>`, `progress <position> <duration>` in milliseconds
//! - `seek on|off|refuse`: whether the next titles offer a jump, `refuse` to offer it and take none;
//!   `jumps`: the places the app asked for so far
//! - `reads quick|lost|<milliseconds>`: how long HEOS takes to read the queue, `lost` for ever
//! - `stopped <reason>`: HEOS stops the music for this reason, in words of its own, or without one
//! - `standby on|off`, `drop` (connections end and nothing answers), `back`
//! - `refuse <HEOS command>`: HEOS answers the next of these, as `player/move_queue_item`, with an
//!   error
//! - `sent`, `heos`: what the app sent so far, without its questions, over HEOS first for the player
//!   and then for the queue; `library`: what it asked of the music lists and what it started there
//! - `asked`: every line the app sent, each with how many milliseconds ago
//! - `info <milliseconds>`: how long the receiver takes to tell its model
//! - `nothing`: HEOS plays nothing any more
//! - `account in|out`: whether somebody is signed in to HEOS
//! - `service on|off`: whether Amazon, which nobody signed in to at first, lets the app in
//! - `delay <milliseconds>`: how long HEOS takes for every answer; above 3000 the app gives up
//! - `calibrated on|off`: whether Audyssey is calibrated, which the app learns when it connects again
//! - `unanswered <line>|<line>`: what the receiver leaves without an answer, nothing without a line;
//!   with `unanswered SSAEQEAC ?` the curves of the graphic EQ cannot be read
//! - `favourites <name>|<name>`: other favourites than the ones at the start, none without a name

use std::io::Cursor;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use denon_core::{
    DevicePorts, HistoryKind, LibrarySection, QueueReads, SimulatedMusic, SimulatedReceiver,
    SimulatorProfile,
};
use image::{ImageFormat, Rgb, RgbImage};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const EMULATOR_HOST: &str = "10.0.2.2";
const COVER_PORT: u16 = 18099;
const REMOTE_PORT: u16 = 18100;
/// The address the simulator names itself by over HEOS.
const OWN_ADDRESS: &str = "127.0.0.1";
const SLOW_PREFIX: &str = "slow-";
const SLOW_COVER: Duration = Duration::from_secs(3);
const NO_COVER: &str = "-";
const REQUEST_CAPACITY: usize = 2048;
const COVER_SIDE: u32 = 480;
const NOW_PLAYING_CHANGED: &str =
    r#"{"heos": {"command": "event/player_now_playing_changed", "message": "pid=1"}}"#;
/// Sets the simulator takes without an answer; a real receiver repeats them.
const ECHOED: [&str; 7] = [
    "SLP",
    "Z2SLP",
    "PSTONE CTRL ",
    "PSBAS ",
    "PSTRE ",
    "PSSWL ",
    "PSSWL2 ",
];
const ECHO_POLL: Duration = Duration::from_millis(50);
/// What stands in the recorded answers, and what the app gets instead.
const INVENTED_NAMES: [(&str, &str); 2] =
    [("ARTIST_NAME", "Nora Vale"), ("ALBUM_TITLE", "Open Water")];
const DIRAC_SLOTS: [(&str, &str); 2] = [("OPDLSSL1NAME", "Reference"), ("OPDLSSL2NAME", "Evening")];
const FIRST_SONGS: [&str; 4] = ["Slow River", "Paper Boats", "North Window", "Late Train"];

const TUNEIN: i64 = 3;
const TIDAL: i64 = 10;
const AMAZON: i64 = 13;
const COVERS: [&str; 3] = ["lake.png", "dunes.png", "night.png"];
const STATIONS: [&str; 6] = [
    "Radio North (Jazz)",
    "Harbour FM (News)",
    "Night Owl Radio (Electronic)",
    "Radio South",
    "Classic Coast (Classical)",
    "The Long Wave Station for Everything Between Midnight and Dawn (Talk)",
];
const GENRES: [&str; 7] = [
    "Blues",
    "Classical",
    "Electronic",
    "Folk",
    "Jazz",
    "Pop",
    "Rock",
];
const ALBUMS: [&str; 5] = [
    "Open Water",
    "Paper Boats",
    "North Window",
    "Tin Roof Sessions",
    "Ferry Timetable",
];
const LONG_PLAYLIST: &str = "Long Drive";
const PLAYLISTS: [&str; 3] = ["Evening", "Kitchen", LONG_PLAYLIST];
/// More than HEOS gives out in one page.
const LONG_PLAYLIST_LENGTH: usize = 240;

/// The value of a signal that has none.
const NOTHING: &str = "---";
const SOURCE_PREFIX: &str = "SI";

/// What arrives and leaves while one source plays, in the words of the Telnet lines. The channels
/// are the digits of `OPINFINS` and `OPINFASP`: 0 not there, 1 idle, 2 in use. Pairs are input and
/// output.
struct Scene {
    name: &'static str,
    source: &'static str,
    format: &'static str,
    sample_rate: &'static str,
    layout: &'static str,
    channels: &'static str,
    speakers: &'static str,
    sound_mode: &'static str,
    /// The group of modes it is listed in.
    sound_mode_group: &'static str,
    resolution: [&'static str; 2],
    hdr: [&'static str; 2],
    colour_space: &'static str,
    colour_depth: &'static str,
    colorimetry: &'static str,
}

/// Every speaker that plays in one of the scenes, besides the subwoofers.
const CHANNELS_WITH_A_LEVEL: [&str; 11] = [
    "FL", "FR", "C", "SL", "SR", "SBL", "SBR", "TFL", "TFR", "TRL", "TRR",
];

const NO_PICTURE: [&str; 2] = [NOTHING, NOTHING];
const NO_CODES: &str = "00";
/// What the X3800H sends while its network player sounds; only the layout tells the channels then.
const NO_CHANNELS: &str = "11111111111111000000";
const STEREO_IN: &str = "22111111111111000000";
const STEREO_OUT: &str = "22121111000000000000000110011000";

/// The receiver has 7.1 speakers and four at the ceiling.
const SCENES: [Scene; 6] = [
    Scene {
        name: "film",
        source: "MPLAY",
        format: "Dolby Atmos - TrueHD",
        sample_rate: "48K",
        layout: "3/4/.1",
        channels: "22222222111111000000",
        speakers: "22222222000000000000000220022000",
        sound_mode: "Dolby Atmos",
        sound_mode_group: "MOV",
        resolution: ["4K24", "4K24"],
        hdr: ["HDR10", "HDR10"],
        colour_space: "11",
        colour_depth: "33",
        colorimetry: "55",
    },
    Scene {
        name: "game",
        source: "GAME1",
        format: "PCM",
        sample_rate: "48K",
        layout: "3/4/.1",
        channels: "22222222111111000000",
        speakers: "22222222000000000000000110011000",
        sound_mode: "Multi Ch In",
        sound_mode_group: "GAM",
        resolution: ["1080p60", "4K60"],
        hdr: [NOTHING, NOTHING],
        colour_space: "32",
        colour_depth: "11",
        colorimetry: NO_CODES,
    },
    Scene {
        name: "television",
        source: "TV",
        format: "Dolby Audio - DD+",
        sample_rate: "48K",
        layout: "3/2/.1",
        channels: "22222211111111000000",
        speakers: "22222222000000000000000220022000",
        sound_mode: "Dolby Audio - DD+ + DSurr",
        sound_mode_group: "MOV",
        resolution: NO_PICTURE,
        hdr: NO_PICTURE,
        colour_space: NO_CODES,
        colour_depth: NO_CODES,
        colorimetry: NO_CODES,
    },
    Scene {
        name: "music",
        source: "NET",
        format: "PCM",
        sample_rate: "96K",
        layout: "2/0/.0",
        channels: NO_CHANNELS,
        speakers: STEREO_OUT,
        sound_mode: "Stereo",
        sound_mode_group: "MUS",
        resolution: NO_PICTURE,
        hdr: NO_PICTURE,
        colour_space: NO_CODES,
        colour_depth: NO_CODES,
        colorimetry: NO_CODES,
    },
    Scene {
        name: "turntable",
        source: "PHONO",
        format: "Analog",
        sample_rate: "NON",
        layout: "2/0/.0",
        channels: STEREO_IN,
        speakers: STEREO_OUT,
        sound_mode: "Stereo",
        sound_mode_group: "MUS",
        resolution: NO_PICTURE,
        hdr: NO_PICTURE,
        colour_space: NO_CODES,
        colour_depth: NO_CODES,
        colorimetry: NO_CODES,
    },
    Scene {
        name: "off",
        source: "BD",
        format: "PCM ZERO",
        sample_rate: "NON",
        layout: "2/0/.0",
        channels: STEREO_IN,
        speakers: STEREO_OUT,
        sound_mode: "Stereo",
        sound_mode_group: "MOV",
        resolution: [NOTHING, "1080p50"],
        hdr: NO_PICTURE,
        colour_space: NO_CODES,
        colour_depth: NO_CODES,
        colorimetry: NO_CODES,
    },
];

/// The groups of modes that take any signal, and those of the group for music as it is.
const SOUND_MODE_GROUPS: [&str; 3] = ["MOV", "MUS", "GAM"];
const PURE_SOUND_MODES: [(&str, &str); 2] = [("PUR", "Direct"), ("PUR", "Pure Direct")];
const STEREO: &str = "Stereo";
const ALL_SPEAKERS: &str = "Multi Ch Stereo";

impl Scene {
    /// The list of all modes as the receiver sends it: group, number, whether it is the one used,
    /// and name.
    fn sound_mode_menu(&self) -> String {
        let own = Some(self.sound_mode).filter(|mode| *mode != STEREO);
        let grouped = SOUND_MODE_GROUPS.iter().flat_map(|group| {
            let names = [Some(STEREO), own, Some(ALL_SPEAKERS)];
            names.into_iter().flatten().map(|name| (*group, name))
        });
        let lines: Vec<String> = grouped
            .chain(PURE_SOUND_MODES)
            .enumerate()
            .map(|(index, (group, name))| {
                let is_used = group == self.sound_mode_group && name == self.sound_mode;
                let number = index + 1;
                format!("OPSMLALL {group}{number:02}{}{name}", u8::from(is_used))
            })
            .collect();
        lines.join("\n")
    }

    /// Told line by line and kept for the questions that follow.
    fn play(&self, receiver: &SimulatedReceiver) {
        receiver.set_resolution(self.resolution[0], self.resolution[1]);
        receiver.set_hdr(self.hdr[0], self.hdr[1]);
        for (name, value) in [
            ("SYSDA", self.format),
            ("SSINFAISFSV", self.sample_rate),
            ("SSINFAISFOR", self.layout),
            ("OPINFINS", self.channels),
            ("OPINFASP", self.speakers),
            ("SSINFSIGCOS", self.colour_space),
            ("SSINFSIGPIX", self.colour_depth),
            ("SSINFSIGECI", self.colorimetry),
        ] {
            receiver.change_in_setup_menu(name, value);
            receiver.inject_line(&format!("{name} {value}"));
        }
        receiver.replace_sound_mode_menu(&self.sound_mode_menu());
        for (name, sides) in [("SSINFSIGRES", self.resolution), ("SSINFSIGHDR", self.hdr)] {
            receiver.inject_line(&format!("{name} I{}", sides[0]));
            receiver.inject_line(&format!("{name} O{}", sides[1]));
        }
    }
}

fn id_of(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// The music to choose from, with covers loaded from `address`.
struct Shelf<'a> {
    address: &'a str,
}

impl Shelf<'_> {
    /// Every fifth entry has no picture.
    fn pictured(&self, index: usize, entry: SimulatedMusic) -> SimulatedMusic {
        if index % 5 == 3 {
            return entry;
        }
        let cover = COVERS[index % COVERS.len()];
        entry.with_picture(&cover_url(self.address, cover))
    }

    fn all(
        &self,
        names: &[&str],
        entry: impl Fn(&str, &str) -> SimulatedMusic,
    ) -> Vec<SimulatedMusic> {
        let entries = names.iter().enumerate();
        entries
            .map(|(index, name)| self.pictured(index, entry(name, &id_of(name))))
            .collect()
    }

    fn fill(&self, receiver: &SimulatedReceiver) {
        let stations = self.all(&STATIONS, SimulatedMusic::station);
        let songs = self.all(&FIRST_SONGS, SimulatedMusic::song);
        let albums = self.all(&ALBUMS, SimulatedMusic::album);
        let playlists = self.all(&PLAYLISTS, SimulatedMusic::playlist);
        for (section, entries) in [
            (LibrarySection::Favourites, stations[..5].to_vec()),
            (
                LibrarySection::History(HistoryKind::Stations),
                stations[1..].to_vec(),
            ),
            (LibrarySection::History(HistoryKind::Tracks), songs.clone()),
            (LibrarySection::Playlists, playlists.clone()),
        ] {
            receiver.set_heos_library(section, entries);
        }
        for (source, cover) in [(TUNEIN, "dunes.png"), (TIDAL, "night.png")] {
            receiver.set_heos_source_picture(source, &cover_url(self.address, cover));
        }
        self.fill_radio(receiver, &stations);
        self.fill_service(receiver, &albums, &songs, playlists);
        receiver.set_heos_level(AMAZON, None, albums);
    }

    fn fill_radio(&self, receiver: &SimulatedReceiver, stations: &[SimulatedMusic]) {
        let genres = GENRES.map(|genre| SimulatedMusic::folder(genre, genre));
        for genre in GENRES {
            receiver.set_heos_level(TUNEIN, Some(genre), stations.to_vec());
        }
        receiver.set_heos_level(TUNEIN, None, genres.to_vec());
        receiver.set_heos_searches(TUNEIN, &[(4, "Station", stations.to_vec())]);
    }

    fn fill_service(
        &self,
        receiver: &SimulatedReceiver,
        albums: &[SimulatedMusic],
        songs: &[SimulatedMusic],
        playlists: Vec<SimulatedMusic>,
    ) {
        let top = [
            SimulatedMusic::folder("Albums", "albums"),
            SimulatedMusic::folder("Playlists", "playlists"),
            SimulatedMusic::folder("Empty Folder", "empty"),
        ];
        receiver.set_heos_level(TIDAL, None, top.to_vec());
        receiver.set_heos_level(TIDAL, Some("albums"), albums.to_vec());
        receiver.set_heos_level(TIDAL, Some("playlists"), playlists.clone());
        for name in ALBUMS.iter().chain(&PLAYLISTS) {
            receiver.set_heos_level(TIDAL, Some(&id_of(name)), songs.to_vec());
        }
        // The first page holds only what is of no use to the app.
        let useless = |number: usize| SimulatedMusic::unusable(&format!("Not for sale {number}"));
        let song = |number: usize| {
            let name = format!("Track {number}");
            self.pictured(number, SimulatedMusic::song(&name, &name))
        };
        let long = (1..=100)
            .map(useless)
            .chain((1..=LONG_PLAYLIST_LENGTH).map(song));
        receiver.set_heos_level(TIDAL, Some(&id_of(LONG_PLAYLIST)), long.collect());
        let artist = SimulatedMusic::artist("Nora Vale", "albums");
        let kinds = [
            (1, "Artist", vec![artist]),
            (2, "Album", albums.to_vec()),
            (3, "Playlist", playlists),
        ];
        receiver.set_heos_searches(TIDAL, &kinds);
    }
}

fn cover_url(address: &str, cover: &str) -> String {
    format!("http://{address}:{COVER_PORT}/{cover}")
}

async fn listen(port: u16) -> TcpListener {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap_or_else(|error| panic!("port {port} is not free: {error}"))
}

async fn connect(port: u16) -> Option<TcpStream> {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.ok()
}

async fn forward(port: u16, to: u16) {
    let listener = listen(port).await;
    while let Ok((mut app, _)) = listener.accept().await {
        tokio::spawn(async move {
            if let Some(mut receiver) = connect(to).await {
                // Ends with either side, which is all there is to know.
                let _ = tokio::io::copy_bidirectional(&mut app, &mut receiver).await;
            }
        });
    }
}

/// HEOS names the receiver by its address, and the app looks for the one it connected to.
async fn forward_heos(port: u16, to: u16, address: String) {
    let listener = listen(port).await;
    while let Ok((app, _)) = listener.accept().await {
        let address = address.clone();
        tokio::spawn(async move {
            let Some(receiver) = connect(to).await else {
                return;
            };
            let (mut from_app, mut to_app) = app.into_split();
            let (from_receiver, mut to_receiver) = receiver.into_split();
            let questions = tokio::io::copy(&mut from_app, &mut to_receiver);
            let answers = async {
                let mut lines = BufReader::new(from_receiver).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut line = line.replace(OWN_ADDRESS, &address) + "\r\n";
                    for (recorded, invented) in INVENTED_NAMES {
                        line = line.replace(recorded, invented);
                    }
                    if to_app.write_all(line.as_bytes()).await.is_err() {
                        return;
                    }
                }
            };
            tokio::select! {
                _ = questions => {}
                () = answers => {}
            }
        });
    }
}

/// `at` within `0.0..=1.0` between two colours.
fn between(first: [f32; 3], second: [f32; 3], at: f32) -> Rgb<u8> {
    let mixed: [f32; 3] =
        std::array::from_fn(|part| first[part] + (second[part] - first[part]) * at);
    Rgb(mixed.map(|part| part as u8))
}

/// Drawn from their formula: light over water, hills of sand, a moon.
fn draw(name: &str) -> Option<RgbImage> {
    let paint: fn(f32, f32) -> Rgb<u8> = match name {
        "lake.png" => |x, y| {
            let wave = ((y * 40.0).sin() * 0.5 + (x * 9.0).cos() * 0.5) * 0.12;
            between(
                [24.0, 86.0, 122.0],
                [198.0, 226.0, 214.0],
                (1.0 - y + wave).clamp(0.0, 1.0),
            )
        },
        "dunes.png" => |x, y| {
            let ridge = 0.55 + (x * 5.0).sin() * 0.12;
            if y < ridge {
                return between([236.0, 178.0, 118.0], [250.0, 226.0, 190.0], y);
            }
            between([176.0, 84.0, 48.0], [92.0, 38.0, 34.0], (y - ridge) * 2.0)
        },
        "night.png" => |x, y| {
            let distance = ((x - 0.68).powi(2) + (y - 0.32).powi(2)).sqrt();
            if distance < 0.14 {
                return Rgb([240, 236, 214]);
            }
            between(
                [28.0, 26.0, 66.0],
                [8.0, 10.0, 24.0],
                (y + distance * 0.4).min(1.0),
            )
        },
        _ => return None,
    };
    let part = |pixel: u32| pixel as f32 / COVER_SIDE as f32;
    let paint = |x, y| paint(part(x), part(y));
    Some(RgbImage::from_fn(COVER_SIDE, COVER_SIDE, paint))
}

fn cover_file(name: &str) -> Option<Vec<u8>> {
    let mut file = Cursor::new(Vec::new());
    draw(name)?.write_to(&mut file, ImageFormat::Png).ok()?;
    Some(file.into_inner())
}

async fn answer_cover(mut stream: TcpStream) -> std::io::Result<()> {
    let mut request = vec![0; REQUEST_CAPACITY];
    let length = stream.read(&mut request).await?;
    let request = String::from_utf8_lossy(&request[..length]).into_owned();
    let path = request.split(' ').nth(1).unwrap_or_default();
    let name = path.trim_start_matches('/');
    if name.starts_with(SLOW_PREFIX) {
        tokio::time::sleep(SLOW_COVER).await;
    }
    let file = cover_file(name.trim_start_matches(SLOW_PREFIX));
    let status = if file.is_some() {
        "200 OK"
    } else {
        "404 Not Found"
    };
    let file = file.unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        file.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&file).await
}

async fn serve_covers() {
    let listener = listen(COVER_PORT).await;
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(async move {
            // The app may have given up on the picture.
            let _ = answer_cover(stream).await;
        });
    }
}

async fn answer_sets(receiver: Arc<SimulatedReceiver>) {
    let mut seen = 0;
    loop {
        let sent = receiver.sent_lines();
        for (_, line) in &sent[seen..] {
            let is_echoed = ECHOED.iter().any(|set| line.starts_with(set));
            if is_echoed && !line.ends_with('?') {
                receiver.inject_line(line);
            }
            let source = line.strip_prefix(SOURCE_PREFIX);
            let scene = SCENES.iter().find(|scene| source == Some(scene.source));
            if let Some(scene) = scene {
                scene.play(&receiver);
            }
        }
        seen = sent.len();
        tokio::time::sleep(ECHO_POLL).await;
    }
}

/// The remote of the tests.
struct Remote {
    receiver: Arc<SimulatedReceiver>,
    /// The address the app loads covers from.
    address: String,
}

impl Remote {
    fn play(&self, kind: &str, rest: &str) -> Result<(), &'static str> {
        let (cover, title) = rest.split_once(' ').ok_or("needs a cover and a title")?;
        let url = if cover == NO_COVER {
            String::new()
        } else {
            cover_url(&self.address, cover)
        };
        self.receiver.set_heos_media_kind(kind);
        self.receiver.set_heos_image_url(&url);
        self.receiver.set_now_playing_song(title);
        self.receiver.inject_heos_event(NOW_PLAYING_CHANGED);
        Ok(())
    }

    fn scene(&self, name: &str) -> Result<(), &'static str> {
        let scene = SCENES.iter().find(|scene| scene.name == name);
        let scene = scene.ok_or("no such scene")?;
        self.receiver
            .inject_line(&format!("{SOURCE_PREFIX}{}", scene.source));
        scene.play(&self.receiver);
        Ok(())
    }

    fn progress(&self, rest: &str) -> Option<()> {
        let (position, duration) = rest.split_once(' ')?;
        let (position, duration) = (position.parse().ok()?, duration.parse().ok()?);
        self.receiver.inject_heos_progress(position, duration);
        Some(())
    }

    fn favourites(&self, names: &str) {
        let shelf = Shelf {
            address: &self.address,
        };
        let names: Vec<&str> = names.split('|').filter(|name| !name.is_empty()).collect();
        let entries = shelf.all(&names, SimulatedMusic::station);
        self.receiver
            .set_heos_library(LibrarySection::Favourites, entries);
    }

    fn sent(&self) -> String {
        let lines = self.receiver.sent_lines();
        let sets = lines.iter().map(|(_, line)| line.as_str());
        let sets: Vec<&str> = sets.filter(|line| !line.ends_with('?')).collect();
        sets.join(";")
    }

    fn asked(&self) -> String {
        let lines = self.receiver.sent_lines();
        let asked: Vec<String> = lines
            .iter()
            .map(|(at, line)| format!("{} {line}", at.elapsed().as_millis()))
            .collect();
        asked.join(";")
    }

    fn carry_out(&self, line: &str) -> Result<String, &'static str> {
        let receiver = &self.receiver;
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "line" => receiver.inject_line(rest),
            "resolution" => {
                let sides = rest.split_once(' ').ok_or("needs an input and an output")?;
                receiver.set_resolution(sides.0, sides.1);
            }
            "scene" => self.scene(rest)?,
            "layout" => receiver.set_channel_layout(rest),
            "song" | "station" => self.play(word, rest)?,
            "queue" => receiver.set_heos_queue(&rest.split('|').collect::<Vec<_>>()),
            "progress" => self.progress(rest).ok_or("needs two times")?,
            "seek" => {
                receiver.set_seek_offered(rest != "off");
                receiver.set_seek_refused(rest == "refuse");
            }
            "jumps" => return Ok(receiver.seeks().join(";")),
            "reads" => receiver.set_heos_queue_reads(match rest {
                "quick" => QueueReads::AtOnce,
                "lost" => QueueReads::Lost,
                rest => {
                    let milliseconds = rest.parse().map_err(|_| "needs milliseconds")?;
                    QueueReads::Slow(Duration::from_millis(milliseconds))
                }
            }),
            "stopped" => {
                receiver.inject_heos_playback_error((!rest.is_empty()).then_some(rest));
            }
            "standby" => receiver.set_standby(rest == "on"),
            "drop" => {
                receiver.set_answering(false);
                receiver.drop_connections();
            }
            "back" => receiver.set_answering(true),
            "sent" => return Ok(self.sent()),
            "asked" => return Ok(self.asked()),
            "info" => {
                let milliseconds = rest.parse().map_err(|_| "needs milliseconds")?;
                receiver.delay_device_info(Duration::from_millis(milliseconds));
            }
            "nothing" => receiver.play_nothing_on_heos(),
            "account" => receiver.set_heos_signed_in(rest == "in"),
            "calibrated" => receiver.set_audyssey_calibrated(rest == "on"),
            "unanswered" => {
                let lines: Vec<&str> = rest.split('|').filter(|line| !line.is_empty()).collect();
                receiver.set_unanswered(&lines);
            }
            "service" => receiver.set_heos_service_refusing(AMAZON, rest != "on"),
            "delay" => {
                let milliseconds = rest.parse().map_err(|_| "needs milliseconds")?;
                receiver.set_heos_reply_delay(Duration::from_millis(milliseconds));
            }
            "favourites" => self.favourites(rest),
            "library" => return Ok(receiver.heos_library_requests().join(";")),
            "heos" => {
                let mut requests = receiver.heos_playback_requests();
                requests.extend(receiver.heos_queue_requests());
                return Ok(requests.join(";"));
            }
            "refuse" => receiver.fail_heos_command(rest, "Processing previous command"),
            _ => return Err("unknown command"),
        }
        Ok(String::new())
    }

    async fn serve(&self) {
        let listener = listen(REMOTE_PORT).await;
        println!("ready");
        while let Ok((stream, _)) = listener.accept().await {
            let (commands, mut answers) = stream.into_split();
            let mut commands = BufReader::new(commands).lines();
            while let Ok(Some(command)) = commands.next_line().await {
                let answer = match self.carry_out(&command) {
                    Ok(result) => format!("ok {result}"),
                    Err(problem) => format!("error {problem}"),
                };
                let answer = format!("{}\n", answer.trim_end());
                if answers.write_all(answer.as_bytes()).await.is_err() {
                    break;
                }
            }
        }
    }
}

#[tokio::main]
async fn main() {
    let mut arguments = std::env::args().skip(1);
    let address = arguments.next().unwrap_or_else(|| EMULATOR_HOST.to_owned());
    let profile = match arguments.next().as_deref() {
        None | Some("x3800h") => SimulatorProfile::X3800h,
        Some("x3600h") => SimulatorProfile::X3600h,
        Some(other) => panic!("no such model: {other}"),
    };
    let receiver = Arc::new(SimulatedReceiver::start(profile).await);
    let simulated = receiver.device_ports();
    let real = DevicePorts::default();
    for (port, to) in [
        (real.telnet, simulated.telnet),
        (real.device_info, simulated.device_info),
        (real.web_control_http, simulated.web_control_http),
        (real.web_control_https, simulated.web_control_https),
        (real.dirac, simulated.dirac),
        (real.upnp, simulated.upnp),
    ] {
        tokio::spawn(forward(port, to));
    }
    tokio::spawn(forward_heos(real.heos, simulated.heos, address.clone()));
    tokio::spawn(serve_covers());
    tokio::spawn(answer_sets(Arc::clone(&receiver)));
    receiver.set_heos_queue(&FIRST_SONGS);
    Shelf { address: &address }.fill(&receiver);
    if profile == SimulatorProfile::X3800h {
        for (value, name) in DIRAC_SLOTS {
            receiver.change_in_setup_menu(value, name);
        }
    }
    // Told only after a step, as by a real receiver.
    for channel in CHANNELS_WITH_A_LEVEL {
        receiver.change_in_setup_menu(&format!("CV{channel}"), "50");
    }
    let remote = Remote { receiver, address };
    let playing = format!("lake.png {}", FIRST_SONGS[0]);
    remote.play("song", &playing).expect("a cover and a title");
    remote.serve().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cover_is_a_picture_of_its_own() {
        let covers = ["lake.png", "dunes.png", "night.png"].map(|name| cover_file(name).unwrap());
        for cover in &covers {
            assert_eq!(image::guess_format(cover).unwrap(), ImageFormat::Png);
        }
        assert!(covers[0] != covers[1] && covers[1] != covers[2]);
        assert_eq!(cover_file("other.png"), None);
    }

    #[tokio::test]
    async fn the_remote_changes_the_receiver_and_names_mistakes() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let remote = Remote {
            receiver: Arc::new(receiver),
            address: EMULATOR_HOST.to_owned(),
        };
        for command in [
            "line MV40",
            "song night.png Late Train",
            "standby on",
            "nothing",
            "account out",
            "service on",
            "delay 4000",
            "refuse player/move_queue_item",
            "info 800",
            "asked",
            "calibrated off",
            "unanswered SSAEQEAC ?|PSDEH ?",
            "unanswered",
            "favourites",
            "favourites Radio North|Radio South",
        ] {
            assert_eq!(remote.carry_out(command), Ok(String::new()), "{command}");
        }
        assert!(remote.carry_out("song night.png").is_err());
        assert!(remote.carry_out("dance").is_err());
        assert!(remote.carry_out("delay long").is_err());
        assert!(remote.carry_out("scene opera").is_err());
        for scene in SCENES {
            let command = format!("scene {}", scene.name);
            assert_eq!(remote.carry_out(&command), Ok(String::new()), "{command}");
        }
    }

    #[test]
    fn the_sound_mode_list_marks_the_one_of_the_scene() {
        for scene in SCENES {
            let menu = scene.sound_mode_menu();
            let used: Vec<&str> = menu
                .lines()
                .filter(|line| line.get(14..15) == Some("1"))
                .collect();
            assert_eq!(used.len(), 1, "{menu}");
            assert!(used[0].ends_with(scene.sound_mode), "{menu}");
        }
    }

    /// Digits of another length are taken for those of an unknown model.
    #[test]
    fn every_scene_has_a_digit_for_each_channel() {
        for scene in SCENES {
            assert_eq!(scene.channels.len(), 20, "{}", scene.name);
            assert_eq!(scene.speakers.len(), 32, "{}", scene.name);
        }
    }
}
