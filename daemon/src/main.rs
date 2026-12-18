use tracing::{error, info, warn, Level};

mod api;
mod assets;
mod bindings;
mod config;
mod drivers;
mod events;
mod fonts;
mod identifiers;
mod panels;
mod plugins;
mod rendering;
mod state;
mod surfaces;
mod variables;

/// `fmt::init()` pins INFO and ignores the environment unless tracing-subscriber is built with
/// `env-filter`, which we do not depend on. Read a bare level instead: `RUST_LOG=debug just dev`.
fn install_tracing() -> Level {
    let requested = std::env::var("RUST_LOG").ok();
    let parsed = requested
        .as_deref()
        .and_then(|value| value.trim().parse::<Level>().ok());
    let level = parsed.unwrap_or(Level::INFO);
    tracing_subscriber::fmt().with_max_level(level).init();
    if let (Some(value), None) = (requested.as_deref(), parsed) {
        warn!(
            value,
            "RUST_LOG is not a bare level (error, warn, info, debug, trace); using info"
        );
    }
    level
}

#[tokio::main]
async fn main() {
    let level = install_tracing();

    info!(%level, "Starting daemon");

    if let Err(error) = fonts::register_bundled() {
        warn!(%error, "unable to register bundled font; using host fonts");
    }

    let state = match state::AppState::load().await {
        Ok(state) => state,
        Err(error) => {
            error!(error = %format_args!("{error:#}"), "unable to load persistent state");
            return;
        }
    };

    surfaces::input::start_hold_expiry(state.surfaces.clone());

    // USB decks are not dialled: the USB driver below finds their hardware, so only the network
    // devices get a connection of their own here.
    for surface in state
        .surfaces
        .managed_surfaces()
        .into_iter()
        .filter(|surface| {
            surface.is_enabled
                && surface.connection.kind() == surfaces::managed::ConnectionKind::Network
        })
    {
        drivers::streamdeck::tcp::session::start_connection_monitor(state.clone(), surface);
    }

    drivers::streamdeck::usb::discovery::start(state.clone());
    drivers::launchpad::discovery::start(state.clone());

    if config::device_discovery_enabled() {
        if let Err(error) = drivers::streamdeck::tcp::discovery::start_discovery(state.clone()) {
            error!(%error, "unable to start Stream Deck discovery");
        }
    }

    if let Err(error) = api::serve(state).await {
        error!(%error, "API server stopped unexpectedly");
    }
}
