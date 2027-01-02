//! Finding and starting music through HEOS: favourites, history, playlists and the music services.
//! Every list is read when asked, because HEOS does not tell when one changes.

use std::sync::Arc;

use denon_core::{
    BrowseContainer, BrowseEntry, BrowseEntryKind, BrowseLocation, BrowsePage, ConnectionState,
    Error, HistoryKind, LibraryIds, LibraryItem, LibraryItemKind, LibraryPage, LibrarySection,
    MusicSource, NOT_ON_HEOS_SOURCE, QueueMode, ReceiverHandle, SearchCriterion,
    station_name_and_genre,
};

use crate::session::{Engine, Session};

/// The lists of the HEOS account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MusicSection {
    Favourites,
    RecentStations,
    RecentTracks,
    Playlists,
}

impl From<MusicSection> for LibrarySection {
    fn from(section: MusicSection) -> Self {
        match section {
            MusicSection::Favourites => Self::Favourites,
            MusicSection::RecentStations => Self::History(HistoryKind::Stations),
            MusicSection::RecentTracks => Self::History(HistoryKind::Tracks),
            MusicSection::Playlists => Self::Playlists,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MusicKind {
    Station,
    Track,
    Album,
    Playlist,
    Artist,
    /// A media server or a USB stick.
    Server,
    Folder,
    Other,
}

impl From<BrowseEntryKind> for MusicKind {
    fn from(kind: BrowseEntryKind) -> Self {
        match kind {
            BrowseEntryKind::Station => Self::Station,
            BrowseEntryKind::Track => Self::Track,
            BrowseEntryKind::Album => Self::Album,
            BrowseEntryKind::Playlist => Self::Playlist,
            BrowseEntryKind::Artist => Self::Artist,
            BrowseEntryKind::Server => Self::Server,
            BrowseEntryKind::Container => Self::Folder,
            BrowseEntryKind::Other => Self::Other,
        }
    }
}

impl From<MusicKind> for BrowseEntryKind {
    fn from(kind: MusicKind) -> Self {
        match kind {
            MusicKind::Station => Self::Station,
            MusicKind::Track => Self::Track,
            MusicKind::Album => Self::Album,
            MusicKind::Playlist => Self::Playlist,
            MusicKind::Artist => Self::Artist,
            MusicKind::Server => Self::Server,
            MusicKind::Folder => Self::Container,
            MusicKind::Other => Self::Other,
        }
    }
}

impl From<LibraryItemKind> for MusicKind {
    fn from(kind: LibraryItemKind) -> Self {
        match kind {
            LibraryItemKind::Station => Self::Station,
            LibraryItemKind::Track => Self::Track,
            LibraryItemKind::Playlist => Self::Playlist,
        }
    }
}

/// One step into the music services. A place is the list of steps that lead to it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MusicStep {
    /// Every place begins with one, and it stands nowhere else.
    Source {
        id: i64,
        name: String,
    },
    Server {
        id: i64,
        name: String,
    },
    Folder {
        id: String,
        name: String,
    },
}

/// A music service, or the media servers of the network.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MusicService {
    pub name: String,
    /// For `Session::cover`; `None` when there is no picture.
    pub image_url: Option<String>,
    pub opens: MusicStep,
}

/// What HEOS needs to play or remove an entry; only to be handed back.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MusicKey {
    pub source_id: i64,
    pub container_id: Option<String>,
    pub media_id: Option<String>,
    /// The place of a favourite, from 1; `None` for anything else.
    pub favourite: Option<u32>,
}

/// An entry of a list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MusicItem {
    /// As HEOS calls it.
    pub name: String,
    /// The name without what `genre` holds.
    pub title: String,
    /// What HEOS adds to the name of a station.
    pub genre: Option<String>,
    pub kind: MusicKind,
    /// For `Session::cover`; `None` when there is no picture.
    pub image_url: Option<String>,
    pub playable: bool,
    /// Where it leads, added to the steps of the list it stands in; `None` for what only plays.
    pub opens: Option<MusicStep>,
    /// Takes every `PlayHow`, not only `Now`.
    pub can_queue: bool,
    /// A favourite that `remove_favourite` takes.
    pub can_remove: bool,
    pub key: MusicKey,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MusicPage {
    pub items: Vec<MusicItem>,
    /// Where the next page starts; `None` at the end, and always for a `MusicSection`. A page can
    /// be empty and still have a next one.
    pub next: Option<u32>,
    /// How many entries HEOS has, also beyond the ones read.
    pub total: u32,
}

