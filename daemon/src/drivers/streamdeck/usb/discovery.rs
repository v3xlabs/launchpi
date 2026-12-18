use std::{collections::HashMap, io::ErrorKind};

use async_hid::{DeviceEvent, DeviceId, HidBackend};
use futures::{Stream, StreamExt};
use tracing::{debug, warn};

use crate::{drivers::streamdeck::model::usb_model, state::AppState};

use super::{
    hid::is_io,
    session::{spawn_session, Running},
};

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
