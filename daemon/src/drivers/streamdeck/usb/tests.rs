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
    session::{parse_firmware, parse_serial, serve, Endpoint, SessionError},
    Running,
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

/// Reads the output reports the way a deck would, so the check does not lean on the code that
/// wrote them: every report whole, a header naming the key and the page, a payload as long as the
/// header says, and zeros after it. Gives each finished image as (key, JPEG bytes).
fn key_images(output: &[Vec<u8>]) -> Vec<(u8, Vec<u8>)> {
    let mut images = Vec::new();
    let mut current: Option<(u8, Vec<u8>, u16)> = None;
    for report in output.iter().filter(|report| report[1] == 0x07) {
        assert_eq!(report.len(), 1024, "an output report is a whole 1024 bytes");
        assert_eq!(report[0], 0x02);
        let (key, is_last) = (report[2], report[3] == 1);
        let length = usize::from(u16::from_le_bytes([report[4], report[5]]));
        let page = u16::from_le_bytes([report[6], report[7]]);
        assert!(length <= 1016, "a page holds at most 1016 bytes");
        assert!(
            report[8 + length..].iter().all(|byte| *byte == 0),
            "the page is zero padded after its payload"
        );
        let (current_key, jpeg, next_page) = current.get_or_insert((key, Vec::new(), 0));
        assert_eq!(
            (*current_key, *next_page),
            (key, page),
            "the pages of one image arrive in order"
        );
        jpeg.extend_from_slice(&report[8..8 + length]);
        *next_page += 1;
        if is_last {
            images.push((key, std::mem::take(jpeg)));
            current = None;
        } else {
            assert_eq!(length, 1016, "only the last page is short");
        }
    }
    images
}

fn decode(jpeg: &[u8]) -> image::RgbImage {
    image::load_from_memory(jpeg)
        .expect("a key image is a jpeg")
        .to_rgb8()
}

fn is_bright_at(image: &image::RgbImage, x: u32, y: u32) -> bool {
    image.get_pixel(x, y).0[0] > 200
}

