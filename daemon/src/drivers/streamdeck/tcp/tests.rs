use std::sync::{atomic::AtomicU64, Arc};

use tokio::sync::mpsc;

use super::{
    dock::{parse_child_device_info, parse_primary_device_info, register_network_dock_child},
    output::{brightness_report, tcp_96px_key_face, PendingRenders, DIAL_RING_COMMAND},
    receive::{handle_legacy_packet, ConnectionStats},
    wire::{TransportMode, LEGACY_PACKET_SIZE, LEGACY_RESPONSE_SIZE},
};
use crate::{
    drivers::streamdeck::model::{
        BrightnessProtocol, ELGATO_VENDOR_ID, NETWORK_DOCK_PRODUCT_ID, STREAM_DECK_NETWORK_DOCK,
        STUDIO_KEY_IMAGE,
    },
    identifiers::SurfaceId,
    panels::rendered_state::{Anchor9, ResolvedLayer, RgbaColor},
    state::AppState,
    surfaces::{
        command::{KeyRendering, SurfaceCommand},
        fixtures::{default_panel, registry_with_studio, studio_device},
        managed::SurfaceStatus,
        problems::ConfigProblemKind,
        registry::SurfaceRegistry,
    },
};

fn label(text: &str) -> ResolvedLayer {
    ResolvedLayer::Text {
        text: text.to_string(),
        color: RgbaColor::opaque(255, 255, 255),
        anchor: Anchor9::Center,
        font_family: "sans-serif".to_string(),
        font_size: None,
    }
}

fn amber() -> RgbaColor {
    RgbaColor {
        red: 200,
        green: 120,
        blue: 0,
        alpha: u8::MAX,
    }
}

async fn flush(pending: &mut PendingRenders) -> Vec<u8> {
    let mut wire = Vec::new();
    pending
        .flush(
            &mut wire,
            TransportMode::Legacy,
            STUDIO_KEY_IMAGE,
            &AtomicU64::new(0),
            None,
        )
        .await
        .expect("writing to a buffer should not fail");
    wire
}

#[test]
fn tcp_uses_the_studio_size_for_every_model_and_rotates_only_the_xl() {
    assert_eq!(tcp_96px_key_face("Stream Deck XL").side, 96);
    assert!(tcp_96px_key_face("Stream Deck XL").is_rotated);
    for model in [
        "Stream Deck Studio",
        "Stream Deck Mk.2",
        "Stream Deck Neo",
        "Stream Deck Plus",
    ] {
        assert_eq!(tcp_96px_key_face(model), STUDIO_KEY_IMAGE);
    }
}

#[tokio::test]
async fn a_burst_of_dial_turns_collapses_to_the_newest_ring_position() {
    let mut pending = PendingRenders::default();
    for lit_segments in 1..=12 {
        pending.push(SurfaceCommand::RenderDialColor {
            dial_index: 1,
            color: amber(),
            lit_segments,
        });
    }

    let wire = flush(&mut pending).await;

    // One knob colour report, one ring report - not one pair per detent.
    assert_eq!(wire.len(), 2 * LEGACY_RESPONSE_SIZE);
    let ring = &wire[LEGACY_RESPONSE_SIZE..];
    assert_eq!(ring[1], DIAL_RING_COMMAND);
    // Twelve segments lit and the thirteenth dark: the last turn won, not the first.
    assert_eq!(ring[3 + 11 * 3], 200);
    assert_eq!(ring[3 + 12 * 3], 0);
}

#[tokio::test]
async fn spinning_a_dial_at_one_colour_stops_resending_the_knob_colour() {
    let mut pending = PendingRenders::default();
    pending.push(SurfaceCommand::RenderDialColor {
        dial_index: 0,
        color: amber(),
        lit_segments: 4,
    });
    assert_eq!(flush(&mut pending).await.len(), 2 * LEGACY_RESPONSE_SIZE);

    pending.push(SurfaceCommand::RenderDialColor {
        dial_index: 0,
        color: amber(),
        lit_segments: 5,
    });
    let wire = flush(&mut pending).await;

    assert_eq!(wire.len(), LEGACY_RESPONSE_SIZE);
    assert_eq!(wire[1], DIAL_RING_COMMAND);
}

