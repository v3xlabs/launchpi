use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    net::TcpStream,
    sync::mpsc,
};
use tracing::{debug, trace, warn};

use crate::{
    drivers::streamdeck::input::{self, Input},
    identifiers::SurfaceId,
    state::AppState,
    surfaces::managed::SurfaceStatus,
};

use super::{
    dock::{handle_device_info_report, is_registered_network_dock, register_network_dock_child},
    session::ConnectionIo,
    wire::{
        frame_cora_message, read_legacy_packet, write_all_timed, CoraHeader, OutboundReport,
        TransportMode, CORA_ACK_NAK, CORA_MAGIC, LEGACY_PACKET_SIZE, LEGACY_RESPONSE_SIZE,
    },
};

/// The device sends an unsolicited keepalive roughly every 4 seconds.
const INBOUND_GAP_WARNING: Duration = Duration::from_secs(6);
const SESSION_RETIRED: &str =
    "the session was disabled, replaced or removed before the deck was acknowledged";
/// Counters for one TCP session, so a disconnect can be explained from a single log line instead of
/// needing trace logging to already have been on when it happened.
pub(super) struct ConnectionStats {
    connected_at: Instant,
    last_inbound_at: Instant,
    pub(super) inbound_packets: u64,
    unhandled_reports: u64,
    suspicious_reads: u64,
}

impl ConnectionStats {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            connected_at: now,
            last_inbound_at: now,
            inbound_packets: 0,
            unhandled_reports: 0,
            suspicious_reads: 0,
        }
    }

    fn note_inbound(&mut self) {
        let gap = self.last_inbound_at.elapsed();
        self.last_inbound_at = Instant::now();
        self.inbound_packets += 1;
        if gap > INBOUND_GAP_WARNING {
            warn!(
                gap_ms = gap.as_millis(),
                inbound_packets = self.inbound_packets,
                "gap between Stream Deck packets exceeded the keepalive interval"
            );
        }
    }

    pub(super) fn uptime_ms(&self) -> u128 {
        self.connected_at.elapsed().as_millis()
    }
}
pub(super) async fn read_loop<R: AsyncRead + Unpin>(
    mut reader: R,
    stats: &mut ConnectionStats,
    replies: &mpsc::Sender<OutboundReport>,
    io: &ConnectionIo<'_>,
) -> Result<(), String> {
    let reports_written = io.reports_written;
    while io.is_active.load(Ordering::Acquire) {
        match read_transport_packet(
            io.state,
            &io.surface.surface_id,
            io.is_active,
            &mut reader,
            Some(io.transport),
            stats,
            replies,
        )
        .await
        {
            Ok(_) => {}
            Err(error) => {
                warn!(
                    %error,
                    uptime_ms = stats.uptime_ms(),
                    inbound_packets = stats.inbound_packets,
                    reports_written = reports_written.load(Ordering::Relaxed),
                    unhandled_reports = stats.unhandled_reports,
                    suspicious_reads = stats.suspicious_reads,
                    "read from the Stream Deck failed"
                );
                return Err(error);
            }
        }
    }
    Ok(())
}
/// The socket is still whole here, so this drains the replies the read path queues itself.
pub(super) async fn wait_for_handshake(
    state: &AppState,
    surface_id: &SurfaceId,
    is_active: &AtomicBool,
    stream: &mut TcpStream,
    stats: &mut ConnectionStats,
    reply_sender: &mpsc::Sender<OutboundReport>,
    replies: &mut mpsc::Receiver<OutboundReport>,
) -> Result<TransportMode, String> {
    loop {
        let negotiated = read_transport_packet(
            state,
            surface_id,
            is_active,
            stream,
            None,
            stats,
            reply_sender,
        )
        .await?;
        while let Ok(reply) = replies.try_recv() {
            write_all_timed(stream, &reply.bytes, reply.what).await?;
        }
        if let Some(transport) = negotiated {
            return Ok(transport);
        }
    }
}

