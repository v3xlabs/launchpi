use std::{
    error::Error,
    fmt::{self, Display, Formatter},
    io::ErrorKind,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use async_hid::{AsyncHidFeatureHandle, AsyncHidRead, AsyncHidWrite, HidError};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{debug, info, warn};

use crate::{
    assets::AssetStore,
    drivers::streamdeck::{
        key_image::render_key_image,
        model::{KeyImage, StreamDeckModel},
        queue::RenderQueue,
        reports::{self, Input, FEATURE_REPORT_SIZE},
    },
    identifiers::SurfaceId,
    surfaces::{
        command::{KeyRendering, SurfaceCommand},
        managed::SurfaceStatus,
        registry::SurfaceRegistry,
    },
};

/// `GET FEATURE 06` answers `[06, declared length, serial ASCII..]`.
const SERIAL_REPORT_ID: u8 = 0x06;
/// `GET FEATURE 05` answers `[05, 0c, checksum x4, version ASCII x8]` for the primary firmware.
const FIRMWARE_REPORT_ID: u8 = 0x05;
const FIRMWARE_VERSION_OFFSET: usize = 6;
const FIRMWARE_VERSION_LENGTH: usize = 8;
/// An input report is at most this long, according to Elgato's HID documentation. Reading into a
/// buffer any smaller would cut a report off.
const INPUT_REPORT_BUFFER_SIZE: usize = 512;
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

    async fn on_report(self, is_present: &impl Fn() -> bool) -> Self {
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

struct Identity {
    serial_number: String,
    firmware_version: Option<String>,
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

fn report_error(what: &'static str) -> impl FnOnce(HidError) -> SessionError {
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

async fn read_identity<F: AsyncHidFeatureHandle>(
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

/// Runs one deck from the moment its HID device is open until it goes away, is switched off in the
/// configuration, or is replaced by a newer session for the same serial number.
///
/// The deck is identified by the serial number it reports, never by where it is plugged in, so a
/// deck that comes back finds the surface and panel it had. `on_new_surface` runs when no stored
/// device had this serial and one was created for it, which is the caller's cue to save it.
/// `stop` ends the session from outside, and ends it quietly.
///
/// The surface status is this session's to move while it holds the surface: connecting, then
/// connected once the deck has been drawn, and unavailable when it ends on its own. A session that
/// was replaced or switched off leaves the status to whoever did that.
pub async fn serve<R, W, F>(
    surfaces: &SurfaceRegistry,
    assets: Option<&Arc<AssetStore>>,
    model: &'static StreamDeckModel,
    endpoint: Endpoint<R, W, F>,
    stop: &mut oneshot::Receiver<()>,
    is_present: impl Fn() -> bool,
    on_new_surface: impl FnOnce(),
) -> Result<(), SessionError>
where
    R: AsyncHidRead,
    W: AsyncHidWrite,
    F: AsyncHidFeatureHandle,
{
    let Endpoint {
        reader,
        writer,
        mut feature,
    } = endpoint;
    let identity = tokio::select! {
        biased;
        _ = &mut *stop => return Ok(()),
        identity = read_identity(&mut feature, &is_present) => identity?,
    };
    info!(
        serial_number = identity.serial_number,
        model = model.name,
        firmware_version = identity.firmware_version.as_deref().unwrap_or("unknown"),
        "detected USB Stream Deck"
    );

    let attachment = surfaces.attach_usb(&identity.serial_number, model);
    if attachment.is_new {
        on_new_surface();
    }
    let surface = attachment.surface;
    if !surface.is_enabled {
        info!(
            surface_id = surface.surface_id.0,
            serial_number = identity.serial_number,
            "USB Stream Deck is disabled in the configuration, leaving it alone"
        );
        return Ok(());
    }

    let surface_id = surface.surface_id;
    surfaces.update_status(&surface_id, SurfaceStatus::Connecting, None);
    let (is_active, mut commands, mut brightness) = surfaces.activate(&surface_id);
    let mut input = InputLoop {
        surfaces,
        surface_id: &surface_id,
        model,
        reader,
    };
    let mut output = OutputLoop {
        assets,
        face: model.key_face(),
        writer,
        feature,
    };

    let session = async {
        let percent = *brightness.borrow_and_update();
        output
            .start(surfaces.active_key_renderings(&surface_id), percent)
            .await?;
        if !is_active.load(Ordering::Acquire) {
            return Ok(());
        }
        surfaces.update_status(&surface_id, SurfaceStatus::Connected, None);
        info!(
            surface_id = surface_id.0,
            serial_number = identity.serial_number,
            "USB Stream Deck connected"
        );
        tokio::select! {
            result = input.run(&is_active) => result,
            result = output.run(&mut commands, &mut brightness) => result,
        }
    };
    let outcome = tokio::select! {
        biased;
        _ = &mut *stop => Ok(()),
        result = async {
            match session.await {
                Ok(()) => Ok(()),
                Err(error) => Err(error.on_report(&is_present).await),
            }
        } => result,
    };

    if surfaces.release(&surface_id, &is_active) {
        let last_error = outcome
            .as_ref()
            .err()
            .filter(|error| !error.is_unplug())
            .map(ToString::to_string);
        surfaces.update_status(&surface_id, SurfaceStatus::Unavailable, last_error);
        info!(
            surface_id = surface_id.0,
            serial_number = identity.serial_number,
            "USB Stream Deck disconnected"
        );
    }
    outcome
}

/// Reads input reports and hands each to the registry.
struct InputLoop<'a, R> {
    surfaces: &'a SurfaceRegistry,
    surface_id: &'a SurfaceId,
    model: &'static StreamDeckModel,
    reader: R,
}

impl<R: AsyncHidRead> InputLoop<'_, R> {
    /// An idle deck sends nothing, and that is not a fault: unlike the network connection there
    /// is no keepalive to miss, so this only ends when a read fails.
    async fn run(&mut self, is_active: &AtomicBool) -> Result<(), SessionError> {
        let key_count = self.model.layout.key_count() as usize;
        let mut report = [0_u8; INPUT_REPORT_BUFFER_SIZE];
        while is_active.load(Ordering::Acquire) {
            let length = self
                .reader
                .read_input_report(&mut report)
                .await
                .map_err(report_error("input report"))?;
            if !is_active.load(Ordering::Acquire) {
                return Ok(());
            }
            let packet = &report[..length.min(INPUT_REPORT_BUFFER_SIZE)];
            let input = reports::decode_input(packet, key_count, self.model.dials);
            match &input {
                Input::Unidentified => {
                    warn!(length, "input report too short to identify");
                }
                Input::Truncated { report } => {
                    warn!(report, length, "input report is too short for its type");
                }
                Input::Unhandled { report } => {
                    debug!(report, length, "unhandled Stream Deck input report");
                }
                Input::Keys(_) | Input::DialPresses(_) | Input::DialTurns(_) | Input::NfcTag(_) => {
                    reports::record_input(self.surfaces, self.surface_id, &input);
                }
            }
        }
        Ok(())
    }
}

/// Draws the deck: output reports for key images, feature reports for everything else.
struct OutputLoop<'a, W, F> {
    assets: Option<&'a Arc<AssetStore>>,
    face: KeyImage,
    writer: W,
    feature: F,
}

impl<W: AsyncHidWrite, F: AsyncHidFeatureHandle> OutputLoop<'_, W, F> {
    async fn start(
        &mut self,
        renderings: Vec<KeyRendering>,
        percent: u8,
    ) -> Result<(), SessionError> {
        self.feature
            .write_feature_report(&reports::show_logo())
            .await
            .map_err(report_error("show logo"))?;
        tokio::task::yield_now().await;
        self.set_brightness(percent).await?;
        for rendering in renderings {
            self.draw(rendering).await?;
        }
        Ok(())
    }

    async fn set_brightness(&mut self, percent: u8) -> Result<(), SessionError> {
        self.feature
            .write_feature_report(&reports::brightness(FEATURE_REPORT_SIZE, percent))
            .await
            .map_err(report_error("brightness"))
    }

    async fn draw(&mut self, rendering: KeyRendering) -> Result<(), SessionError> {
        let image =
            render_key_image(&rendering, self.face, self.assets).map_err(SessionError::Render)?;
        for page in
            reports::key_image_pages(rendering.key_index, &image).map_err(SessionError::Render)?
        {
            self.writer
                .write_output_report(&page)
                .await
                .map_err(report_error("key image"))?;
            tokio::task::yield_now().await;
        }
        Ok(())
    }

    /// Ends when the surface is deactivated, which closes both channels.
    async fn run(
        &mut self,
        commands: &mut mpsc::Receiver<SurfaceCommand>,
        brightness: &mut watch::Receiver<u8>,
    ) -> Result<(), SessionError> {
        let mut pending = RenderQueue::default();
        loop {
            tokio::select! {
                command = commands.recv() => {
                    let Some(command) = command else {
                        return Ok(());
                    };
                    pending.push(command);
                    // Everything already queued is collapsed into this one pass, so a burst of
                    // repaints costs one image per key.
                    while let Ok(next) = commands.try_recv() {
                        pending.push(next);
                    }
                    drop(pending.take_dials());
                    for (_, rendering) in pending.take_keys() {
                        self.draw(rendering).await?;
                    }
                }
                changed = brightness.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let percent = *brightness.borrow_and_update();
                    self.set_brightness(percent).await?;
                }
            }
        }
    }
}
