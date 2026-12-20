#![forbid(unsafe_code)]
mod about;
mod app;
#[cfg(feature = "center")]
mod center;
mod credit;
mod data;
mod deadline;
mod geo;
mod handoff;
mod i18n;
#[cfg(test)]
mod i18n_tests;
mod map;
mod net;
mod overview;
mod prefs;
#[cfg(test)]
mod tests;
mod view;
const APP_ID: &str = "dev.enzim.Maps";
fn main() -> iced::Result {
    use enzui_widgets::{
        app_shell::{DesktopApplicationIdentity, ShellLayout},
        single_instance::{InstanceStart, SingleInstance},
    };

    let mut theme = None;
    let mut disabled = false;
    let mut reduced = false;
    #[cfg(feature = "center")]
    let mut background = false;
    let launch = enzui_core::activation::launch_request_from_env();
    let incoming = handoff::point(&launch.intent);
    if matches!(
        &launch.intent,
        enzui_core::activation::ApplicationIntent::Open(_)
    ) && incoming.is_none()
    {
        eprintln!(
            "{}",
            i18n::tr(
                "Expected one plain geo:latitude,longitude link. No files, parameters or search terms."
            )
        );
        std::process::exit(2)
    }
    for arg in launch.options {
        match arg.to_str().unwrap_or("") {
            "--no-tiles" => disabled = true,
            "--light" => theme = Some(false),
            "--dark" => theme = Some(true),
            "--reduce-motion" => reduced = true,
            "--version" => {
                println!("enzim-maps {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            #[cfg(feature = "center")]
            "--export-agent-manifest" => {
                use std::io::Write;
                let bytes = enzui_agent::center::installed::manifest(
                    &center::registry(),
                    center::metadata(),
                )
                .expect("valid Maps tool catalog");
                std::io::stdout().write_all(&bytes).expect("write catalog");
                return Ok(());
            }
            #[cfg(feature = "center")]
            "--agent-background" => {
                background = true;
            }
            "--check" => {
                if !net::available() || jiff::tz::TimeZone::get("Europe/London").is_err() {
                    eprintln!(
                        "{}",
                        i18n::tr("Check curl HTTPS support and timezone data.")
                    );
                    std::process::exit(1)
                }
                println!("{}", i18n::cli_ready(env!("CARGO_PKG_VERSION")));
                return Ok(());
            }
            "-h" | "--help" => {
                println!(
                    "{}",
                    i18n::tr(
                        "Usage: enzim-maps [--no-tiles] [--light | --dark] [--reduce-motion] [--check | --version] [-- geo:latitude,longitude]"
                    )
                );
                return Ok(());
            }
            _ => {
                eprintln!("{}", i18n::tr("Unknown option. Use enzim-maps --help."));
                std::process::exit(2)
            }
        }
    }
    // A forwarded Open carries URIs, not flags. Never drop a no-tiles restriction.
    if disabled && incoming.is_some() {
        eprintln!(
            "{}",
            i18n::tr("Start Maps with --no-tiles first, then open the link in that session.")
        );
        std::process::exit(2)
    }
    let mut owner = match SingleInstance::start_with_intent(APP_ID, &launch.intent) {
        InstanceStart::Forwarded => return Ok(()),
        InstanceStart::Owner(o, _) => Some(o),
    };
    #[cfg(feature = "center")]
    let presented = if background {
        match center::run_background(owner.take().expect("owned instance")) {
            Ok(Some(app)) => Some(app),
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("enzim-maps: background mode: {error}");
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    #[cfg(feature = "center")]
    let boot = std::sync::Mutex::new(Some((owner, presented)));
    #[cfg(not(feature = "center"))]
    let owner = std::sync::Mutex::new(owner);
    let has = |name: &str| std::env::var_os(name).is_some_and(|s| !s.is_empty());
    if !(has("WAYLAND_DISPLAY") || has("WAYLAND_SOCKET") || cfg!(feature = "x11") && has("DISPLAY"))
    {
        eprintln!(
            "{}",
            i18n::tr(
                "Maps needs a graphical session. Use enzim-maps --check for a headless self-check."
            )
        );
        std::process::exit(1)
    }
    let id = DesktopApplicationIdentity::new(APP_ID).expect("valid Maps identity");
    let window = id.apply_to_window_settings(iced::window::Settings {
        size: app::SIZE,
        min_size: Some(app::MIN),
        exit_on_close_request: false,
        ..id.window_settings(ShellLayout::FloatingTitlebar)
    });
    enzui_widgets::app_setup::run_with_services(
        iced::application(
            move || {
                #[cfg(feature = "center")]
                {
                    let (inst, pres) = boot
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                        .unwrap_or((None, None));
                    if let Some(app) = pres {
                        return (app, iced::Task::none());
                    }
                    let instance = inst.unwrap_or_else(SingleInstance::standalone);
                    let (mut app, boot_task) = app::Maps::new(instance, theme, reduced, disabled);
                    let review = app.review(incoming);
                    (app, iced::Task::batch([boot_task, review]))
                }
                #[cfg(not(feature = "center"))]
                {
                    let instance = owner
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                        .unwrap_or_else(SingleInstance::standalone);
                    let (mut app, boot) = app::Maps::new(instance, theme, reduced, disabled);
                    let review = app.review(incoming);
                    (app, iced::Task::batch([boot, review]))
                }
            },
            app::Maps::update,
            view::root,
        )
        .title(|_: &app::Maps| i18n::tr("Maps"))
        .theme(app::Maps::theme)
        .subscription(app::Maps::subscription)
        .window(window),
        enzui_widgets::app_setup::AppServices::default().localizer(i18n::from_environment()),
    )
}
