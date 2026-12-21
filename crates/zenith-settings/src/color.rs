//! The shared colour picker (ui.md, docs/specs/settings-app.md §4.4): a hue
//! ring around a saturation and brightness square, a hex field and the
//! Zenith Nova presets. The Appearance page shows it inline; a widget's own
//! accent opens it from a swatch.

use eframe::egui::{self, Color32, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use zenith_core::config::{ACCENT_PRESETS, Rgb};

/// The wheel's size in points.
const WHEEL: f32 = 180.0;
/// The ring's width.
const RING: f32 = 16.0;
/// Segments around the ring, and cells across the square.
const STEPS: usize = 72;
const CELLS: usize = 16;

/// What the picker keeps between frames: the colour as hue, saturation and
/// value (so the hue stays put while the colour is grey), the hex text being
/// typed, and which part a drag began on.
#[derive(Clone)]
struct Held {
    /// The colour last shown; another one from outside resets the rest.
    seen: Rgb,
    /// The colour last picked: sent once, and not taken for an outside
    /// change when Zenith answers with it.
    sent: Option<Rgb>,
    hsv: [f32; 3],
    hex: String,
    /// What is wrong with `hex`, worked out when it was typed.
    error: Option<&'static str>,
    dragging: Option<Part>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Ring,
    Square,
}

/// A swatch of `current` that opens the picker under it; the new colour
/// when the user picks one.
pub fn button(ui: &mut egui::Ui, id_salt: impl egui::AsIdSalt, current: Rgb) -> Option<Rgb> {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            ui.spacing().interact_size.y * 1.6,
            ui.spacing().interact_size.y,
        ),
        Sense::click(),
    );
    swatch(ui, rect, current, response.hovered());
    let response = response.on_hover_text(current.hex());
    let id = ui.scope_id().with(id_salt);
    egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| picker(ui, id, current))
        .and_then(|shown| shown.inner)
}

/// The picker itself, for `current`; the new colour when the user picks
/// one.
pub fn picker(ui: &mut egui::Ui, id: Id, current: Rgb) -> Option<Rgb> {
    let mut held = ui
        .data(|d| d.get_temp::<Held>(id))
        .filter(|h| h.dragging.is_some() || h.seen == current || h.sent == Some(current))
        .unwrap_or_else(|| Held {
            seen: current,
            sent: None,
            hsv: current.to_hsv(),
            hex: current.hex(),
            error: None,
            dragging: None,
        });
    let mut picked = None;
    ui.vertical(|ui| {
        if let Some(hsv) = wheel(ui, &mut held) {
            held.hsv = hsv;
            let rgb = Rgb::from_hsv(hsv);
            held.hex = rgb.hex();
            held.error = None;
            picked = Some(rgb);
        }
        ui.horizontal(|ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            ui.label("Hex");
            let edit = ui.add(egui::TextEdit::singleline(&mut held.hex).desired_width(80.0));
            // Read only when the text changes, not every frame.
            if edit.changed() {
                match parse_hex(&held.hex) {
                    Ok(rgb) => {
                        held.hsv = rgb.to_hsv();
                        held.error = None;
                        picked = Some(rgb);
                    }
                    Err(why) => held.error = Some(why),
                }
            }
        });
        if let Some(why) = held.error {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
        ui.horizontal(|ui| {
            for (name, rgb) in ACCENT_PRESETS {
                let (rect, response) = ui
                    .allocate_exact_size(Vec2::splat(ui.spacing().interact_size.y), Sense::click());
                swatch(ui, rect, rgb, response.hovered() || rgb == current);
                if response.on_hover_text(name).clicked() {
                    held.hsv = rgb.to_hsv();
                    held.hex = rgb.hex();
                    held.error = None;
                    picked = Some(rgb);
                }
            }
        });
    });
    held.seen = current;
    // The same colour again (a still pointer, a second pass of the frame)
    // is not picked again.
    let picked = picked.filter(|rgb| *rgb != held.sent.unwrap_or(current));
    if picked.is_some() {
        held.sent = picked;
    }
    ui.data_mut(|d| d.insert_temp(id, held));
    picked
}

/// Draws the ring and the square and follows a drag on either; the new
/// hue, saturation and value while one moves.
fn wheel(ui: &mut egui::Ui, held: &mut Held) -> Option<[f32; 3]> {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(WHEEL), Sense::click_and_drag());
    let center = rect.center();
    let outer = WHEEL / 2.0;
    let inner = outer - RING;
    // The square inside the ring, with a little air.
    let half = inner / std::f32::consts::SQRT_2 - 4.0;
    let square = Rect::from_center_size(center, Vec2::splat(2.0 * half));
    let [h, s, v] = held.hsv;

    let painter = ui.painter_at(rect);
    painter.add(Shape::mesh(ring_mesh(center, inner, outer)));
    painter.add(Shape::mesh(square_mesh(square, h)));
    // Where the colour is: a ring mark at the hue, a circle in the square.
    let angle = h * std::f32::consts::TAU;
    let mark = center + Vec2::angled(angle) * (inner + RING / 2.0);
    let line = Stroke::new(2.0, Color32::WHITE);
    let shadow = Stroke::new(4.0, Color32::from_black_alpha(160));
    for stroke in [shadow, line] {
        painter.circle_stroke(mark, RING / 2.0 - 1.0, stroke);
        painter.circle_stroke(
            Pos2::new(
                square.left() + s * square.width(),
                square.bottom() - v * square.height(),
            ),
            5.0,
            stroke,
        );
    }

    let pointer = response.interact_pointer_pos()?;
    if response.drag_started() || response.clicked() || held.dragging.is_none() {
        let from_center = (pointer - center).length();
        held.dragging = if square.contains(pointer) {
            Some(Part::Square)
        } else if (inner - 4.0..=outer + 4.0).contains(&from_center) {
            Some(Part::Ring)
        } else {
            None
        };
    }
    if response.drag_stopped() {
        held.dragging = None;
        return None;
    }
    match held.dragging? {
        Part::Ring => {
            let d = pointer - center;
            let hue = d.y.atan2(d.x) / std::f32::consts::TAU;
            Some([hue.rem_euclid(1.0), s, v])
        }
        Part::Square => {
            let s = ((pointer.x - square.left()) / square.width()).clamp(0.0, 1.0);
            let v = ((square.bottom() - pointer.y) / square.height()).clamp(0.0, 1.0);
            Some([h, s, v])
        }
    }
}