/// What can be searched for in a service, in the words of HEOS.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MusicSearchKind {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayHow {
    Now,
    /// After the title that plays.
    Next,
    AtEnd,
    /// Plays at once, and the queue holds nothing else.
    ReplaceQueue,
}

impl From<PlayHow> for QueueMode {
    fn from(how: PlayHow) -> Self {
        match how {
            PlayHow::Now => Self::PlayNow,
            PlayHow::Next => Self::PlayNext,
            PlayHow::AtEnd => Self::AddToEnd,
            PlayHow::ReplaceQueue => Self::ReplaceAndPlay,
        }
    }
}

/// Why music was not read, played, saved or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum MusicError {
    #[error("the receiver is not connected")]
    NotConnected,
    /// The receiver is connected, but HEOS did not answer in time.
    #[error("no answer from HEOS")]
    NoAnswer,
    #[error("no HEOS account is signed in")]
    SignedOut,
    #[error("the music service is not signed in")]
    ServiceSignedOut,
    /// Nothing was sent.
    #[error("the main zone is off")]
    ReceiverOff,
    /// The favourites are not the ones shown any more; nothing was played.
    #[error("the favourites have changed")]
    Changed,
    /// The main zone plays another input, see `choose_source` of `Session::play_music`.
    #[error("the main zone plays another input")]
    OtherSource,
    /// Anything else; `detail` is English and for a report of the problem, not for the screen.
    #[error("{detail}")]
    Failed { detail: String },
}

#[uniffi::export]
impl Session {
    /// At most the first 100 entries; `MusicPage::total` tells how many there are.
    pub async fn music_section(&self, section: MusicSection) -> Result<MusicPage, MusicError> {
        self.music(move |music| async move { music.section(section).await })
            .await
    }

    /// The services and servers that `browse_music` can start from.
    pub async fn music_sources(&self) -> Result<Vec<MusicService>, MusicError> {
        self.music(|music| async move { music.sources().await })
            .await
    }

    /// The entries of the place `path` leads to, from `start` on: 0, then `MusicPage::next`.
    pub async fn browse_music(
        &self,
        path: Vec<MusicStep>,
        start: u32,
    ) -> Result<MusicPage, MusicError> {
        self.music(move |music| async move { music.browse(&path, start).await })
            .await
    }

    /// `source_id` is that of the last source or server on the way; nothing for one without search.
    pub async fn music_search_kinds(
        &self,
        source_id: i64,
    ) -> Result<Vec<MusicSearchKind>, MusicError> {
        self.music(move |music| async move { music.search_kinds(source_id).await })
            .await
    }

    /// What `text` finds, from `start` on as in `browse_music`.
    pub async fn search_music(
        &self,
        source_id: i64,
        kind_id: i64,
        text: String,
        start: u32,
    ) -> Result<MusicPage, MusicError> {
        self.music(move |music| async move { music.search(source_id, kind_id, &text, start).await })
            .await
    }

    /// Plays or queues an entry. While the main zone plays another input this ends as
    /// `OtherSource`, unless `choose_source` allows to change that first. A station takes `Now`
    /// only.
    pub async fn play_music(
        &self,
        item: MusicItem,
        how: PlayHow,
        choose_source: bool,
    ) -> Result<(), MusicError> {
        self.music(move |music| async move { music.play(&item, how, choose_source).await })
            .await
    }

    /// Makes the station that plays a favourite.
    pub async fn save_station(&self) -> Result<(), MusicError> {
        self.music(|music| async move { music.save_station().await })
            .await
    }

    pub async fn remove_favourite(&self, item: MusicItem) -> Result<(), MusicError> {
        self.music(move |music| async move { music.remove_favourite(&item).await })
            .await
    }
}

impl Session {
    async fn music<T, F>(
        &self,
        task: impl FnOnce(Music) -> F + Send + 'static,
    ) -> Result<T, MusicError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, MusicError>> + Send + 'static,
    {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move { task(engine.music()?).await })
            .await
    }
}

impl Engine {
    fn music(&self) -> Result<Music, MusicError> {
        let tasks = self.tasks().ok_or(MusicError::NotConnected)?;
        let music = Music(tasks.handle.clone());
        if !music.is_online() {
            return Err(MusicError::NotConnected);
        }
        Ok(music)
    }
}

/// The music of the open connection.
struct Music(ReceiverHandle);

impl Music {
    fn is_online(&self) -> bool {
        self.0.snapshot().connection == ConnectionState::Online
    }

    fn told<T>(&self, result: Result<T, Error>) -> Result<T, MusicError> {
        result.map_err(|error| music_error(error, self.is_online()))
    }

