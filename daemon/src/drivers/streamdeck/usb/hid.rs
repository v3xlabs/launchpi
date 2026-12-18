use std::{
    error::Error,
    fmt::{self, Display, Formatter},
    io::ErrorKind,
};

use async_hid::{
    AsyncHidFeatureHandle, DeviceFeatureHandle, DeviceId, DeviceReader, DeviceWriter, HidBackend,
    HidError,
};
use tracing::warn;

use crate::drivers::streamdeck::{
    model::{usb_model, StreamDeckModel},
    reports::FEATURE_REPORT_SIZE,
};

/// `GET FEATURE 06` answers `[06, declared length, serial ASCII..]`.
const SERIAL_REPORT_ID: u8 = 0x06;
/// `GET FEATURE 05` answers `[05, 0c, checksum x4, version ASCII x8]` for the primary firmware.
const FIRMWARE_REPORT_ID: u8 = 0x05;
const FIRMWARE_VERSION_OFFSET: usize = 6;
const FIRMWARE_VERSION_LENGTH: usize = 8;

const ENODEV: i32 = 19;
const EPROTO: i32 = 71;
/// Linux can report a failed transfer before it removes the hidraw node.
const REMOVE_EVENT_GRACE: std::time::Duration = std::time::Duration::from_millis(500);

/// The three halves of one opened USB HID device. They are separate because HID keeps them
/// separate: input reports come off the reader, output reports go to the writer, and feature
/// reports are their own calls. Nothing here is a byte stream, and nothing here is framed.
pub struct Endpoint<R, W, F> {
    pub reader: R,
    pub writer: W,
    pub feature: F,
}

#[derive(Debug)]
pub enum SessionError {
    /// The device could not be opened.
    Open(HidError),
    /// A report did not go through. `what` names which one.
    Report {
        what: &'static str,
        source: HidError,
    },
    /// The serial number report held no serial, and a deck without one cannot be told apart from
    /// another of its model.
    NoSerial,
    Render(String),
}

impl SessionError {
    pub fn is_unplug(&self) -> bool {
        matches!(
            self,
            Self::Open(HidError::Disconnected | HidError::NotConnected)
                | Self::Report {
                    source: HidError::Disconnected | HidError::NotConnected,
                    ..
                }
        )
    }

    pub fn on_device(mut self, is_present: impl FnOnce() -> bool) -> Self {
        if let Self::Open(source) | Self::Report { source, .. } = &mut self {
            if (cfg!(target_os = "linux") && hid_errno(source) == Some(ENODEV)) || !is_present() {
                *source = HidError::Disconnected;
            }
        }
        self
    }

    pub(super) async fn on_report(self, is_present: &impl Fn() -> bool) -> Self {
        let error = self.on_device(is_present);
        if cfg!(target_os = "linux")
            && matches!(&error, Self::Report { source, .. }
                if matches!(source, HidError::Message(_)) || hid_errno(source) == Some(EPROTO))
        {
            // async-hid does not expose a typed errno for failed feature ioctls.
            tokio::time::sleep(REMOVE_EVENT_GRACE).await;
            return error.on_device(is_present);
        }
        error
    }

    /// A report failed on a device that is still there, which another open may get past.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Open(source) => is_io(source, ErrorKind::PermissionDenied),
            Self::Report { .. } => !self.is_unplug(),
            _ => false,
        }
    }
}

impl Display for SessionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(source) if is_io(source, ErrorKind::PermissionDenied) => write!(
                formatter,
                "unable to open the USB HID device: {source}; the service user needs read and \
                 write access to its hidraw node, which the udev rule of the NixOS module grants \
                 to the launchpi group"
            ),
            Self::Open(source) => write!(formatter, "unable to open the USB HID device: {source}"),
            Self::Report { what, source } => write!(formatter, "{what} failed: {source}"),
            Self::NoSerial => formatter.write_str(
                "the device reported no serial number, so it cannot be told apart from another deck",
            ),
            Self::Render(message) => write!(formatter, "unable to draw a key: {message}"),
        }
    }
}

impl Error for SessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Open(source) | Self::Report { source, .. } => Some(source),
            Self::NoSerial | Self::Render(_) => None,
        }
    }
}

/// Whether the error is an operating system error of this kind. async-hid wraps those in
/// `HidError::Other` instead of giving them variants of their own.
pub fn is_io(error: &HidError, kind: ErrorKind) -> bool {
    matches!(
        error,
        HidError::Other(inner)
            if inner
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io_error| io_error.kind() == kind)
    )
}