async fn read_transport_packet<R: AsyncRead + Unpin>(
    state: &AppState,
    surface_id: &SurfaceId,
    is_active: &AtomicBool,
    stream: &mut R,
    negotiated: Option<TransportMode>,
    stats: &mut ConnectionStats,
    replies: &mpsc::Sender<OutboundReport>,
) -> Result<Option<TransportMode>, String> {
    let mut first_bytes = [0_u8; 4];
    stream
        .read_exact(&mut first_bytes)
        .await
        .map_err(|error| error.to_string())?;
    stats.note_inbound();

    if first_bytes == CORA_MAGIC {
        let header = CoraHeader::read(stream).await?;
        note_cora_header(&header, stats);
        let payload = header.read_payload(stream).await?;
        handle_cora_packet(
            state, surface_id, is_active, &header, &payload, stats, replies,
        )
    } else {
        // Once a session speaks Cora every packet carries the magic. A packet that does not means
        // we are reading from the middle of one - the stream is out of frame.
        if negotiated == Some(TransportMode::Cora) {
            stats.suspicious_reads += 1;
            warn!(
                header = ?first_bytes,
                suspicious_reads = stats.suspicious_reads,
                "expected a Cora frame but found no magic; the read stream may be out of frame"
            );
        }
        let packet = read_legacy_packet(stream, first_bytes).await?;
        handle_legacy_packet(state, surface_id, is_active, &packet, stats, replies)
    }
}

pub(super) fn handle_legacy_packet(
    state: &AppState,
    surface_id: &SurfaceId,
    is_active: &AtomicBool,
    packet: &[u8; LEGACY_PACKET_SIZE],
    stats: &mut ConnectionStats,
    replies: &mpsc::Sender<OutboundReport>,
) -> Result<Option<TransportMode>, String> {
    trace!(
        header = ?&packet[..8],
        "read legacy Stream Deck packet"
    );

    // Every report the device sends starts with a non-zero report id; zeroes are packet padding,
    // so reading one as a header means the stream is out of frame.
    if packet[0] == 0 {
        stats.suspicious_reads += 1;
        warn!(
            header = ?&packet[..8],
            suspicious_reads = stats.suspicious_reads,
            "read a zero report id; the read stream may be out of frame"
        );
        return Ok(None);
    }

    if packet[0] != 1 {
        debug!(header = ?&packet[..packet.len().min(8)], "received Stream Deck TCP report");
        handle_device_info_report(
            state,
            surface_id,
            packet,
            Some(TransportMode::Legacy),
            replies,
        );
        return Ok(None);
    }

    if packet[1] == 0x0b && is_registered_network_dock(state, surface_id) {
        register_network_dock_child(state, surface_id, packet);
        return Ok(None);
    }

    if packet[1] != 10 {
        record_key_events(state, surface_id, packet, stats);
        return Ok(None);
    }

    let mut acknowledgement = vec![0_u8; LEGACY_RESPONSE_SIZE];
    acknowledgement[0] = 3;
    acknowledgement[1] = 26;
    acknowledgement[2] = packet[5];
    debug!(
        connection = packet[5],
        uptime_ms = stats.uptime_ms(),
        inbound_packets = stats.inbound_packets,
        "acknowledging Stream Deck keepalive"
    );
    if !state
        .surfaces
        .update_session_status(surface_id, is_active, SurfaceStatus::Connected, None)
    {
        return Err(SESSION_RETIRED.to_string());
    }
    queue_reply(
        replies,
        OutboundReport {
            what: "keepalive acknowledgement",
            bytes: acknowledgement,
        },
    );

    Ok(Some(TransportMode::Legacy))
}

fn note_cora_header(header: &CoraHeader, stats: &mut ConnectionStats) {
    let CoraHeader {
        flags,
        hid_operation,
        message_id,
        payload_size,
    } = *header;
    let is_verbatim = header.is_verbatim();
    // Real payloads are one HID report; anything far bigger means we parsed a header out of frame.
    if payload_size > 4 * LEGACY_RESPONSE_SIZE {
        stats.suspicious_reads += 1;
        warn!(
            payload_size,
            flags = format_args!("{flags:#06x}"),
            hid_operation,
            message_id,
            suspicious_reads = stats.suspicious_reads,
            "implausibly large Cora payload; the read stream may be out of frame"
        );
    }
    trace!(
        payload_size,
        is_verbatim,
        hid_operation,
        message_id,
        "read Cora Stream Deck frame"
    );
}