    async fn section(&self, section: MusicSection) -> Result<MusicPage, MusicError> {
        self.told(self.0.read_library(section.into()).await)
            .map(library_page)
    }

    async fn sources(&self) -> Result<Vec<MusicService>, MusicError> {
        let sources = self.told(self.0.music_sources().await)?;
        let browsable = sources.into_iter().filter(MusicSource::is_browsable);
        Ok(browsable.map(service).collect())
    }

    async fn browse(&self, path: &[MusicStep], start: u32) -> Result<MusicPage, MusicError> {
        let location =
            location(path).ok_or_else(|| failed(format!("these steps lead nowhere: {path:?}")))?;
        let page = self.0.browse(&location, start as usize).await;
        browse_page(self.told(page)?, start)
    }

    async fn search_kinds(&self, source_id: i64) -> Result<Vec<MusicSearchKind>, MusicError> {
        let kinds = self.told(self.0.search_criteria(source_id).await)?;
        let kind = |SearchCriterion { id, name, .. }| MusicSearchKind { id, name };
        Ok(kinds.into_iter().map(kind).collect())
    }

    async fn search(
        &self,
        source_id: i64,
        kind_id: i64,
        text: &str,
        start: u32,
    ) -> Result<MusicPage, MusicError> {
        let page = self
            .0
            .search(source_id, kind_id, text, start as usize)
            .await;
        browse_page(self.told(page)?, start)
    }

    async fn play(
        &self,
        item: &MusicItem,
        how: PlayHow,
        choose_source: bool,
    ) -> Result<(), MusicError> {
        self.require_main_zone_on()?;
        let switches = choose_source && !self.told(self.0.plays_heos_source().await)?;
        let favourite = item.key.favourite.map(|place| favourite(item, place));
        let result = match (favourite, switches) {
            (Some(favourite), true) => self.0.select_source_and_play(&favourite).await,
            (Some(favourite), false) => self.0.play_library_item(&favourite).await,
            (None, true) => {
                self.0
                    .select_source_and_play_entry(&entry(item), how.into())
                    .await
            }
            (None, false) => self.0.play_entry(&entry(item), how.into()).await,
        };
        self.told(result)
    }

    async fn save_station(&self) -> Result<(), MusicError> {
        self.require_main_zone_on()?;
        self.told(self.0.add_favourite().await)
    }

    async fn remove_favourite(&self, item: &MusicItem) -> Result<(), MusicError> {
        let place = item.key.favourite;
        let place = place.ok_or_else(|| failed("this entry is no favourite".to_owned()))?;
        self.told(self.0.remove_favourite(&favourite(item, place)).await)
    }

    /// Choosing a source would switch the receiver on, which nobody asked for.
    fn require_main_zone_on(&self) -> Result<(), MusicError> {
        if self.0.snapshot().state.main.power == Some(false) {
            return Err(MusicError::ReceiverOff);
        }
        Ok(())
    }
}

fn failed(detail: String) -> MusicError {
    MusicError::Failed { detail }
}

/// Without a catch-all: a new error of the core has to be given its reason here. HEOS has a
/// connection of its own, so its failure says nothing about the receiver's: that is `is_online`.
fn music_error(error: Error, is_online: bool) -> MusicError {
    match error {
        Error::Connection(_) | Error::HeosConnection(_) | Error::Unconfirmed { .. }
            if is_online =>
        {
            MusicError::NoAnswer
        }
        Error::Connection(_)
        | Error::HeosConnection(_)
        | Error::Unconfirmed { .. }
        | Error::Shutdown => MusicError::NotConnected,
        Error::HeosSignedOut(_) => MusicError::SignedOut,
        Error::HeosServiceUnavailable(_) => MusicError::ServiceSignedOut,
        Error::FavouriteMoved(_) | Error::QueueChanged(_) => MusicError::Changed,
        // Another input was chosen before HEOS became the source.
        Error::Superseded => MusicError::OtherSource,
        Error::Unsupported(reason) if reason == NOT_ON_HEOS_SOURCE => MusicError::OtherSource,
        Error::Unsupported(_)
        | Error::OutOfRange(_)
        | Error::DeviceReported(_)
        | Error::DiracSlotsMissing
        | Error::QuietLimit(_)
        | Error::HdmiTestRefused(_)
        | Error::Unreadable { .. }
        | Error::Malformed(_)
        | Error::Configuration(_)
        | Error::SoundModeEntryNotReached(_) => failed(error.to_string()),
    }
}