#[tokio::test]
async fn a_usb_xl_session_draws_reads_dims_and_survives_a_replug() {
    let surfaces = registry(vec![bar_panel(8, 4)]);
    let mut events = surfaces.subscribe();
    let saved = Arc::new(AtomicUsize::new(0));
    let deck = FakeDeck::new(SERIAL);

    let first = plug(&surfaces, &STREAM_DECK_XL, &deck, &saved);
    wait_for_status(&mut events, SurfaceStatus::Connected).await;

    // The deck got its own surface, found by serial, on the panel that fits its 8x4 grid, and
    // nothing was invented for an address.
    let xl = surfaces
        .managed_by_usb_serial(SERIAL)
        .expect("the deck has a surface");
    assert_eq!(xl.connection, Connection::Usb);
    assert_eq!(xl.model, "Stream Deck XL");
    assert_eq!(xl.serial_number.as_deref(), Some(SERIAL));
    assert_eq!(
        xl.layout,
        SurfaceLayout::Grid {
            columns: 8,
            rows: 4
        }
    );
    assert_eq!(
        xl.active_panel_id.as_ref().map(|panel| panel.0.as_str()),
        Some("bar-8x4")
    );
    assert_eq!(
        saved.load(Ordering::SeqCst),
        1,
        "a new device is saved once"
    );

    assert_eq!(
        deck.feature_writes(),
        vec![padded(&[0x03, 0x02], 32), padded(&[0x03, 0x08, 100], 32)]
    );
    let output = deck.output();
    assert!(output
        .iter()
        .all(|report| report.len() == 1024 && report[..2] == [0x02, 0x07]));

    // All 32 keys are drawn, in order, as the exact JPEG the renderer makes for the XL's 96 px
    // key turned half a revolution.
    let drawn = key_images(&output);
    assert_eq!(
        drawn.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        (0..32).collect::<Vec<u8>>()
    );
    let renderings = surfaces.active_key_renderings(&xl.surface_id);
    for ((key, jpeg), rendering) in drawn.iter().zip(&renderings) {
        let expected =
            render_key_image(rendering, STREAM_DECK_XL.key_face(), None).expect("a key renders");
        assert_eq!(
            jpeg, &expected,
            "key {key} on the wire is the renderer's image"
        );
    }
    let key_zero = decode(&drawn[0].1);
    assert_eq!(key_zero.dimensions(), (96, 96));
    assert!(
        is_bright_at(&key_zero, 48, 2) && !is_bright_at(&key_zero, 48, 93),
        "the bar was along the bottom, so a half turn puts it along the top"
    );

    // A key report is decoded for real: the registry sees keys 0 and 5 held, key 0 repaints in
    // its pressed look, and the deck is sent that picture as another set of pages.
    deck.press(key_report(32, &[0, 5]));
    wait_for_key(&mut events, 5, true).await;
    let held: Vec<u8> = surfaces
        .inventory()
        .key_states
        .iter()
        .map(|state| state.key_index)
        .collect();
    assert!(
        held.contains(&0) && held.contains(&5),
        "held keys: {held:?}"
    );
    let repaint = deck
        .wait_for(|wire| {
            let images = key_images(&wire.output);
            (images.iter().filter(|(key, _)| *key == 0).count() == 2).then_some(images)
        })
        .await;
    let key_zero_images: Vec<_> = repaint.iter().filter(|(key, _)| *key == 0).collect();
    assert_ne!(
        key_zero_images[0].1, key_zero_images[1].1,
        "a held key is drawn differently"
    );

    // Brightness is a feature report again, never an output report.
    surfaces
        .set_brightness_for(std::slice::from_ref(&xl.surface_id), 40)
        .expect("the deck can be dimmed");
    let writes = deck
        .wait_for(|wire| (wire.feature_writes.len() == 3).then(|| wire.feature_writes.clone()))
        .await;
    assert_eq!(writes[2], padded(&[0x03, 0x08, 40], 32));
    assert!(deck.output().iter().all(|report| report.len() == 1024));

    // Unplugging fails the session's reads, and the session lets go: held keys are released,
    // the surface is unavailable but still the same device.
    deck.unplug();
    wait_for_key(&mut events, 5, false).await;
    let outcome = first.ended().await;
    assert!(
        matches!(&outcome, Err(error) if error.is_unplug()),
        "{outcome:?}"
    );
    assert!(surfaces.inventory().key_states.is_empty());
    let unplugged = surfaces
        .managed(&xl.surface_id)
        .expect("an unplugged deck is not forgotten");
    assert_eq!(unplugged.status, SurfaceStatus::Unavailable);
    assert_eq!(unplugged.last_error, None, "an unplug is not an error");

    // Plugging it back in, on a node the kernel numbered differently, finds the same surface and
    // panel, is not saved again, and starts at the brightness it was left at.
    let replugged = FakeDeck::new(SERIAL);
    let second = plug(&surfaces, &STREAM_DECK_XL, &replugged, &saved);
    wait_for_status(&mut events, SurfaceStatus::Connected).await;
    let again = surfaces
        .managed_by_usb_serial(SERIAL)
        .expect("the deck still has its surface");
    assert_eq!(again.surface_id, xl.surface_id);
    assert_eq!(again.active_panel_id, xl.active_panel_id);
    assert_eq!(
        surfaces.managed_surfaces().len(),
        2,
        "the default network deck and one USB XL, not a second XL"
    );
    assert_eq!(
        saved.load(Ordering::SeqCst),
        1,
        "a known device is not saved again"
    );
    assert_eq!(replugged.feature_writes()[1], padded(&[0x03, 0x08, 40], 32));
    assert_eq!(key_images(&replugged.output()).len(), 32);

    second
        .stopped()
        .await
        .expect("a stopped session ends cleanly");
    assert_eq!(
        surfaces.managed(&xl.surface_id).map(|deck| deck.status),
        Some(SurfaceStatus::Unavailable)
    );
}

