//! The player's button symbols, painted from shapes: the app's fonts have no media glyphs.
//! All sizes are shares of the icon's side, so a symbol scales with its button.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2};

/// Line width of the outlined symbols (shuffle, repeat).
const LINE_SHARE: f32 = 0.12;
/// Width of the bar beside a skip triangle.
const SKIP_BAR_SHARE: f32 = 0.18;
/// Margin around the stop square, so it looks as heavy as the play triangle.
const STOP_INSET_SHARE: f32 = 0.09;
const PAUSE_BAR_SHARE: f32 = 0.27;
/// Margin left and right of the pause bars.
const PAUSE_INSET_SHARE: f32 = 0.15;
/// Margin above and below the outlined symbols, which are wider than tall.
const OUTLINE_INSET_SHARE: f32 = 0.2;
/// Arrowhead length of shuffle and repeat.
const ARROW_SHARE: f32 = 0.28;
/// Half the arrowhead's height relative to its length.
const ARROW_SPREAD: f32 = 0.7;
const FILLED_RADIUS: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerIcon {
    Previous,
    Play,
    Pause,
    Stop,
    Next,
    Shuffle,
    Repeat,
}

/// Paints `icon` centred in `rect`, as large as the square that fits.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: PlayerIcon, colour: Color32) {
    let side = rect.width().min(rect.height());
    let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
    match icon {
        PlayerIcon::Play => triangle(painter, square, true, colour),
        PlayerIcon::Pause => pause(painter, square, colour),
        PlayerIcon::Stop => {
            let inner = square.shrink(side * STOP_INSET_SHARE);
            painter.rect_filled(inner, FILLED_RADIUS, colour);
        }
        PlayerIcon::Previous => skip(painter, square, false, colour),
        PlayerIcon::Next => skip(painter, square, true, colour),
        PlayerIcon::Shuffle => shuffle(painter, square, colour),
        PlayerIcon::Repeat => repeat(painter, square, colour),
    }
}

fn triangle(painter: &Painter, rect: Rect, rightwards: bool, colour: Color32) {
    let points = if rightwards {
        vec![rect.left_top(), rect.right_center(), rect.left_bottom()]
    } else {
        vec![rect.right_top(), rect.right_bottom(), rect.left_center()]
    };
    painter.add(Shape::convex_polygon(points, colour, Stroke::NONE));
}

fn pause(painter: &Painter, rect: Rect, colour: Color32) {
    let side = rect.width();
    let bar = Vec2::new(side * PAUSE_BAR_SHARE, rect.height());
    let inset = side * PAUSE_INSET_SHARE;
    let left = Rect::from_min_size(rect.left_top() + Vec2::new(inset, 0.0), bar);
    let right = Rect::from_min_size(rect.right_top() - Vec2::new(inset + bar.x, 0.0), bar);
    painter.rect_filled(left, FILLED_RADIUS, colour);
    painter.rect_filled(right, FILLED_RADIUS, colour);
}

/// A triangle with a bar on the side it points to.
fn skip(painter: &Painter, rect: Rect, forwards: bool, colour: Color32) {
    let bar_width = rect.width() * SKIP_BAR_SHARE;
    let (triangle_rect, bar) = if forwards {
        rect.split_left_right_at_x(rect.right() - bar_width)
    } else {
        let (bar, triangle_rect) = rect.split_left_right_at_x(rect.left() + bar_width);
        (triangle_rect, bar)
    };
    triangle(painter, triangle_rect, forwards, colour);
    painter.rect_filled(bar, 0.0, colour);
}

/// Two crossing lines, each ending in an arrowhead on the right.
fn shuffle(painter: &Painter, rect: Rect, colour: Color32) {
    let side = rect.width();
    let stroke = Stroke::new(side * LINE_SHARE, colour);
    let area = rect.shrink2(Vec2::new(0.0, side * OUTLINE_INSET_SHARE));
    let line_end_x = area.right() - side * ARROW_SHARE / 2.0;
    let left_top = area.left_top();
    let left_bottom = area.left_bottom();
    painter.line_segment([left_bottom, pos2(line_end_x, area.top())], stroke);
    painter.line_segment([left_top, pos2(line_end_x, area.bottom())], stroke);
    arrowhead(painter, area.right_top(), side, colour);
    arrowhead(painter, area.right_bottom(), side, colour);
}

/// A loop closed at the top right by an arrowhead pointing along it.
fn repeat(painter: &Painter, rect: Rect, colour: Color32) {
    let side = rect.width();
    let stroke = Stroke::new(side * LINE_SHARE, colour);
    let area = rect.shrink2(Vec2::new(0.0, side * OUTLINE_INSET_SHARE));
    let arrow_length = side * ARROW_SHARE;
    let tip = area.right_top();
    let path = vec![
        tip - Vec2::new(arrow_length, 0.0),
        area.left_top(),
        area.left_bottom(),
        area.right_bottom(),
        tip + Vec2::new(0.0, arrow_length * ARROW_SPREAD),
    ];
    painter.add(Shape::line(path, stroke));
    arrowhead(painter, tip, side, colour);
}

/// A small triangle pointing right with its tip at `tip`.
fn arrowhead(painter: &Painter, tip: Pos2, side: f32, colour: Color32) {
    let length = side * ARROW_SHARE;
    let half_height = length * ARROW_SPREAD;
    let points = vec![
        tip,
        pos2(tip.x - length, tip.y + half_height),
        pos2(tip.x - length, tip.y - half_height),
    ];
    painter.add(Shape::convex_polygon(points, colour, Stroke::NONE));
}
