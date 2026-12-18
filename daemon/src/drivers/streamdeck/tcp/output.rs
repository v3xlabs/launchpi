use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use tokio::{
    io::AsyncWrite,
    sync::{mpsc, watch},
    time::interval,
};
use tracing::{debug, warn};

use crate::{
    assets::AssetStore,
    drivers::streamdeck::{
        key_image::{render_key_image, rgb},
        model::{
            model_by_name, BrightnessProtocol, KeyImage, STREAM_DECK_STUDIO, STREAM_DECK_XL,
            STUDIO_KEY_IMAGE,
        },
        queue::RenderQueue,
        reports,
    },
    panels::rendered_state::RgbaColor,
    surfaces::{
        command::{KeyRendering, SurfaceCommand},
        dials::DIAL_RING_SEGMENTS,
        logs::SurfaceLogLevel,
        managed::ManagedSurface,
    },
};

use super::{
    dock::{child_device_request, CORA_CHILD_INFO_MESSAGE_ID},
    session::ConnectionIo,
    wire::{
        send_report, write_all_timed, write_cora_message, OutboundReport, TransportMode,
        CORA_SEND_REPORT, CORA_VERBATIM, CORA_WRITE, LEGACY_RESPONSE_SIZE, SLOW_WRITE_WARNING,
    },
};

pub(super) const DIAL_RING_COMMAND: u8 = 0x0f;
const DIAL_KNOB_COMMAND: u8 = 0x10;
const CHILD_QUERY_INTERVAL: Duration = Duration::from_secs(5);
/// What the network driver holds back from the wire: the newest render per key and dial, and the
/// knob colours the device already shows.
#[derive(Default)]
pub(super) struct PendingRenders {
    queue: RenderQueue,
    /// Knob colours already on the device. The ring report carries the level, so a spin at a fixed
    /// colour needs no knob report at all - half the bytes per detent.
    knob_colors: BTreeMap<u8, RgbaColor>,
}

impl PendingRenders {
    pub(super) fn push(&mut self, command: SurfaceCommand) {
        self.queue.push(command);
    }

