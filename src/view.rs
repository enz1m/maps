//! Real native widgets for the floating chrome, map controls and detail sheets.
use crate::{
    app::{Maps, Msg, Panel},
    data::{Kind, local},
    geo::{MAX_Z, MIN_Z},
    map::Map,
};
use enzui_widgets::{
    action_bar::ActionItem,
    activity_pulse::enz_activity_pulse,
    app_shell::{ShellLayout, ShellTokens, enz_app_shell},
    button::{ButtonKind as Style, ButtonSize, enz_button},
    icon::{IconTone, enz_icon},
    key_badge::enz_key_badge,
    link::{LinkSize, LinkTokens, enz_link},
    list_row_surface::enz_list_row_surface,
    scroll_view::enz_scroll_view,
    text_field::{TextFieldSize, enz_text_field_owned},
    theme_lookup::palette,
    title_bar::enz_title_bar,
    toolbar_icon::enz_toolbar_icon,
};
use iced::{
    Alignment, Color, Element, Fill, Font, Length, Padding, Shadow, Vector,
    advanced::widget::Id,
    font,
    widget::{Space, canvas, column, container, row, rule, stack, text},
};
use std::time::Duration;
type El<'a> = Element<'a, Msg>;
fn title<'a>(s: impl Into<String>, px: f32) -> El<'a> {
    text(s.into())
        .font(Font {
            weight: font::Weight::Semibold,
            ..Font::default()
        })
        .size(px)
        .wrapping(text::Wrapping::None)
        .ellipsis(text::Ellipsis::End)
        .into()
}
fn sub<'a>(s: impl Into<String>) -> El<'a> {
    text(s.into())
        .size(12)
        .style(|t| text::Style {
            color: Some(palette(t).text_muted),
        })
        .into()
}
fn line<'a>(s: impl Into<String>) -> El<'a> {
    text(s.into())
        .size(12)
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
fn icon<'a>(glyph: &'static str, label: &str, id: &'static str, m: Msg, enabled: bool) -> El<'a> {
    enz_toolbar_icon(glyph, m)
        .aria_label(label.to_owned())
        .tooltip(label.to_owned())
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
pub fn root(a: &Maps) -> El<'_> {
    let shell = enz_app_shell(move || body(a))
        .tokens(ShellTokens::default().gap(0.))
        .layout(ShellLayout::FloatingTitlebar)
        .titlebar(move || {
            if a.pending.is_some() || a.restoring {
                return enz_title_bar()
                    .title("Maps")
                    .id("maps-titlebar")
                    .into_element();
            }
            let mut items = vec![];
            if a.panel != Panel::Map && a.panel != Panel::Find {
                items.push(ActionItem::icon(
                    "maps.search",
                    "search",
                    "Find a place",
                    Msg::Find,
                ))
            }
            if a.panel != Panel::Map && a.panel != Panel::Layers {
                items.push(ActionItem::icon(
                    "maps.layers",
                    "layers",
                    "Explore layers",
                    Msg::Layers,
                ))
            }
            items.push(ActionItem::icon(
                "maps.full",
                "maximize",
                if a.fullscreen {
                    "Leave fullscreen"
                } else {
                    "Fullscreen"
                },
                Msg::Fullscreen,
            ));
            if a.opened && !a.disabled {
                items.push(ActionItem::icon(
                    "maps.tile-toggle",
                    "map",
                    "Stop map downloads",
                    Msg::Tiles(false),
                ))
            }
            items.push(ActionItem::icon(
                "maps.keys",
                "keyboard",
                "Keyboard shortcuts",
                Msg::Shortcuts,
            ));
            items.push(ActionItem::icon(
                "maps.pause",
                if a.online { "pause" } else { "play" },
                if a.online {
                    "Pause requests"
                } else {
                    "Resume requests"
                },
                Msg::Pause,
            ));
            items.push(ActionItem::icon(
                "maps.about",
                "info",
                "Map sources",
                Msg::About,
            ));
            enz_title_bar()
                .title("Maps")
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
// Attribution stays legible when controls hide or requests pause.
fn credit(a: &Maps) -> El<'_> {
    let theme = a.theme();
    let p = palette(&theme);
    let mut ink = LinkTokens::from_palette(&p);
    ink.accent = enzui_theme::Palette::with_contrast_on(p.surface_elevated, p.accent, 5.);
    ink.accent_hover =
        enzui_theme::Palette::with_contrast_on(p.surface_elevated, p.accent_hover, 5.);
    let entry =
        |name: &'static str, url: &'static str, id: &'static str, osm: bool| -> El<'static> {
            if !a.online || a.pending.is_some() {
                return container(text(name).size(LinkSize::Md.text_size()))
                    .id(Id::new(id))
                    .into();
            }
            enz_link(name, url, move |_| Msg::Source(osm))
                .tokens(ink)
                .size(LinkSize::Md)
                .id(Id::new(id))
                .into_element()
        };
    let mut c = column![entry(
        "© OpenStreetMap contributors",
        "https://www.openstreetmap.org/copyright",
        "osm",
        true
    )]
    .align_x(Alignment::End)
    .spacing(1);
    if a.tfl() {
        c = c.push(entry(
            "Powered by TfL Open Data",
            "https://tfl.gov.uk/corporate/terms-and-conditions/transport-data-service",
            "tfl",
            false,
        ));
    }
    surface(c, 5, 8.)
}
fn attribution(a: &Maps) -> El<'_> {
    let (m, label) = a.view.scale();
    let left: El = if a.view.size.width >= 460. {
        surface(
            row![title(label, 11.), container(rule::horizontal(2)).width(m)]
                .align_y(Alignment::Center)
                .spacing(5),
            5,
            8.,
        )
    } else {
        Space::new().width(1).into()
    };
    let foot = row![left, Space::new().width(Fill), credit(a)]
        .align_y(Alignment::End)
        .spacing(5);
    container(foot)
        .align_bottom(Fill)
        .width(Fill)
        .padding([8, 10])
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
                "Open & load tiles",
                "Only open public places. This sends the visible area to OpenStreetMap and keeps map downloads enabled.",
            )
        } else {
            (
                "Open offline",
                "Network tiles are off. Opening this pin won't send a request or resume downloads.",
            )
        };
        let buttons = row![
            btn("Cancel", "decline", Msg::Decide(pin.id, false), false),
            Space::new().width(Fill),
            btn(action, "accept-pin", Msg::Decide(pin.id, true), true)
        ]
        .align_y(Alignment::Center)
        .spacing(4);
        let content = column![
            title("Open this pin?", 19.),
            text(pin.point.name()).size(16),
            sub(details),
            buttons
        ]
        .spacing(12);
        let card = surface(container(content).width(Length::Fill.max(304.)), 16, 20.);
        return stack![
            canvas(crate::map::Base(a)).width(Fill).height(Fill),
            container(card)
                .padding(Padding::from(9).top(52).bottom(58))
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
    if a.panel == Panel::Map {
        let controls = column![
            surface(
                column![
                    icon("plus", "Zoom in", "plus", Msg::Zoom(1, None), a.z() < MAX_Z),
                    icon(
                        "minus",
                        "Zoom out",
                        "minus",
                        Msg::Zoom(-1, None),
                        a.z() > MIN_Z
                    )
                ]
                .spacing(2),
                2,
                18.
            ),
            surface(
                icon(
                    "locate-fixed",
                    "Return to searched place",
                    "recenter",
                    Msg::Recenter,
                    a.anchor.is_some()
                ),
                2,
                18.
            ),
            surface(
                icon("map-pin", "Drop a pin at center", "pin", Msg::Pin, true),
                2,
                18.
            )
        ]
        .spacing(6);
        layers = layers.push(
            container(controls)
                .align_right(Fill)
                .center_y(Fill)
                .padding([0, 12]),
        );
        let mut quick = row![
            surface(
                icon("search", "Find a place", "find", Msg::Find, true),
                2,
                18.
            ),
            surface(
                icon("layers", "Places & layers", "layers", Msg::Layers, true),
                2,
                18.
            )
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        if let Some(list) = &a.list {
            let s = if list.expired(a.at) {
                "Older results".to_string()
            } else {
                format!("{}  ·  {}", list.query.kind.label(), list.items.len())
            };
            quick = quick.push(surface(btn(s, "results", Msg::Results, false), 3, 17.))
        } else if a.start.is_some() {
            quick = quick.push(surface(
                btn("Clear start", "clear-start", Msg::ClearStart, false),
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
            Some(btn("Requests paused · Resume", "resume", Msg::Pause, false))
        } else if a.disabled {
            Some(sub("Map downloads disabled"))
        } else if !a.opened {
            Some(
                column![
                    btn("Load OSM tiles", "load", Msg::Tiles(true), false),
                    sub("Sends visible area · remembers choice")
                ]
                .spacing(2)
                .into(),
            )
        } else if let Some(e) = a.tiles.message {
            Some(
                column![
                    sub(e.message()),
                    btn("Retry map", "retry", Msg::Retry, false)
                ]
                .spacing(3)
                .into(),
            )
        } else if a.tiles.busy() {
            Some(sub(format!(
                "Drawing map  ·  {} / {}",
                a.tiles.images.len(),
                a.tiles.requested
            )))
        } else if a.start.is_some() && a.list.is_none() {
            Some(sub("Choose a London destination"))
        } else {
            None
        };
        if let Some(note) = status {
            layers =
                layers.push(container(surface(note, 6, 14.)).padding(Padding::from(12).top(55)))
        }
    } else {
        let max_h = (a.view.size.height - if a.tfl() { 148. } else { 128. }).max(190.);
        let panel = container(
            enz_scroll_view(container(sheet(a)).width(Fill))
                .id(Id::new("place-sheet"))
                .insets(
                    0.,
                    enzui_theme::text_defaults::scrollbar()
                        .normalized()
                        .hit_width,
                    0.,
                    0.,
                )
                .height(Length::Shrink)
                .into_element(),
        )
        .height(Length::Shrink.max(max_h))
        .width(Length::Fill.max(322.));
        let floating = surface(panel, 11, 18.);
        let x = container(floating)
            .padding(
                Padding::from(12)
                    .top(54)
                    .bottom(if a.tfl() { 64. } else { 44. }),
            )
            .width(Fill)
            .height(Fill);
        layers = layers.push(if matches!(a.panel, Panel::Detail | Panel::Route) {
            x.align_bottom(Fill)
        } else {
            x
        })
    }
    layers.push(attribution(a)).into()
}
fn sheet(a: &Maps) -> El<'_> {
    let header = match a.panel {
        Panel::Find => "Find a place",
        Panel::Layers => "Explore this area",
        Panel::Results => a.list.as_ref().map_or("Results", |l| l.query.kind.label()),
        Panel::Detail => {
            if a.selected.as_ref().is_some_and(|p| !p.legs.is_empty()) {
                "Journey details"
            } else if a.selected.as_ref().is_some_and(|p| p.pos.is_none()) {
                "Details"
            } else {
                "Place details"
            }
        }
        Panel::Route => "Plan a trip",
        Panel::About => "Map sources",
        Panel::Shortcuts => "Keyboard shortcuts",
        _ => "Maps",
    };
    let mut top = row![].spacing(5).align_y(Alignment::Center);
    if (a.panel == Panel::Detail && a.list.is_some())
        || matches!(a.panel, Panel::Route | Panel::Results)
    {
        top = top.push(icon("chevron-left", "Back", "back", Msg::Back, true))
    }
    top = top
        .push(container(title(header, 17.)).width(Fill))
        .push(icon("x", "Close", "hide", Msg::Hide, true));
    let mut all = column![top].spacing(9).width(Fill);
    if let Some(msg) = a.notice {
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
                "Request this trip again"
            } else {
                "Refresh TfL results"
            },
            "reload",
            Msg::Reload,
            false,
        ))
    }
    if a.request.is_some() && a.panel != Panel::Find {
        all = all.push(
            row![
                sub("Checking the source…"),
                Space::new().width(Fill),
                btn("Cancel", "cancel", Msg::Cancel, false)
            ]
            .align_y(Alignment::Center),
        )
    }
    match a.panel {
        Panel::Find => {
            let action = if a.request.is_some() {
                enz_toolbar_icon("x", Msg::Cancel)
                    .label("Cancel place search")
                    .id(Id::new("cancel"))
            } else {
                enz_toolbar_icon("search", Msg::Submit)
                    .label("Search for this public place")
                    .id(Id::new("submit"))
            }
            .size(30., 16.)
            .hover_fill_inset(2.)
            .into_element();
            let field = enz_text_field_owned("", "City or landmark", a.query.clone(), Msg::Query)
                .on_submit(if a.request.is_some() {
                    Msg::Cancel
                } else {
                    Msg::Submit
                })
                .id(Id::new("query"))
                .aria_label("Public place name")
                .size(TextFieldSize::Lg)
                .padding_x(7.)
                .trailing(action)
                .into_element();
            all = all.push(container(field).width(Fill).id(Id::new("search-frame")));
            if a.request.is_some() {
                all = all.push(sub("Looking up places…"))
            } else if a
                .list
                .as_ref()
                .is_some_and(|l| l.query.kind == Kind::Search)
            {
                all = all.push(results(a))
            } else {
                all=all.push(sub("Search public places with Photon. Selecting a result keeps your zoom and tile settings."))
            }
        }
        Panel::Layers => {
            all=all.push(sub("Nearby uses the map center, rounded to three decimals. Pick a category to request results from Photon."));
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
            all = all
                .push(row![cell(Kind::Shops, "shops"), cell(Kind::Food, "food")].spacing(7))
                .push(
                    row![
                        cell(Kind::Services, "services"),
                        cell(Kind::Leisure, "culture")
                    ]
                    .spacing(7),
                )
                .push(cell(Kind::Transit, "transit"));
            if a.view.center.london() {
                all = all
                    .push(rule::horizontal(1))
                    .push(title("London only · TfL", 14.))
                    .push(sub(
                        "Stops and cycle docks near the rounded center. Tube status covers London.",
                    ));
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
                all = all.push(text(p.name.clone()).size(18).font(Font {
                    weight: font::Weight::Semibold,
                    ..Font::default()
                }));
                if !p.brief.is_empty() {
                    all = all.push(text(p.brief.clone()).size(14))
                }
                if !p.detail.is_empty() {
                    all = all.push(sub(p.detail.clone()))
                }
                if !p.legs.is_empty() {
                    for (i, l) in p.legs.iter().enumerate() {
                        all = all.push(sub(format!("{}. {}", i + 1, l.text)))
                    }
                }
                if let Some(c) = p.pos.filter(|p| p.london()).filter(|_| p.legs.is_empty()) {
                    let mut ops = row![].spacing(4);
                    if p.stop.is_some() {
                        ops = ops.push(btn("Arrivals", "arrivals", Msg::Arrivals, true))
                    }
                    if a.start.is_some_and(|s| s.distance(c) > 40.) {
                        ops = ops.push(btn("Route here", "route", Msg::End, true))
                    } else {
                        ops = ops.push(btn("Set as start", "start", Msg::SetStart, false))
                    }
                    all = all.push(ops);
                }
                if a.tfl()
                    && let Some(l) = &a.list
                {
                    all = all.push(sub(format!(
                        "TfL · checked {} London{}",
                        local(l.at),
                        if l.expired(a.at) { " · old data" } else { "" }
                    )))
                }
            }
        }
        Panel::Route => {
            if let (Some(from), Some(to)) = (a.start, a.selected.as_ref().and_then(|p| p.pos)) {
                all=all.push(title("London · Bus, Tube or walking",15.)).push(sub(format!("TfL will receive the two map points below, rounded to four decimals. Do not use private locations.\n\nFrom  {:.4}, {:.4}\nTo      {:.4}, {:.4}",from.lat,from.lon,to.lat,to.lon))).push(btn("Check journeys","plan",Msg::Plan,true))
            }
        }
        Panel::About => {
            all=all.push(title("Places & public transport",14.)).push(sub("OpenStreetMap tiles and Photon search use OSM data, ODbL. No automatic GPS or IP location. Search and layers run only when requested. Photon is a shared demo for occasional use. 25 MiB private tile cache. Reuse: up to 7 days. Older files may remain for revalidation. Maps saves your last center, zoom and request preferences on this computer. Offline overview: Natural Earth 1:110m (public domain). Country borders are approximate and may be disputed."))
 .push(sub("London: Powered by TfL Open Data. Contains OS data © Crown copyright and database rights 2016. Geomni UK Map data © and database rights [2019]."))
 .push(sub("Nearby lists are samples. TfL times are local to London. Status, arrivals, cycle counts and journeys are snapshots, not live navigation."))
 .push(btn("TfL licence terms","terms",Msg::Source(false),false)).push(rule::horizontal(1))
 .push(btn("Keyboard shortcuts","keys",Msg::Shortcuts,false));
            if a.journal.failed {
                all = all.push(sub("The last view cannot be saved in this session."))
            }
        }
        Panel::Shortcuts => all = all.push(shortcuts()),
        _ => {}
    }
    all.into()
}
fn results(a: &Maps) -> El<'_> {
    let Some(l) = &a.list else {
        return sub("No results yet.");
    };
    let mut rows = column![].spacing(3).width(Fill);
    if l.query.kind.tfl() {
        rows = rows.push(sub(format!(
            "Checked {} London · {}{}",
            local(l.at),
            l.items.len(),
            if l.expired(a.at) { " · old data" } else { "" }
        )))
    } else if l.query.kind != Kind::Search {
        rows = rows.push(sub(format!(
            "{} matches near the requested center · Photon",
            l.items.len()
        )))
    }
    if l.items.is_empty() {
        rows = rows.push(sub("No matching results were returned."))
    }
    for (i, p) in l.items.iter().enumerate() {
        let mut elements = column![title(p.name.clone(), 14.)].spacing(3).width(Fill);
        if p.expiry.is_some_and(|t| t <= a.at) {
            elements = elements.push(line("Expired"))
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
        .label(format!("{}, {}", p.name, p.brief))
        .outer_gutter(0.)
        .row_height(48.)
        .content_padding(9.)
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
            "Navigate",
            &[
                ("Pan", "← ↑ ↓ →"),
                ("Zoom in / out", "+ −"),
                ("Drop center pin", "P"),
                ("Return to anchor", "0"),
            ][..],
        ),
        (
            "Find & explore",
            &[
                ("Find a place", "Ctrl F"),
                ("Places & layers", "Ctrl L"),
                ("Move focus", "Tab"),
                ("Activate row", "Enter"),
            ][..],
        ),
        (
            "Window",
            &[
                ("Shortcuts", "F1"),
                ("Fullscreen", "F11"),
                ("Cancel / back", "Esc"),
                ("Quit", "Ctrl Q"),
            ][..],
        ),
    ] {
        all = all.push(title(section, 14.));
        for (what, keys) in entries {
            let mut e = row![container(text(*what).size(13)).width(Fill)]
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
