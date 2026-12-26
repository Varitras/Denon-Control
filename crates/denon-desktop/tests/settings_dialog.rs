//! The settings dialog on its own: what each row asks for, what can be reset, and that it fits
//! every window size.

use denon_desktop::appearance::{
    Appearance, BaseColour, DashboardLayout, LabelStyle, Rgb, ThemeChoice, VolumeScale,
};
use denon_desktop::model::dashboard::DashboardTab;
use denon_desktop::settings::StartTab;
use denon_desktop::text::{Language, Text, tr};
use denon_desktop::ui::header::HeaderRequest;
use denon_desktop::ui::theme::{self, Tokens};
use denon_desktop::ui::{ViewState, settings, testing};
use eframe::egui::accesskit::Toggled;
use eframe::egui::{Color32, Rect, Role, Shape, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

const README_WINDOW: Vec2 = Vec2::new(1116.0, 706.0);
const SMALLEST_WINDOW: Vec2 = Vec2::new(640.0, 480.0);
/// The smallest window at the largest zoom.
const SMALLEST_WINDOW_ZOOMED: Vec2 = Vec2::new(427.0, 320.0);
const SETTLE_FRAMES: usize = 6;
const TABS: [Text; 4] = [
    Text::SettingsGeneral,
    Text::Appearance,
    Text::Colours,
    Text::SettingsAbout,
];

struct Dialog {
    view: ViewState,
    requests: Vec<HeaderRequest>,
    closed: bool,
}

fn view(language: Language, appearance: Appearance) -> ViewState {
    ViewState {
        language,
        loud: false,
        dark: true,
        receiver_names: true,
        tab: DashboardTab::Listen,
        start_tab: StartTab::LastUsed,
        appearance,
    }
}

fn dialog_in(size: Vec2, view: ViewState) -> Harness<'static, Dialog> {
    let dialog = Dialog {
        view,
        requests: Vec::new(),
        closed: false,
    };
    let mut harness = Harness::builder().with_size(size).build_ui_state(
        |ui, dialog: &mut Dialog| {
            if !testing::ready(ui) {
                return;
            }
            let outcome = settings::show(ui.ctx(), &dialog.view);
            if let Some(HeaderRequest::Appearance(appearance)) = outcome.request {
                dialog.view.appearance = appearance;
            }
            dialog.requests.extend(outcome.request);
            dialog.closed |= outcome.closed;
        },
        dialog,
    );
    harness.run_steps(SETTLE_FRAMES);
    harness
}

fn dialog(appearance: Appearance) -> Harness<'static, Dialog> {
    dialog_in(README_WINDOW, view(Language::English, appearance))
}

fn english(text: Text) -> &'static str {
    tr(Language::English, text)
}

fn click(harness: &mut Harness<'_, Dialog>, role: Role, text: Text) {
    let label = tr(harness.state().view.language, text);
    harness.get_by_role_and_label(role, label).click();
    harness.run_steps(SETTLE_FRAMES);
}

fn disabled(harness: &Harness<'_, Dialog>, text: Text) -> bool {
    harness
        .get_by_role_and_label(Role::Button, english(text))
        .accesskit_node()
        .is_disabled()
}

/// The classic layout, where every choice can be used.
fn classic() -> Appearance {
    Appearance {
        layout: DashboardLayout::Classic,
        ..Appearance::default()
    }
}

fn changed(change: impl FnOnce(&mut Appearance)) -> Appearance {
    let mut appearance = classic();
    change(&mut appearance);
    appearance
}

#[test]
fn every_choice_and_switch_asks_for_its_change() {
    let looks = |change: fn(&mut Appearance)| HeaderRequest::Appearance(changed(change));
    let general = Text::SettingsGeneral;
    let cases = [
        (
            general,
            Role::Button,
            Text::LanguageNameGerman,
            HeaderRequest::Language(Language::German),
        ),
        (
            general,
            Role::Button,
            Text::VolumeScaleAbsolute,
            looks(|looks| looks.volume_scale = VolumeScale::Absolute),
        ),
        (
            general,
            Role::Switch,
            Text::ShowReceiverNames,
            HeaderRequest::ReceiverNames(false),
        ),
        (
            general,
            Role::Switch,
            Text::ShowUnavailable,
            looks(|looks| looks.show_unavailable = true),
        ),
        (
            Text::Appearance,
            Role::Button,
            Text::ThemeLight,
            looks(|looks| looks.theme = ThemeChoice::Light),
        ),
        (
            Text::Appearance,
            Role::Button,
            Text::LayoutPlayerHeader,
            looks(|looks| looks.layout = DashboardLayout::PlayerHeader),
        ),
        (
            Text::Appearance,
            Role::Button,
            Text::LabelsText,
            looks(|looks| looks.labels = LabelStyle::Text),
        ),
        (
            Text::Appearance,
            Role::Switch,
            Text::AutoColumns,
            looks(|looks| looks.auto_columns = false),
        ),
        (
            Text::Appearance,
            Role::Switch,
            Text::ThirdColumn,
            looks(|looks| looks.third_column = true),
        ),
    ];
    for (tab, role, control, expected) in cases {
        let mut harness = dialog(classic());
        click(&mut harness, Role::Tab, tab);
        click(&mut harness, role, control);
        assert_eq!(harness.state().requests, [expected], "{control:?}");
    }
}

