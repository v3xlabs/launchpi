use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};

use tokio::{
    net::TcpStream,
    sync::{mpsc, watch},
    time::{sleep, timeout},
};
use tracing::{debug, info, info_span, warn, Instrument};

use crate::{
    state::AppState,
    surfaces::{
        logs::SurfaceLogLevel,
        managed::{Connection, ManagedSurface, SurfaceStatus},
        queue::Commands,
    },
};

use super::{
    dock::{is_network_dock, request_device_info},
    output::{
        reset_device, reset_key_stream, send_brightness, send_dial_ring, send_key_image,
        send_knob_color, tcp_96px_key_face, write_loop,
    },
    receive::{read_loop, wait_for_handshake, ConnectionStats},
    wire::{OutboundReport, TransportMode},
};

const DEFAULT_STREAM_DECK_PORT: u16 = 5343;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RECONNECT_DELAY: Duration = Duration::from_secs(5);
const CHILD_START_DELAY: Duration = Duration::from_secs(2);
const CHILD_INITIALIZATION_RETRY_DELAY: Duration = Duration::from_secs(1);
const READ_TIMEOUT: Duration = Duration::from_secs(8);
/// Replies the read loop owes the device - acknowledgements and probes, never renders.
const REPLY_QUEUE_SIZE: usize = 8;
/// What the read and write loops of one connection share.
pub(super) struct ConnectionIo<'a> {
    pub(super) state: &'a AppState,
    pub(super) surface: &'a ManagedSurface,
    pub(super) transport: TransportMode,
    pub(super) reports_written: &'a AtomicU64,
    pub(super) is_active: &'a AtomicBool,
}
pub fn start_connection_monitor(state: AppState, surface: ManagedSurface) {
    let Connection::Network { host, port } = surface.connection.clone() else {
        unreachable!(
            "the network driver was started for {}, which is not a network surface",
            surface.surface_id.0
        );
    };
    let (is_active, mut commands, mut brightness) = state.surfaces.activate(&surface.surface_id);
    let is_child = surface.parent_surface_id.is_some();
    // Every log emitted while the connection task runs is tagged with this, so the low-level read
    // and write helpers do not have to carry the surface id around.
    let span = info_span!(
        "surface",
        id = surface.surface_id.0,
        host = host,
        port = port
    );

    tokio::spawn(
        async move {
            if is_child {
                sleep(CHILD_START_DELAY).await;
            }

            let mut attempt: u64 = 0;
            let mut consecutive_failures: u64 = 0;

            while is_active.load(Ordering::Acquire) {
                attempt += 1;
                if !state.update_session_status(
                    &surface.surface_id,
                    &is_active,
                    SurfaceStatus::Connecting,
                    None,
                ) {
                    break;
                }
                debug!(attempt, "connecting to Stream Deck");

                let failure =
                    match timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), port))).await
                    {
                        Ok(Ok(stream)) => match stream.set_nodelay(true) {
                            Err(error) => Some(format!("unable to disable Nagle: {error}")),
                            Ok(()) => handle_connection(
                                &state,
                                &surface,
                                stream,
                                &is_active,
                                &mut commands,
                                &mut brightness,
                            )
                            .await
                            .err(),
                        },
                        Ok(Err(error)) => Some(error.to_string()),
                        Err(_) => Some(format!(
                            "connection timed out after {}s",
                            CONNECT_TIMEOUT.as_secs()
                        )),
                    };
                state.surfaces.clear_input_state(&surface.surface_id);

                match failure {
                    Some(error) => {
                        consecutive_failures += 1;
                        warn!(
                            attempt,
                            consecutive_failures,
                            %error,
                            "Stream Deck connection ended with an error"
                        );
                        state.update_session_status(
                            &surface.surface_id,
                            &is_active,
                            SurfaceStatus::Unavailable,
                            Some(error),
                        );
                    }
                    None => {
                        consecutive_failures = 0;
                        info!("Stream Deck connection closed cleanly");
                    }
                }

                if is_active.load(Ordering::Acquire) {
                    debug!(
                        delay_ms = RECONNECT_DELAY.as_millis(),
                        "waiting before reconnecting to Stream Deck"
                    );
                    sleep(RECONNECT_DELAY).await;
                }
            }

            debug!("stopped monitoring Stream Deck");
        }
        .instrument(span),
    );
}

