use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use launchy::{mini, mini_mk3, InputDevice};
use tokio::sync::{mpsc, oneshot};

use super::{
    discovery::{Endpoints, Sessions, Spawned},
    input::Heard,
    model::{Key, LaunchpadModel},
    output::red_green,
    session::Liveness,
};

#[test]
fn every_button_is_a_key_in_the_order_panels_number_them_and_the_logo_is_none() {
    let corners = [
        (mini::Button::ControlButton { index: 0 }, 0),
        (mini::Button::ControlButton { index: 7 }, 7),
        (mini::Button::GridButton { x: 0, y: 0 }, 9),
        (mini::Button::GridButton { x: 8, y: 0 }, 17),
        (mini::Button::GridButton { x: 8, y: 7 }, 80),
    ];
    for (button, index) in corners {
        assert_eq!(Key::from_button(button).map(Key::index), Some(index));
    }

    let keys = (0..=u8::MAX)
        .filter_map(Key::from_index)
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 80);
    assert!(Key::from_index(8).is_none());
    for key in keys {
        assert_eq!(Key::from_button(key.button()), Some(key));
    }
}

#[test]
fn the_mini_mk2_shows_the_nearest_red_and_green_levels_and_no_blue() {
    assert_eq!(red_green(255, 128), mini::Color::new(3, 2));
    assert_eq!(red_green(0, 0), mini::Color::new(0, 0));
}

#[test]
fn stray_midi_from_either_model_is_ignored_instead_of_ending_the_session() {
    let mini_mk3 = [
        &[0x90, 10, 127][..],
        &[0xB0, 99, 127],
        &[0x90, 11, 64],
        &[0xF8],
    ];
    for bytes in mini_mk3 {
        assert_eq!(
            Heard::from_mini_mk3(mini_mk3::Input::decode_message(0, bytes)),
            None
        );
    }
    let mini = [&[0x90, 0, 64][..], &[0xB0, 104, 1], &[0xF8]];
    for bytes in mini {
        assert_eq!(
            Heard::from_mini(mini::Input::decode_message(0, bytes)),
            None
        );
    }

    let Some(Heard::Key(press)) =
        Heard::from_mini_mk3(mini_mk3::Input::decode_message(0, &[0xB0, 19, 127]))
    else {
        panic!("the bottom side button is a key");
    };
    assert_eq!((press.key.index(), press.is_pressed), (80, true));
}

#[test]
fn a_launchpad_that_answered_and_then_went_quiet_is_gone_and_one_that_never_answered_is_not() {
    let start = Instant::now();
    let mut liveness = Liveness::default();
    assert!(!liveness.went_silent_after_answering(start + Duration::from_secs(60)));

    let reply = [
        0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x20, 0x29, 0x13, 0x01, 0x00, 0x00, 0, 1, 2, 3, 0xF7,
    ];
    assert_eq!(
        Heard::from_mini_mk3(mini_mk3::Input::decode_message(0, &reply)),
        Some(Heard::Identity)
    );
    liveness.heard(start);
    assert!(!liveness.went_silent_after_answering(start + Duration::from_secs(4)));
    assert!(liveness.went_silent_after_answering(start + Duration::from_secs(6)));
    liveness.heard(start + Duration::from_secs(6));
    assert!(!liveness.went_silent_after_answering(start + Duration::from_secs(7)));
}

#[tokio::test]
async fn a_session_whose_ports_are_replaced_is_torn_down_before_one_starts_on_the_new_ports() {
    let (events, mut seen) = mpsc::unbounded_channel();
    let mut sessions = Sessions::default();
    let listing = async |sessions: &mut Sessions, input: &str| {
        let endpoints = Endpoints {
            input: input.to_string(),
            output: format!("{input} out"),
        };
        let found = HashMap::from([(LaunchpadModel::MiniMk3, (endpoints, input.to_string()))]);
        sessions
            .reconcile(found, |_, input| {
                let events = events.clone();
                let (stop, stopped) = oneshot::channel::<()>();
                events.send(format!("started on {input}")).unwrap();
                let task = tokio::spawn(async move {
                    let _ = stopped.await;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    let _ = events.send(format!("released {input}"));
                });
                Some(Spawned { stop, task })
            })
            .await;
    };
    let mut next = async || {
        tokio::time::timeout(Duration::from_secs(1), seen.recv())
            .await
            .expect("an event")
            .expect("the channel is open")
    };

    listing(&mut sessions, "pad 32:0").await;
    assert_eq!(next().await, "started on pad 32:0");
    listing(&mut sessions, "pad 32:0").await;
    listing(&mut sessions, "pad 33:0").await;
    assert_eq!(next().await, "released pad 32:0");
    assert_eq!(next().await, "started on pad 33:0");
}