/// `None` for steps that lead nowhere.
fn location(path: &[MusicStep]) -> Option<BrowseLocation> {
    let (first, further) = path.split_first()?;
    let MusicStep::Source { id, name } = first else {
        return None;
    };
    let source = BrowseLocation::source(*id, name);
    further.iter().try_fold(source, |place, step| match step {
        MusicStep::Source { .. } => None,
        MusicStep::Server { id, name } => Some(BrowseLocation {
            parent: Some(Box::new(place)),
            ..BrowseLocation::source(*id, name)
        }),
        MusicStep::Folder { id, name } => Some(place.opened(BrowseContainer {
            id: id.clone(),
            name: name.clone(),
        })),
    })
}

fn service(source: MusicSource) -> MusicService {
    MusicService {
        name: source.name.clone(),
        image_url: source.image_url,
        opens: MusicStep::Source {
            id: source.id,
            name: source.name,
        },
    }
}

fn count(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

fn library_page(page: LibraryPage) -> MusicPage {
    MusicPage {
        total: count(page.total),
        next: None,
        items: page.items.into_iter().map(library_item).collect(),
    }
}

/// A page from another place than asked for would show entries twice or leave some out.
fn browse_page(page: BrowsePage, start: u32) -> Result<MusicPage, MusicError> {
    if page.start != start as usize {
        let place = page.start;
        return Err(failed(format!(
            "page from place {place} instead of {start}"
        )));
    }
    let next = (page.remaining() > 0).then(|| count(page.next));
    let items = page.entries.into_iter().map(browse_item);
    Ok(MusicPage {
        // A folder without an id of its own cannot be opened.
        items: items
            .filter(|item| item.playable || item.opens.is_some())
            .collect(),
        next,
        total: count(page.total),
    })
}

/// The name without the genre, and the genre.
fn title_and_genre(name: &str, kind: MusicKind) -> (String, Option<String>) {
    let (title, genre) = match kind {
        MusicKind::Station => station_name_and_genre(name),
        _ => (name, None),
    };
    (title.to_owned(), genre.map(str::to_owned))
}

fn key(ids: LibraryIds) -> MusicKey {
    MusicKey {
        source_id: ids.source_id,
        container_id: ids.container_id,
        media_id: ids.media_id,
        favourite: ids.preset.map(count),
    }
}

fn library_item(item: LibraryItem) -> MusicItem {
    let kind = item.kind.into();
    let (title, genre) = title_and_genre(&item.name, kind);
    let is_favourite = item.ids.preset.is_some();
    MusicItem {
        name: item.name,
        title,
        genre,
        kind,
        image_url: item.image_url,
        playable: true,
        opens: None,
        can_queue: kind != MusicKind::Station,
        // HEOS removes a favourite by this id.
        can_remove: is_favourite && item.ids.media_id.is_some(),
        key: key(item.ids),
    }
}

fn browse_item(entry: BrowseEntry) -> MusicItem {
    let kind = entry.kind.into();
    let (title, genre) = title_and_genre(&entry.name, kind);
    let name = entry.name.clone();
    let opens = match kind {
        MusicKind::Server => Some(MusicStep::Server {
            id: entry.ids.source_id,
            name,
        }),
        _ => {
            let container = entry.ids.container_id.clone();
            let container = container.filter(|_| entry.container);
            container.map(|id| MusicStep::Folder { id, name })
        }
    };
    MusicItem {
        name: entry.name,
        title,
        genre,
        kind,
        image_url: entry.image_url,
        playable: entry.playable,
        opens,
        can_queue: entry.playable && kind != MusicKind::Station,
        can_remove: false,
        key: key(entry.ids),
    }
}

fn ids(key: &MusicKey) -> LibraryIds {
    LibraryIds {
        source_id: key.source_id,
        container_id: key.container_id.clone(),
        media_id: key.media_id.clone(),
        preset: key.favourite.map(|place| place as usize),
    }
}

fn favourite(item: &MusicItem, place: u32) -> LibraryItem {
    LibraryItem {
        name: item.name.clone(),
        kind: LibraryItemKind::Station,
        ids: LibraryIds {
            preset: Some(place as usize),
            ..ids(&item.key)
        },
        image_url: item.image_url.clone(),
    }
}

/// History and playlists as well: HEOS starts them like the same thing in a service, and only that
/// way takes every `PlayHow`.
fn entry(item: &MusicItem) -> BrowseEntry {
    BrowseEntry {
        name: item.name.clone(),
        kind: item.kind.into(),
        ids: ids(&item.key),
        playable: item.playable,
        container: item.opens.is_some(),
        image_url: item.image_url.clone(),
    }
}

#[cfg(test)]
mod tests;
