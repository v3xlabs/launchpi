mod session;
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    future::Future,
    io::{self, ErrorKind},
    thread::{self, JoinHandle},
    time::Duration,
};

use async_hid::{
    DeviceEvent, DeviceFeatureHandle, DeviceId, DeviceReader, DeviceWriter, HidBackend,
};
use futures::{Stream, StreamExt};
use tokio::{runtime, sync::oneshot, time::sleep};
use tracing::{debug, info, warn};

use crate::{
    drivers::streamdeck::model::{usb_model, StreamDeckModel},
    state::AppState,
};
use session::{is_io, serve, Endpoint, SessionError};

/// How long a session that failed on a report waits before the deck is opened again. A deck that
/// is still plugged in after a failed write is worth another try, and one every few seconds is
/// slow enough not to flood the log when it keeps failing.
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// One plugged-in deck's session, kept so an unplug can end it and a scan can tell it is alive.
struct Running {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Running {
    fn spawn<F>(run: impl FnOnce(oneshot::Receiver<()>) -> F + Send + 'static) -> io::Result<Self>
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

/// Starts finding Stream Decks on USB: the ones already plugged in, and every one that comes or
/// goes from then on. Does not block, and does not fail the daemon when there is no USB HID to
/// look at, so a machine with no decks starts as it always did.
pub fn start(state: AppState) {
    tokio::spawn(watch(state));
}

async fn watch(state: AppState) {
    let backend = HidBackend::default();
    // Subscribe before enumeration so an add during enumeration cannot be missed.
    let mut events = match backend.watch() {
        Ok(events) => Some(events),
        Err(error) => {
            warn!(
                %error,
                "USB hotplug detection is unavailable, so Stream Decks are only found at startup \
                 and when one is enabled"
            );
            None
        }
    };
    let mut running = HashMap::<DeviceId, Running>::new();
    scan(&state, &backend, &mut running).await;

    loop {
        running.retain(|_, deck| !deck.task.is_finished());
        tokio::select! {
            event = next_event(&mut events) => match event {
                Some(DeviceEvent::Connected(id)) => {
                    connected(&state, &backend, &mut running, id).await;
                }
                Some(DeviceEvent::Disconnected(id)) => disconnected(&mut running, &id),
                None => {
                    warn!("USB hotplug events ended, Stream Decks are no longer detected as they come and go");
                    events = None;
                }
            },
            () = state.surfaces.usb_scan_requested() => {
                scan(&state, &backend, &mut running).await;
            }
        }
    }
}

async fn next_event<S: Stream<Item = DeviceEvent> + Unpin>(
    events: &mut Option<S>,
) -> Option<DeviceEvent> {
    match events {
        Some(events) => events.next().await,
        None => std::future::pending().await,
    }
}

/// Starts a session for every supported deck that does not have a live one. This is how decks
/// already plugged in at startup are found, and how one that was switched off and on again is
/// picked back up.
async fn scan(state: &AppState, backend: &HidBackend, running: &mut HashMap<DeviceId, Running>) {
    let devices = match backend.enumerate().await {
        Ok(devices) => devices.collect::<Vec<_>>().await,
        // No hidraw class at all, which is what a machine without a single HID device looks like.
        // Not a fault, and a deck plugged in later still arrives as an event.
        Err(error) if is_io(&error, ErrorKind::NotFound) => {
            debug!(%error, "no USB HID devices to look at");
            return;
        }
        Err(error) => {
            warn!(%error, "unable to list the USB HID devices");
            return;
        }
    };
    for device in devices {
        if usb_model(device.vendor_id, device.product_id).is_none() {
            continue;
        }
        let is_alive = running
            .get(&device.id)
            .is_some_and(|deck| !deck.task.is_finished());
        if !is_alive {
            if let Some(deck) = spawn_session(state, backend, &device.id) {
                running.insert(device.id.clone(), deck);
            }
        }
    }
}

async fn connected(
    state: &AppState,
    backend: &HidBackend,
    running: &mut HashMap<DeviceId, Running>,
    id: DeviceId,
) {
    if running
        .get(&id)
        .is_some_and(|deck| !deck.task.is_finished())
    {
        return;
    }

    let is_deck = match backend.query_devices(&id).await {
        Ok(mut devices) => {
            devices.any(|device| usb_model(device.vendor_id, device.product_id).is_some())
        }
        Err(error) => {
            debug!(%error, "unable to look at the new HID device");
            false
        }
    };
    if !is_deck {
        return;
    }
    if let Some(deck) = spawn_session(state, backend, &id) {
        running.insert(id, deck);
    }
}

fn disconnected(running: &mut HashMap<DeviceId, Running>, id: &DeviceId) {
    if let Some(deck) = running.remove(id) {
        // The task may already be over, which is the same outcome.
        let _ = deck.stop.send(());
    }
}

fn spawn_session(state: &AppState, backend: &HidBackend, id: &DeviceId) -> Option<Running> {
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

fn is_present(id: &DeviceId) -> bool {
    #[cfg(target_os = "linux")]
    if let DeviceId::DevPath(path) = id {
        return !matches!(path.try_exists(), Ok(false));
    }
    true
}

/// Opens the supported deck at this path, or finds nothing there any more.
async fn open(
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