#[tokio::test]
async fn only_the_newest_render_of_a_key_reaches_the_wire() {
    let mut pending = PendingRenders::default();
    for text in ["one", "two", "three"] {
        pending.push(SurfaceCommand::RenderKey(KeyRendering {
            key_index: 3,
            layers: vec![label(text)],
            ..KeyRendering::default()
        }));
    }

    let wire = flush(&mut pending).await;
    let single = {
        let mut pending = PendingRenders::default();
        pending.push(SurfaceCommand::RenderKey(KeyRendering {
            key_index: 3,
            layers: vec![label("three")],
            ..KeyRendering::default()
        }));
        flush(&mut pending).await
    };

    assert_eq!(wire, single);
}

#[test]
fn brightness_reports_use_the_network_transports_expected_size() {
    let legacy = brightness_report(TransportMode::Legacy, false, BrightnessProtocol::Gen2, 0);
    assert_eq!(legacy.len(), LEGACY_RESPONSE_SIZE);
    assert_eq!(&legacy[..3], &[0x03, 0x08, 0]);

    let primary_cora = brightness_report(TransportMode::Cora, true, BrightnessProtocol::Gen2, 65);
    assert_eq!(primary_cora.len(), LEGACY_RESPONSE_SIZE);
    assert_eq!(&primary_cora[..3], &[0x03, 0x08, 65]);

    let child_cora = brightness_report(TransportMode::Cora, false, BrightnessProtocol::Gen2, 100);
    assert_eq!(child_cora.len(), 32);
    assert_eq!(&child_cora[..3], &[0x03, 0x08, 100]);

    let mini_cora = brightness_report(TransportMode::Cora, false, BrightnessProtocol::Gen1, 25);
    assert_eq!(mini_cora.len(), 17);
    assert_eq!(&mini_cora[..6], &[0x05, 0x55, 0xaa, 0xd1, 0x01, 25]);
}

#[test]
fn parses_vendor_and_product_from_a_primary_device_info_reply() {
    let mut payload = [0_u8; 64];
    payload[0] = 0x03;
    payload[1] = 0x80;
    payload[12..14].copy_from_slice(&ELGATO_VENDOR_ID.to_le_bytes());
    payload[14..16].copy_from_slice(&NETWORK_DOCK_PRODUCT_ID.to_le_bytes());
    assert_eq!(
        parse_primary_device_info(&payload),
        Some((ELGATO_VENDOR_ID, NETWORK_DOCK_PRODUCT_ID))
    );
    assert_eq!(parse_primary_device_info(&[0x03, 0x80]), None);
    assert_eq!(parse_primary_device_info(&[0_u8; 64]), None);
}

#[test]
fn parses_a_network_dock_child_report() {
    let mut payload = [0_u8; 512];
    payload[0..5].copy_from_slice(&[0x01, 0x0b, 0x7c, 0x00, 0x02]);
    payload[26..28].copy_from_slice(&ELGATO_VENDOR_ID.to_le_bytes());
    payload[28..30].copy_from_slice(&0x008f_u16.to_le_bytes());
    payload[94..108].copy_from_slice(b"A00NA33330CRSJ");
    payload[126..128].copy_from_slice(&20004_u16.to_le_bytes());

    assert_eq!(
        parse_child_device_info(&payload),
        Some((0x008f, 20004, Some("A00NA33330CRSJ".to_string())))
    );
}

#[test]
fn rejects_non_child_and_truncated_reports() {
    assert_eq!(parse_child_device_info(&[0_u8; 127]), None);

    let mut payload = [0_u8; 128];
    payload[0..5].copy_from_slice(&[0x01, 0x0b, 0x7c, 0x00, 0x01]);
    assert_eq!(parse_child_device_info(&payload), None);
}

