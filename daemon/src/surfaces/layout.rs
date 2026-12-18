use serde::{Deserialize, Serialize};

use crate::{identifiers::SurfaceId, surfaces::command::KeyRendering};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Surface {
    pub surface_id: SurfaceId,
    pub name: String,
    pub kind: SurfaceKind,
    pub layout: SurfaceLayout,
    pub controls: Vec<SurfaceControl>,
    pub capabilities: SurfaceCapabilities,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum SurfaceKind {
    StreamDeck,
    Midi,
    Keyboard,
    Launchpad,
    Custom(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum SurfaceLayout {
    Grid { columns: u16, rows: u16 },
    Freeform,
}

impl SurfaceLayout {
    /// How many keys the layout holds. A freeform surface has no key grid to index into.
    pub fn key_count(self) -> u32 {
        match self {
            Self::Grid { columns, rows } => u32::from(columns) * u32::from(rows),
            Self::Freeform => 0,
        }
    }

    pub fn black_keys(self) -> Vec<KeyRendering> {
        (0..self.key_count())
            .filter_map(|index| u8::try_from(index).ok())
            .map(|key_index| KeyRendering::black(key_index, false))
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SurfaceControl {
    pub surface_control_id: String,
    pub kind: SurfaceControlKind,
    pub position: SurfacePosition,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum SurfaceControlKind {
    Key,
    Encoder,
    Fader,
    Display,
    InputOnly,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SurfacePosition {
    pub column: u16,
    pub row: u16,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct SurfaceCapabilities {
    pub supports_color: bool,
    pub supports_images: bool,
    pub supports_text: bool,
    pub supports_brightness: bool,
    pub supports_haptics: bool,
}