fn hid_errno(source: &HidError) -> Option<i32> {
    let HidError::Other(error) = source else {
        return None;
    };
    error.downcast_ref::<std::io::Error>()?.raw_os_error()
}

pub(super) struct Identity {
    pub(super) serial_number: String,
    pub(super) firmware_version: Option<String>,
}

/// The serial number out of a `GET FEATURE 06` answer. The string ends where the report says it
/// does or at the first NUL, whichever comes first. A zero length is treated as not declared,
/// since the NUL still ends the string.
pub fn parse_serial(report: &[u8]) -> Option<String> {
    let declared = usize::from(*report.get(1)?);
    let text = report.get(2..)?;
    let text = if declared == 0 {
        text
    } else {
        &text[..declared.min(text.len())]
    };
    ascii_before_nul(text)
}

/// The primary firmware version out of a `GET FEATURE 05` answer.
pub fn parse_firmware(report: &[u8]) -> Option<String> {
    let version = report.get(FIRMWARE_VERSION_OFFSET..)?;
    ascii_before_nul(&version[..FIRMWARE_VERSION_LENGTH.min(version.len())])
}

fn ascii_before_nul(bytes: &[u8]) -> Option<String> {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let text = &bytes[..end];
    (!text.is_empty() && text.is_ascii())
        .then(|| String::from_utf8_lossy(text).trim().to_string())
        .filter(|text| !text.is_empty())
}

pub(super) fn report_error(what: &'static str) -> impl FnOnce(HidError) -> SessionError {
    move |source| SessionError::Report { what, source }
}

async fn read_feature<F: AsyncHidFeatureHandle>(
    feature: &mut F,
    report_id: u8,
    what: &'static str,
    is_present: &impl Fn() -> bool,
) -> Result<Vec<u8>, SessionError> {
    let mut report = [0_u8; FEATURE_REPORT_SIZE];
    report[0] = report_id;
    let length = match feature.read_feature_report(&mut report).await {
        Ok(length) => length,
        Err(source) => {
            return Err(SessionError::Report { what, source }
                .on_report(is_present)
                .await)
        }
    };
    Ok(report[..length.min(FEATURE_REPORT_SIZE)].to_vec())
}

pub(super) async fn read_identity<F: AsyncHidFeatureHandle>(
    feature: &mut F,
    is_present: &impl Fn() -> bool,
) -> Result<Identity, SessionError> {
    let serial_number =
        parse_serial(&read_feature(feature, SERIAL_REPORT_ID, "serial number", is_present).await?)
            .ok_or(SessionError::NoSerial)?;
    tokio::task::yield_now().await;
    // Firmware is optional, but do not warn or attach a deck that left during the ioctl.
    let firmware_version =
        match read_feature(feature, FIRMWARE_REPORT_ID, "firmware version", is_present).await {
            Ok(report) => parse_firmware(&report),
            Err(error) => {
                if error.is_unplug() {
                    return Err(error);
                }
                warn!(%error, serial_number, "unable to read the firmware version");
                None
            }
        };
    Ok(Identity {
        serial_number,
        firmware_version,
    })
}

pub(super) fn is_present(id: &DeviceId) -> bool {
    #[cfg(target_os = "linux")]
    if let DeviceId::DevPath(path) = id {
        return !matches!(path.try_exists(), Ok(false));
    }
    true
}

/// Opens the supported deck at this path, or finds nothing there any more.
pub(super) async fn open(
    backend: &HidBackend,
    id: &DeviceId,
) -> Result<
    Option<(
        &'static StreamDeckModel,
        Endpoint<DeviceReader, DeviceWriter, DeviceFeatureHandle>,
    )>,
    SessionError,
> {
    let devices = backend
        .query_devices(id)
        .await
        .map_err(SessionError::Open)?;
    let Some((device, model)) = devices.into_iter().find_map(|device| {
        usb_model(device.vendor_id, device.product_id).map(|model| (device, model))
    }) else {
        return Ok(None);
    };
    let (reader, writer) = device.open().await.map_err(SessionError::Open)?;
    let feature = device
        .open_feature_handle()
        .await
        .map_err(SessionError::Open)?;
    Ok(Some((
        model,
        Endpoint {
            reader,
            writer,
            feature,
        },
    )))
}
