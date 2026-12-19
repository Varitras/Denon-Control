//! One-shot execution of receiver commands.

use std::io::Write;

use denon_core::{
    BrowsePage, DeviceConfiguration, LibraryItem, LibrarySection, MusicSource, NOT_ON_HEOS_SOURCE,
    PlaybackCommand, ReceiverHandle, SearchCriterion, Startup,
};

use crate::arguments::{FavouriteAction, PlayItem, QueueEdit, ReadAction};
use crate::connector::Connector;
use crate::output::{self, CommandResult, SnapshotReport, StatusReport};
use crate::settings::Selection;
use crate::setup_guard::{self, Answers};
use crate::translate::{self, Request, SearchPlay};
use crate::{CliError, Outcome};

/// Sends the request's commands one after the other and stops at the first failure, or before
/// the first one the 0 dB guard refuses. The confirmed ones are reported before the failure is
/// returned.
pub async fn command(
    connector: &Connector,
    device: &DeviceConfiguration,
    request: Request,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let mut results = Vec::new();
    let mut failure = None;
    for command in request.commands {
        let state = handle.snapshot().state;
        if let Err(error) = translate::check_quiet(&command, request.loud, &state) {
            failure = Some(error);
            break;
        }
        let sent = if request.loud {
            handle.send_allowing_loud(command.clone()).await
        } else {
            handle.send(command.clone()).await
        };
        match sent {
            Ok(confirmation) => {
                results.push(CommandResult::new(&device.name, &command, confirmation));
            }
            Err(error) => {
                failure = Some(error.into());
                break;
            }
        }
    }
    handle.shutdown().await;
    let written = output::write_command_results(stdout, &results, json);
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(written?)
}

/// HEOS playback is not a Telnet command: the core sends it over HEOS and HEOS confirms it.
pub async fn playback(
    connector: &Connector,
    device: &DeviceConfiguration,
    command: PlaybackCommand,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let result = handle.control_playback(command).await;
    handle.shutdown().await;
    result?;
    Ok(output::write_playback_result(
        stdout,
        &device.name,
        command,
        json,
    )?)
}

/// Without an edit lists the whole queue, on any source; an edit needs the HEOS source.
pub async fn queue(
    connector: &Connector,
    device: &DeviceConfiguration,
    edit: Option<&QueueEdit>,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let Some(edit) = edit else {
        let result = handle.read_queue().await;
        handle.shutdown().await;
        return Ok(output::write_queue(stdout, &result?, json)?);
    };
    let command = translate::queue_command(edit);
    let result = handle.control_queue(command.clone(), None).await;
    handle.shutdown().await;
    result?;
    Ok(output::write_queue_result(
        stdout,
        &device.name,
        &command,
        json,
    )?)
}

/// Reads the list the number belongs to, then plays that entry: the numbers are those of the
/// list as HEOS has it now.
pub async fn play_library(
    connector: &Connector,
    device: &DeviceConfiguration,
    item: &PlayItem,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let result = play_from(&handle, item).await;
    handle.shutdown().await;
    let name = result?;
    let done = format!("play {name}");
    Ok(output::write_library_result(
        stdout,
        &device.name,
        &done,
        json,
    )?)
}

/// A CLI cannot ask before switching the source, so it switches only when told to.
/// The source is checked here, before HEOS is asked anything, so the hint names only that
/// refusal; the core's own refusals pass through as they are.
async fn play_from(handle: &ReceiverHandle, item: &PlayItem) -> Result<String, CliError> {
    if let Some(search) = translate::search_play_target(item) {
        require_net_or_switch(handle, search.switch_to_net).await?;
        return play_search_hit(handle, &search).await;
    }
    let Some((section, number, switch_to_net)) = translate::play_target(item) else {
        return Err(CliError::Usage("nothing to play".to_owned()));
    };
    require_net_or_switch(handle, switch_to_net).await?;
    let entry = numbered(handle, section, number).await?;
    if switch_to_net {
        handle.select_source_and_play(&entry).await?;
        return Ok(entry.name);
    }
    handle.play_library_item(&entry).await?;
    Ok(entry.name)
}

async fn require_net_or_switch(
    handle: &ReceiverHandle,
    switch_to_net: bool,
) -> Result<(), CliError> {
    if switch_to_net || handle.plays_heos_source().await? {
        return Ok(());
    }
    Err(CliError::Refused(format!(
        "{NOT_ON_HEOS_SOURCE}; add --switch-to-net to switch to NET and play"
    )))
}

async fn play_search_hit(
    handle: &ReceiverHandle,
    search: &SearchPlay<'_>,
) -> Result<String, CliError> {
    let page = search_hits(handle, search.source, search.text, search.criterion).await?;
    let (count, total) = (page.entries.len(), page.total);
    let entry = search
        .number
        .checked_sub(1)
        .and_then(|index| page.entries.into_iter().nth(index))
        .ok_or_else(|| missing_entry(search.number, count, total))?;
    if search.switch_to_net {
        handle
            .select_source_and_play_entry(&entry, search.mode)
            .await?;
        return Ok(entry.name);
    }
    handle.play_entry(&entry, search.mode).await?;
    Ok(entry.name)
}