#[test]
fn the_start_tab_is_picked_from_a_drop_down() {
    let mut harness = dialog(classic());
    click(&mut harness, Role::ComboBox, Text::OpenAtStart);
    click(&mut harness, Role::Button, Text::TabDevice);
    let expected = HeaderRequest::StartTab(StartTab::Tab(DashboardTab::Device));
    assert_eq!(harness.state().requests, [expected]);
}

/// The choices not chosen looked like plain text until they were hovered.
#[test]
fn choices_stand_in_one_frame_and_tell_which_is_chosen() {
    let mut harness = dialog(classic());
    click(&mut harness, Role::Tab, Text::Appearance);
    assert!(
        harness
            .query_by_role_and_label(Role::RadioGroup, english(Text::Theme))
            .is_some()
    );
    let tokens = Tokens::built_in(DashboardLayout::default(), true);
    let frames = framed(&harness, tokens.field_border, tokens.field);
    for (text, chosen) in [
        (Text::ThemeSystem, Toggled::True),
        (Text::ThemeLight, Toggled::False),
        (Text::ThemeDark, Toggled::False),
    ] {
        let choice = harness.get_by_role_and_label(Role::Button, english(text));
        let in_frame = frames.iter().any(|frame| {
            let wider = frame.width() > choice.rect().width() * 2.0;
            wider && frame.contains_rect(choice.rect())
        });
        assert!(in_frame, "{text:?} in {frames:?}");
        assert_eq!(choice.accesskit_node().toggled(), Some(chosen), "{text:?}");
    }
}

