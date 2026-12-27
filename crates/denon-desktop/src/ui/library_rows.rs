//! The rows of the library window: a picture or symbol, the name over its genre, and what the
//! row offers at its end. All are equally high, so only those on screen are built.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{
    Align2, Color32, ColorImage, FontFamily, FontId, Id, Image, Rect, Response, RichText, Role,
    Sense, TextStyle, TextWrapMode, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, WidgetInfo,
    WidgetText, pos2, vec2,
};

use super::icons;
use super::library_keys;
use super::theme::{FAMILY_MEDIUM, RADIUS_SMALL, Tokens};
use super::widgets::focus_ring;
use crate::cover_image::CoverImage;
use crate::model::cover::CoverState;
use crate::model::library_pictures::LibraryPictures;

pub(super) const ROW_HEIGHT: f32 = 40.0;
pub(super) const ROW_GAP: f32 = 2.0;
const PICTURE_SIDE: f32 = 30.0;
const PICTURE_RADIUS: u8 = 4;
const PICTURE_INSET: f32 = 6.0;
const TEXT_GAP: f32 = 10.0;
/// Between a name and its genre.
const LINE_GAP: f32 = 1.0;
const SYMBOL_SIZE: f32 = 18.0;
pub(super) const BUTTON_SIDE: f32 = 26.0;
const BUTTON_SYMBOL_SIZE: f32 = 16.0;
/// Kept free at a row's end whether something stands there or not, so names end alike.
const END_ROOM: f32 = 38.0;
/// How large the letters stand on the stand-in for a picture.
const LETTER_SHARE: f32 = 0.42;
const LETTERS: usize = 2;
const LETTER_COLOUR: Color32 = Color32::from_gray(240);
/// Muted enough for both themes; the letters keep a contrast of at least 4.5 on each.
const STAND_INS: [Color32; 7] = [
    Color32::from_rgb(62, 88, 128),
    Color32::from_rgb(120, 70, 84),
    Color32::from_rgb(52, 98, 90),
    Color32::from_rgb(112, 88, 54),
    Color32::from_rgb(92, 74, 128),
    Color32::from_rgb(68, 96, 58),
    Color32::from_rgb(126, 78, 56),
];
const TEXTURES_ID: &str = "library-picture-textures";

type Textures = HashMap<String, (Arc<CoverImage>, TextureHandle)>;

/// What stands in front of a row's name.
#[derive(Clone, Copy)]
pub(super) enum Lead<'a> {
    Symbol(char),
    /// The picture at this address; until it is there, or without one, letters of the name.
    Picture(Option<&'a str>),
}

/// The pictures of the rows drawn in this frame: what is loaded, and what to load.
pub(super) struct Shelf<'a> {
    pictures: &'a LibraryPictures,
    textures: Textures,
    drawn: Vec<String>,
    /// The next row drawn takes the keyboard focus.
    pub(super) focus_next: bool,
}

impl<'a> Shelf<'a> {
    pub(super) fn new(ui: &Ui, pictures: &'a LibraryPictures) -> Self {
        let textures = ui.data(|data| data.get_temp(Id::unique(TEXTURES_ID)));
        Self {
            pictures,
            textures: textures.unwrap_or_default(),
            drawn: Vec::new(),
            focus_next: false,
        }
    }

    /// Keeps the textures of the rows drawn, as egui itself never drops them; returns the
    /// addresses of their pictures from top to bottom.
    pub(super) fn finish(mut self, ui: &Ui) -> Vec<String> {
        self.textures.retain(|url, _| self.drawn.contains(url));
        ui.data_mut(|data| data.insert_temp(Id::unique(TEXTURES_ID), self.textures));
        self.drawn
    }

    fn texture(&mut self, ui: &Ui, url: &str) -> Option<TextureHandle> {
        self.drawn.push(url.to_owned());
        let Some(CoverState::Ready(image)) = self.pictures.state(url) else {
            return None;
        };
        let uploaded = self.textures.get(url);
        if let Some((_, texture)) = uploaded.filter(|(known, _)| Arc::ptr_eq(known, image)) {
            return Some(texture.clone());
        }
        let pixels = ColorImage::from_rgba_unmultiplied(image.size, &image.rgba);
        let texture = ui
            .ctx()
            .load_texture("library picture", pixels, TextureOptions::LINEAR);
        let entry = (Arc::clone(image), texture.clone());
        self.textures.insert(url.to_owned(), entry);
        Some(texture)
    }
}

