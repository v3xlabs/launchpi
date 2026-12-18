use tokio::{io::AsyncWrite, sync::mpsc};
use tracing::{debug, error, info, trace, warn};

use crate::{
    drivers::streamdeck::model::{
        model_for_product_id, ELGATO_VENDOR_ID, NETWORK_DOCK_PRODUCT_ID, STREAM_DECK_NETWORK_DOCK,
    },
    identifiers::SurfaceId,
    state::AppState,
    surfaces::{
        ids::IdMintError,
        managed::{Connection, ManagedSurface, NewSurface, UnknownSurface},
        registry::SurfaceRegistry,
    },
};

use super::{
    receive::queue_reply,
    session::start_connection_monitor,
    wire::{
        frame_cora_message, write_all_timed, write_cora_message, OutboundReport, TransportMode,
        CORA_GET_REPORT, CORA_VERBATIM, LEGACY_RESPONSE_SIZE,
    },
};

const CORA_PRIMARY_INFO_MESSAGE_ID: u32 = 1;
pub(super) const CORA_CHILD_INFO_MESSAGE_ID: u32 = 4;
pub(super) async fn request_device_info<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
) -> Result<(), String> {
    match transport {
        TransportMode::Legacy => {
            let mut primary_packet = [0_u8; LEGACY_RESPONSE_SIZE];
            primary_packet[0] = 0x03;
            primary_packet[1] = 0x80;
            let mut secondary_packet = [0_u8; LEGACY_RESPONSE_SIZE];
            secondary_packet[0] = 0x08;
            let mut mini_packet = [0_u8; LEGACY_RESPONSE_SIZE];
            mini_packet[0] = 0xa1;
            write_all_timed(stream, &primary_packet, "primary device info probe").await?;
            write_all_timed(stream, &secondary_packet, "secondary device info probe").await?;
            write_all_timed(stream, &mini_packet, "mini device info probe").await
        }
        TransportMode::Cora => {
            write_cora_message(
                stream,
                0,
                CORA_GET_REPORT,
                CORA_PRIMARY_INFO_MESSAGE_ID,
                &[0x03, 0x80],
            )
            .await?;
            write_cora_message(stream, CORA_VERBATIM, CORA_GET_REPORT, 2, &[0x08]).await?;
            write_cora_message(stream, CORA_VERBATIM, CORA_GET_REPORT, 3, &[0xa1]).await
        }
    }
}

pub(super) fn child_device_request(transport: TransportMode, message_id: u32) -> OutboundReport {
    let bytes = match transport {
        TransportMode::Legacy => {
            let mut packet = vec![0_u8; LEGACY_RESPONSE_SIZE];
            packet[0] = 0x03;
            packet[1] = 0x1c;
            packet
        }
        TransportMode::Cora => frame_cora_message(0, CORA_GET_REPORT, message_id, &[0x03, 0x1c]),
    };
    OutboundReport {
        what: "child device info request",
        bytes,
    }
}

pub(super) fn handle_device_info_report(
    state: &AppState,
    surface_id: &SurfaceId,
    packet: &[u8],
    probe_transport: Option<TransportMode>,
    replies: &mpsc::Sender<OutboundReport>,
) {
    if let Some(transport) = probe_transport {
        if let Some((vendor_id, product_id)) = parse_primary_device_info(packet) {
            let is_dock = vendor_id == ELGATO_VENDOR_ID && product_id == NETWORK_DOCK_PRODUCT_ID;
            match model_for_product_id(product_id) {
                Some(model) => state.surfaces.set_identity(surface_id, model),
                None => warn!(
                    product_id = format_args!("{product_id:#06x}"),
                    "the device reports a product id this daemon does not know, so it keeps the model it has"
                ),
            }
            if is_dock {
                queue_reply(
                    replies,
                    child_device_request(transport, CORA_CHILD_INFO_MESSAGE_ID),
                );
            }
        }
    }
    register_network_dock_child(state, surface_id, packet);
}

