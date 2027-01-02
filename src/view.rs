//! Real native widgets for the floating chrome, map controls and detail sheets.
use crate::{
    app::{Maps, Msg, Panel},
    data::{Kind, local},
    geo::MAX_Z,
    i18n::{self, tr},
    map::Map,
};
use enzui_widgets::{
    action_bar::ActionItem,
    activity_pulse::enz_activity_pulse,
    app_shell::{ShellLayout, ShellTokens, enz_app_shell},
    banner::{BannerActionEmphasis, BannerTokens, enz_banner},
    button::{ButtonKind as Style, ButtonSize, enz_button},
    icon::{IconTone, enz_icon},
    key_badge::enz_key_badge,
    list_row_surface::enz_list_row_surface,
    scroll_view::enz_scroll_view,
    text_field::TextFieldSize,
    theme_lookup::palette,
    title_bar::enz_title_bar,
    toolbar_icon::enz_toolbar_icon,
};
use iced::{
    Alignment, Color, Element, Fill, Font, Length, Padding, Shadow, Vector,
    advanced::widget::Id,
    font,
    widget::{Space, canvas, column, container, row, rule, sensor, stack, text},
};
use std::time::Duration;
type El<'a> = Element<'a, Msg>;
/// A text size of this app at the desktop text size.
fn px(size: f32) -> f32 {
    enzui_theme::text_scale::effective().apply_px(size)
}
/// The size of an icon button, which follows the desktop text size.
fn control() -> f32 {
    enzui_widgets::window_controls::default_control_size()
}
/// How far something floating over the map stays below the window's top edge.
fn below_titlebar() -> f32 {
    enzui_widgets::title_bar::titlebar_height() + 10.
}
fn title<'a>(s: impl Into<String>, size: f32) -> El<'a> {
    text(s.into())
        .font(Font {
            weight: font::Weight::Semibold,
            ..Font::default()
        })
        .size(px(size))
        .wrapping(text::Wrapping::None)
        .ellipsis(text::Ellipsis::End)
        .into()
}
fn sub<'a>(s: impl Into<String>) -> El<'a> {
    text(s.into())
        .size(px(12.))
        .style(|t| text::Style {
            color: Some(palette(t).text_muted),
        })
        .into()
}
fn line<'a>(s: impl Into<String>) -> El<'a> {
    text(s.into())
        .size(px(12.))
        .wrapping(text::Wrapping::None)
        .ellipsis(text::Ellipsis::End)
        .style(|t| text::Style {
            color: Some(palette(t).text_muted),
        })
        .into()
}
fn surface<'a>(content: impl Into<El<'a>>, pad: u16, r: f32) -> El<'a> {
    container(content)
        .padding(pad)
        .style(move |t| container::Style {
            background: Some(
                Color {
                    a: if palette(t).is_dark() { 0.91 } else { 0.89 },
                    ..palette(t).surface_elevated
                }
                .into(),
            ),
            border: iced::border::rounded(r)
                .color(if palette(t).is_dark() {
                    Color::from_rgba8(255, 255, 255, 0.18)
                } else {
                    Color::from_rgba8(69, 90, 116, 0.19)
                })
                .width(1.),
            shadow: Shadow {
                color: Color::from_rgba8(14, 27, 41, 0.16),
                offset: Vector::new(0., 3.),
                blur_radius: 9.,
            },
            ..Default::default()
        })
        .into()
}
fn icon<'a>(
    glyph: &'static str,
    label: impl Into<String>,
    id: &'static str,
    m: Msg,
    enabled: bool,
) -> El<'a> {
    let label = label.into();
    enz_toolbar_icon(glyph, m)
        .aria_label(label.to_owned())
        .tooltip(match glyph {
            "plus" | "minus" | "search" => "",
            _ => &label,
        })
        .enabled(enabled)
        .id(Id::new(id))
        .into_element()
}
fn btn<'a>(s: impl Into<String>, id: &'static str, m: Msg, primary: bool) -> El<'a> {
    enz_button(s.into(), m)
        .id(Id::new(id))
        .kind(if primary { Style::Accent } else { Style::Ghost })
        .size(ButtonSize::Lg)
        .into_element()
}
fn notice<'a>(s: impl Into<String>, act: String, id: &'static str, m: Msg) -> El<'a> {
    let act = enz_button(act, m)
        .id(Id::new(id))
        .size(ButtonSize::Lg)
        .into_element();
    container(column![sub(s), act].spacing(8)).padding(6).into()
}
/// Asks once before the detailed map sends anything.
fn question<'a>() -> El<'a> {
    enz_banner(tr("Show streets and places?"))
        .body(tr(
            "The detailed map comes from OpenStreetMap, which sees the areas you look at.",
        ))
        .icon("map")
        .tokens(BannerTokens {
            radius: 14.,
            padding_x: 16.,
            padding_y: 14.,
            gap: 14.,
            title_size: px(15.),
            elevation: 3,
            ..Default::default()
        })
        .secondary_action(tr("Not now"), Msg::Tiles(false))
        .action_text(tr("Show details"))
        .action_emphasis(BannerActionEmphasis::Suggested)
        .on_action(Msg::Tiles(true))
        .id_prefix("maps-question")
        .into_element()
}
pub fn root(a: &Maps) -> El<'_> {
    crate::about::INFO.host(a.about_open, main_view(a), Msg::AppAbout)
}
fn main_view(a: &Maps) -> El<'_> {
    let shell = enz_app_shell(move || body(a))
        .tokens(ShellTokens::default().gap(0.))
        .layout(ShellLayout::FloatingTitlebar)
        .titlebar(move || {
            if a.pending.is_some() || a.restoring {
                return enz_title_bar()
                    .title(tr("Maps"))
                    .id("maps-titlebar")
                    .into_element();
            }
            let mut items = vec![];
            if a.panel != Panel::Map && a.panel != Panel::Find {
                items.push(ActionItem::icon(
                    "maps.search",
                    "search",
                    tr("Find a place"),
                    Msg::Find,
                ))
            }
            if a.panel != Panel::Map && a.panel != Panel::Layers {
                items.push(ActionItem::icon(
                    "maps.layers",
                    "layers",
                    tr("Explore layers"),
                    Msg::Layers,
                ))
            }
            items.push(ActionItem::icon(
                "maps.full",
                "maximize",
                if a.fullscreen {
                    tr("Leave fullscreen")
                } else {
                    tr("Fullscreen")
                },
                Msg::Fullscreen,
            ));
            if !a.disabled {
                items.push(ActionItem::icon(
                    "maps.tile-toggle",
                    "map",
                    if a.opened {
                        tr("Stop map downloads")
                    } else {
                        tr("Show streets and places")
                    },
                    Msg::Tiles(!a.opened),
                ))
            }
            items.push(ActionItem::icon(
                "maps.keys",
                "keyboard",
                tr("Keyboard shortcuts"),
                Msg::Shortcuts,
            ));
            items.push(ActionItem::icon(
                "maps.pause",
                if a.online { "pause" } else { "play" },
                if a.online {
                    tr("Pause requests")
                } else {
                    tr("Resume requests")
                },
                Msg::Pause,
            ));
            items.push(ActionItem::icon(
                "maps.about",
                "info",
                tr("Map sources"),
                Msg::About,
            ));
            items.push(crate::about::INFO.action(Msg::AppAbout(
                enzui_widgets::about_dialog::AboutAction::Show,
            )));
            enz_title_bar()
                .title(tr("Maps"))
                .actions(items, Msg::Menu)
                .action_inline_limit(if a.panel == Panel::Map {
                    1
                } else if a.opened && a.view.size.width >= 430. {
                    3
                } else {
                    2
                })
                .overflow_open(a.menu)
                .action_dismiss(Msg::Dismiss)
                .action_menu_id_prefix("maps-menu")
                .action_overflow_trigger_id(Id::new("maps-overflow"))
                .id("maps-titlebar")
                .into_element()
        })
        .titlebar_scrim(true)
        .chrome_visible(a.shown())
        .fullscreen(a.fullscreen)
        .fullscreen_chrome_visible(a.shown())
        .on_close(Msg::Close)
        .on_window_gesture(Msg::Window)
        .into_element();
    enz_activity_pulse(shell, Msg::Activity)
        .on_idle(Duration::from_millis(2000), Msg::Idle)
        .into_element()
}
fn attribution(a: &Maps) -> El<'_> {
    let (m, label) = a.view.scale();
    let left: El = if a.view.size.width >= 460. {
        surface(
            row![
                title(label, 11.),
                container(rule::horizontal(2).style(|t| rule::Style {
                    color: palette(t).text_muted,
                    ..rule::default(t)
                }))
                .width(m)
            ]
            .align_y(Alignment::Center)
            .spacing(5),
            6,
            8.,
        )
    } else {
        Space::new().width(1).into()
    };
    let foot = row![left, Space::new().width(Fill), crate::credit::links(a)]
        .align_y(Alignment::End)
        .spacing(5);
    container(foot)
        .align_bottom(Fill)
        .width(Fill)
        .padding(Padding::from(0).left(10.).right(7.).bottom(4.))
        .into()
}
fn body(a: &Maps) -> El<'_> {
    if a.restoring {
        return stack![
            canvas(crate::map::Base(a)).width(Fill).height(Fill),
            attribution(a)
        ]
        .into();
    }
    if let Some(pin) = a.pending {
        let online = a.online && !a.disabled;
        let (action, details) = if online {
            (
                tr("Open & load tiles"),
                tr(
                    "Only open public places. This sends the visible area to OpenStreetMap and keeps map downloads enabled.",
                ),
            )
        } else {
            (
                tr("Open offline"),
                tr(
                    "Network tiles are off. Opening this pin won't send a request or resume downloads.",
                ),
            )
        };
        let buttons = row![
            btn(tr("Cancel"), "decline", Msg::Decide(pin.id, false), false),
            Space::new().width(Fill),
            btn(action, "accept-pin", Msg::Decide(pin.id, true), true)
        ]
        .align_y(Alignment::Center)
        .spacing(4);
        let content = column![
            title(tr("Open this pin?"), 19.),
            text(pin.point.name()).size(px(16.)),
            sub(details),
            buttons
        ]
        .spacing(12);
        let card = surface(container(content).width(Length::Fill.max(304.)), 16, 20.);
        return stack![
            canvas(crate::map::Base(a)).width(Fill).height(Fill),
            container(card)
                .padding(Padding::from(9).top(below_titlebar()).bottom(58))
                .center_x(Fill)
                .center_y(Fill),
            attribution(a)
        ]
        .width(Fill)
        .height(Fill)
        .into();
    }
    let mut layers = stack![
        canvas(crate::map::Base(a)).width(Fill).height(Fill),
        canvas(Map(a)).width(Fill).height(Fill)
    ]
    .clip(true)
    .width(Fill)
    .height(Fill);
    let controls = shows_map_controls(a.panel).then(|| {
        let controls = column![
            surface(
                column![
                    icon(
                        "plus",
                        tr("Zoom in"),
                        "plus",
                        Msg::Zoom(1, None),
                        a.z() < MAX_Z
                    ),
                    icon(
                        "minus",
                        tr("Zoom out"),
                        "minus",
                        Msg::Zoom(-1, None),
                        a.z() > a.view.min_z()
                    )
                ]
                .spacing(2),
                2,
                control() / 2. + 4.
            ),
            surface(
                icon(
                    "locate-fixed",
                    tr("Return to searched place"),
                    "recenter",
                    Msg::Recenter,
                    a.anchor.is_some()
                ),
                2,
                control() / 2. + 4.
            ),
            surface(
                icon("map-pin", tr("Drop a pin at center"), "pin", Msg::Pin, true),
                2,
                control() / 2. + 4.
            )
        ]
        .spacing(6);
        container(iced::widget::opaque(container(controls).padding([0, 12])))
            .align_right(Fill)
            .center_y(Fill)
    });
    if a.panel == Panel::Map {
        let asks = a.online && !a.disabled && !a.opened && !a.asked;
        // In a small window the question would cover part of these buttons.
        let covered = asks
            && a.view.size.width < px(620.) + 120.
            && a.view.size.height < px(260.) + 254. + 4. * control();
        if let Some(controls) = controls.filter(|_| !covered) {
            layers = layers.push(controls);
        }
        let mut quick = row![
            surface(
                icon("search", tr("Find a place"), "find", Msg::Find, true),
                2,
                control() / 2. + 4.
            ),
            surface(
                icon("layers", tr("Places & layers"), "layers", Msg::Layers, true),
                2,
                control() / 2. + 4.
            )
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        if let Some(list) = &a.list {
            let s = if list.expired(a.at) {
                tr("Older results")
            } else {
                i18n::with(
                    "maps-results-count",
                    &[
                        ("kind", list.query.kind.label().into()),
                        ("count", list.items.len().into()),
                    ],
                )
            };
            quick = quick.push(surface(btn(s, "results", Msg::Results, false), 3, 17.))
        } else if a.start.is_some() {
            quick = quick.push(surface(
                btn(tr("Clear start"), "clear-start", Msg::ClearStart, false),
                3,
                17.,
            ))
        }
        layers = layers.push(
            container(quick)
                .align_bottom(Fill)
                .padding(Padding::from(12).bottom(if a.tfl() { 68. } else { 48. })),
        );
        let status: Option<El> = if !a.online {
            Some(btn(
                tr("Requests paused · Resume"),
                "resume",
                Msg::Pause,
                false,
            ))
        } else if a.disabled {
            Some(sub(tr("Map downloads disabled")))
        } else if !a.opened {
            None
        } else if let Some(e) = a.tiles.message {
            Some(notice(e.message(), tr("Retry map"), "retry", Msg::Retry))
        } else if a.tiles.busy() {
            Some(sub(i18n::with(
                "maps-drawing-progress",
                &[
                    ("loaded", a.tiles.images.len().into()),
                    ("requested", a.tiles.requested.into()),
                ],
            )))
        } else if a.start.is_some() && a.list.is_none() {
            Some(sub(tr("Choose a London destination")))
        } else {
            None
        };
        if let Some(note) = status {
            layers = layers.push(
                container(surface(note, 6, 14.)).padding(Padding::from(12).top(below_titlebar())),
            )
        }
        if asks {
            layers = layers.push(
                container(iced::widget::opaque(
                    container(question()).width(Length::Fill.max(px(620.))),
                ))
                .center_x(Fill)
                .align_bottom(Fill)
                .padding(Padding::from(12).bottom(if a.tfl() { 88. } else { 68. } + control())),
            );
        }
    } else {
        let max_h =
            (a.view.size.height - below_titlebar() - if a.tfl() { 64. } else { 44. }).max(200.);
        let gutter = enzui_theme::text_defaults::scrollbar()
            .normalized()
            .hit_width
            .max(12.);
        let panel = container(
            enz_scroll_view(container(sheet(a)).width(Fill).id(Id::new("sheet-body")))
                .id(Id::new("place-sheet"))
                .insets(gutter, gutter, 4., 12.)
                .scrollbar_insets(Padding::from(0).bottom(13.))
                .height(Length::Shrink)
                .into_element(),
        )
        .height(Length::Shrink.max(max_h - 36.));
        let group = container(column![header(a, gutter), panel])
            .width(Length::Fill.max(344.))
            .id(Id::new("sheet-shell"));
        let floating = surface(group, 0, 18.);
        let bottom = if a.tfl() { 64. } else { 44. };
        let docked = matches!(a.panel, Panel::Detail | Panel::Route);
        let floating: El<'_> = if a.panel == Panel::Detail {
            // The route fit keeps the journey clear of the sheet as laid out:
            // its width and the map height it hides above the window's bottom.
            let covered =
                move |s: iced::Size| Msg::Sheet(iced::Size::new(s.width, s.height + bottom));
            sensor(floating).on_show(covered).on_resize(covered).into()
        } else {
            floating
        };
        if dismisses_on_outside_click(a.panel) {
            layers = layers.push(
                iced::widget::mouse_area(Space::new().width(Fill).height(Fill)).on_press(Msg::Hide),
            );
        }
        if let Some(controls) = controls {
            layers = layers.push(controls);
        }
        let x = container(iced::widget::opaque(floating))
            .padding(Padding::from(12).top(below_titlebar()).bottom(bottom))
            .width(Fill)
            .height(Fill);
        layers = layers.push(if docked { x.align_bottom(Fill) } else { x })
    }

    layers.push(attribution(a)).into()
}
fn header(a: &Maps, gutter: f32) -> El<'_> {
    let header = match a.panel {
        Panel::Find => tr("Find a place"),
        Panel::Layers => tr("Explore this area"),
        Panel::Results => a
            .list
            .as_ref()
            .map_or(tr("Results"), |l| l.query.kind.label()),
        Panel::Detail => {
            if a.selected.as_ref().is_some_and(|p| !p.legs.is_empty()) {
                tr("Journey details")
            } else if a.selected.as_ref().is_some_and(|p| p.pos.is_none()) {
                tr("Details")
            } else {
                tr("Place details")
            }
        }
        Panel::Route => tr("Plan a trip"),
        Panel::About => tr("Map sources"),
        Panel::Shortcuts => tr("Keyboard shortcuts"),
        _ => tr("Maps"),
    };

    let back = (a.panel == Panel::Detail && a.list.is_some())
        || matches!(a.panel, Panel::Route | Panel::Results);
    let mut top = row![].spacing(4).align_y(Alignment::Center);
    if back {
        top = top.push(
            enz_toolbar_icon("chevron-left", Msg::Back)
                .aria_label(tr("Back"))
                .tooltip("")
                .size(30., 16.)
                .hover_fill_inset(2.)
                .id(Id::new("back"))
                .into_element(),
        );
    }
    let close = enz_toolbar_icon("x", Msg::Hide)
        .aria_label(i18n::with(
            "maps-close-header",
            &[("header", header.clone().into())],
        ))
        .tooltip("")
        .size(30., 16.)
        .hover_fill_inset(2.)
        .id(Id::new("hide"))
        .into_element();
    // The close target's centre coincides with the 18 px corner arc. The body
    // owns the scrollbar, so neither scroll nor a permanent thumb moves the X.
    top.push(container(title(header, 17.)).width(Fill))
        .push(close)
        .padding(Padding::from(3).left(if back { 3. } else { gutter }))
        .into()
}
fn sheet(a: &Maps) -> El<'_> {
    let mut all = column![].spacing(9).width(Fill);
    if a.online
        && a.opened
        && !a.disabled
        && a.tiles.images.is_empty()
        && let Some(error) = a.tiles.message
    {
        all = all.push(notice(
            error.message(),
            tr("Retry map"),
            "retry",
            Msg::Retry,
        ));
    }
    if let Some(msg) = &a.notice {
        all = all.push(sub(msg))
    }
    if a.request.is_none()
        && matches!(a.panel, Panel::Results | Panel::Detail)
        && a.list
            .as_ref()
            .is_some_and(|l| l.query.kind.tfl() && l.expired(a.at))
    {
        all = all.push(btn(
            if a.list
                .as_ref()
                .is_some_and(|l| l.query.kind == Kind::Journey)
            {
                tr("Request this trip again")
            } else {
                tr("Refresh TfL results")
            },
            "reload",
            Msg::Reload,
            false,
        ))
    }
    if a.request.is_some() && a.panel != Panel::Find {
        all = all.push(
            row![
                sub(tr("Checking the source…")),
                Space::new().width(Fill),
                btn(tr("Cancel"), "cancel", Msg::Cancel, false)
            ]
            .align_y(Alignment::Center),
        )
    }
    match a.panel {
        Panel::Find => {
            let action = if a.request.is_some() {
                enz_toolbar_icon("x", Msg::Cancel)
                    .aria_label(tr("Cancel place search"))
                    .tooltip("")
                    .id(Id::new("cancel"))
            } else {
                enz_toolbar_icon("search", Msg::Submit)
                    .aria_label(tr("Search for this public place"))
                    .tooltip("")
                    .id(Id::new("submit"))
            }
            .size(30., 16.)
            .hover_fill_inset(2.)
            .into_element();
            let field = enzui_widgets::search_field::enz_search_field(&a.query, Msg::Query)
                .placeholder(tr("Public place name"))
                .id(Id::new("query"))
                .responsive(false)
                .size(TextFieldSize::Lg)
                .on_submit(if a.request.is_some() {
                    Msg::Cancel
                } else {
                    Msg::Submit
                })
                .into_element();
            all = all.push(
                container(row![field, action].spacing(4).align_y(Alignment::Center))
                    .width(Fill)
                    .id(Id::new("search-frame")),
            );
            if a.request.is_some() {
                all = all.push(sub(tr("Looking up places…")))
            } else if a
                .list
                .as_ref()
                .is_some_and(|l| l.query.kind == Kind::Search)
            {
                all = all.push(results(a))
            } else {
                all = all.push(sub(tr("Search public places with Photon.")))
            }
        }
        Panel::Layers => {
            all=all.push(sub(tr("Nearby uses the map center, rounded to three decimals. Pick a category to request results from Photon.")));
            let cell = |kind: Kind, id: &'static str| {
                container(
                    enz_button(kind.label(), Msg::Layer(kind))
                        .size(ButtonSize::Lg)
                        .icon(kind.icon())
                        .fill_width(true)
                        .kind(Style::Primary)
                        .id(Id::new(id))
                        .into_element(),
                )
                .width(Fill)
            };
            // Two names don't fit side by side once the text is larger.
            let pair = |a, b| -> Element<'_, Msg> {
                if enzui_theme::text_scale::effective().apply_px(1.) > 1.2 {
                    column![a, b].spacing(7).into()
                } else {
                    row![a, b].spacing(7).into()
                }
            };
            all = all
                .push(pair(cell(Kind::Shops, "shops"), cell(Kind::Food, "food")))
                .push(pair(
                    cell(Kind::Services, "services"),
                    cell(Kind::Leisure, "culture"),
                ))
                .push(cell(Kind::Transit, "transit"));
            if a.view.center.london() {
                all = all
                    .push(rule::horizontal(1))
                    .push(title(tr("London only · TfL"), 14.))
                    .push(sub(tr(
                        "Stops and cycle docks near the rounded center. Tube status covers London.",
                    )));
                for (k, id) in [
                    (Kind::Stops, "stops"),
                    (Kind::Bikes, "bikes"),
                    (Kind::Lines, "lines"),
                ] {
                    all = all.push(
                        enz_button(k.label(), Msg::Layer(k))
                            .size(ButtonSize::Lg)
                            .icon(k.icon())
                            .kind(Style::Ghost)
                            .fill_width(true)
                            .id(Id::new(id))
                            .into_element(),
                    )
                }
            }
        }
        Panel::Results => all = all.push(results(a)),
        Panel::Detail => {
            if let Some(p) = &a.selected {
                all = all.push(text(p.name.clone()).size(px(18.)).font(Font {
                    weight: font::Weight::Semibold,
                    ..Font::default()
                }));
                if !p.brief.is_empty() {
                    all = all.push(text(p.brief.clone()).size(px(14.)))
                }
                if !p.detail.is_empty() {
                    all = all.push(sub(p.detail.clone()))
                }
                if !p.legs.is_empty() {
                    for (i, l) in p.legs.iter().enumerate() {
                        all = all.push(sub(i18n::with(
                            "maps-leg-number",
                            &[
                                ("number", (i + 1).into()),
                                ("instruction", l.text.clone().into()),
                            ],
                        )))
                    }
                }
                if let Some(c) = p.pos.filter(|p| p.london()).filter(|_| p.legs.is_empty()) {
                    let mut ops = row![].spacing(4);
                    if p.stop.is_some() {
                        ops = ops.push(btn(tr("Arrivals"), "arrivals", Msg::Arrivals, true))
                    }
                    if a.start.is_some_and(|s| s.distance(c) > 40.) {
                        ops = ops.push(btn(tr("Route here"), "route", Msg::End, true))
                    } else {
                        ops = ops.push(btn(tr("Set as start"), "start", Msg::SetStart, false))
                    }
                    all = all.push(ops);
                }
                if a.tfl()
                    && let Some(l) = &a.list
                {
                    all = all.push(sub(i18n::with(
                        "maps-tfl-checked-detail",
                        &[
                            ("time", local(l.at).into()),
                            (
                                "age",
                                if l.expired(a.at) {
                                    tr("· old data")
                                } else {
                                    String::new()
                                }
                                .into(),
                            ),
                        ],
                    )))
                }
            }
        }
        Panel::Route => {
            if let (Some(from), Some(to)) = (a.start, a.selected.as_ref().and_then(|p| p.pos)) {
                all = all
                    .push(title(tr("London · Bus, Tube or walking"), 15.))
                    .push(sub(i18n::with(
                        "maps-route-privacy-coordinates",
                        &[
                            ("from_lat", format!("{:.4}", from.lat).into()),
                            ("from_lon", format!("{:.4}", from.lon).into()),
                            ("to_lat", format!("{:.4}", to.lat).into()),
                            ("to_lon", format!("{:.4}", to.lon).into()),
                        ],
                    )))
                    .push(btn(tr("Check journeys"), "plan", Msg::Plan, true))
            }
        }
        Panel::About => {
            all=all.push(title(tr("Places & public transport"),14.)).push(sub(tr("Tiles and Photon: © OpenStreetMap contributors, ODbL.\nopenstreetmap.org/copyright")))
 .push(sub(tr("No automatic GPS or IP location. Search and layers run only when requested. Photon is a shared demo for occasional use. 25 MiB private tile cache. Reuse: up to 7 days. Older files may remain for revalidation. Maps saves your last center, zoom and request preferences on this computer. Offline overview: Natural Earth 1:110m (public domain). Country borders are approximate and may be disputed.")))
 .push(sub(tr("London: Powered by TfL Open Data. Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019].")))
 .push(sub(tr("Nearby lists are samples. TfL times are local to London. Status, arrivals, cycle counts and journeys are snapshots, not live navigation.")))
 .push(if a.online {btn(tr("TfL licence terms"),"terms",Msg::Source(false),false)}else{sub("tfl.gov.uk/corporate/terms-and-conditions/transport-data-service")}).push(rule::horizontal(1))
 .push(btn(tr("Keyboard shortcuts"),"keys",Msg::Shortcuts,false));
            if a.journal.failed {
                all = all.push(sub(tr("The last view cannot be saved in this session.")))
            }
        }
        Panel::Shortcuts => all = all.push(shortcuts()),
        _ => {}
    }
    all.into()
}
fn results(a: &Maps) -> El<'_> {
    let Some(l) = &a.list else {
        return sub(tr("No results yet."));
    };
    let mut rows = column![].spacing(3).width(Fill);
    if l.query.kind.tfl() {
        rows = rows.push(sub(i18n::with(
            "maps-tfl-checked-count",
            &[
                ("time", local(l.at).into()),
                ("count", l.items.len().to_string().into()),
                (
                    "age",
                    if l.expired(a.at) {
                        tr("· old data")
                    } else {
                        String::new()
                    }
                    .into(),
                ),
            ],
        )))
    } else if l.query.kind != Kind::Search {
        rows = rows.push(sub(i18n::with(
            "maps-nearby-matches",
            &[("count", l.items.len().into())],
        )))
    }
    if l.items.is_empty() {
        rows = rows.push(sub(tr("No matching results were returned.")))
    }
    for (i, p) in l.items.iter().enumerate() {
        let mut elements = column![title(p.name.clone(), 14.)].spacing(3).width(Fill);
        if p.expiry.is_some_and(|t| t <= a.at) {
            elements = elements.push(line(tr("Expired")))
        } else if !p.brief.is_empty() {
            elements = elements.push(line(p.brief.clone()))
        }
        let arrow = enz_icon("chevron-right")
            .size(15.)
            .tint_theme_tone(IconTone::Muted)
            .into_element();
        let choice = enz_list_row_surface(
            row![elements, arrow].spacing(6).align_y(Alignment::Center),
            Msg::Choose(i),
        )
        .label(i18n::with(
            "maps-result-accessible-label",
            &[
                ("name", p.name.clone().into()),
                ("brief", p.brief.clone().into()),
            ],
        ))
        .outer_gutter(0.)
        .row_height(px(48.))
        .content_padding(5.)
        .reduced_motion(a.reduced || a.themes.theme().motion.reduced_motion)
        .id(Id::from(format!("item-{i}")))
        .into_element();
        rows = rows.push(choice);
    }
    rows.into()
}

