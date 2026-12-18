//! The USB session driven through an in-memory HID device. The deck here is the smallest thing that
//! can stand in for hardware: reports the host writes are kept, reports the host reads are queued
//! by the test, and unplugging makes every call fail the way `/dev/hidrawN` does.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use async_hid::{AsyncHidFeatureHandle, AsyncHidRead, AsyncHidWrite, HidError, HidResult};
use tokio::{
    sync::{broadcast, oneshot, watch},
    time::timeout,
};

use super::{
    hid::{parse_firmware, parse_serial, Endpoint, SessionError},
    session::{serve, Running},
};

use crate::{
    drivers::streamdeck::{
        key_image::render_key_image,
        model::{StreamDeckModel, STREAM_DECK_MK2, STREAM_DECK_ORIGINAL_V2, STREAM_DECK_XL},
    },
    events::ServerEvent,
    identifiers::{ControlId, PanelId, SurfaceId},
    panels::{
        control::Control,
        rendered_state::{Edge, Layer, RenderedState, RgbaColor, ValueBinding},
        Panel, PanelLayout,
    },
    surfaces::{
        defaults::{default_panel, studio_capabilities},
        layout::{SurfaceLayout, SurfacePosition},
        managed::{Connection, SurfaceStatus},
        registry::SurfaceRegistry,
    },
};

const PATIENCE: Duration = Duration::from_secs(10);
const SERIAL: &str = "A00NA33330CRSJ";

/// Every report the deck has seen or has been told to say.
#[derive(Default)]
struct Wire {
    features: HashMap<u8, Vec<u8>>,
    input: VecDeque<Vec<u8>>,
    output: Vec<Vec<u8>>,
    feature_writes: Vec<Vec<u8>>,
    is_unplugged: bool,
    remove_after_presence_check: bool,
    stalled_write: Option<StalledWrite>,
}

struct StalledWrite {
    is_feature: bool,
    started: oneshot::Sender<()>,
    unplug: mpsc::Receiver<HidError>,
}

struct Shared {
    wire: Mutex<Wire>,
    changed: watch::Sender<u64>,
}

/// One HID device. The reader, the writer and the feature handle are clones of it, as they are
/// three handles on one hidraw node.
#[derive(Clone)]
struct FakeDeck(Arc<Shared>);

impl FakeDeck {
    fn new(serial: &str) -> Self {
        let mut serial_report = vec![0x06, serial.len() as u8];
        serial_report.extend_from_slice(serial.as_bytes());
        serial_report.resize(32, 0);
        let mut firmware_report = vec![0x05, 0x0c, 0xde, 0xad, 0xbe, 0xef];
        firmware_report.extend_from_slice(b"1.00.012");
        firmware_report.resize(32, 0);
        let wire = Wire {
            features: HashMap::from([(0x06, serial_report), (0x05, firmware_report)]),
            ..Wire::default()
        };
        Self(Arc::new(Shared {
            wire: Mutex::new(wire),
            changed: watch::channel(0_u64).0,
        }))
    }

    fn endpoint(&self) -> Endpoint<Self, Self, Self> {
        Endpoint {
            reader: self.clone(),
            writer: self.clone(),
            feature: self.clone(),
        }
    }

    fn change(&self, edit: impl FnOnce(&mut Wire)) {
        edit(&mut self.0.wire.lock().unwrap());
        self.0.changed.send_modify(|version| *version += 1);
    }

    fn press(&self, report: Vec<u8>) {
        self.change(|wire| wire.input.push_back(report));
    }

    fn unplug(&self) {
        self.change(|wire| wire.is_unplugged = true);
    }

    fn is_present(&self) -> bool {
        let mut wire = self.0.wire.lock().unwrap();
        let is_present = !wire.is_unplugged;
        if std::mem::take(&mut wire.remove_after_presence_check) {
            wire.is_unplugged = true;
        }
        is_present
    }

