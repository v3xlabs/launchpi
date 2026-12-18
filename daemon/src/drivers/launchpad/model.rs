use launchy::{mini::Button, InputDevice};

use crate::surfaces::layout::{SurfaceCapabilities, SurfaceLayout};

/// Every button is a key: the top row, the 8 by 8 pads and the side column.
const COLUMNS: u8 = 9;
const ROWS: u8 = 9;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LaunchpadModel {
    MiniMk2,
    MiniMk3,
}

impl LaunchpadModel {
    pub const ALL: [Self; 2] = [Self::MiniMk2, Self::MiniMk3];

    pub fn name(self) -> &'static str {
        match self {
            Self::MiniMk2 => "Launchpad Mini Mk2",
            Self::MiniMk3 => "Launchpad Mini Mk3",
        }
    }

    pub fn port_keyword(self) -> &'static str {
        match self {
            Self::MiniMk2 => launchy::mini::Input::MIDI_DEVICE_KEYWORD,
            Self::MiniMk3 => launchy::mini_mk3::Input::MIDI_DEVICE_KEYWORD,
        }
    }

    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|model| model.name() == name)
    }

    /// A Launchpad reports no serial number over MIDI, so the model name stands in for one.
    pub fn serial_number(self) -> &'static str {
        self.name()
    }

    pub fn layout(self) -> SurfaceLayout {
        SurfaceLayout::Grid {
            columns: COLUMNS.into(),
            rows: ROWS.into(),
        }
    }

    pub fn capabilities(self) -> SurfaceCapabilities {
        SurfaceCapabilities {
            supports_color: true,
            ..SurfaceCapabilities::default()
        }
    }
}

/// One key of the grid, numbered `row * 9 + column` from the top left as panels number them.
/// The top-right cell is the logo and is not a key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Key(u8);

impl Key {
    pub fn from_index(index: u8) -> Option<Self> {
        let (row, column) = (index / COLUMNS, index % COLUMNS);
        (row < ROWS && !(row == 0 && column == COLUMNS - 1)).then_some(Self(index))
    }

    pub fn from_button(button: Button) -> Option<Self> {
        match button {
            Button::ControlButton { index } if index < COLUMNS - 1 => Some(Self(index)),
            Button::GridButton { x, y } if x < COLUMNS && y < ROWS - 1 => {
                Some(Self((y + 1) * COLUMNS + x))
            }
            _ => None,
        }
    }

    pub fn index(self) -> u8 {
        self.0
    }

    pub fn button(self) -> Button {
        match (self.0 / COLUMNS, self.0 % COLUMNS) {
            (0, column) => Button::ControlButton { index: column },
            (row, column) => Button::GridButton {
                x: column,
                y: row - 1,
            },
        }
    }
}
