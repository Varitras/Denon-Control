//! The cover of the playing title: the picture once it arrived, otherwise a painted note.

use std::sync::Arc;

use eframe::egui::{
    Color32, ColorImage, CornerRadius, Id, Image, Painter, Rect, Response, Role, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::theme::{RADIUS_WINDOW, Tokens};
use crate::cover_image::CoverImage;
use crate::model::cover::{CoverCache, CoverState};
use crate::text::{Language, Text, tr};

/// The note's head radius relative to the cover's side.
const NOTE_HEAD_SHARE: f32 = 0.09;
/// The note's stem height relative to the cover's side.
const NOTE_STEM_SHARE: f32 = 0.36;
/// Line width of stem and flag relative to the cover's side.
const NOTE_LINE_SHARE: f32 = 0.03;
/// The flag's reach to the right and down relative to the cover's side.
const NOTE_FLAG_SHARE: f32 = 0.12;

/// A square `side` points wide: the ready cover of `url`, or the placeholder while it loads,
/// failed or there is none.
pub fn cover(
    ui: &mut Ui,
    cache: &CoverCache,
    url: Option<&str>,
    side: f32,
    language: Language,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let ready = url.and_then(|url| match cache.state(url) {
        Some(CoverState::Ready(image)) => Some((url, image)),
        Some(CoverState::Loading | CoverState::Failed) | None => None,
    });
    let name = if ready.is_some() {
        Text::Cover
    } else {
        Text::NoCover
    };
    let label = tr(language, name);
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, label));
    let Some((url, image)) = ready else {
        paint_placeholder(ui, rect);
        return response;
    };
    let texture = texture(ui, url, image);
    let fitted = fitted_rect(rect, image.size);
    Image::new((texture.id(), fitted.size()))
        .corner_radius(RADIUS_WINDOW)
        .paint_at(ui, fitted);
    response
}

/// Where the uploaded cover is kept: one slot, as one receiver's cover is shown at a time, and
/// egui never drops temporary data, so a slot per URL would keep every cover of a long radio
/// evening on the graphics card.
const TEXTURE_SLOT: &str = "cover-texture";

/// Uploads a cover once; a new URL or a cover that arrived again replaces the upload.
fn texture(ui: &Ui, url: &str, image: &Arc<CoverImage>) -> TextureHandle {
    let id = Id::unique(TEXTURE_SLOT);
    let known = ui
        .ctx()
        .data(|data| data.get_temp::<(String, Arc<CoverImage>, TextureHandle)>(id));
    if let Some((uploaded_url, uploaded, texture)) = known
        && uploaded_url == url
        && Arc::ptr_eq(&uploaded, image)
    {
        return texture;
    }
    let pixels = ColorImage::from_rgba_unmultiplied(image.size, &image.rgba);
    let texture = ui
        .ctx()
        .load_texture(format!("cover {url}"), pixels, TextureOptions::LINEAR);
    ui.ctx().data_mut(|data| {
        data.insert_temp(id, (url.to_owned(), Arc::clone(image), texture.clone()));
    });
    texture
}

/// The largest rect of the picture's shape centred in `rect`.
fn fitted_rect(rect: Rect, size: [usize; 2]) -> Rect {
    let [width, height] = size.map(|pixels| pixels.max(1) as f32);
    let scale = (rect.width() / width).min(rect.height() / height);
    Rect::from_center_size(rect.center(), vec2(width, height) * scale)
}

fn paint_placeholder(ui: &Ui, rect: Rect) {
    let tokens = Tokens::get(ui.ctx());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_WINDOW), tokens.field);
    paint_note(painter, rect, tokens.text_dim);
}

/// An eighth note: a head, a stem rising from its right and a flag.
fn paint_note(painter: &Painter, rect: Rect, colour: Color32) {
    let side = rect.width();
    let head_radius = side * NOTE_HEAD_SHARE;
    let stem_height = side * NOTE_STEM_SHARE;
    let flag = side * NOTE_FLAG_SHARE;
    let stroke = Stroke::new(side * NOTE_LINE_SHARE, colour);
    let head = rect.center() + vec2(-head_radius, stem_height / 2.0);
    let stem_x = head.x + head_radius;
    let stem_top = pos2(stem_x, head.y - stem_height);
    painter.circle_filled(head, head_radius, colour);
    painter.line_segment([pos2(stem_x, head.y), stem_top], stroke);
    painter.line_segment([stem_top, stem_top + vec2(flag, flag)], stroke);
}
