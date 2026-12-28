//! World coordinates are diagram units. Pan and viewport sizes are logical UI points.
use crate::model::{Layout, Point, View};
use eframe::egui::{self, PointerButton, Vec2};

pub const MIN_ZOOM: f32 = 0.001;
pub const MAX_ZOOM: f32 = 12.0;
const MARGIN: f32 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fit {
    Screen,
    Width,
    Height,
    Actual,
    #[default]
    Manual,
}

pub fn fitted(bounds: Layout, size: Vec2, mode: Fit) -> View {
    let available = (size - Vec2::splat(2. * MARGIN)).max(Vec2::splat(1.));
    let width = available.x / bounds.size.x.max(1.);
    let height = available.y / bounds.size.y.max(1.);
    let zoom = match mode {
        Fit::Screen => width.min(height),
        Fit::Width => width,
        Fit::Height => height,
        Fit::Actual => 1.,
        Fit::Manual => unreachable!(),
    }
    .clamp(MIN_ZOOM, MAX_ZOOM);
    let mut x = (size.x - bounds.size.x * zoom) * 0.5;
    let mut y = (size.y - bounds.size.y * zoom) * 0.5;
    // A long document starts at the readable edge in one-axis fit modes.
    if mode == Fit::Width {
        y = y.max(MARGIN);
    }
    if mode == Fit::Height {
        x = x.max(MARGIN);
    }
    View {
        zoom,
        pan: Point::new(x - bounds.pos.x * zoom, y - bounds.pos.y * zoom),
    }
}

#[derive(Default, Clone)]
pub struct Navigation {
    mode: Fit,
    last: Option<Vec2>,
    step: f32,
}

impl Navigation {
    pub fn fit(&mut self, mode: Fit) {
        self.mode = mode;
        self.last = None;
        self.step = 0.;
    }
    pub fn refresh(&mut self) {
        self.last = None;
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, zoom: f32, fullscreen: &mut bool) {
        let choices = [
            (Fit::Screen, "화면 맞춤"),
            (Fit::Width, "너비 맞춤"),
            (Fit::Height, "높이 맞춤"),
            (Fit::Actual, "100%"),
        ];
        let compact = ui.available_size_before_wrap().x < 490.;
        let mut modes = |ui: &mut egui::Ui| {
            for (mode, label) in choices {
                if ui.selectable_label(self.mode == mode, label).clicked() {
                    self.fit(mode);
                    if compact {
                        ui.close();
                    }
                }
            }
        };
        if compact {
            ui.menu_button("맞춤", &mut modes);
        } else {
            modes(ui);
        }
        if ui.button("−").on_hover_text("축소").clicked() {
            self.step = 1. / 1.2;
        }
        ui.label(if zoom < 0.1 {
            format!("{:.1}%", zoom * 100.)
        } else {
            format!("{:.0}%", zoom * 100.)
        })
        .on_hover_text("휠로 확대·축소 · Shift+휠 또는 가운데 버튼 드래그로 이동");
        if ui.button("+").on_hover_text("확대").clicked() {
            self.step = 1.2;
        }
        if ui
            .button(if *fullscreen {
                "전체 화면 종료"
            } else {
                "전체 화면"
            })
            .on_hover_text("F11 · Esc로 종료")
            .clicked()
        {
            *fullscreen = !*fullscreen;
        }
    }

