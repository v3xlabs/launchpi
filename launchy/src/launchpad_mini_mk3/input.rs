pub use crate::protocols::query::*;

use super::{Button, Layout, SleepMode};

#[derive(Debug, Eq, PartialEq, Hash, Clone)]
/// A Launchpad Mini MK3 input message
pub enum Message {
    /// A button was pressed
    Press { button: Button },
    /// A button was released
    Release { button: Button },
    /// One of the responses to a [device inquiry request](super::Output::request_device_inquiry)
    ApplicationVersion(Version),
    /// One of the responses to a [device inquiry request](super::Output::request_device_inquiry)
    BootloaderVersion(Version),
    /// The response to initialization commands to change the mode to Programmer mode
    ChangeLayout(Layout),
    /// The response to a [sleep mode request](super::Output::request_sleep_mode)
    SleepMode(SleepMode),
    /// The response to a [brigtness request](super::Output::request_brightness).
    Brightness(u8),
    /// Bytes this decoder does not know
    Unknown(Vec<u8>),
}

/// A version structure
///
/// The version is 4 bytes from 0-9.
#[derive(Debug, Eq, PartialEq, Hash, Clone)]
pub struct Version {
    pub bytes: [u8; 4],
}

/// The Launchpad Mini MK3 input connection creator.
pub struct Input;

fn decode_grid_button(btn: u8) -> Option<Button> {
    match (btn / 10, btn % 10) {
        (row @ 1..=8, column @ 1..=9) => Some(Button::GridButton {
            x: column - 1,
            y: 8 - row,
        }),
        _ => None,
    }
}

fn decode_control_button(btn: u8) -> Option<Button> {
    // The top control buttons are encoded as 91, 92, 95, 96, 97, 98, while the
    // right-side control buttons are encoded as 89, 79, 69, 59, 49, 39, 29, 19
    // (which fits in line with the grid button coordinates).
    //
    // In fact, Launchy considers the right-side control buttons as
    // grid buttons.
    match btn {
        91..=98 => Some(Button::ControlButton { index: btn - 91 }),
        19..=89 if btn % 10 == 9 => decode_grid_button(btn),
        _ => None,
    }
}

impl crate::InputDevice for Input {
    /// Device name.
    ///
    /// Here's OS MIDI device names seen in the wild:
    /// - Launchpad Mini MK3 LPMiniMK3 DAW (MacOS)
    /// - Launchpad Mini MK3 LPMiniMK3 MIDI (MacOS)
    /// - Launchpad Mini MK3:Launchpad Mini MK3 LPMiniMK3 DA 32:0 (Linux)
    /// - Launchpad Mini MK3:Launchpad Mini MK3 LPMiniMK3 MI 32:1 (Linux)
    ///
    /// On some platforms, the string is truncated, and the device with "DAW" in its name does not work.
    const MIDI_DEVICE_KEYWORD: &'static str = "Launchpad Mini MK3 LPMiniMK3 MI";
    const MIDI_CONNECTION_NAME: &'static str = "Launchy Mini Mk3 Input";
    type Message = Message;

    fn decode_message(_timestamp: u64, data: &[u8]) -> Message {
        match data {
            &[0x90, button, velocity] => match (decode_grid_button(button), velocity) {
                (Some(button), 0) => Message::Release { button },
                (Some(button), 127) => Message::Press { button },
                _ => Message::Unknown(data.to_vec()),
            },
            &[0xB0, number, velocity] => match (decode_control_button(number), velocity) {
                (Some(button), 0) => Message::Release { button },
                (Some(button), 127) => Message::Press { button },
                _ => Message::Unknown(data.to_vec()),
            },
            &[0x80, button, _] => match decode_grid_button(button) {
                Some(button) => Message::Release { button },
                None => Message::Unknown(data.to_vec()),
            },
            // Response to a Device Inquiry
            &[240, 126, _, 6, 2, 0, 32, 41, 19, 1, 0, 0, v1, v2, v3, v4, 247] => {
                Message::ApplicationVersion(Version {
                    bytes: [v1, v2, v3, v4],
                })
            }
            &[240, 126, _, 6, 2, 0, 32, 41, 19, 17, 0, 0, v1, v2, v3, v4, 247] => {
                Message::BootloaderVersion(Version {
                    bytes: [v1, v2, v3, v4],
                })
            }
            // Response to sleep mode query
            &[240, 0, 32, 41, 2, 13, 9, sleep, 247] => Message::SleepMode(match sleep {
                0 => SleepMode::Sleep,
                _ => SleepMode::Wake,
            }),
            // Response to layout command
            &[240, 0, 32, 41, 2, 13, 14, layout @ 0..=1, 247] => Message::ChangeLayout(layout.into()),
            // Response to brightness query
            &[240, 0, 32, 41, 2, 13, 8, brightness, 247] => Message::Brightness(brightness),
            _ => Message::Unknown(data.to_vec()),
        }
    }
}