/// The rectangles filled with `fill` inside a border of `border`.
fn framed(harness: &Harness<'_, Dialog>, border: Color32, fill: Color32) -> Vec<Rect> {
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(rect) if rect.stroke.color == border && rect.fill == fill => {
                Some(rect.rect)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_zoom_steps_by_ten_and_stops_at_its_limits() {
    for (percent, label, expected) in [
        (100, "+", Some(110)),
        (100, "−", Some(90)),
        (150, "+", None),
        (80, "−", None),
    ] {
        let mut harness = dialog(changed(|looks| looks.zoom_percent = percent));
        click(&mut harness, Role::Tab, Text::Appearance);
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run_steps(SETTLE_FRAMES);
        let wanted: Vec<HeaderRequest> = expected
            .map(|zoom| HeaderRequest::Appearance(changed(|looks| looks.zoom_percent = zoom)))
            .into_iter()
            .collect();
        assert_eq!(harness.state().requests, wanted, "{percent} {label}");
    }
}

const DANGER: Rgb = Rgb([9, 8, 7]);
const DARK_CARD: Rgb = Rgb([1, 2, 3]);
const ACCENT: Rgb = Rgb([4, 5, 6]);

fn with_own_colours() -> Appearance {
    changed(|looks| {
        looks.accent = Some(ACCENT);
        looks.colours.status.danger = Some(DANGER);
        looks.colours.dark.card = Some(DARK_CARD);
    })
}

#[test]
fn one_colour_is_reset_and_the_others_stay() {
    let dark_card = format!(
        "{} ({})",
        english(Text::ColourCard),
        english(Text::ThemeDark)
    );
    let mut without_accent = with_own_colours();
    without_accent.accent = None;
    let mut without_danger = with_own_colours();
    without_danger.colours.status.danger = None;
    let mut without_card = with_own_colours();
    without_card.colours.dark.set(BaseColour::Card, None);
    for (swatch, expected) in [
        (english(Text::AccentColour), without_accent),
        (english(Text::ColourDanger), without_danger),
        (dark_card.as_str(), without_card),
    ] {
        let mut harness = dialog(with_own_colours());
        click(&mut harness, Role::Tab, Text::Colours);
        harness
            .get_by_role_and_label(Role::ColorWell, swatch)
            .click();
        harness.run_steps(SETTLE_FRAMES);
        click(&mut harness, Role::Button, Text::ResetColour);
        assert_eq!(harness.state().view.appearance, expected, "{swatch}");
        assert!(disabled(&harness, Text::ResetColour), "{swatch}");
    }
}

#[test]
fn a_colour_not_changed_cannot_be_reset() {
    let only_danger = changed(|looks| looks.colours.status.danger = Some(DANGER));
    let mut harness = dialog(only_danger);
    click(&mut harness, Role::Tab, Text::Colours);
    assert!(disabled(&harness, Text::ResetColour));
}

#[test]
fn the_reset_of_the_looks_keeps_the_general_settings() {
    let general = Appearance {
        volume_scale: VolumeScale::Absolute,
        show_unavailable: true,
        ..Appearance::default()
    };
    let mut own = with_own_colours();
    own.volume_scale = general.volume_scale;
    own.show_unavailable = general.show_unavailable;
    own.third_column = true;
    own.layout = DashboardLayout::Classic;
    own.accent_from_cover = Some(false);
    for tab in [Text::Appearance, Text::Colours] {
        let mut harness = dialog(own);
        assert!(
            harness
                .query_by_label(english(Text::ResetAppearance))
                .is_none()
        );
        click(&mut harness, Role::Tab, tab);
        click(&mut harness, Role::Button, Text::ResetAppearance);
        assert_eq!(harness.state().view.appearance, general, "{tab:?}");
        assert!(disabled(&harness, Text::ResetAppearance), "{tab:?}");
    }
}

fn switch_state(harness: &Harness<'_, Dialog>, text: Text) -> (Option<Toggled>, bool) {
    let switch = harness.get_by_role_and_label(Role::Switch, english(text));
    let node = switch.accesskit_node();
    (node.toggled(), node.is_disabled())
}

fn with_header(change: impl FnOnce(&mut Appearance)) -> Appearance {
    changed(|looks| {
        looks.layout = DashboardLayout::PlayerHeader;
        change(looks);
    })
}

/// With the player header the switch for two columns decides about three as well.
#[test]
fn the_third_column_is_locked_with_its_reason_in_the_header_layout() {
    let note = english(Text::ThirdColumnWithHeader);
    for (looks, locked) in [
        (classic(), false),
        (with_header(|looks| looks.third_column = true), true),
    ] {
        let mut harness = dialog(looks);
        click(&mut harness, Role::Tab, Text::Appearance);
        let (on, disabled) = switch_state(&harness, Text::ThirdColumn);
        assert_eq!(disabled, locked);
        assert_eq!(on == Some(Toggled::True), looks.third_column);
        assert_eq!(harness.query_by_label(note).is_some(), locked);
    }
}

/// The switch shows what applies, also where the user never touched it.
#[test]
fn the_switch_for_the_covers_colour_shows_what_applies() {
    let own = |looks: &mut Appearance| looks.accent = Some(ACCENT);
    for (looks, on) in [
        (with_header(|_| {}), true),
        (with_header(own), false),
        (
            with_header(|looks| looks.accent_from_cover = Some(false)),
            false,
        ),
        (changed(|_| {}), true),
        (changed(own), false),
    ] {
        let is_classic = looks.layout == DashboardLayout::Classic;
        // The picker stands beside the list, or above it in the smallest window.
        for size in [README_WINDOW, SMALLEST_WINDOW_ZOOMED] {
            let mut harness = dialog_in(size, view(Language::English, looks));
            click(&mut harness, Role::Tab, Text::Colours);
            let wanted = if on { Toggled::True } else { Toggled::False };
            let state = switch_state(&harness, Text::AccentFromCover);
            assert_eq!(state, (Some(wanted), is_classic), "{looks:?}");
            let reason = harness.query_by_label(english(Text::AccentFromCoverNeedsHeader));
            assert_eq!(reason.is_some(), is_classic, "{looks:?}");
            let switch =
                harness.get_by_role_and_label(Role::Switch, english(Text::AccentFromCover));
            switch.scroll_to_me();
            harness.run_steps(SETTLE_FRAMES);
            click(&mut harness, Role::Switch, Text::AccentFromCover);
            let mut expected = looks;
            if !is_classic {
                expected.accent_from_cover = Some(!on);
            }
            assert_eq!(harness.state().view.appearance, expected, "{size}");
        }
    }
}

/// The picked colour jumped back to the cover's: the pick looked ignored.
#[test]
fn a_picked_accent_replaces_the_covers_colour() {
    let on = with_header(|looks| looks.accent_from_cover = Some(true));
    let mut harness = dialog(on);
    click(&mut harness, Role::Tab, Text::Colours);
    let wheel = wheel(&harness);
    let beside_the_centre = wheel.center() + Vec2::new(40.0, 10.0);
    harness.hover_at(beside_the_centre);
    harness.run_steps(2);
    harness.drag_at(beside_the_centre);
    harness.run_steps(2);
    harness.drop_at(beside_the_centre);
    harness.run_steps(SETTLE_FRAMES);
    let picked = harness.state().view.appearance;
    assert!(picked.accent.is_some());
    assert_eq!(picked.accent_from_cover, None);
    let off = (Some(Toggled::False), false);
    assert_eq!(switch_state(&harness, Text::AccentFromCover), off);
    click(&mut harness, Role::Button, Text::ResetColour);
    let on = (Some(Toggled::True), false);
    assert_eq!(switch_state(&harness, Text::AccentFromCover), on);
}

/// The accent of the settings stands on the swatch and in the code, not the cover's: the picker
/// would change with every title.
#[test]
fn the_picker_shows_the_accent_of_the_settings() {
    const COVER: Rgb = Rgb([255, 60, 60]);
    let own = with_header(|looks| {
        looks.accent = Some(ACCENT);
        looks.accent_from_cover = Some(true);
    });
    for (looks, code) in [(own, "#040506"), (with_header(|_| {}), "#378ef0")] {
        let mut harness = dialog(looks);
        click(&mut harness, Role::Tab, Text::Colours);
        theme::apply_with_cover(&harness.ctx, true, &looks, Some(COVER));
        harness.run_steps(SETTLE_FRAMES);
        assert_ne!(Tokens::get(&harness.ctx).accent, Tokens::dark().accent);
        let wheel = harness.get_by_role_and_label(Role::ColorWell, english(Text::AccentWheel));
        assert_eq!(wheel.accesskit_node().value().as_deref(), Some(code));
    }
}

/// The colours tab showed the classic layout's greys as the built-in ones.
#[test]
fn the_swatches_show_the_greys_of_the_layout() {
    let looks = with_header(|_| {});
    let mut harness = dialog(looks);
    click(&mut harness, Role::Tab, Text::Colours);
    let name = format!(
        "{} ({})",
        english(Text::ColourCanvas),
        english(Text::ThemeDark)
    );
    let swatch = harness.get_by_role_and_label(Role::ColorWell, &name).rect();
    let fills: Vec<Color32> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(shape) if shape.rect == swatch => Some(shape.fill),
            _ => None,
        })
        .collect();
    let canvas = Tokens::built_in(DashboardLayout::PlayerHeader, true).canvas;
    assert_eq!(fills, [canvas]);
}

