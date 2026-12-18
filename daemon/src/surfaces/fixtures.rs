use crate::{
    drivers::streamdeck::model::STREAM_DECK_STUDIO,
    identifiers::{ControlId, PanelId, SurfaceId},
    panels::{
        control::Control,
        dial::PanelDial,
        rendered_state::{RenderedState, RgbaColor},
        Panel, PanelLayout,
    },
    surfaces::{
        layout::SurfacePosition,
        managed::{Connection, ManagedSurface, SurfaceStatus},
        registry::SurfaceRegistry,
    },
};

pub fn registry_with_studio(panels: Vec<Panel>) -> SurfaceRegistry {
    SurfaceRegistry::from_configuration(vec![studio_device()], panels)
}

pub fn studio_device() -> ManagedSurface {
    ManagedSurface {
        surface_id: SurfaceId("stream-deck-studio-1".to_string()),
        name: STREAM_DECK_STUDIO.name.to_string(),
        connection: Connection::Network {
            host: "127.0.0.1".to_string(),
            port: crate::drivers::streamdeck::tcp::session::default_port(),
        },
        serial_number: None,
        model: STREAM_DECK_STUDIO.name.to_string(),
        layout: STREAM_DECK_STUDIO.layout,
        capabilities: STREAM_DECK_STUDIO.capabilities(),
        brightness: 100,
        is_display_off: false,
        active_panel_id: None,
        requested_panel_id: None,
        open_subpanels: Vec::new(),
        is_enabled: true,
        parent_surface_id: None,
        status: SurfaceStatus::Connecting,
        last_error: None,
    }
}

pub fn default_panel() -> Panel {
    Panel {
        panel_id: PanelId("panel-1".to_string()),
        name: "Hello".to_string(),
        layout: PanelLayout {
            columns: 16,
            rows: 2,
        },
        font_family: None,
        capabilities: STREAM_DECK_STUDIO.capabilities(),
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

fn white() -> RgbaColor {
    color(u8::MAX, u8::MAX, u8::MAX)
}

fn color(red: u8, green: u8, blue: u8) -> RgbaColor {
    RgbaColor {
        red,
        green,
        blue,
        alpha: u8::MAX,
    }
}
