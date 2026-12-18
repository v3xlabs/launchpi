use crate::{
    drivers::streamdeck::model::{StreamDeckModel, STREAM_DECK_STUDIO},
    identifiers::{PanelId, SurfaceId},
    panels::rendered_state::RgbaColor,
    surfaces::{
        layout::{SurfaceCapabilities, SurfaceLayout},
        managed::{Connection, ManagedSurface, SurfaceStatus},
    },
};
#[cfg(test)]
use crate::{
    identifiers::ControlId,
    panels::{
        control::Control, dial::PanelDial, rendered_state::RenderedState, Panel, PanelLayout,
    },
    surfaces::layout::SurfacePosition,
};

pub fn stream_deck_capabilities(model: &StreamDeckModel) -> SurfaceCapabilities {
    SurfaceCapabilities {
        supports_color: true,
        supports_images: true,
        supports_text: true,
        supports_brightness: model.supports_brightness,
        supports_haptics: false,
    }
}

pub fn studio_capabilities() -> SurfaceCapabilities {
    stream_deck_capabilities(&STREAM_DECK_STUDIO)
}

pub(super) fn default_device(
    devices: &[ManagedSurface],
    active_panel_id: Option<PanelId>,
) -> ManagedSurface {
    ManagedSurface {
        surface_id: SurfaceId(format!("stream-deck-studio-{}", devices.len() + 1)),
        name: "Stream Deck Studio".to_string(),
        connection: Connection::Network {
            host: "127.0.0.1".to_string(),
            port: crate::drivers::streamdeck::tcp::session::default_port(),
        },
        serial_number: None,
        model: "Stream Deck Studio".to_string(),
        layout: SurfaceLayout::Grid {
            columns: 16,
            rows: 2,
        },
        capabilities: studio_capabilities(),
        brightness: 100,
        is_display_off: false,
        requested_panel_id: active_panel_id.clone(),
        active_panel_id,
        open_subpanels: Vec::new(),
        is_enabled: true,
        parent_surface_id: None,
        status: SurfaceStatus::Connecting,
        last_error: None,
    }
}

#[cfg(test)]
pub(crate) fn default_panel() -> Panel {
    Panel {
        panel_id: PanelId("panel-1".to_string()),
        name: "Hello".to_string(),
        layout: PanelLayout {
            columns: 16,
            rows: 2,
        },
        font_family: None,
        capabilities: studio_capabilities(),
        controls: vec![Control {
            control_id: ControlId("hello".to_string()),
            name: "Hello".to_string(),
            position: SurfacePosition { column: 0, row: 0 },
            default_state: RenderedState::labelled("Hello", white(), color(0, 0, 0), false),
            pressed_state: Some(RenderedState::labelled(
                "Hello",
                white(),
                color(0, 0, 0),
                true,
            )),
            action_bindings: Vec::new(),
        }],
        dials: vec![
            PanelDial {
                index: 0,
                level: 100,
                color: color(35, 88, 165),
            },
            PanelDial {
                index: 1,
                level: 100,
                color: color(35, 88, 165),
            },
        ],
    }
}

pub(super) fn white() -> RgbaColor {
    color(u8::MAX, u8::MAX, u8::MAX)
}

pub(super) fn color(red: u8, green: u8, blue: u8) -> RgbaColor {
    RgbaColor {
        red,
        green,
        blue,
        alpha: u8::MAX,
    }
}
