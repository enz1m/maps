//! A text-only source link. Shape once, then draw a fine opposing edge so the
//! same glyphs remain readable above high-detail raster tiles.
use crate::{
    app::{Maps, Msg},
    geo::MAX_Z,
    net,
};
use enzui_core::semantics::{Role, Semantics};
use enzui_widgets::focus_button::{FocusStatus, focus_button_maybe};
use iced::{
    Color, Element, Font, Length, Rectangle, Renderer, Size, Theme, Vector,
    advanced::{
        layout, mouse, renderer, text as glyph,
        widget::{Tree, Widget, tree},
    },
    font,
    widget::{button, column, text},
};
type Paragraph = text::State<<Renderer as glyph::Renderer>::Paragraph>;
struct Label(&'static str);
impl Widget<Msg, Theme, Renderer> for Label {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Paragraph>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Paragraph::default())
    }
    fn frame_interest(&self, _: &Tree) -> bool {
        false
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) {
        let format = text::Format {
            size: Some(enzui_theme::text_scale::ui_px(11.).into()),
            font: Some(Font {
                weight: font::Weight::Medium,
                ..Default::default()
            }),
            align_x: text::Alignment::Right,
            ..Default::default()
        };
        let size = text::layout(
            tree.state.downcast_mut::<Paragraph>(),
            renderer,
            limits,
            self.0,
            format,
        );
        layout::Node::new(size).apply(tree);
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        style: &renderer::Style,
        layout: layout::Layout,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let run = tree.state.downcast_ref::<Paragraph>().raw();
        let bounds = layout.bounds();
        // The map stays light in both modes.
        let halo = Color::from_rgba8(255, 255, 255, 0.91);
        for (x, y) in [(0.85, 0.), (-0.85, 0.), (0., 0.85), (0., -0.85)] {
            text::draw(
                renderer,
                style,
                bounds + Vector::new(x, y),
                run,
                text::Style { color: Some(halo) },
                viewport,
            )
        }
        text::draw(
            renderer,
            style,
            bounds,
            run,
            text::Style::default(),
            viewport,
        );
    }
}
fn link(label: &'static str, id: &'static str, action: Option<Msg>) -> Element<'static, Msg> {
    let enabled = action.is_some();
    let semantics = Semantics::new(Role::Link)
        .label(label)
        .disabled(!enabled)
        .default_action();
    focus_button_maybe(Element::new(Label(label)), action)
        .id(iced::advanced::widget::Id::new(id))
        .padding([5, 3])
        .content_text(label)
        .semantics(semantics)
        .underline(move |status, pointer| {
            enabled && (pointer || matches!(status, FocusStatus::Focused | FocusStatus::Pressed))
        })
        .style_focus(move |_, s| {
            let v = match s {
                FocusStatus::Focused | FocusStatus::Pressed => 24,
                FocusStatus::Hovered => 43,
                _ => 69,
            };
            button::Style {
                text_color: Color::from_rgb8(v, v, v),
                ..Default::default()
            }
        })
        .into()
}
pub(crate) fn osm_visible(a: &Maps) -> bool {
    if a.list
        .as_ref()
        .is_some_and(|l| !l.query.kind.tfl() && !l.items.is_empty())
    {
        return true;
    }
    street_map_visible(a)
}
fn street_map_visible(a: &Maps) -> bool {
    if !a.tiles.has_raster() {
        return false;
    }
    // Consent alone is not a source. Check what is actually under this viewport,
    // including paused, cached, or provisional coverage during a zoom.
    a.view.layout().into_iter().any(|(k, _)| {
        a.tiles.image(k).is_some()
            || (1..=net::PARENT_DEPTH)
                .filter_map(|d| net::ancestor(k, d))
                .any(|p| a.tiles.preview(p).is_some())
            || (k.z < MAX_Z
                && net::children(k)
                    .iter()
                    .any(|&c| a.tiles.preview(c).is_some()))
    })
}
pub(crate) fn links(a: &Maps) -> Element<'static, Msg> {
    let available = a.pending.is_none() && !a.restoring;
    let source = |osm| {
        available.then_some(if a.online {
            Msg::Source(osm)
        } else {
            Msg::About
        })
    };
    let mut c = column![].align_x(iced::Alignment::End);
    if osm_visible(a) {
        c = c.push(link("© OpenStreetMap contributors", "osm", source(true)));
    } else if a.view.z <= crate::overview::MAX_ZOOM {
        c = c.push(link(
            "Natural Earth",
            "earth",
            available.then_some(Msg::About),
        ));
    }
    if a.tfl() {
        c = c.push(link("Powered by TfL Open Data", "tfl", source(false)))
    }
    c.into()
}
