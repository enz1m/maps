//! Maps' enzui-center functions, behind the `center` feature.

use enzui_agent::center::background::{
    BackgroundApp, BackgroundExit, DEFAULT_IDLE_EXIT, Disposition, run as run_background_loop,
};
use enzui_agent::center::task_host::{TaskHost, TaskHostError};
use enzui_agent::center::{
    AppFunction, AppFunctionRegistry, AppMetadata, CenterFailure, CenterHost, CenterOutcome,
    CenterProvision, CenterStatus, CenterTurn, ConnectorEvent, ConsentScope, FunctionRisk,
    FunctionSpec, object_schema,
};
use iced::{Subscription, Task};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::app::{Maps, Msg};
use crate::data::Item;
use crate::geo::Coord;

pub(crate) const CENTER_APP_ID: &str = crate::APP_ID;

#[derive(Debug, PartialEq)]
pub(crate) enum CenterCall {
    SearchPlaces { query: String },
    GetDirections {
        destination: String,
        from_lat: Option<f64>,
        from_lon: Option<f64>,
        to_lat: Option<f64>,
        to_lon: Option<f64>,
    },
    CurrentResults,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DirectionsArgs {
    destination: String,
    #[serde(default)]
    from_lat: Option<f64>,
    #[serde(default)]
    from_lon: Option<f64>,
    #[serde(default)]
    to_lat: Option<f64>,
    #[serde(default)]
    to_lon: Option<f64>,
}

fn parse_optional_coord(
    label: &str,
    lat: Option<f64>,
    lon: Option<f64>,
) -> Result<Option<Coord>, CenterFailure> {
    match (lat, lon) {
        (None, None) => Ok(None),
        (Some(_), None) | (None, Some(_)) => Err(CenterFailure::new(
            "invalid_arguments",
            format!("provide both {label}_lat and {label}_lon together"),
        )),
        (Some(lat), Some(lon)) => {
            if !lat.is_finite() || !lon.is_finite() {
                return Err(CenterFailure::new(
                    "invalid_arguments",
                    format!("{label} coordinates must be finite numbers"),
                ));
            }
            Coord::checked(lat, lon).map(Some).ok_or_else(|| {
                CenterFailure::new(
                    "invalid_arguments",
                    format!("{label} coordinates are out of valid map range"),
                )
            })
        }
    }
}

pub(crate) fn registry() -> AppFunctionRegistry<CenterCall> {
    let scopes = vec![
        ConsentScope::Once,
        ConsentScope::Session,
        ConsentScope::Always,
    ];
    let search = FunctionSpec::new(
        "search_places",
        "Search places",
        "Searches for a public place or address in Maps and shows matching results.",
        object_schema(
            json!({
                "query": {"type": "string", "minLength": 2, "maxLength": 96}
            }),
            &["query"],
        ),
        object_schema(
            json!({
                "query": {"type": "string"},
                "submitted": {"type": "boolean"}
            }),
            &["query", "submitted"],
        ),
        FunctionRisk::Mutating,
        scopes.clone(),
    );
    let directions = FunctionSpec::new(
        "get_directions",
        "Get directions",
        "Plans a route in Maps to a destination (pass destination name and optional from_lat/from_lon and to_lat/to_lon pairs).",
        object_schema(
            json!({
                "destination": {"type": "string", "minLength": 2, "maxLength": 96},
                "from_lat": {"type": "number", "minimum": -85.0511, "maximum": 85.0511},
                "from_lon": {"type": "number", "minimum": -180.0, "maximum": 180.0},
                "to_lat": {"type": "number", "minimum": -85.0511, "maximum": 85.0511},
                "to_lon": {"type": "number", "minimum": -180.0, "maximum": 180.0}
            }),
            &["destination"],
        ),
        object_schema(
            json!({
                "destination": {"type": "string"},
                "route_planned": {"type": "boolean"},
                "submitted": {"type": "boolean"}
            }),
            &["destination", "route_planned", "submitted"],
        ),
        FunctionRisk::Mutating,
        scopes.clone(),
    );
    let results = FunctionSpec::new(
        "current_results",
        "Read current map results",
        "Returns the place search or route results currently loaded in Maps.",
        object_schema(json!({}), &[]),
        object_schema(
            json!({
                "results": {"type": "array", "items": object_schema(json!({
                    "name": {"type": "string"},
                    "brief": {"type": "string"},
                    "lat": {"type": ["number", "null"]},
                    "lon": {"type": ["number", "null"]}
                }), &["name", "brief", "lat", "lon"])}
            }),
            &["results"],
        ),
        FunctionRisk::ReadOnly,
        scopes,
    );
    AppFunctionRegistry::from_functions(vec![
        AppFunction::typed(search, |args: SearchArgs| CenterCall::SearchPlaces {
            query: args.query,
        })
        .expect("search_places spec"),
        AppFunction::typed(directions, |args: DirectionsArgs| {
            CenterCall::GetDirections {
                destination: args.destination,
                from_lat: args.from_lat,
                from_lon: args.from_lon,
                to_lat: args.to_lat,
                to_lon: args.to_lon,
            }
        })
        .expect("get_directions spec"),
        AppFunction::new(results, |_| CenterCall::CurrentResults).expect("current_results spec"),
    ])
    .expect("the maps registry is valid")
}

pub(crate) fn metadata() -> AppMetadata {
    AppMetadata {
        id: CENTER_APP_ID.into(),
        name: "Maps".into(),
        description: "Maps and directions".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

impl Maps {
    pub(crate) fn start_center(&mut self) {
        let Some(provision) = CenterProvision::discover(CENTER_APP_ID) else {
            return;
        };
        match CenterHost::spawn(provision, metadata(), registry()) {
            Ok(host) => self.center = Some(host),
            Err(error) => eprintln!("enzim-maps: center connector disabled: {error}"),
        }
    }

    pub(crate) fn center_subscription(&self) -> Subscription<Msg> {
        self.center
            .as_ref()
            .map_or_else(Subscription::none, |host| host.subscription(Msg::Center))
    }

    pub(crate) fn center_event(&mut self, event: ConnectorEvent) -> Task<Msg> {
        let Some(host) = self.center.as_mut() else {
            return Task::none();
        };
        let CenterTurn::Call(call, request) = host.receive_with_ends(event).turn else {
            return Task::none();
        };
        let (task, outcome) = self.apply_center_call(request);
        if let Some(host) = self.center.as_mut() {
            host.answer(call, outcome);
        }
        task
    }

    fn apply_center_call(&mut self, request: CenterCall) -> (Task<Msg>, CenterOutcome) {
        match request {
            CenterCall::SearchPlaces { query } => {
                let q = query.trim().to_owned();
                if q.len() < 2 || q.len() > 96 {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "invalid_arguments",
                            "enter a place query between 2 and 96 characters",
                        )),
                    );
                }
                let t1 = if self.panel == crate::app::Panel::Find {
                    Task::none()
                } else {
                    self.update(Msg::Find)
                };
                let t2 = self.update(Msg::Query(q.clone()));
                let t3 = self.update(Msg::Submit);
                (
                    Task::batch([t1, t2, t3]),
                    Ok(json!({ "query": q, "submitted": true })),
                )
            }
            CenterCall::GetDirections {
                destination,
                from_lat,
                from_lon,
                to_lat,
                to_lon,
            } => {
                let dest = destination.trim().to_owned();
                if dest.len() < 2 || dest.len() > 96 {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "invalid_arguments",
                            "enter a destination between 2 and 96 characters",
                        )),
                    );
                }
                let from_coord = match parse_optional_coord("from", from_lat, from_lon) {
                    Ok(c) => c,
                    Err(failure) => return (Task::none(), Err(failure)),
                };
                let to_coord = match parse_optional_coord("to", to_lat, to_lon) {
                    Ok(c) => c,
                    Err(failure) => return (Task::none(), Err(failure)),
                };
                self.start = from_coord.or(Some(self.view.center));
                if let Some(end_coord) = to_coord {
                    self.selected = Some(Item {
                        name: dest.clone(),
                        brief: String::new(),
                        detail: String::new(),
                        pos: Some(end_coord),
                        locality: false,
                        stop: None,
                        legs: Vec::new(),
                        expiry: None,
                    });
                    let t1 = self.update(Msg::End);
                    let t2 = self.update(Msg::Plan);
                    return (
                        Task::batch([t1, t2]),
                        Ok(json!({
                            "destination": dest,
                            "route_planned": true,
                            "submitted": true,
                        })),
                    );
                }
                let t1 = if self.panel == crate::app::Panel::Find {
                    Task::none()
                } else {
                    self.update(Msg::Find)
                };
                let t2 = self.update(Msg::Query(dest.clone()));
                let t3 = self.update(Msg::Submit);
                (
                    Task::batch([t1, t2, t3]),
                    Ok(json!({
                        "destination": dest,
                        "route_planned": false,
                        "submitted": true,
                    })),
                )
            }
            CenterCall::CurrentResults => {
                let results: Vec<Value> = self
                    .list
                    .as_ref()
                    .map(|l| {
                        l.items
                            .iter()
                            .take(25)
                            .map(|item| {
                                json!({
                                    "name": item.name,
                                    "brief": item.brief,
                                    "lat": item.pos.map(|p| p.lat),
                                    "lon": item.pos.map(|p| p.lon),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                (Task::none(), Ok(json!({ "results": results })))
            }
        }
    }
}

#[derive(Clone, Debug)]
enum BgMsg {
    App(Msg),
    TaskRefused,
}

struct Background {
    app: Maps,
    present: bool,
    tasks: Arc<TaskHost<BgMsg>>,
    #[cfg(test)]
    allow_idle_without_host: bool,
    #[cfg(test)]
    test_pending_dest: Option<String>,
    #[cfg(test)]
    test_reply: Option<Result<serde_json::Value, CenterFailure>>,
}

impl BackgroundApp for Background {
    type Message = BgMsg;

    fn update(&mut self, message: BgMsg) -> Task<BgMsg> {
        match message {
            BgMsg::App(msg) => {
                if matches!(msg, Msg::Activate) {
                    if !self.app.desktop.drain::<()>(None).0.is_empty() {
                        self.present = true;
                    }
                    return Task::none();
                }
                #[cfg_attr(not(test), allow(unused_mut))]
                let mut task = self.app.update(msg).map(BgMsg::App);
                #[cfg(test)]
                if !self.app.restoring
                    && self.test_reply.is_none()
                    && let Some(dest) = self.test_pending_dest.take()
                {
                    let (t, reply) = self.app.apply_center_call(CenterCall::GetDirections {
                        destination: dest,
                        from_lat: None,
                        from_lon: None,
                        to_lat: None,
                        to_lon: None,
                    });
                    self.test_reply = Some(reply);
                    task = Task::batch([task, t.map(BgMsg::App)]);
                }
                task
            }
            BgMsg::TaskRefused => Task::none(),
        }
    }

    fn subscription(&self) -> Subscription<BgMsg> {
        Subscription::batch([
            self.app.subscription().map(BgMsg::App),
            self.tasks
                .subscription(1, |res| res.unwrap_or(BgMsg::TaskRefused)),
        ])
    }

    fn disposition(&self) -> Disposition {
        if self.present {
            return Disposition::Present;
        }
        let live_calls = self.app.center.as_ref().map_or(0, CenterHost::live_calls);
        if self.app.restoring || live_calls > 0 || self.tasks.has_work() || self.app.job.is_some() {
            return Disposition::Working;
        }
        let Some(host) = self.app.center.as_ref() else {
            #[cfg(test)]
            if self.allow_idle_without_host {
                return Disposition::Idle;
            }
            return Disposition::Exit;
        };
        match host.status() {
            CenterStatus::Stopped(_) | CenterStatus::Disconnected(_) => Disposition::Exit,
            _ => Disposition::Idle,
        }
    }

    fn wake_at(&self) -> Option<Instant> {
        let deadline = self.app.center.as_ref()?.next_deadline()?;
        let wait = deadline
            .duration_since(SystemTime::now())
            .unwrap_or_default();
        Some(Instant::now() + wait)
    }

    fn wake(&mut self) -> Task<BgMsg> {
        if let Some(host) = self.app.center.as_mut() {
            let _ = host.poll_ended();
        }
        Task::none()
    }

    fn refused(&mut self, _error: TaskHostError) -> Task<BgMsg> {
        Task::none()
    }
}

pub(crate) fn run_background(
    instance: enzui_widgets::single_instance::SingleInstance,
) -> Result<Option<Maps>, String> {
    let tasks =
        Arc::new(TaskHost::spawn().map_err(|error| format!("task host did not start: {error}"))?);
    let (app, boot) = Maps::new(instance, None, false, false);
    match run_background_loop(
        Background {
            app,
            present: false,
            tasks: Arc::clone(&tasks),
            #[cfg(test)]
            allow_idle_without_host: false,
            #[cfg(test)]
            test_pending_dest: None,
            #[cfg(test)]
            test_reply: None,
        },
        boot.map(BgMsg::App),
        &tasks,
        DEFAULT_IDLE_EXIT,
    )
    .map_err(|error| error.to_string())?
    {
        BackgroundExit::Present(bg) => Ok(Some(bg.app)),
        BackgroundExit::Idle(mut bg) | BackgroundExit::Exit(mut bg) => {
            if let Some(host) = bg.app.center.take() {
                host.shutdown();
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn maps_registry_exposes_flat_search_and_directions_schemas() {
        let reg = registry();
        for id in ["search_places", "get_directions", "current_results"] {
            let desc = reg.descriptor(id).expect("registered");
            assert!(desc.input_schema.get("oneOf").is_none());
        }
        assert!(parse_optional_coord("from", Some(51.5), None).is_err());
        assert!(parse_optional_coord("from", None, Some(-0.1)).is_err());
        assert!(parse_optional_coord("from", Some(95.0), Some(0.0)).is_err());
        assert!(parse_optional_coord("from", Some(f64::NAN), Some(0.0)).is_err());
        assert!(parse_optional_coord("from", Some(51.5), Some(-0.1)).is_ok());
    }

    #[test]
    fn background_worker_delivers_tasks_handles_directions_query_and_exits_on_idle() {
        let tasks = Arc::new(TaskHost::spawn().expect("task host"));
        let (app, boot) = Maps::new(
            enzui_widgets::single_instance::SingleInstance::standalone(),
            None,
            false,
            true,
        );
        let exit = run_background_loop(
            Background {
                app,
                present: false,
                tasks: Arc::clone(&tasks),
                allow_idle_without_host: true,
                test_pending_dest: Some("Central Station".to_owned()),
                test_reply: None,
            },
            boot.map(BgMsg::App),
            &tasks,
            Duration::from_millis(80),
        )
        .expect("background loop");
        let BackgroundExit::Idle(bg) = exit else {
            panic!("expected BackgroundExit::Idle");
        };
        assert!(!bg.app.restoring, "cold-start cache restore must complete");
        let reply = bg
            .test_reply
            .expect("call delivered after cold-start restore")
            .expect("directions call succeeded");
        assert_eq!(reply["destination"], "Central Station");
        assert_eq!(bg.app.query, "Central Station");
        assert!(!tasks.has_work());
    }
}
