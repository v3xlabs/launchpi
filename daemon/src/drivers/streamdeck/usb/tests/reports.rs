use std::{fs, path::PathBuf};

use crate::config::{devices, panels};

use super::*;

struct ScratchConfig(PathBuf);

impl ScratchConfig {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("launchpi-xl-config-{}", std::process::id()));
        fs::create_dir(&path).expect("a scratch configuration directory");
        Self(path)
    }
}

impl Drop for ScratchConfig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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

    let config = ScratchConfig::new();
    let devices_path = config.0.join("devices.toml");
    let panels_path = config.0.join("panels.toml");
    devices::save(&devices_path, surfaces.managed_surfaces()).expect("store the USB XL");
    panels::save(&panels_path, surfaces.panels()).expect("store its assigned panel");
    let surfaces = Arc::new(SurfaceRegistry::from_configuration(
        devices::load(&devices_path).expect("reload devices from disk"),
        panels::load(&panels_path).expect("reload panels from disk"),
    ));
    let restored = surfaces
        .managed_by_usb_serial(SERIAL)
        .expect("the stored XL loads by serial");
    assert_eq!(restored.surface_id, xl.surface_id);
    assert_eq!(restored.active_panel_id, xl.active_panel_id);
    let mut events = surfaces.subscribe();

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