#[tokio::test]
async fn a_keepalive_after_a_disable_is_refused_and_acknowledges_nothing() {
    let home = std::env::temp_dir().join(format!("launchpi-tcp-{}", std::process::id()));
    let surfaces = Arc::new(registry_with_studio(vec![default_panel()]));
    let surface_id = SurfaceId("stream-deck-studio-1".to_string());
    let (is_active, _commands, _brightness) = surfaces.activate(&surface_id);
    let state = AppState::scratch(surfaces.clone(), &home).await;
    let (replies, mut queued) = mpsc::channel(1);
    let mut keepalive = [0_u8; LEGACY_PACKET_SIZE];
    keepalive[0] = 1;
    keepalive[1] = 10;

    surfaces.set_enabled(&surface_id.0, false);
    let result = handle_legacy_packet(
        &state,
        &surface_id,
        &is_active,
        &keepalive,
        &mut ConnectionStats::new(),
        &replies,
    );

    let status = surfaces.managed(&surface_id).expect("the device").status;
    std::fs::remove_dir_all(&home).expect("clean up the scratch directory");
    assert!(result.is_err(), "the session ends instead of initialising");
    assert!(
        queued.try_recv().is_err(),
        "nothing is sent to a retired session"
    );
    assert_eq!(status, SurfaceStatus::Disabled);
}

#[tokio::test]
async fn a_supported_deck_reported_after_an_unknown_one_takes_its_place_undialled() {
    let home = std::env::temp_dir().join(format!("launchpi-dock-{}", std::process::id()));
    let mut dock = studio_device();
    dock.model = STREAM_DECK_NETWORK_DOCK.name.to_string();
    let surfaces = Arc::new(SurfaceRegistry::from_configuration(
        vec![dock],
        vec![default_panel()],
    ));
    let parent_id = SurfaceId("stream-deck-studio-1".to_string());
    let state = AppState::scratch(surfaces.clone(), &home).await;
    let at_child_endpoint = || surfaces.managed_by_endpoint("127.0.0.1", 20004);

    register_network_dock_child(&state, &parent_id, &child_report(0xdead, 20004, ""));
    register_network_dock_child(&state, &parent_id, &child_report(0xdead, 20004, ""));
    tokio::task::yield_now().await;

    let unknown = at_child_endpoint().expect("the unknown deck is registered once");
    assert!(!unknown.has_known_model());
    assert_eq!(unknown.status, SurfaceStatus::Unavailable);
    assert_eq!(surfaces.managed_surfaces().len(), 2);
    assert_eq!(
        surfaces
            .problems()
            .iter()
            .filter(|problem| problem.kind == ConfigProblemKind::UnknownModel)
            .count(),
        1
    );

    register_network_dock_child(
        &state,
        &parent_id,
        &child_report(0x006c, 20004, "A00NA33330CRSJ"),
    );

    let child = at_child_endpoint().expect("the supported deck is registered");
    let remaining = surfaces.managed_surfaces().len();
    let problems = surfaces.problems();
    std::fs::remove_dir_all(&home).expect("clean up the scratch directory");
    assert_eq!(child.model, "Stream Deck XL");
    assert_eq!(remaining, 2, "the unknown deck is gone");
    assert!(problems
        .iter()
        .all(|problem| problem.kind != ConfigProblemKind::UnknownModel));
}

fn child_report(product_id: u16, port: u16, serial: &str) -> [u8; 512] {
    let mut payload = [0_u8; 512];
    payload[0..5].copy_from_slice(&[0x01, 0x0b, 0x7c, 0x00, 0x02]);
    payload[26..28].copy_from_slice(&ELGATO_VENDOR_ID.to_le_bytes());
    payload[28..30].copy_from_slice(&product_id.to_le_bytes());
    payload[94..94 + serial.len()].copy_from_slice(serial.as_bytes());
    payload[126..128].copy_from_slice(&port.to_le_bytes());
    payload
}