    fn zoom_at(&mut self, view: &mut View, anchor: Vec2, factor: f32) {
        let zoom = (view.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let ratio = zoom / view.zoom;
        view.pan.x = anchor.x + (view.pan.x - anchor.x) * ratio;
        view.pan.y = anchor.y + (view.pan.y - anchor.y) * ratio;
        view.zoom = zoom;
        self.mode = Fit::Manual;
    }

    pub fn resize(&mut self, view: &mut View, size: Vec2, bounds: impl FnOnce() -> Option<Layout>) {
        if self.last != Some(size) {
            if self.mode != Fit::Manual {
                if let Some(bounds) = bounds() {
                    *view = fitted(bounds, size, self.mode);
                }
            } else if let Some(last) = self.last {
                view.pan.x += (size.x - last.x) * 0.5;
                view.pan.y += (size.y - last.y) * 0.5;
            }
            self.last = Some(size);
        }
        let step = std::mem::take(&mut self.step);
        if step > 0. {
            self.zoom_at(view, size * 0.5, step);
        }
    }

    pub fn interact(&mut self, response: &egui::Response, view: &mut View, primary_pan: bool) {
        if !response.enabled() {
            return;
        }
        let mut delta = Vec2::ZERO;
        if let Some(cursor) = response.hover_pos() {
            let (wheel, pinch, shift) = response
                .ctx
                .input(|i| (i.raw_scroll_delta, i.zoom_delta(), i.modifiers.shift));
            if pinch != 1. {
                self.zoom_at(view, cursor - response.rect.min, pinch);
            } else if shift || wheel.y == 0. {
                delta = wheel;
            } else {
                self.zoom_at(
                    view,
                    cursor - response.rect.min,
                    (wheel.y * 0.004).clamp(-1., 1.).exp(),
                );
            }
        }
        if response.dragged_by(PointerButton::Middle)
            || response.dragged_by(PointerButton::Secondary)
            || (primary_pan && response.dragged_by(PointerButton::Primary))
        {
            response.ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            delta += response.drag_delta();
        }
        if delta != Vec2::ZERO {
            self.mode = Fit::Manual;
            view.pan.x += delta.x;
            view.pan.y += delta.y;
        }
    }
}

pub fn compact_spacing(ui: &mut egui::Ui) {
    let spacing = ui.spacing_mut();
    spacing.interact_size.y = 26.;
    spacing.item_spacing = egui::vec2(5., 4.);
    spacing.button_padding = egui::vec2(7., 4.);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, MouseWheelUnit, Pos2, Rect, pos2, vec2};
    #[test]
    fn fit_centers_nonzero_bounds_and_handles_extreme_aspects() {
        for (w, h) in [(110., 70.), (500., 12000.), (14000., 300.)] {
            let bounds = Layout::new(-120., 83., w, h);
            let size = vec2(860., 600.);
            let v = fitted(bounds, size, Fit::Screen);
            assert!((bounds.center().x * v.zoom + v.pan.x - size.x / 2.).abs() < 0.001);
            assert!((bounds.center().y * v.zoom + v.pan.y - size.y / 2.).abs() < 0.001);
            assert!(w * v.zoom <= size.x - 15.99 && h * v.zoom <= size.y - 15.99);
            assert!((w * v.zoom - 844.).abs() < 0.01 || (h * v.zoom - 584.).abs() < 0.01);
            let width = fitted(bounds, size, Fit::Width);
            let height = fitted(bounds, size, Fit::Height);
            assert!((width.zoom * w - 844.).abs() < 0.01 && (height.zoom * h - 584.).abs() < 0.01);
            assert_eq!(fitted(bounds, size, Fit::Actual).zoom, 1.);
        }
    }
    #[test]
    fn wheel_anchor_and_drag_are_stable_across_resize() {
        let ctx = egui::Context::default();
        let mut nav = Navigation::default();
        nav.fit(Fit::Screen);
        let mut view = View::default();
        let mut run = |size: Vec2, events: Vec<Event>| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let (_, response) = ui.allocate_exact_size(
                                ui.available_size(),
                                egui::Sense::click_and_drag(),
                            );
                            nav.resize(&mut view, response.rect.size(), || {
                                Some(Layout::new(0., 0., 400., 200.))
                            });
                            nav.interact(&response, &mut view, true);
                        });
                },
            );
            view
        };
        let size = vec2(800., 600.);
        let anchor = pos2(150., 240.);
        let small = run(size * 0.5, vec![]);
        let before = run(size, vec![Event::PointerMoved(anchor)]);
        assert!(before.zoom > small.zoom);
        let after = run(
            size,
            vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., 85.),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(after.zoom > before.zoom);
        let world = crate::canvas::screen_to_world(anchor, Pos2::ZERO, before);
        assert!(crate::canvas::world_to_screen(world, Pos2::ZERO, after).distance(anchor) < 0.01);
        run(
            size,
            vec![Event::PointerButton {
                pos: anchor,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
        );
        let dragged = run(size, vec![Event::PointerMoved(anchor + vec2(50., 40.))]);
        assert!((dragged.pan.x - after.pan.x - 50.).abs() < 0.01);
        assert!((dragged.pan.y - after.pan.y - 40.).abs() < 0.01);
        let resized = run(size + vec2(200., 0.), vec![]);
        assert_eq!(resized.zoom, after.zoom);
        assert!((resized.pan.x - dragged.pan.x - 100.).abs() < 0.01);
    }
}