fn ring_mesh(center: Pos2, inner: f32, outer: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let Rgb(r, g, b) = Rgb::from_hsv([t, 1.0, 1.0]);
        let color = Color32::from_rgb(r, g, b);
        let dir = Vec2::angled(t * std::f32::consts::TAU);
        mesh.colored_vertex(center + dir * inner, color);
        mesh.colored_vertex(center + dir * outer, color);
    }
    for i in 0..STEPS as u32 {
        let k = 2 * i;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    mesh
}

/// Saturation across, value up, at `hue`, as a grid so the colours between
/// the corners are right.
fn square_mesh(square: Rect, hue: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let n = CELLS;
    for row in 0..=n {
        for col in 0..=n {
            let (s, v) = (col as f32 / n as f32, 1.0 - row as f32 / n as f32);
            let Rgb(r, g, b) = Rgb::from_hsv([hue, s, v]);
            let pos = Pos2::new(
                square.left() + s * square.width(),
                square.top() + row as f32 / n as f32 * square.height(),
            );
            mesh.colored_vertex(pos, Color32::from_rgb(r, g, b));
        }
    }
    let w = (n + 1) as u32;
    for row in 0..n as u32 {
        for col in 0..n as u32 {
            let k = row * w + col;
            mesh.add_triangle(k, k + 1, k + w);
            mesh.add_triangle(k + 1, k + w + 1, k + w);
        }
    }
    mesh
}

/// A filled rounded swatch, framed more strongly when `strong`.
fn swatch(ui: &egui::Ui, rect: Rect, Rgb(r, g, b): Rgb, strong: bool) {
    let visuals = ui.visuals();
    let frame = if strong {
        visuals.widgets.hovered.fg_stroke
    } else {
        visuals.widgets.inactive.bg_stroke
    };
    let painter = ui.painter();
    painter.rect_filled(rect.shrink(2.0), 3.0, Color32::from_rgb(r, g, b));
    painter.rect_stroke(rect.shrink(1.0), 4.0, frame, StrokeKind::Inside);
}

/// `#RRGGBB` or `RRGGBB`, spaces around ignored; why not, in words for the
/// user.
pub fn parse_hex(text: &str) -> Result<Rgb, &'static str> {
    let text = text.trim();
    let with_hash = if text.starts_with('#') {
        text.to_string()
    } else {
        format!("#{text}")
    };
    Rgb::parse(&with_hash).ok_or("Use six hex digits, like #00E5FF")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one frame of the picker for `current`, with `events`: what it
    /// picked, and where the wheel's top-left corner was.
    fn frame(ctx: &egui::Context, current: Rgb, events: Vec<egui::Event>) -> (Option<Rgb>, Pos2) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0))),
            events,
            ..Default::default()
        };
        let (mut picked, mut corner) = (None, Pos2::ZERO);
        ctx.run_ui(input, |ui| {
            corner = ui.cursor().min;
            picked = picker(ui, Id::unique("test picker"), current).or(picked);
        })
        .drop_without_applying_deltas();
        (picked, corner)
    }

    #[test]
    fn a_still_pointer_on_the_wheel_picks_once_even_before_zenith_answers() {
        let ctx = egui::Context::default();
        let red = Rgb(255, 0, 0);
        let (_, corner) = frame(&ctx, red, Vec::new());
        // The middle of the ring's left side: cyan's hue.
        let at = corner + Vec2::new(RING / 2.0, WHEEL / 2.0);
        let press = vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let (first, _) = frame(&ctx, red, press);
        let first = first.expect("the press picks a colour");
        assert_ne!(first, red);
        // Held still: nothing new, whether Zenith has answered or not.
        for current in [red, red, first, first] {
            assert_eq!(frame(&ctx, current, Vec::new()).0, None);
        }
    }

    #[test]
    fn a_hex_with_or_without_its_hash_is_read_and_a_bad_one_says_why() {
        assert_eq!(parse_hex("#00E5FF"), Ok(Rgb(0, 0xE5, 0xFF)));
        assert_eq!(parse_hex(" b44cff "), Ok(Rgb(0xB4, 0x4C, 0xFF)));
        for bad in ["", "#", "#0EF", "#00E5FG", "00E5FF00", "cyan", "# 00E5FF"] {
            assert_eq!(
                parse_hex(bad),
                Err("Use six hex digits, like #00E5FF"),
                "{bad:?}"
            );
        }
    }
}