pub(super) fn register_network_dock_child(
    state: &AppState,
    parent_surface_id: &SurfaceId,
    packet: &[u8],
) {
    let Some(parent) = state.surfaces.managed(parent_surface_id) else {
        return;
    };
    let Connection::Network {
        host: parent_host, ..
    } = &parent.connection
    else {
        return;
    };

    if !is_network_dock(&parent.model) || packet.len() < 128 {
        return;
    }

    let Some((product_id, child_port, serial_number)) = parse_child_device_info(packet) else {
        debug!(
            header = ?&packet[..packet.len().min(8)],
            "dock report did not parse as child device info"
        );
        return;
    };
    let model = model_for_product_id(product_id);
    debug!(
        product_id = format_args!("{product_id:#06x}"),
        model = model.map_or("unknown", |model| model.name),
        child_port,
        serial_number = serial_number.as_deref().unwrap_or("unknown"),
        "dock reports an attached Stream Deck"
    );

    if child_port == 0 {
        info!("dock reports no attached Stream Deck, disconnecting its child");
        state.surfaces.deactivate_children_of(parent_surface_id);
        return;
    }

    if let Some(existing) = state.surfaces.managed_by_endpoint(parent_host, child_port) {
        let is_unknown_child = existing.parent_surface_id.as_ref() == Some(parent_surface_id)
            && !existing.has_known_model();
        if !is_unknown_child || model.is_none() {
            trace!(
                child_port,
                "dock child is already managed, nothing to register"
            );
            return;
        }
        state.surfaces.remove_managed(&existing.surface_id.0);
    }

    let child = match dock_child(
        &state.surfaces,
        &parent,
        parent_host,
        child_port,
        product_id,
        serial_number,
    ) {
        Ok(child) => child,
        Err(error) => {
            error!(%error, "no surface was created for the dock child");
            return;
        }
    };
    let child = state.surfaces.add_managed_child(parent_surface_id, child);

    if child.has_known_model() {
        start_connection_monitor(state.clone(), child);
    }
}

pub(super) fn dock_child(
    surfaces: &SurfaceRegistry,
    parent: &ManagedSurface,
    host: &str,
    child_port: u16,
    product_id: u16,
    serial_number: Option<String>,
) -> Result<ManagedSurface, IdMintError> {
    let connection = Connection::Network {
        host: host.to_string(),
        port: child_port,
    };
    let parent_surface_id = Some(parent.surface_id.clone());
    match model_for_product_id(product_id) {
        Some(model) => surfaces.surface_for_model(NewSurface {
            name: model.name.to_string(),
            connection,
            serial_number,
            model: model.into(),
            brightness: parent.brightness,
            parent_surface_id,
        }),
        None => {
            let model = format!("Unknown Stream Deck {product_id:#06x}");
            surfaces.surface_for_unknown_model(UnknownSurface {
                name: model.clone(),
                model,
                connection,
                serial_number,
                brightness: parent.brightness,
                parent_surface_id,
            })
        }
    }
}

pub(super) fn is_network_dock(model: &str) -> bool {
    model == STREAM_DECK_NETWORK_DOCK.name
}

pub(super) fn is_registered_network_dock(state: &AppState, surface_id: &SurfaceId) -> bool {
    state
        .surfaces
        .managed(surface_id)
        .is_some_and(|surface| is_network_dock(&surface.model))
}

pub(super) fn parse_primary_device_info(payload: &[u8]) -> Option<(u16, u16)> {
    if payload.len() < 16 || payload[0] != 0x03 || payload[1] != 0x80 {
        return None;
    }
    let vendor_id = u16::from_le_bytes([payload[12], payload[13]]);
    let product_id = u16::from_le_bytes([payload[14], payload[15]]);
    Some((vendor_id, product_id))
}

pub(super) fn parse_child_device_info(payload: &[u8]) -> Option<(u16, u16, Option<String>)> {
    if payload.len() < 128 {
        return None;
    }

    let is_child_info =
        (payload[0] == 0x03 && payload[1] == 0x1c) || (payload[0] == 0x01 && payload[1] == 0x0b);
    if !is_child_info || payload[4] != 0x02 {
        return None;
    }

    let vendor_id = u16::from_le_bytes([payload[26], payload[27]]);
    if vendor_id != ELGATO_VENDOR_ID {
        return None;
    }

    let product_id = u16::from_le_bytes([payload[28], payload[29]]);
    let child_port = u16::from_le_bytes([payload[126], payload[127]]);
    let serial_number = String::from_utf8_lossy(&payload[94..125])
        .trim_end_matches('\0')
        .to_string();

    Some((
        product_id,
        child_port,
        (!serial_number.is_empty()).then_some(serial_number),
    ))
}
