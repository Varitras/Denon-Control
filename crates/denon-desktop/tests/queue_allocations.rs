//! What a frame of the queue card costs. In a file of its own because it counts through the
//! allocator of the whole test program.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use denon_core::{ConnectionState, HeosPlayback, QueueEntry, ReceiverState, Snapshot};
use denon_desktop::appearance::Appearance;
use denon_desktop::model::device::DeviceModel;
use denon_desktop::text::Language;
use denon_desktop::ui::{queue, theme};
use eframe::egui::{Context, RawInput};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call goes to the system allocator unchanged; the counter allocates nothing.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Enough for the fonts and the first sizing passes.
const SETTLE_FRAMES: usize = 6;
const SHORT_QUEUE: usize = 50;
const LONG_QUEUE: usize = 1000;

fn model(entries: usize) -> DeviceModel {
    let queue = (1..=entries)
        .map(|index| QueueEntry {
            queue_id: index as i64,
            song: Some(format!("SONG_{index}")),
            artist: Some("ARTIST".to_owned()),
            album: Some("ALBUM".to_owned()),
        })
        .collect();
    let state = ReceiverState {
        playback: Some(HeosPlayback {
            queue,
            queue_count: entries,
            queue_complete: true,
            ..HeosPlayback::default()
        }),
        ..ReceiverState::default()
    };
    DeviceModel::from_snapshot(
        "Living room",
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: None,
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        },
    )
}

/// The allocations of one settled frame with every menu closed.
fn allocations_per_frame(entries: usize) -> usize {
    let model = model(entries);
    let ctx = Context::default();
    theme::install_fonts(&ctx);
    let frame = || {
        ctx.run_ui(RawInput::default(), |ui| {
            theme::apply(ui.ctx(), true, &Appearance::default());
            queue::show(ui, &model, Language::English, &mut Vec::new());
        })
        .textures_delta
        .clear();
    };
    for _ in 0..SETTLE_FRAMES {
        frame();
    }
    let before = ALLOCATIONS.with(Cell::get);
    frame();
    ALLOCATIONS.with(Cell::get) - before
}

/// Every visible row copied the whole loaded queue for its menu in every frame, closed or not.
#[test]
fn a_frame_with_closed_menus_does_not_copy_the_queue() {
    let short = allocations_per_frame(SHORT_QUEUE);
    let long = allocations_per_frame(LONG_QUEUE);
    let added_entries = LONG_QUEUE - SHORT_QUEUE;
    assert!(
        long < short + added_entries,
        "{short} allocations with {SHORT_QUEUE} entries, {long} with {LONG_QUEUE}"
    );
}