fn shortcuts() -> El<'static> {
    let mut all = column![].spacing(7);
    for (section, entries) in [
        (
            tr("Navigate"),
            &[
                (tr("Pan"), "← ↑ ↓ →"),
                (tr("Zoom in / out"), "+ −"),
                (tr("Drop center pin"), "P"),
                (tr("Return to anchor"), "0"),
            ][..],
        ),
        (
            tr("Find & explore"),
            &[
                (tr("Find a place"), "Ctrl F"),
                (tr("Places & layers"), "Ctrl L"),
                (tr("Move focus"), "Tab"),
                (tr("Activate row"), "Enter"),
            ][..],
        ),
        (
            tr("Window"),
            &[
                (tr("Shortcuts"), "F1"),
                (tr("Fullscreen"), "F11"),
                (tr("Cancel / back"), "Esc"),
                (tr("Quit"), "Ctrl Q"),
            ][..],
        ),
    ] {
        all = all.push(title(section, 14.));
        for (what, keys) in entries {
            let mut e = row![container(text(what.clone()).size(px(13.))).width(Fill)]
                .align_y(Alignment::Center)
                .spacing(3);
            for key in keys.split(' ') {
                e = e.push(
                    enz_key_badge(key)
                        .symbol(false)
                        .height(23.)
                        .min_width(23.)
                        .text_size(12.)
                        .into_element(),
                )
            }
            all = all.push(e);
        }
    }
    all.into()
}

fn shows_map_controls(panel: Panel) -> bool {
    !matches!(panel, Panel::About | Panel::Shortcuts)
}

fn dismisses_on_outside_click(panel: Panel) -> bool {
    matches!(panel, Panel::Find | Panel::Results)
}

#[cfg(test)]
mod controls_visibility_tests {
    use super::*;

    #[test]
    fn search_and_results_popups_dismiss_on_outside_click() {
        assert!(dismisses_on_outside_click(Panel::Find));
        assert!(dismisses_on_outside_click(Panel::Results));
        assert!(!dismisses_on_outside_click(Panel::Map));
        assert!(!dismisses_on_outside_click(Panel::Detail));
        assert!(!dismisses_on_outside_click(Panel::Route));
    }
}