    fn stall_write(&self, is_feature: bool) -> (oneshot::Receiver<()>, mpsc::Sender<HidError>) {
        let (started, report_started) = oneshot::channel();
        let (finish, unplug) = mpsc::channel();
        self.change(|wire| {
            wire.stalled_write = Some(StalledWrite {
                is_feature,
                started,
                unplug,
            })
        });
        (report_started, finish)
    }

    fn write(&self, buf: &[u8], is_feature: bool) -> HidResult<()> {
        let mut wire = self.0.wire.lock().unwrap();
        if wire.is_unplugged {
            return Err(HidError::Disconnected);
        }
        if wire
            .stalled_write
            .as_ref()
            .is_some_and(|write| write.is_feature == is_feature)
        {
            let StalledWrite {
                started, unplug, ..
            } = wire.stalled_write.take().unwrap();
            drop(wire);
            started
                .send(())
                .expect("the test observes the stalled report");
            return Err(unplug
                .recv_timeout(PATIENCE)
                .expect("the daemon can run while HID is blocked"));
        }
        if is_feature {
            wire.feature_writes.push(buf.to_vec());
        } else {
            wire.output.push(buf.to_vec());
        }
        drop(wire);
        self.0.changed.send_modify(|version| *version += 1);
        Ok(())
    }

    fn output(&self) -> Vec<Vec<u8>> {
        self.0.wire.lock().unwrap().output.clone()
    }

    fn feature_writes(&self) -> Vec<Vec<u8>> {
        self.0.wire.lock().unwrap().feature_writes.clone()
    }

    async fn wait_for<T>(&self, mut check: impl FnMut(&Wire) -> Option<T>) -> T {
        let mut changes = self.0.changed.subscribe();
        timeout(PATIENCE, async {
            loop {
                if let Some(found) = check(&self.0.wire.lock().unwrap()) {
                    return found;
                }
                changes.changed().await.expect("the deck is still there");
            }
        })
        .await
        .expect("the deck saw what the test waits for")
    }
}

impl AsyncHidRead for FakeDeck {
    async fn read_input_report<'a>(&'a mut self, buf: &'a mut [u8]) -> HidResult<usize> {
        let mut changes = self.0.changed.subscribe();
        loop {
            {
                let mut wire = self.0.wire.lock().unwrap();
                if wire.is_unplugged {
                    return Err(HidError::Disconnected);
                }
                if let Some(report) = wire.input.pop_front() {
                    buf[..report.len()].copy_from_slice(&report);
                    return Ok(report.len());
                }
            }
            if changes.changed().await.is_err() {
                return Err(HidError::Disconnected);
            }
        }
    }
}

impl AsyncHidWrite for FakeDeck {
    async fn write_output_report<'a>(&'a mut self, buf: &'a [u8]) -> HidResult<()> {
        self.write(buf, false)
    }
}

impl AsyncHidFeatureHandle for FakeDeck {
    async fn read_feature_report<'a>(&'a mut self, buf: &'a mut [u8]) -> HidResult<usize> {
        let wire = self.0.wire.lock().unwrap();
        if wire.is_unplugged {
            return Err(HidError::Disconnected);
        }
        let answer = wire
            .features
            .get(&buf[0])
            .ok_or_else(|| HidError::message("the deck has no such feature report"))?;
        buf[..answer.len()].copy_from_slice(answer);
        Ok(answer.len())
    }

    async fn write_feature_report<'a>(&'a mut self, buf: &'a [u8]) -> HidResult<()> {
        self.write(buf, true)
    }
}

/// A session that is running against a fake deck.
struct Plugged {
    stop: oneshot::Sender<()>,
    task: oneshot::Receiver<Result<(), SessionError>>,
}

impl Plugged {
    /// Waits for the session to end by itself. The stop signal is kept alive meanwhile, because a
    /// dropped sender would end the session and hide how it really ended.
    async fn ended(self) -> Result<(), SessionError> {
        let Self { stop: _stop, task } = self;
        timeout(PATIENCE, task)
            .await
            .expect("the session ended in time")
            .expect("the session did not panic")
    }

