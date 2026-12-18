use super::*;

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
