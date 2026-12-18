use launchy::{mini, mini_mk3, MidiError, OutputDevice};
use midir::{MidiOutput, MidiOutputPort};

use crate::{panels::rendered_state::RgbaColor, surfaces::command::KeyRendering};

use super::{
    model::{Key, LaunchpadModel},
    session::CLIENT_NAME,
};

pub enum Output {
    MiniMk2(mini::Output),
    MiniMk3(mini_mk3::Output),
}

impl Output {
    /// Connecting puts a Mini Mk3 in Programmer mode, where every button is reported and lit by its own number.
    pub fn connect(
        model: LaunchpadModel,
        midi: MidiOutput,
        port: &MidiOutputPort,
    ) -> Result<Self, MidiError> {
        let connection = midi.connect(port, CLIENT_NAME)?;
        Ok(match model {
            LaunchpadModel::MiniMk2 => Self::MiniMk2(mini::Output::from_connection(connection)?),
            LaunchpadModel::MiniMk3 => {
                Self::MiniMk3(mini_mk3::Output::from_connection(connection)?)
            }
        })
    }

    pub fn clear(&mut self) -> Result<(), MidiError> {
        match self {
            Self::MiniMk2(output) => output.light_all(mini::Color::BLACK),
            Self::MiniMk3(output) => output.clear(),
        }
    }

    pub fn request_identity(&mut self) -> Result<(), MidiError> {
        match self {
            Self::MiniMk2(output) => output.request_device_inquiry(mini_mk3::DeviceIdQuery::Any),
            Self::MiniMk3(output) => output.request_device_inquiry(mini_mk3::DeviceIdQuery::Any),
        }
    }

    pub fn draw(&mut self, rendering: &KeyRendering) -> Result<(), MidiError> {
        match Key::from_index(rendering.key_index) {
            Some(key) => self.light(key, rendering.palette_color().as_ref()),
            None => Ok(()),
        }
    }

    fn light(&mut self, key: Key, color: Option<&RgbaColor>) -> Result<(), MidiError> {
        let (red, green, blue) = color.map_or((0, 0, 0), RgbaColor::over_black);
        match self {
            Self::MiniMk2(output) => output.light(key.button(), red_green(red, green)),
            Self::MiniMk3(output) => output.light_rgb(
                key.button(),
                mini_mk3::RgbColor::new(red >> 1, green >> 1, blue >> 1),
            ),
        }
    }

    /// Hands the device back: the Mini Mk2 dark, the Mini Mk3 in Live mode with its own lights.
    pub fn release(self) -> Result<(), MidiError> {
        match self {
            Self::MiniMk2(mut output) => output.reset(),
            Self::MiniMk3(mut output) => output.change_layout(mini_mk3::Layout::Live),
        }
    }
}

/// The Mini Mk2 has a red and a green LED per key, each lit at level 0 to 3; blue has no LED.
pub fn red_green(red: u8, green: u8) -> mini::Color {
    let level = |channel: u8| ((u16::from(channel) * 3 + 127) / 255) as u8;
    mini::Color::new(level(red), level(green))
}