/// Lists the first page of hits of a search in the source named `source`.
pub async fn search(
    connector: &Connector,
    device: &DeviceConfiguration,
    source: &str,
    text: &str,
    criterion: Option<&str>,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let result = search_hits(&handle, source, text, criterion).await;
    handle.shutdown().await;
    Ok(output::write_browse_page(stdout, &result?, json)?)
}

/// Names are matched without case and spaces (`tunein`, `local music`).
fn normalised(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

async fn search_hits(
    handle: &ReceiverHandle,
    source: &str,
    text: &str,
    criterion: Option<&str>,
) -> Result<BrowsePage, CliError> {
    let sources: Vec<MusicSource> = handle
        .music_sources()
        .await?
        .into_iter()
        .filter(MusicSource::is_browsable)
        .collect();
    let wanted = normalised(source);
    let Some(found) = sources
        .iter()
        .find(|known| normalised(&known.name) == wanted)
    else {
        let known: Vec<&str> = sources.iter().map(|known| known.name.as_str()).collect();
        return Err(CliError::Refused(format!(
            "there is no music source {source:?}; known: {}",
            known.join(", ")
        )));
    };
    let criteria = handle.search_criteria(found.id).await?;
    let chosen = match criterion {
        Some(name) => criteria
            .iter()
            .find(|offered| normalised(&offered.name) == normalised(name)),
        None => criteria.first(),
    };
    let Some(chosen) = chosen else {
        return Err(no_search(&found.name, criterion, &criteria));
    };
    Ok(handle.search(found.id, chosen.id, text, 0).await?)
}

/// Amazon offered no criteria without a sign-in (2026-11-15).
fn no_search(source: &str, asked: Option<&str>, offered: &[SearchCriterion]) -> CliError {
    if let Some(asked) = asked.filter(|_| !offered.is_empty()) {
        let names: Vec<&str> = offered
            .iter()
            .map(|criterion| criterion.name.as_str())
            .collect();
        return CliError::Refused(format!(
            "{source} has no search criterion {asked:?}; it offers: {}",
            names.join(", ")
        ));
    }
    CliError::Refused(format!(
        "{source} offers no search here; a streaming service needs a sign-in in the HEOS app"
    ))
}

pub async fn favourite(
    connector: &Connector,
    device: &DeviceConfiguration,
    action: &FavouriteAction,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let result = change_favourites(&handle, action).await;
    handle.shutdown().await;
    let done = result?;
    Ok(output::write_library_result(
        stdout,
        &device.name,
        &done,
        json,
    )?)
}

async fn change_favourites(
    handle: &ReceiverHandle,
    action: &FavouriteAction,
) -> Result<String, CliError> {
    match action {
        FavouriteAction::Add => {
            handle.add_favourite().await?;
            Ok("add favourite".to_owned())
        }
        FavouriteAction::Remove { number } => {
            let entry = numbered(handle, LibrarySection::Favourites, *number).await?;
            handle.remove_favourite(&entry).await?;
            Ok(format!("remove {}", entry.name))
        }
    }
}

/// Entry `number` (1-based) of the list; a number the list does not have is refused before
/// anything is sent.
async fn numbered(
    handle: &ReceiverHandle,
    section: LibrarySection,
    number: usize,
) -> Result<LibraryItem, CliError> {
    let page = handle.read_library(section).await?;
    let (count, total) = (page.items.len(), page.total);
    let entry = number
        .checked_sub(1)
        .and_then(|index| page.items.into_iter().nth(index));
    entry.ok_or_else(|| missing_entry(number, count, total))
}

/// HEOS lists at most `LIBRARY_DISPLAY_LIMIT` entries; a number beyond them exists but cannot
/// be played from here.
fn missing_entry(number: usize, count: usize, total: usize) -> CliError {
    let beyond_listed = number > count && total > count;
    if beyond_listed {
        return CliError::Refused(format!(
            "entry {number} cannot be played: only the first {count} of {total} entries are listed"
        ));
    }
    let entries = if count == 1 { "entry" } else { "entries" };
    CliError::Refused(format!(
        "there is no entry {number}: the list has {count} {entries}"
    ))
}

/// Connects every selected device at once, so the run waits one deadline for all of them. A
/// device that does not come online, or whose task fails, is reported in its own block and on
/// `stderr` instead of failing the run; the outcome is the most severe one among the devices.
pub async fn status(
    connector: &Connector,
    selection: Selection,
    json: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<Outcome, CliError> {
    let devices = match selection {
        Selection::One(device) => vec![device],
        Selection::All(devices) => devices,
    };
    let mut tasks = Vec::new();
    for device in devices {
        let connector = connector.clone();
        let name = device.name.clone();
        let task = tokio::spawn(async move { status_of(&connector, &device).await });
        tasks.push((name, task));
    }
    // Awaiting handle by handle keeps configuration order, and a failed task leaves the
    // others running to their normal shutdown.
    let mut reports = Vec::new();
    let mut outcome = Outcome::Success;
    for (name, task) in tasks {
        let (report, failure) = match task.await {
            Ok(result) => result,
            Err(error) => (
                StatusReport::unreachable(&name),
                Some(CliError::Refused(format!(
                    "{name}: status task failed: {error}"
                ))),
            ),
        };
        if let Some(error) = failure {
            // A closed stderr leaves nowhere to report to; the exit code still tells.
            let _ = writeln!(stderr, "error: {error}");
            outcome = outcome.max_by_code(error.outcome());
        }
        reports.push(report);
    }
    output::write_status(stdout, &reports, json)?;
    Ok(outcome)
}

async fn status_of(
    connector: &Connector,
    device: &DeviceConfiguration,
) -> (StatusReport, Option<CliError>) {
    match connector.connect(device, Startup::Full).await {
        Ok(handle) => {
            let snapshot = handle.snapshot();
            handle.shutdown().await;
            (StatusReport::from_snapshot(&device.name, &snapshot), None)
        }
        Err(error) => (StatusReport::unreachable(&device.name), Some(error)),
    }
}

pub async fn read(
    connector: &Connector,
    device: &DeviceConfiguration,
    action: &ReadAction,
    answers: &mut Answers,
    json: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<(), CliError> {
    if let ReadAction::Setup {
        area,
        kind,
        anyway: false,
    } = action
    {
        let offered = connector.setup_overview_offered(device).await?;
        if setup_guard::needs_confirmation(offered, area, *kind) {
            setup_guard::confirm(area, *kind, answers, stderr).await?;
        }
    }
    let startup = if action.needs_full_state() {
        Startup::Full
    } else {
        Startup::Commands
    };
    let handle = connector.connect(device, startup).await?;
    let result = read_from(&handle, device, action, json, stdout).await;
    handle.shutdown().await;
    result
}

async fn read_from(
    handle: &ReceiverHandle,
    device: &DeviceConfiguration,
    action: &ReadAction,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    match action {
        ReadAction::Setup { area, kind, .. } => {
            let page = handle.read_setup(area, *kind).await?;
            output::write_xml_tree(stdout, &page, json)?;
        }
        ReadAction::DiracSlots => {
            let slots = handle.read_dirac_slots().await?;
            output::write_dirac_slots(stdout, &slots, json)?;
        }
        ReadAction::AppCommand { commands } => {
            let names: Vec<&str> = commands.iter().map(String::as_str).collect();
            let answers = handle.read_app_command(&names).await?;
            output::write_xml_trees(stdout, &answers, json)?;
        }
        ReadAction::NowPlaying => {
            let playing = handle.read_now_playing().await?;
            output::write_now_playing(stdout, playing.as_ref(), json)?;
        }
        ReadAction::Favourites => {
            let page = handle.read_library(LibrarySection::Favourites).await?;
            output::write_library_page(stdout, &page, json)?;
        }
        ReadAction::History { kind } => {
            let section = LibrarySection::History(translate::history_kind(*kind));
            let page = handle.read_library(section).await?;
            output::write_library_page(stdout, &page, json)?;
        }
        ReadAction::Playlists => {
            let page = handle.read_library(LibrarySection::Playlists).await?;
            output::write_library_page(stdout, &page, json)?;
        }
        ReadAction::SpeakerMap => {
            let map = handle.read_speaker_map().await?;
            output::write_speaker_map(stdout, &map, json)?;
        }
        ReadAction::SpeakerSetup => {
            let read = handle.read_speaker_setup().await?;
            let snapshot = handle.snapshot();
            output::write_speaker_setup(
                stdout,
                &snapshot.state.speaker_setup,
                &snapshot.state.setup_values,
                &read,
                json,
            )?;
        }
        ReadAction::Snapshot => {
            // Read after going online in the background; the snapshot must not miss them.
            handle.read_sound_mode_menu().await?;
            // Independent queries: awaited one after the other, each read's unanswered queries
            // would add their own confirmation deadline.
            tokio::try_join!(
                handle.read_sound_details(),
                handle.read_device_details(),
                handle.read_zone2_settings(),
            )?;
            let mut snapshot = handle.snapshot();
            // Through the state's own setters: availability adds what it derives from the sound
            // mode (Center Spread), which a raw assignment would drop.
            if let Ok(services) = handle.read_device_services().await {
                snapshot.state.set_device_services(services);
            }
            // Read in the background after going online too; the snapshot must not miss them.
            if let Ok(names) = handle.read_receiver_names().await {
                snapshot.state.set_receiver_names(names);
            }
            // Optional like the other HTTP reads: without it the availability stays unknown.
            if let Ok(availability) = handle.read_sound_detail_availability().await {
                snapshot.state.set_sound_detail_availability(availability);
            }
            let report = SnapshotReport::from_snapshot(&device.name, &snapshot);
            report.write(stdout, json)?;
        }
    }
    Ok(())
}

pub async fn discover(
    connector: &Connector,
    host: Option<&str>,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let Some(host) = host else {
        let found = connector.search().await;
        return Ok(output::write_found_receivers(stdout, &found, json)?);
    };
    let players = connector.discover(host).await?;
    Ok(output::write_players(stdout, &players, json)?)
}
