use launchy::{mini, mini_mk3, InputDevice, InputDeviceHandler, MidiError};
use midir::{MidiInput, MidiInputPort};
use tokio::sync::mpsc;

use super::model::{Key, LaunchpadModel};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyChange {
    pub key: Key,
    pub is_pressed: bool,
}

impl KeyChange {
    fn new(button: mini::Button, is_pressed: bool) -> Option<Self> {
        Key::from_button(button).map(|key| Self { key, is_pressed })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Heard {
    Key(KeyChange),
    /// A reply to the universal device inquiry.
    Identity,
}

impl Heard {
    pub fn from_mini(message: mini::Message) -> Option<Self> {
        match message {
            mini::Message::Press { button } => KeyChange::new(button, true).map(Self::Key),
            mini::Message::Release { button } => KeyChange::new(button, false).map(Self::Key),
            mini::Message::DeviceInquiry(_) => Some(Self::Identity),
            _ => None,
        }
    }

    pub fn from_mini_mk3(message: mini_mk3::Message) -> Option<Self> {
        match message {
            mini_mk3::Message::Press { button } => KeyChange::new(button, true).map(Self::Key),
            mini_mk3::Message::Release { button } => KeyChange::new(button, false).map(Self::Key),
            mini_mk3::Message::ApplicationVersion(_) | mini_mk3::Message::BootloaderVersion(_) => {
                Some(Self::Identity)
            }
            _ => None,
        }
    }
}

impl LaunchpadModel {
    pub fn listen(
        self,
        midi: MidiInput,
        port: &MidiInputPort,
        heard: mpsc::UnboundedSender<Heard>,
    ) -> Result<InputDeviceHandler, MidiError> {
        match self {
            Self::MiniMk2 => mini::Input::from_port(midi, port, move |message| {
                if let Some(message) = Heard::from_mini(message) {
                    let _ = heard.send(message);
                }
            }),
            Self::MiniMk3 => mini_mk3::Input::from_port(midi, port, move |message| {
                if let Some(message) = Heard::from_mini_mk3(message) {
                    let _ = heard.send(message);
                }
            }),
        }
    }
}