    /// Dials go first: they are live feedback under the user's fingers, while a key image is both
    /// larger and already late by the time it is queued behind one.
    pub(super) async fn flush<W: AsyncWrite + Unpin>(
        &mut self,
        writer: &mut W,
        transport: TransportMode,
        face: KeyImage,
        reports_written: &AtomicU64,
        assets: Option<&Arc<AssetStore>>,
    ) -> Result<(), String> {
        for (dial_index, (color, lit_segments)) in self.queue.take_dials() {
            if self.knob_colors.get(&dial_index) != Some(&color) {
                send_knob_color(writer, transport, dial_index, color.clone()).await?;
                reports_written.fetch_add(1, Ordering::Relaxed);
                self.knob_colors.insert(dial_index, color.clone());
            }
            send_dial_ring(writer, transport, dial_index, color, lit_segments).await?;
            reports_written.fetch_add(1, Ordering::Relaxed);
        }
        for (_, rendering) in self.queue.take_keys() {
            send_key_image(writer, transport, rendering, face, assets).await?;
            reports_written.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }
}
pub(super) async fn write_loop<W: AsyncWrite + Unpin>(
    mut writer: W,
    is_network_dock: bool,
    commands: &mut mpsc::Receiver<SurfaceCommand>,
    brightness: &mut watch::Receiver<u8>,
    replies: &mut mpsc::Receiver<OutboundReport>,
    io: &ConnectionIo<'_>,
) -> Result<(), String> {
    let (transport, reports_written) = (io.transport, io.reports_written);
    let assets = Some(&io.state.assets);
    let face = tcp_96px_key_face(&io.surface.model);
    let mut child_query_interval = interval(CHILD_QUERY_INTERVAL);
    child_query_interval.tick().await;
    let mut pending = PendingRenders::default();

    while io.is_active.load(Ordering::Acquire) {
        tokio::select! {
            // Acknowledgements keep the session alive, so they never queue behind renders.
            biased;
            Some(reply) = replies.recv() => {
                debug!(
                    what = reply.what,
                    bytes = reply.bytes.len(),
                    "writing Stream Deck reply"
                );
                write_all_timed(&mut writer, &reply.bytes, reply.what).await?;
                reports_written.fetch_add(1, Ordering::Relaxed);
                debug!(what = reply.what, "wrote Stream Deck reply");
            }
            command = commands.recv() => {
                let Some(command) = command else {
                    debug!(
                        reports_written = reports_written.load(Ordering::Relaxed),
                        "surface command channel closed, ending connection"
                    );
                    return Ok(());
                };
                pending.push(command);
                // Everything already queued is collapsed into this one pass, so a burst of dial
                // detents costs one ring report instead of one per detent.
                let mut coalesced = 0_u64;
                while let Ok(next) = commands.try_recv() {
                    pending.push(next);
                    coalesced += 1;
                }
                let started = Instant::now();
                pending
                    .flush(&mut writer, transport, face, reports_written, assets)
                    .await?;
                let elapsed = started.elapsed();
                if elapsed > SLOW_WRITE_WARNING {
                    warn!(
                        elapsed_ms = elapsed.as_millis(),
                        coalesced,
                        "slow write to the Stream Deck"
                    );
                    io.state.surfaces.log(
                        &io.surface.surface_id,
                        SurfaceLogLevel::Warning,
                        format!(
                            "slow write: {}ms, {coalesced} superseded renders dropped",
                            elapsed.as_millis()
                        ),
                    );
                }
            }
            result = brightness.changed(), if !is_network_dock => {
                if result.is_err() {
                    return Ok(());
                }
                let brightness = *brightness.borrow_and_update();
                send_brightness(
                    &mut writer,
                    transport,
                    io.surface,
                    brightness,
                ).await?;
                reports_written.fetch_add(1, Ordering::Relaxed);
            }
            _ = child_query_interval.tick(), if is_network_dock => {
                let request = child_device_request(transport, CORA_CHILD_INFO_MESSAGE_ID);
                write_all_timed(&mut writer, &request.bytes, request.what).await?;
                reports_written.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    Ok(())
}
pub(super) fn tcp_96px_key_face(model: &str) -> KeyImage {
    KeyImage {
        is_rotated: model == STREAM_DECK_XL.name,
        ..STUDIO_KEY_IMAGE
    }
}
pub(super) async fn send_key_image<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
    rendering: KeyRendering,
    face: KeyImage,
    assets: Option<&Arc<AssetStore>>,
) -> Result<(), String> {
    let image = render_key_image(&rendering, face, assets)?;

    for report in reports::key_image_pages(rendering.key_index, &image)? {
        match transport {
            TransportMode::Legacy => write_all_timed(stream, &report, "key image").await?,
            TransportMode::Cora => {
                write_cora_message(stream, CORA_VERBATIM, CORA_WRITE, 0, &report).await?
            }
        }
    }

    Ok(())
}

pub(super) async fn reset_key_stream<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
) -> Result<(), String> {
    let report = reports::key_stream_reset();
    match transport {
        TransportMode::Legacy => write_all_timed(stream, &report, "key stream reset").await,
        TransportMode::Cora => {
            write_cora_message(stream, CORA_VERBATIM, CORA_WRITE, 0, &report).await
        }
    }
}

pub(super) async fn reset_device<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
) -> Result<(), String> {
    send_report(stream, transport, &reports::show_logo()).await
}

pub(super) fn brightness_report(
    transport: TransportMode,
    is_primary: bool,
    protocol: BrightnessProtocol,
    brightness: u8,
) -> Vec<u8> {
    if !is_primary && protocol == BrightnessProtocol::Gen1 {
        let report_size = if transport == TransportMode::Legacy {
            LEGACY_RESPONSE_SIZE
        } else {
            17
        };
        let mut report = vec![0_u8; report_size];
        report[..6].copy_from_slice(&[0x05, 0x55, 0xaa, 0xd1, 0x01, brightness.min(100)]);
        return report;
    }
    let report_size = if transport == TransportMode::Legacy || is_primary {
        LEGACY_RESPONSE_SIZE
    } else {
        reports::FEATURE_REPORT_SIZE
    };
    reports::brightness(report_size, brightness)
}

pub(super) async fn send_brightness<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
    surface: &ManagedSurface,
    brightness: u8,
) -> Result<(), String> {
    let is_primary = surface.parent_surface_id.is_none();
    let protocol = model_by_name(&surface.model)
        .map_or(BrightnessProtocol::Gen2, |model| model.brightness_protocol);
    let report = brightness_report(transport, is_primary, protocol, brightness);
    match transport {
        TransportMode::Legacy => write_all_timed(stream, &report, "brightness report").await,
        TransportMode::Cora => {
            write_cora_message(stream, CORA_VERBATIM, CORA_SEND_REPORT, 0, &report).await
        }
    }
}

/// Lights the knob's own LED. Independent of the ring, so it only needs sending when the colour
/// changes.
pub(super) async fn send_knob_color<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
    dial_index: u8,
    color: RgbaColor,
) -> Result<(), String> {
    if !STREAM_DECK_STUDIO.has_dial(dial_index) {
        return Err(format!(
            "invalid Stream Deck Studio dial index {dial_index}"
        ));
    }
    let (red, green, blue) = rgb(&color);
    let mut knob_report = vec![0_u8; LEGACY_RESPONSE_SIZE];
    knob_report[..6].copy_from_slice(&[0x02, DIAL_KNOB_COMMAND, dial_index, red, green, blue]);
    send_report(stream, transport, &knob_report).await
}

pub(super) async fn send_dial_ring<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
    dial_index: u8,
    color: RgbaColor,
    lit_segments: u8,
) -> Result<(), String> {
    if !STREAM_DECK_STUDIO.has_dial(dial_index) {
        return Err(format!(
            "invalid Stream Deck Studio dial index {dial_index}"
        ));
    }
    let ring_segments = usize::from(DIAL_RING_SEGMENTS);
    let (red, green, blue) = rgb(&color);
    let mut segments = vec![[0_u8; 3]; ring_segments];
    for segment in segments
        .iter_mut()
        .take(usize::from(lit_segments.min(DIAL_RING_SEGMENTS)))
    {
        *segment = [red, green, blue];
    }
    if dial_index == 0 {
        segments.rotate_left(ring_segments / 2);
    }
    let mut ring_report = vec![0_u8; LEGACY_RESPONSE_SIZE];
    ring_report[..3].copy_from_slice(&[0x02, DIAL_RING_COMMAND, dial_index]);
    for (index, segment) in segments.into_iter().enumerate() {
        ring_report[3 + index * 3..6 + index * 3].copy_from_slice(&segment);
    }
    send_report(stream, transport, &ring_report).await
}