#[tokio::test]
async fn every_usb_model_is_drawn_at_its_own_size_and_orientation() {
    let models = [&STREAM_DECK_ORIGINAL_V2, &STREAM_DECK_MK2, &STREAM_DECK_XL];
    let surfaces = registry(vec![bar_panel(5, 3), bar_panel(8, 4)]);
    let saved = Arc::new(AtomicUsize::new(0));

    for (index, model) in models.into_iter().enumerate() {
        let mut events = surfaces.subscribe();
        let deck = FakeDeck::new(&format!("SERIAL{index}"));
        let plugged = plug(&surfaces, model, &deck, &saved);
        wait_for_status(&mut events, SurfaceStatus::Connected).await;

        let drawn = key_images(&deck.output());
        let face = model.key_face();
        assert_eq!(
            drawn.len(),
            model.layout.key_count() as usize,
            "{} draws each of its keys",
            model.name
        );
        for (key, jpeg) in &drawn {
            let image = decode(jpeg);
            assert_eq!(
                image.dimensions(),
                (face.side as u32, face.side as u32),
                "{} key {key}",
                model.name
            );
        }
        let key_zero = decode(&drawn[0].1);
        let middle = face.side as u32 / 2;
        let (top, bottom) = (2, face.side as u32 - 3);
        assert_eq!(
            (
                is_bright_at(&key_zero, middle, top),
                is_bright_at(&key_zero, middle, bottom)
            ),
            if face.is_rotated {
                (true, false)
            } else {
                (false, true)
            },
            "{} bar orientation",
            model.name
        );

        plugged
            .stopped()
            .await
            .expect("a stopped session ends cleanly");
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn stalled_output_and_feature_writes_leave_the_daemon_responsive_and_unplug_cleanly() {
    for (is_feature, error, remove_after_presence_check, disconnects) in [
        (
            false,
            std::io::Error::from_raw_os_error(19).into(),
            false,
            true,
        ),
        (
            false,
            std::io::Error::from_raw_os_error(71).into(),
            true,
            true,
        ),
        (
            true,
            HidError::message("feature request failed"),
            true,
            true,
        ),
        (
            false,
            std::io::Error::from_raw_os_error(71).into(),
            false,
            false,
        ),
    ] {
        let surfaces = registry(vec![bar_panel(8, 4)]);
        let mut events = surfaces.subscribe();
        let deck = FakeDeck::new(SERIAL);
        let plugged = plug(&surfaces, &STREAM_DECK_XL, &deck, &Arc::default());
        wait_for_status(&mut events, SurfaceStatus::Connected).await;
        let id = surfaces.managed_by_usb_serial(SERIAL).unwrap().surface_id;
        let (started, unplug) = deck.stall_write(is_feature);
        if is_feature {
            surfaces
                .set_brightness_for(std::slice::from_ref(&id), 55)
                .unwrap();
        } else {
            deck.press(key_report(32, &[0]));
        }
        timeout(PATIENCE, started).await.unwrap().unwrap();
        // A separate network task gets a turn while the synchronous HID syscall is still blocked.
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        tokio::spawn(async move { tokio::net::TcpStream::connect(address).await.unwrap() });
        timeout(PATIENCE, socket.accept()).await.unwrap().unwrap();
        deck.change(|wire| wire.remove_after_presence_check = remove_after_presence_check);
        unplug.send(error).unwrap();

        let error = plugged.ended().await.unwrap_err();
        assert_eq!(error.is_unplug(), disconnects, "{error}");
        assert_eq!(error.is_transient(), !disconnects, "{error}");
        let detached = surfaces.managed(&id).unwrap();
        assert_eq!(detached.status, SurfaceStatus::Unavailable);
        assert_eq!(detached.last_error.is_none(), disconnects);
    }
}

#[tokio::test]
async fn a_replug_before_the_old_session_noticed_leaves_the_new_session_connected() {
    let surfaces = registry(vec![bar_panel(8, 4)]);
    let mut events = surfaces.subscribe();
    let saved = Arc::new(AtomicUsize::new(0));
    let old_deck = FakeDeck::new(SERIAL);
    let old = plug(&surfaces, &STREAM_DECK_XL, &old_deck, &saved);
    wait_for_status(&mut events, SurfaceStatus::Connected).await;
    let surface_id = surfaces
        .managed_by_usb_serial(SERIAL)
        .expect("the deck has a surface")
        .surface_id;

    // The same deck shows up on a new node while the old one has not failed yet.
    let new_deck = FakeDeck::new(SERIAL);
    let new = plug(&surfaces, &STREAM_DECK_XL, &new_deck, &saved);
    wait_for_status(&mut events, SurfaceStatus::Connected).await;

    old.ended()
        .await
        .expect("a session that was replaced ends cleanly");
    let after = surfaces.managed(&surface_id).expect("the surface is kept");
    assert_eq!(after.status, SurfaceStatus::Connected);
    assert_eq!(
        surfaces
            .managed_surfaces()
            .iter()
            .filter(|surface| surface.connection == Connection::Usb)
            .count(),
        1,
        "one deck is one device"
    );

    // And the new session is the one that answers: a brightness change reaches the new deck only.
    surfaces
        .set_brightness_for(std::slice::from_ref(&surface_id), 10)
        .expect("the deck can be dimmed");
    new_deck
        .wait_for(|wire| {
            wire.feature_writes
                .last()
                .filter(|report| report[..3] == [0x03, 0x08, 10])
                .map(|_| ())
        })
        .await;
    assert!(old_deck
        .feature_writes()
        .iter()
        .all(|report| report[..3] != [0x03, 0x08, 10]));
    assert_eq!(saved.load(Ordering::SeqCst), 1);

    new.stopped().await.expect("a stopped session ends cleanly");
}

#[tokio::test]
async fn two_decks_with_different_serials_are_two_devices_that_do_not_hear_each_other() {
    let surfaces = registry(vec![bar_panel(8, 4)]);
    let mut events = surfaces.subscribe();
    let saved = Arc::new(AtomicUsize::new(0));
    let (deck_a, deck_b) = (FakeDeck::new("SERIAL-A"), FakeDeck::new("SERIAL-B"));

    let a = plug(&surfaces, &STREAM_DECK_XL, &deck_a, &saved);
    wait_for_status(&mut events, SurfaceStatus::Connected).await;
    let b = plug(&surfaces, &STREAM_DECK_XL, &deck_b, &saved);
    wait_for_status(&mut events, SurfaceStatus::Connected).await;

    let surface_a = surfaces.managed_by_usb_serial("SERIAL-A").expect("deck A");
    let surface_b = surfaces.managed_by_usb_serial("SERIAL-B").expect("deck B");
    assert_ne!(surface_a.surface_id, surface_b.surface_id);
    assert_eq!(
        surface_a.model, surface_b.model,
        "the model is not identity"
    );
    assert_eq!(saved.load(Ordering::SeqCst), 2);

    // A key held on deck B is deck B's surface only.
    deck_b.press(key_report(32, &[3]));
    wait_for_key(&mut events, 3, true).await;
    let held: Vec<SurfaceId> = surfaces
        .inventory()
        .key_states
        .into_iter()
        .map(|state| state.surface_id)
        .collect();
    assert_eq!(held, vec![surface_b.surface_id.clone()]);

    for plugged in [a, b] {
        plugged
            .stopped()
            .await
            .expect("a stopped session ends cleanly");
    }
}

#[tokio::test]
async fn a_disabled_usb_device_is_recognised_but_neither_drawn_nor_started() {
    let surfaces = registry(Vec::new());
    let attached = surfaces.attach_usb(SERIAL, &STREAM_DECK_XL);
    surfaces
        .set_enabled(&attached.surface.surface_id.0, false)
        .expect("the device exists");
    let saved = Arc::new(AtomicUsize::new(0));
    let deck = FakeDeck::new(SERIAL);

    plug(&surfaces, &STREAM_DECK_XL, &deck, &saved)
        .ended()
        .await
        .expect("a disabled deck is left alone without error");

    assert!(deck.output().is_empty());
    assert!(deck.feature_writes().is_empty());
    assert_eq!(saved.load(Ordering::SeqCst), 0, "it was already known");
    assert_eq!(
        surfaces
            .managed(&attached.surface.surface_id)
            .map(|surface| surface.status),
        Some(SurfaceStatus::Disabled)
    );
}

#[tokio::test]
async fn a_deck_that_reports_no_serial_is_refused_instead_of_being_filed_under_nothing() {
    let surfaces = registry(Vec::new());
    let deck = FakeDeck::new("");

    let outcome = plug(&surfaces, &STREAM_DECK_XL, &deck, &Arc::default())
        .ended()
        .await;

    assert!(
        matches!(outcome, Err(SessionError::NoSerial)),
        "{outcome:?}"
    );
    assert_eq!(
        surfaces.managed_surfaces().len(),
        1,
        "only the default network deck exists"
    );
}

#[test]
fn serial_numbers_end_at_the_declared_length_or_the_first_nul() {
    let report = |bytes: &[u8]| padded(bytes, 32);

    assert_eq!(
        parse_serial(&report(b"\x06\x0eA00NA33330CRSJ")).as_deref(),
        Some("A00NA33330CRSJ")
    );
    assert_eq!(
        parse_serial(&report(b"\x06\x04ABCDEFGH")).as_deref(),
        Some("ABCD"),
        "the declared length cuts it short"
    );
    assert_eq!(
        parse_serial(&report(b"\x06\x0eAB\0CDEFGH")).as_deref(),
        Some("AB"),
        "a NUL cuts it short"
    );
    assert_eq!(
        parse_serial(&report(b"\x06\x00XYZ")).as_deref(),
        Some("XYZ"),
        "no declared length leaves the NUL to end it"
    );
    assert_eq!(parse_serial(&report(b"\x06\x0c")), None);
    assert_eq!(parse_serial(&report(b"\x06\x02\xc3\xa9")), None);
    assert_eq!(parse_serial(&[0x06]), None);
}

#[test]
fn the_firmware_version_is_the_eight_ascii_bytes_after_the_checksum() {
    assert_eq!(
        parse_firmware(&padded(b"\x05\x0c\x01\x02\x03\x041.00.012", 32)).as_deref(),
        Some("1.00.012")
    );
    assert_eq!(parse_firmware(&[0x05, 0x0c, 1, 2, 3, 4]), None);
}