/// One entry over the whole width; the row itself is the button. `end` draws what stands at its
/// end, in a slot of [`BUTTON_SIDE`].
pub(super) fn row(
    ui: &mut Ui,
    shelf: &mut Shelf<'_>,
    lead: Lead<'_>,
    name: (&str, Option<&str>),
    full_name: &str,
    end: impl FnOnce(&mut Ui),
) -> Response {
    let tokens = Tokens::get(ui.ctx());
    let enabled = ui.is_enabled();
    let size = vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, full_name));
    if std::mem::take(&mut shelf.focus_next) {
        response.request_focus();
    }
    if response.gained_focus() || library_keys::arrived_at(ui, response.id) {
        response.scroll_to_me(None);
    }
    let is_visible = ui.is_rect_visible(rect);
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, RADIUS_SMALL, tokens.hover);
    }
    let (title, details) = name;
    let centre = pos2(
        rect.left() + PICTURE_INSET + PICTURE_SIDE / 2.0,
        rect.center().y,
    );
    let place = Rect::from_center_size(centre, Vec2::splat(PICTURE_SIDE));
    match lead {
        Lead::Symbol(icon) => symbol(ui, place, icon, SYMBOL_SIZE, tokens.text_dim),
        Lead::Picture(url) => {
            let texture = url
                .filter(|_| is_visible)
                .and_then(|url| shelf.texture(ui, url));
            match texture {
                Some(texture) => Image::new((texture.id(), place.size()))
                    .corner_radius(PICTURE_RADIUS)
                    .paint_at(ui, place),
                None => stand_in(ui, place, title),
            }
        }
    }
    let words = Rect::from_min_max(
        pos2(place.right() + TEXT_GAP, rect.top()),
        pos2(rect.right() - END_ROOM, rect.bottom()),
    );
    let is_cut = paint_name(ui, words, title, details);
    let slot = Rect::from_center_size(
        pos2(rect.right() - END_ROOM / 2.0, rect.center().y),
        Vec2::splat(BUTTON_SIDE),
    );
    end(&mut ui.new_child(UiBuilder::new().max_rect(slot)));
    if response.has_focus() {
        focus_ring(ui, rect.shrink(ROW_GAP), f32::from(RADIUS_SMALL));
    }
    if is_cut {
        return response.on_hover_text(full_name);
    }
    response
}

/// The name, or the name over its genre, centred in the row. Painted, not labels: the row carries
/// the name for a screen reader, which would say it twice. Returns whether any of it is cut off.
fn paint_name(ui: &Ui, rect: Rect, title: &str, details: Option<&str>) -> bool {
    let tokens = Tokens::get(ui.ctx());
    let line = |text: &str, style: TextStyle, colour: Color32| {
        WidgetText::from(RichText::new(text).color(colour)).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            rect.width(),
            style,
        )
    };
    let title = line(title, TextStyle::Body, tokens.text);
    let details = details.map(|details| line(details, TextStyle::Small, tokens.text_dim));
    let lines: Vec<_> = std::iter::once(title).chain(details).collect();
    let gaps = (lines.len() - 1) as f32 * LINE_GAP;
    let height = lines.iter().map(|line| line.size().y).sum::<f32>() + gaps;
    let is_cut = lines.iter().any(|line| line.elided);
    let mut top = rect.center().y - height / 2.0;
    for line in lines {
        let below = top + line.size().y + LINE_GAP;
        ui.painter()
            .galley(pos2(rect.left(), top), line, tokens.text);
        top = below;
    }
    is_cut
}

/// The mark of a row that opens something instead of playing it.
pub(super) fn opens_mark(ui: &mut Ui) {
    let colour = Tokens::get(ui.ctx()).text_faint;
    let place = ui.max_rect();
    symbol(ui, place, icons::CHEVRON_RIGHT, BUTTON_SYMBOL_SIZE, colour);
}

/// A button of only a symbol; `name` is what a screen reader says and the tooltip.
pub(super) fn symbol_button(ui: &mut Ui, icon: char, name: &str, tooltip: &str) -> Response {
    let tokens = Tokens::get(ui.ctx());
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(BUTTON_SIDE), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if response.gained_focus() || library_keys::arrived_at(ui, response.id) {
        response.scroll_to_me(None);
    }
    let pointed_at = response.hovered() && enabled;
    if pointed_at {
        ui.painter().rect_filled(rect, RADIUS_SMALL, tokens.pressed);
    }
    let colour = if pointed_at {
        tokens.text
    } else {
        tokens.text_dim
    };
    symbol(ui, rect, icon, BUTTON_SYMBOL_SIZE, colour);
    if response.has_focus() {
        focus_ring(ui, rect, f32::from(RADIUS_SMALL));
    }
    response.on_hover_text(tooltip)
}

fn symbol(ui: &Ui, rect: Rect, icon: char, size: f32, colour: Color32) {
    let font = FontId::proportional(size);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, icon, font, colour);
}

/// The first letters of the name on a colour that stays the same for it.
fn stand_in(ui: &Ui, rect: Rect, name: &str) {
    let sum = name.bytes().fold(0_usize, |sum, byte| {
        sum.wrapping_mul(31) + usize::from(byte)
    });
    let fill = STAND_INS[sum % STAND_INS.len()];
    ui.painter().rect_filled(rect, PICTURE_RADIUS, fill);
    let font = FontId::new(
        rect.width() * LETTER_SHARE,
        FontFamily::Name(FAMILY_MEDIUM.into()),
    );
    let place = rect.center();
    let letters = first_letters(name);
    ui.painter()
        .text(place, Align2::CENTER_CENTER, letters, font, LETTER_COLOUR);
}

fn first_letters(name: &str) -> String {
    name.split(|character: char| !character.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .take(LETTERS)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_shows_the_first_letters_of_two_words() {
        for (name, letters) in [
            ("Radio Nordlicht", "RN"),
            ("125 Bpm", "1B"),
            ("SWR3", "S"),
            ("élan – vital", "ÉV"),
            ("…", ""),
        ] {
            assert_eq!(first_letters(name), letters, "{name}");
        }
    }

    #[test]
    fn the_letters_are_readable_on_every_stand_in() {
        use crate::ui::theme::contrast_between;
        for fill in STAND_INS {
            assert!(contrast_between(LETTER_COLOUR, fill) >= 4.5, "{fill:?}");
        }
    }
}