/// Reached with Tab, a colour did not show that it has the keyboard.
#[test]
fn a_focused_colour_shows_the_focus_ring() {
    let mut harness = dialog_in(README_WINDOW, view(Language::English, classic()));
    click(&mut harness, Role::Tab, Text::Colours);
    let frames = |harness: &Harness<'_, Dialog>, around: Rect| {
        harness
            .output()
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                Shape::Rect(shape) => {
                    shape.stroke.width > 1.0
                        && shape.rect.contains_rect(around)
                        && around.expand(4.0).contains_rect(shape.rect)
                }
                _ => false,
            })
            .count()
    };
    let name = english(Text::ColourWarning);
    let swatch = harness.get_by_role_and_label(Role::ColorWell, name).rect();
    assert_eq!(frames(&harness, swatch), 0);
    harness.get_by_role_and_label(Role::ColorWell, name).focus();
    harness.run_steps(SETTLE_FRAMES);
    assert_eq!(frames(&harness, swatch), 1);
}

/// The last swatch of the list.
fn last_swatch(harness: &Harness<'_, Dialog>) -> Rect {
    let label = format!(
        "{} ({})",
        english(Text::ColourTextFaint),
        english(Text::ThemeDark)
    );
    harness
        .get_by_role_and_label(Role::ColorWell, &label)
        .rect()
}

fn wheel(harness: &Harness<'_, Dialog>) -> Rect {
    harness
        .get_by_role_and_label(Role::ColorWell, english(Text::AccentWheel))
        .rect()
}

fn scroll_to_last_swatch(harness: &mut Harness<'_, Dialog>) {
    let label = format!(
        "{} ({})",
        english(Text::ColourTextFaint),
        english(Text::ThemeDark)
    );
    harness
        .get_by_role_and_label(Role::ColorWell, &label)
        .scroll_to_me();
    harness.run_steps(SETTLE_FRAMES);
}

