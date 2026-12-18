use std::{
    future::Future,
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use async_hid::{AsyncHidFeatureHandle, AsyncHidRead, AsyncHidWrite, DeviceId, HidBackend};
use tokio::{
    runtime,
    sync::{oneshot, watch},
    time::sleep,
};
use tracing::{debug, info, warn};

use crate::{
    assets::AssetStore,
    drivers::streamdeck::{
        input::{self, Input},
        key_image::render_key_image,
        model::{KeyImage, StreamDeckModel},
        reports::{self, FEATURE_REPORT_SIZE},
    },
    identifiers::SurfaceId,
    state::AppState,
    surfaces::{
        command::KeyRendering,
        connection::SessionEnd,
        managed::SurfaceStatus,
        queue::{Commands, RenderQueue},
        registry::SurfaceRegistry,
    },
};

use super::hid::{is_present, open, read_identity, report_error, Endpoint, SessionError};

/// An input report is at most this long, according to Elgato's HID documentation. Reading into a
/// buffer any smaller would cut a report off.
const INPUT_REPORT_BUFFER_SIZE: usize = 512;

/// How long a session that failed on a report waits before the deck is opened again. A deck that
/// is still plugged in after a failed write is worth another try, and one every few seconds is
/// slow enough not to flood the log when it keeps failing.
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// One plugged-in deck's session, kept so an unplug can end it and a scan can tell it is alive.
pub(super) struct Running {
    pub(super) stop: oneshot::Sender<()>,
    pub(super) task: JoinHandle<()>,
}

impl Running {
    pub(super) fn spawn<F>(
        run: impl FnOnce(oneshot::Receiver<()>) -> F + Send + 'static,
    ) -> io::Result<Self>
    where
        F: Future<Output = ()>,
    {
        let (stop, stopped) = oneshot::channel();
        // hidraw writes and feature ioctls can block even when the file is nonblocking.
        let task = thread::Builder::new()
            .name("launchpi-usb".to_string())
            .spawn(
                move || match runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(runtime) => runtime.block_on(run(stopped)),
                    Err(error) => warn!(%error, "unable to start USB Stream Deck runtime"),
                },
            )?;
        Ok(Self { stop, task })
    }
}

pub(super) fn spawn_session(
    state: &AppState,
    backend: &HidBackend,
    id: &DeviceId,
) -> Option<Running> {
    let (state, backend, device) = (state.clone(), backend.clone(), id.clone());
    match Running::spawn(move |stopped| keep(state, backend, device, stopped)) {
        Ok(deck) => Some(deck),
        Err(error) => {
            warn!(hid_path = ?id, %error, "unable to start USB Stream Deck thread");
            None
        }
    }
}

/// Keeps one deck going: opens it, runs it, and opens it again after a failure that is not the
/// deck leaving.
async fn keep(
    state: AppState,
    backend: HidBackend,
    id: DeviceId,
    mut stopped: oneshot::Receiver<()>,
) {
    loop {
        let error = match open_and_serve(&state, &backend, &id, &mut stopped).await {
            Ok(()) => return,
            Err(error) => error.on_device(|| is_present(&id)),
        };
        if error.is_unplug() {
            debug!(%error, "USB Stream Deck is gone");
            return;
        }
        if !error.is_transient() {
            warn!(%error, "USB Stream Deck was not started");
            return;
        }
        warn!(
            %error,
            retry_in_seconds = RETRY_DELAY.as_secs(),
            "USB Stream Deck session failed"
        );
        tokio::select! {
            () = sleep(RETRY_DELAY) => {}
            _ = &mut stopped => return,
        }
    }
}

async fn open_and_serve(
    state: &AppState,
    backend: &HidBackend,
    id: &DeviceId,
    stopped: &mut oneshot::Receiver<()>,
) -> Result<(), SessionError> {
    let Some((model, endpoint)) = open(backend, id).await? else {
        return Ok(());
    };
    info!(
        hid_path = ?id,
        model = model.name,
        "opened USB Stream Deck"
    );
    serve(
        &state.surfaces,
        Some(&state.assets),
        model,
        endpoint,
        stopped,
        || is_present(id),
        || {
            if let Err(error) = state.persist_configuration() {
                warn!(%error, "unable to save the newly detected USB Stream Deck");
            }
        },
    )
    .await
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

    let attachment = match surfaces.attach_usb(&identity.serial_number, model) {
        Ok(attachment) => attachment,
        Err(error) => {
            tracing::error!(
                serial_number = identity.serial_number,
                %error,
                "no surface was created for the USB Stream Deck"
            );
            return Ok(());
        }
    };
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
    let (is_active, mut commands, mut brightness) = surfaces.activate(&surface_id);
    if !surfaces.update_session_status(&surface_id, &is_active, SurfaceStatus::Connecting, None) {
        surfaces.release(&surface_id, &is_active);
        return Ok(());
    }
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
        if !surfaces.update_session_status(&surface_id, &is_active, SurfaceStatus::Connected, None)
        {
            return Ok(());
        }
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

    let last_error = outcome
        .as_ref()
        .err()
        .filter(|error| !error.is_unplug())
        .map(ToString::to_string);
    if surfaces.end_session(&surface_id, &is_active, last_error) == SessionEnd::ReportedUnavailable
    {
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
            let input = input::decode_input(packet, key_count, self.model.dials);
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
                    input::record_input(self.surfaces, self.surface_id, &input);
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
        commands: &mut Commands,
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
                    while let Some(next) = commands.try_recv() {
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
