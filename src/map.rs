//! The tile geometry and vector overlays are separate native render layers.
use crate::{
    app::{Maps, Msg, Panel},
    data::Kind,
    geo::View,
};
use enzui_widgets::theme_lookup::palette;
use iced::{
    Color, Point, Rectangle, Renderer, Size, Theme,
    mouse::{self, Cursor},
    touch,
    widget::canvas::{self, Action, Event, Frame, Geometry, Path, Stroke},
};
pub struct Map<'a>(pub &'a Maps);
#[derive(Default)]
pub struct Pointer {
    drag: Option<(Point, Point, bool)>,
    scroll: f32,
}
fn drag(state: &mut Pointer, p: Point) -> Option<Action<Msg>> {
    let (start, last, active) = state.drag?;
    if p == last {
        return None;
    }
    if !active && start.distance(p) < 4. {
        return None;
    }
    state.drag = Some((start, p, true));
    Some(Action::publish(Msg::Pan(p.x - last.x, p.y - last.y)))
}
fn release(state: &mut Pointer, p: Option<Point>) -> Option<Action<Msg>> {
    let (start, _, active) = state.drag.take()?;
    if let Some(p) = p.filter(|p| !active && p.distance(start) < 4.) {
        return Some(Action::publish(Msg::Tap(p)));
    }
    Some(Action::capture())
}
impl canvas::Program<Msg> for Map<'_> {
    type State = Pointer;
    fn frame_interest(&self, _: &Pointer) -> bool {
        false
    }
    fn update(
        &self,
        s: &mut Pointer,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Msg>> {
        if self.0.panel != Panel::Map {
            s.drag = None;
            return None;
        }
        let rel = |p: Point| Point::new(p.x - bounds.x, p.y - bounds.y);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                s.drag = Some((p, p, false));
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => drag(s, rel(*position)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                release(s, cursor.position_in(bounds))
            }
            Event::Mouse(mouse::Event::CursorLeft)
            | Event::Window(iced::window::Event::Unfocused)
            | Event::Touch(touch::Event::FingerLost { .. }) => {
                s.drag = None;
                None
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = cursor.position_in(bounds)?;
                s.scroll += match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 70.,
                };
                if s.scroll.abs() < 0.9 {
                    return Some(Action::capture());
                }
                let by = if s.scroll > 0. { 1 } else { -1 };
                s.scroll = 0.;
                Some(Action::publish(Msg::Zoom(by, Some(p))))
            }
            Event::Touch(touch::Event::FingerPressed { position, .. })
                if bounds.contains(*position) =>
            {
                let p = rel(*position);
                s.drag = Some((p, p, false));
                Some(Action::capture())
            }
            Event::Touch(touch::Event::FingerMoved { position, .. }) => drag(s, rel(*position)),
            Event::Touch(touch::Event::FingerLifted { position, .. }) => {
                release(s, Some(rel(*position)))
            }
            _ => None,
        }
    }
    fn mouse_interaction(
        &self,
        s: &Pointer,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        if !cursor.is_over(bounds) || self.0.panel != Panel::Map {
            mouse::Interaction::default()
        } else if s.drag.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        }
    }
    fn draw(
        &self,
        _: &Pointer,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<Geometry> {
        let a = self.0;
        let v = View {
            size: bounds.size(),
            ..a.view
        };
        let mut f = Frame::new(renderer, bounds.size());
        let project = v.projector();
        let blue = Color::from_rgb8(31, 94, 227);
        let coral = Color::from_rgb8(200, 51, 37);
        if let Some(item) = &a.selected {
            for leg in &item.legs {
                if leg.line.len() >= 2 {
                    let line = Path::new(|b| {
                        b.move_to(project(leg.line[0]));
                        for p in &leg.line[1..] {
                            b.line_to(project(*p))
                        }
                    });
                    f.stroke(
                        &line,
                        Stroke::default().with_width(9.).with_color(Color::WHITE),
                    );
                    f.stroke(
                        &line,
                        Stroke::default().with_width(5.).with_color(if leg.walking {
                            Color::from_rgb8(24, 120, 96)
                        } else {
                            blue
                        }),
                    );
                }
            }
        }
        if let Some(l) = &a.list {
            let color = match l.query.kind {
                Kind::Food => Color::from_rgb8(189, 78, 22),
                Kind::Shops => Color::from_rgb8(123, 56, 186),
                Kind::Bikes | Kind::Leisure => Color::from_rgb8(2, 117, 99),
                _ => blue,
            };
            let mut used: Vec<Point> = vec![];
            if l.query.kind != Kind::Journey {
                for i in &l.items {
                    if let Some(c) = i.pos {
                        let p = project(c);
                        if p.x < -10.
                            || p.y < -10.
                            || p.x > bounds.width + 10.
                            || p.y > bounds.height + 10.
                            || used.iter().any(|o| o.distance(p) < 17.)
                        {
                            continue;
                        }
                        used.push(p);
                        f.fill(&Path::circle(p, 8.), Color::WHITE);
                        f.fill(&Path::circle(p, 6.), color);
                        f.fill(&Path::circle(p, 2.), Color::WHITE);
                    }
                }
            }
        }
        if let Some(start) = a.start {
            let p = project(start);
            f.fill(&Path::circle(p, 11.), Color::WHITE);
            f.fill(&Path::circle(p, 8.), blue);
            f.fill(&Path::circle(p, 3.), Color::WHITE)
        }
        if let Some(p) = a.selected.as_ref().and_then(|i| i.pos) {
            let p = project(p);
            let top = Point::new(p.x, p.y - 16.);
            let tail = Path::new(|b| {
                b.move_to(Point::new(top.x - 11., top.y + 5.));
                b.line_to(Point::new(p.x, p.y + 2.));
                b.line_to(Point::new(top.x + 11., top.y + 5.));
                b.close()
            });
            f.fill(&Path::circle(top, 15.), Color::WHITE);
            f.fill(&tail, coral);
            f.fill(&Path::circle(top, 12.5), coral);
            f.fill(&Path::circle(top, 5.), Color::WHITE);
        }
        if a.panel == Panel::Map && a.selected.is_none() && a.list.is_none() {
            let m = v.middle();
            let color = Color::from_rgba8(16, 49, 72, 0.8);
            f.stroke(
                &Path::circle(m, 5.),
                Stroke::default().with_width(3.5).with_color(Color::WHITE),
            );
            f.stroke(
                &Path::circle(m, 5.),
                Stroke::default().with_width(1.6).with_color(color),
            );
        }
        vec![f.into_geometry()]
    }
}
/// Tiny Skia batches raster images after primitives in the same render layer.
/// Keep the interactive vector canvas in a separate iced Stack layer.
pub struct Base<'a>(pub &'a Maps);
impl canvas::Program<Msg> for Base<'_> {
    type State = ();
    fn frame_interest(&self, _: &()) -> bool {
        false
    }
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<Geometry> {
        let a = self.0;
        let v = View {
            size: bounds.size(),
            ..a.view
        };
        let mut base = Frame::new(renderer, bounds.size());
        let dark = palette(theme).is_dark();
        let layout = v.layout();
        if v.z <= crate::overview::MAX_ZOOM
            && layout.iter().any(|(k, _)| a.tiles.image(*k).is_none())
        {
            crate::overview::draw(
                &mut base,
                v,
                dark,
                a.tiles.images.is_empty() && (!a.opened || !a.online || a.disabled),
            );
        } else {
            let shade = if dark {
                Color::from_rgb8(36, 43, 49)
            } else {
                Color::from_rgb8(228, 235, 234)
            };
            base.fill_rectangle(Point::ORIGIN, bounds.size(), shade);
        }
        for (t, p) in layout {
            let cell = Rectangle::new(p, Size::new(256., 256.));
            if let Some(h) = a.tiles.image(t) {
                base.draw_image(cell, h);
                continue;
            }
            for d in 1..=crate::net::PARENT_DEPTH {
                let Some(k) = crate::net::ancestor(t, d) else {
                    break;
                };
                if let Some(h) = a.tiles.preview(k) {
                    base.with_clip(cell, |f| f.draw_image(parent_rect(t, p, d), h));
                    break;
                }
            }
            if t.z < crate::geo::MAX_Z {
                for k in crate::net::children(t) {
                    if let Some(h) = a.tiles.preview(k) {
                        let corner = Point::new(
                            p.x + 128. * (k.x % 2) as f32,
                            p.y + 128. * (k.y % 2) as f32,
                        );
                        base.draw_image(Rectangle::new(corner, Size::new(128., 128.)), h);
                    }
                }
            }
        }
        vec![base.into_geometry()]
    }
}

// Scale the original handle once in map coordinates, clipping to the child cell.
// At every depth siblings share the same origin and integer edge, without copies.
pub(crate) fn parent_rect(t: crate::geo::Tile, p: Point, d: u8) -> Rectangle {
    let n = 1u32 << d;
    let origin = Point::new(p.x - (t.x % n) as f32 * 256., p.y - (t.y % n) as f32 * 256.);
    let side = 256. * n as f32;
    Rectangle::new(origin, Size::new(side, side))
}