fn handle_cora_packet(
    state: &AppState,
    surface_id: &SurfaceId,
    is_active: &AtomicBool,
    header: &CoraHeader,
    payload: &[u8],
    stats: &mut ConnectionStats,
    replies: &mpsc::Sender<OutboundReport>,
) -> Result<Option<TransportMode>, String> {
    let CoraHeader {
        hid_operation,
        message_id,
        ..
    } = *header;
    let is_verbatim = header.is_verbatim();

    if payload.is_empty() {
        debug!(hid_operation, message_id, "empty Cora payload");
        return Ok(None);
    }

    if payload.len() <= 5 || payload[0] != 1 {
        debug!(header = ?&payload[..payload.len().min(8)], "received Stream Deck TCP report");
        handle_device_info_report(
            state,
            surface_id,
            payload,
            (!is_verbatim).then_some(TransportMode::Cora),
            replies,
        );
        return Ok(None);
    }

    if payload[1] != 10 {
        if payload[1] == 0x0b && is_registered_network_dock(state, surface_id) {
            register_network_dock_child(state, surface_id, payload);
            return Ok(None);
        }
        record_key_events(state, surface_id, payload, stats);
        return Ok(None);
    }

    let mut acknowledgement = [0_u8; 32];
    acknowledgement[0] = 3;
    acknowledgement[1] = 26;
    acknowledgement[2] = payload[5];
    if !state
        .surfaces
        .update_session_status(surface_id, is_active, SurfaceStatus::Connected, None)
    {
        return Err(SESSION_RETIRED.to_string());
    }
    queue_reply(
        replies,
        OutboundReport {
            what: "keepalive acknowledgement",
            bytes: frame_cora_message(CORA_ACK_NAK, hid_operation, message_id, &acknowledgement),
        },
    );

    Ok(Some(TransportMode::Cora))
}

/// A reply is only useful while the session it answers is alive, and the reader must never block on
/// a wedged writer, so a full queue drops the reply and lets the read timeout end the connection.
pub(super) fn queue_reply(replies: &mpsc::Sender<OutboundReport>, report: OutboundReport) {
    if replies.try_send(report).is_err() {
        warn!("dropped a reply to the Stream Deck: the write side is not keeping up");
    }
}
fn record_key_events(
    state: &AppState,
    surface_id: &SurfaceId,
    packet: &[u8],
    stats: &mut ConnectionStats,
) {
    let key_count = state
        .surfaces
        .managed(surface_id)
        .map_or(0, |surface| surface.layout.key_count() as usize);
    let dials = state.surfaces.surface_dials(surface_id);
    let input = input::decode_input(packet, key_count, dials);
    match &input {
        Input::Unidentified => {
            stats.unhandled_reports += 1;
            warn!(length = packet.len(), "input report too short to identify");
        }
        // Truncated variants of reports we do handle: worth a warning, since it means either a
        // short read or a report layout that differs from what we expect.
        Input::Truncated { report } => {
            stats.unhandled_reports += 1;
            warn!(
                report,
                length = packet.len(),
                header = ?&packet[..packet.len().min(8)],
                "input report is too short for its type"
            );
        }
        // An input report the daemon has no handler for. The device does not need a reply, so this
        // is safe to skip - but it is exactly what to look at when the hardware misbehaves.
        Input::Unhandled { report } => {
            stats.unhandled_reports += 1;
            debug!(
                report,
                length = packet.len(),
                header = ?&packet[..packet.len().min(12)],
                unhandled_reports = stats.unhandled_reports,
                "unhandled Stream Deck input report"
            );
        }
        Input::Keys(_) | Input::DialPresses(_) | Input::DialTurns(_) | Input::NfcTag(_) => {
            input::record_input(&state.surfaces, surface_id, &input);
        }
    }
}
