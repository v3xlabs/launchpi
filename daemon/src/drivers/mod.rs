use crate::{
    drivers::{launchpad::model::LaunchpadModel, streamdeck::model::StreamDeckModel},
    surfaces::layout::{SurfaceCapabilities, SurfaceLayout},
};

pub mod launchpad;
pub mod streamdeck;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceModel {
    StreamDeck(&'static StreamDeckModel),
    Launchpad(LaunchpadModel),
}

impl DeviceModel {
    pub fn by_name(name: &str) -> Option<Self> {
        streamdeck::model::model_by_name(name)
            .map(Self::StreamDeck)
            .or_else(|| LaunchpadModel::by_name(name).map(Self::Launchpad))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::StreamDeck(model) => model.name,
            Self::Launchpad(model) => model.name(),
        }
    }

    pub fn usb_name(self, serial_number: &str) -> String {
        match self {
            Self::StreamDeck(model) => format!("{} {serial_number}", model.name),
            Self::Launchpad(model) => model.serial_number().to_string(),
        }
    }

    pub fn layout(self) -> SurfaceLayout {
        match self {
            Self::StreamDeck(model) => model.layout,
            Self::Launchpad(model) => model.layout(),
        }
    }

    pub fn capabilities(self) -> SurfaceCapabilities {
        match self {
            Self::StreamDeck(model) => model.capabilities(),
            Self::Launchpad(model) => model.capabilities(),
        }
    }
}

impl From<&'static StreamDeckModel> for DeviceModel {
    fn from(model: &'static StreamDeckModel) -> Self {
        Self::StreamDeck(model)
    }
}

impl From<LaunchpadModel> for DeviceModel {
    fn from(model: LaunchpadModel) -> Self {
        Self::Launchpad(model)
    }
}