/// Scrolled to a colour further down, the picker was out of sight.
#[test]
fn the_picker_stays_in_view_while_the_list_scrolls() {
    for size in [README_WINDOW, SMALLEST_WINDOW] {
        let mut harness = dialog_in(size, view(Language::English, classic()));
        click(&mut harness, Role::Tab, Text::Colours);
        let before = (wheel(&harness), last_swatch(&harness));
        scroll_to_last_swatch(&mut harness);
        assert_eq!(wheel(&harness), before.0, "{size}");
        assert!(last_swatch(&harness).top() < before.1.top(), "{size}");
    }
}

/// With no height for the whole picker it scrolls with the list, so each end can be reached.
#[test]
fn in_a_low_window_the_picker_scrolls_with_the_list() {
    let mut harness = dialog_in(SMALLEST_WINDOW_ZOOMED, view(Language::English, classic()));
    click(&mut harness, Role::Tab, Text::Colours);
    let before = wheel(&harness).top();
    scroll_to_last_swatch(&mut harness);
    assert!(wheel(&harness).top() < before);
    let close = harness
        .get_by_role_and_label(Role::Button, english(Text::Close))
        .rect();
    assert!(last_swatch(&harness).bottom() <= close.top());
}

#[test]
fn the_dialog_fits_every_window_and_keeps_its_size() {
    for size in [README_WINDOW, SMALLEST_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        for language in Language::ALL {
            let mut harness = dialog_in(size, view(language, classic()));
            let mut places = Vec::new();
            for tab in TABS {
                click(&mut harness, Role::Tab, tab);
                let of = |role, text| {
                    harness
                        .get_by_role_and_label(role, tr(language, text))
                        .rect()
                };
                let first_tab = of(Role::Tab, Text::SettingsGeneral);
                let close = of(Role::Button, Text::Close);
                let window = Rect::from_min_size(Default::default(), size);
                assert!(window.contains_rect(first_tab), "{size} {first_tab}");
                assert!(window.contains_rect(close), "{size} {close}");
                places.push((first_tab, close));
            }
            assert!(
                places.iter().all(|place| *place == places[0]),
                "{size} {places:?}"
            );
        }
    }
}

/// Every name ends before its own control starts, also in German and in the smallest window.
#[test]
fn no_setting_name_runs_into_its_control() {
    const CONTROLS: [Role; 4] = [Role::Button, Role::Switch, Role::ComboBox, Role::ColorWell];
    for size in [README_WINDOW, SMALLEST_WINDOW, SMALLEST_WINDOW_ZOOMED] {
        for (language, looks) in [
            (Language::English, classic()),
            (Language::German, classic()),
            (Language::German, with_header(|_| {})),
        ] {
            for tab in TABS {
                let mut harness = dialog_in(size, view(language, looks));
                click(&mut harness, Role::Tab, tab);
                let controls: Vec<Rect> = CONTROLS
                    .into_iter()
                    .flat_map(|role| harness.query_all_by_role(role))
                    .map(|node| node.rect())
                    .collect();
                // A word scrolled out of view still has its place, under the footer.
                let footer = harness
                    .get_by_role_and_label(Role::Button, tr(language, Text::Close))
                    .rect()
                    .top();
                for label in harness.query_all_by_role(Role::Label) {
                    let place = label.rect().shrink(0.5);
                    let hit = controls
                        .iter()
                        .find(|control| control.bottom() < footer && control.intersects(place));
                    let name = label.accesskit_node().value();
                    assert!(hit.is_none(), "{size} {language:?} {name:?} meets {hit:?}");
                }
            }
        }
    }
}

/// An older copy of the program was tried in place of a new one: nothing in the window told which
/// version it was.
#[test]
fn the_version_stands_under_about() {
    let version_file = std::path::Path::new(
        &std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    )
    .join("../../VERSION");
    let version = std::fs::read_to_string(&version_file).expect("VERSION in the repository root");
    let mut harness = dialog(classic());
    click(&mut harness, Role::Tab, Text::SettingsAbout);
    assert!(harness.query_by_label(version.trim()).is_some());
    let reset = harness.query_by_label(english(Text::ResetAppearance));
    assert!(reset.is_none(), "the looks are chosen on other tabs");
}

#[test]
fn close_ends_the_dialog() {
    let mut harness = dialog(classic());
    click(&mut harness, Role::Button, Text::Close);
    assert!(harness.state().closed);
}