    /// Ends the session the way the hotplug watcher does when it sees the deck go.
    async fn stopped(self) -> Result<(), SessionError> {
        let Self { stop, task } = self;
        let _ = stop.send(());
        timeout(PATIENCE, task)
            .await
            .expect("the session ended in time")
            .expect("the session did not panic")
    }
}

/// Runs the real session against `deck`. `saved` counts how often the session asked for the new
/// device to be written to the configuration.
fn plug(
    surfaces: &Arc<SurfaceRegistry>,
    model: &'static StreamDeckModel,
    deck: &FakeDeck,
    saved: &Arc<AtomicUsize>,
) -> Plugged {
    let (surfaces, endpoint, saved) = (surfaces.clone(), deck.endpoint(), saved.clone());
    let (done, task) = oneshot::channel();
    let present = deck.clone();
    let Running { stop, .. } = Running::spawn(move |mut stopped| async move {
        let result = serve(
            &surfaces,
            None,
            model,
            endpoint,
            &mut stopped,
            || present.is_present(),
            || {
                saved.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await;
        done.send(result)
            .expect("the test observes the session outcome");
    })
    .expect("the HID worker starts");
    Plugged { stop, task }
}

/// A panel for one grid with a white bar along the bottom of key 0 and every other key black, so
/// a picture on the wire says which way up it was sent.
fn bar_panel(columns: u16, rows: u16) -> Panel {
    Panel {
        panel_id: PanelId(format!("bar-{columns}x{rows}")),
        name: format!("Bar {columns}x{rows}"),
        layout: PanelLayout { columns, rows },
        font_family: None,
        capabilities: studio_capabilities(),
        controls: vec![Control {
            control_id: ControlId("bar".to_string()),
            name: "Bar".to_string(),
            position: SurfacePosition { column: 0, row: 0 },
            default_state: RenderedState {
                layers: vec![
                    Layer::Fill {
                        color: RgbaColor::opaque(0, 0, 0).into(),
                    },
                    Layer::Bar {
                        value: ValueBinding::Literal(1),
                        maximum: ValueBinding::Literal(1),
                        color: RgbaColor::opaque(255, 255, 255).into(),
                        edge: Edge::Bottom,
                        thickness: 12,
                    },
                ],
                is_pressed: false,
            },
            pressed_state: None,
            action_bindings: Vec::new(),
        }],
        dials: Vec::new(),
    }
}

fn registry(panels: Vec<Panel>) -> Arc<SurfaceRegistry> {
    let mut all = vec![default_panel()];
    all.extend(panels);
    Arc::new(SurfaceRegistry::from_configuration(Vec::new(), all))
}

async fn wait_for_event(
    events: &mut broadcast::Receiver<ServerEvent>,
    mut wanted: impl FnMut(&ServerEvent) -> bool,
) {
    timeout(PATIENCE, async {
        loop {
            match events.recv().await {
                Ok(event) if wanted(&event) => return,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("the registry went away"),
            }
        }
    })
    .await
    .expect("the event the test waits for arrived");
}

async fn wait_for_status(events: &mut broadcast::Receiver<ServerEvent>, wanted: SurfaceStatus) {
    wait_for_event(
        events,
        |event| matches!(event, ServerEvent::DeviceStatus { status, .. } if *status == wanted),
    )
    .await;
}

async fn wait_for_key(events: &mut broadcast::Receiver<ServerEvent>, key: u8, is_pressed: bool) {
    wait_for_event(events, |event| {
        matches!(
            event,
            ServerEvent::KeyState { key_index, is_pressed: pressed, .. }
                if *key_index == key && *pressed == is_pressed
        )
    })
    .await;
}

fn padded(prefix: &[u8], length: usize) -> Vec<u8> {
    let mut report = prefix.to_vec();
    report.resize(length, 0);
    report
}

/// An input report as the deck sends it: report 01, command 00, the key count, then one byte per
/// key. A real one is padded out to 512 bytes.
fn key_report(key_count: usize, held: &[usize]) -> Vec<u8> {
    let mut report = padded(&[0x01, 0x00, key_count as u8, 0x00], 512);
    for key in held {
        report[4 + key] = 1;
    }
    report
}

mod lifecycle;
mod reports;