async fn handle_connection(
    state: &AppState,
    surface: &ManagedSurface,
    mut stream: TcpStream,
    is_active: &AtomicBool,
    commands: &mut Commands,
    brightness: &mut watch::Receiver<u8>,
) -> Result<(), String> {
    let mut stats = ConnectionStats::new();
    let (reply_sender, mut replies) = mpsc::channel::<OutboundReport>(REPLY_QUEUE_SIZE);
    let reports_written = AtomicU64::new(0);
    let transport = timeout(
        READ_TIMEOUT,
        wait_for_handshake(
            state,
            &surface.surface_id,
            is_active,
            &mut stream,
            &mut stats,
            &reply_sender,
            &mut replies,
        ),
    )
    .await
    .map_err(|_| {
        format!(
            "no Stream Deck handshake within {}s ({} packets read)",
            READ_TIMEOUT.as_secs(),
            stats.inbound_packets
        )
    })??;
    // Keep using the session's model here; a probe can change the registry's model.
    let is_dock = is_network_dock(&surface.model);
    info!(
        ?transport,
        handshake_ms = stats.uptime_ms(),
        "Stream Deck connected"
    );
    state.surfaces.log(
        &surface.surface_id,
        SurfaceLogLevel::Info,
        format!(
            "handshake complete over {} in {}ms",
            match transport {
                TransportMode::Cora => "cora",
                TransportMode::Legacy => "legacy hid",
            },
            stats.uptime_ms()
        ),
    );

    if is_dock {
        request_device_info(&mut stream, transport).await?;
    }

    if !is_dock {
        let initialization_attempts = if surface.parent_surface_id.is_some() {
            2
        } else {
            1
        };
        let face = tcp_96px_key_face(&surface.model);
        info!(
            ?transport,
            initialization_attempts, "starting Stream Deck initialization before read loop"
        );
        for attempt in 0..initialization_attempts {
            if attempt > 0 {
                sleep(CHILD_INITIALIZATION_RETRY_DELAY).await;
            }
            let started = Instant::now();
            reset_device(&mut stream, transport).await?;
            let effective_brightness = *brightness.borrow_and_update();
            send_brightness(&mut stream, transport, surface, effective_brightness).await?;
            reset_key_stream(&mut stream, transport).await?;
            let renderings = state.surfaces.active_key_renderings(&surface.surface_id);
            let key_count = renderings.len();
            for rendering in renderings {
                send_key_image(&mut stream, transport, rendering, face, Some(&state.assets))
                    .await?;
            }
            let dials = state.surfaces.active_dial_rings(&surface.surface_id);
            let dial_count = dials.len();
            for (dial_index, color, lit_segments) in dials {
                send_knob_color(&mut stream, transport, dial_index, color.clone()).await?;
                send_dial_ring(&mut stream, transport, dial_index, color, lit_segments).await?;
            }
            info!(
                attempt,
                key_count,
                dial_count,
                elapsed_ms = started.elapsed().as_millis(),
                "completed Stream Deck initialization before read loop"
            );
        }
    }

    // Reads and writes get their own half of the socket from here on. Sharing one task made a
    // half-read packet collateral damage of whichever write won the `select!`, which desynced the
    // stream, and made every keepalive acknowledgement wait behind the render queue.
    let (read_half, write_half) = stream.into_split();
    let io = ConnectionIo {
        state,
        surface,
        transport,
        reports_written: &reports_written,
        is_active,
    };
    let outcome = tokio::select! {
        result = read_loop(read_half, &mut stats, &reply_sender, &io) => result,
        result = write_loop(write_half, is_dock, commands, brightness, &mut replies, &io) => result,
    };

    debug!(
        uptime_ms = stats.uptime_ms(),
        inbound_packets = stats.inbound_packets,
        reports_written = reports_written.load(Ordering::Relaxed),
        is_error = outcome.is_err(),
        "Stream Deck connection ended"
    );
    outcome
}
pub fn default_port() -> u16 {
    DEFAULT_STREAM_DECK_PORT
}
