use tracing::info;

use crate::{
    drivers::streamdeck::model::DialPlacement, identifiers::SurfaceId,
    surfaces::registry::SurfaceRegistry,
};

/// An output report is always this long, zero padded: a key image page is exactly one.
pub const OUTPUT_REPORT_SIZE: usize = 1024;
/// A feature report is always this long, zero padded.
pub const FEATURE_REPORT_SIZE: usize = 32;
const IMAGE_REPORT_HEADER_SIZE: usize = 8;
/// What one key image page carries after its header.
const IMAGE_PAGE_PAYLOAD_SIZE: usize = OUTPUT_REPORT_SIZE - IMAGE_REPORT_HEADER_SIZE;
/// Input reports start with this report id.
const INPUT_REPORT_ID: u8 = 0x01;
/// What an input report reports on: keys, dials, NFC tags.
const KEY_INPUT: u8 = 0x00;
const DIAL_INPUT: u8 = 0x03;
const NFC_INPUT: u8 = 0x04;
const DIAL_PRESS: u8 = 0x00;
const DIAL_TURN: u8 = 0x01;

/// The pages that carry one key's JPEG to the device, each a full output report:
/// `[02, 07, key, last, len_lo, len_hi, page_lo, page_hi, payload.., zero padding]`.
pub fn key_image_pages(
    key_index: u8,
    image: &[u8],
) -> Result<impl Iterator<Item = Vec<u8>> + '_, String> {
    let page_count = image.len().div_ceil(IMAGE_PAGE_PAYLOAD_SIZE);
    u16::try_from(page_count).map_err(|_| "key image has too many pages".to_string())?;
    Ok(image
        .chunks(IMAGE_PAGE_PAYLOAD_SIZE)
        .enumerate()
        .map(move |(page, chunk)| {
            let mut report = vec![0_u8; OUTPUT_REPORT_SIZE];
            report[0] = 0x02;
            report[1] = 0x07;
            report[2] = key_index;
            report[3] = u8::from(page + 1 == page_count);
            // A page holds at most 1016 bytes and there are at most `u16::MAX` pages.
            report[4..6].copy_from_slice(&(chunk.len() as u16).to_le_bytes());
            report[6..8].copy_from_slice(&(page as u16).to_le_bytes());
            report[IMAGE_REPORT_HEADER_SIZE..IMAGE_REPORT_HEADER_SIZE + chunk.len()]
                .copy_from_slice(chunk);
            report
        }))
}

/// Ends any key image the device was part way through receiving, so the next page starts fresh.
pub fn key_stream_reset() -> Vec<u8> {
    let mut report = vec![0_u8; OUTPUT_REPORT_SIZE];
    report[0] = 0x02;
    report
}

/// Puts the boot logo back on the screen: the clean slate every connection starts from.
pub fn show_logo() -> Vec<u8> {
    let mut report = vec![0_u8; FEATURE_REPORT_SIZE];
    report[..2].copy_from_slice(&[0x03, 0x02]);
    report
}

/// Backlight level, `[03, 08, percent]`, padded to `size`. How long the report is depends on what
/// carries it: the network driver pads to what its transport wants, USB sends a feature report.
pub fn brightness(size: usize, percent: u8) -> Vec<u8> {
    let mut report = vec![0_u8; size];
    report[..3].copy_from_slice(&[0x03, 0x08, percent.min(100)]);
    report
}

/// What one input report says happened.
#[derive(Debug, Eq, PartialEq)]
pub enum Input {
    /// Whether each key is held, in key order. A report carries every key, so releases arrive here.
    Keys(Vec<bool>),
    DialPresses(Vec<(u8, bool)>),
    DialTurns(Vec<(u8, i8)>),
    NfcTag(String),
    /// Too short to say which kind of report it is.
    Unidentified,
    /// A kind this decoder reads, with fewer bytes than that kind needs.
    Truncated {
        report: u8,
    },
    /// A kind nothing here handles. The device needs no reply, so it is safe to skip.
    Unhandled {
        report: u8,
    },
}

/// Reads an input report, with its report id first. `key_count` is how many keys the model has:
/// the Neo's report also carries two touch sensors after its eight keys, and the Mk.2's carries
/// fifteen keys where the Studio's carries thirty-two. Reading any other count would record keys
/// that do not exist or miss ones that do.
pub fn decode_input(packet: &[u8], key_count: usize, dials: &[DialPlacement]) -> Input {
    if packet.len() < 2 {
        return Input::Unidentified;
    }
    if packet[0] != INPUT_REPORT_ID {
        return Input::Unhandled { report: packet[0] };
    }
    match packet[1] {
        KEY_INPUT if packet.len() >= 4 + key_count => Input::Keys(
            packet[4..4 + key_count]
                .iter()
                .map(|state| *state != 0)
                .collect(),
        ),
        // Like the key report, this carries the state of every dial, so releases arrive here too.
        DIAL_INPUT if packet.len() >= dial_report_size(dials) && packet[4] == DIAL_PRESS => {
            Input::DialPresses(
                dials
                    .iter()
                    .map(|dial| (dial.index, packet[5 + usize::from(dial.index)] != 0))
                    .collect(),
            )
        }
        DIAL_INPUT if packet.len() >= dial_report_size(dials) && packet[4] == DIAL_TURN => {
            Input::DialTurns(
                dials
                    .iter()
                    .map(|dial| (dial.index, packet[5 + usize::from(dial.index)] as i8))
                    .collect(),
            )
        }
        NFC_INPUT if packet.len() >= 4 => {
            let identifier_length = usize::from(packet[2]) + usize::from(packet[3]) * 256;
            match packet.get(4..4 + identifier_length) {
                Some(identifier) => Input::NfcTag(String::from_utf8_lossy(identifier).into_owned()),
                None => Input::Truncated { report: NFC_INPUT },
            }
        }
        // Truncated variants of reports we do handle: worth a warning, since it means either a
        // short read or a report layout that differs from what we expect.
        report @ (KEY_INPUT | DIAL_INPUT) => Input::Truncated { report },
        report => Input::Unhandled { report },
    }
}

/// Five header bytes, then one byte per dial, indexed by the dial's own wire index.
pub fn dial_report_size(dials: &[DialPlacement]) -> usize {
    5 + dials
        .iter()
        .map(|dial| usize::from(dial.index) + 1)
        .max()
        .unwrap_or(0)
}

/// Hands what the device reported to the registry: the one place a gesture from either transport
/// becomes a key press, a dial turn or a log line, exactly as the API's own input route does.
/// Reports the decoder could not use are left to the caller, which knows how to count and say so.
pub fn record_input(surfaces: &SurfaceRegistry, surface_id: &SurfaceId, input: &Input) {
    match input {
        Input::Keys(states) => {
            for (key_index, is_pressed) in (0_u8..).zip(states) {
                surfaces.record_key_state(surface_id, key_index, *is_pressed);
            }
        }
        Input::DialPresses(states) => {
            for (dial_index, is_pressed) in states {
                surfaces.record_dial_press(surface_id, *dial_index, *is_pressed);
            }
        }
        Input::DialTurns(turns) => {
            for (dial_index, detents) in turns {
                surfaces.record_dial_turn(surface_id, *dial_index, *detents);
            }
        }
        Input::NfcTag(identifier) => info!(nfc_identifier = %identifier, "Stream Deck NFC scanned"),
        Input::Unidentified | Input::Truncated { .. } | Input::Unhandled { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::streamdeck::model::{STREAM_DECK_PLUS, STREAM_DECK_STUDIO, STREAM_DECK_XL};

    #[test]
    fn a_key_image_is_cut_into_1016_byte_pages_with_the_last_one_flagged() {
        let image: Vec<u8> = (0..2100_u32).map(|index| (index % 251) as u8 + 1).collect();

        let pages: Vec<_> = key_image_pages(5, &image)
            .expect("a small image fits")
            .collect();

        assert_eq!(pages.len(), 3);
        assert!(pages.iter().all(|page| page.len() == OUTPUT_REPORT_SIZE));
        assert_eq!(&pages[0][..8], &[0x02, 0x07, 5, 0, 0xf8, 0x03, 0, 0]);
        assert_eq!(&pages[1][..8], &[0x02, 0x07, 5, 0, 0xf8, 0x03, 1, 0]);
        assert_eq!(&pages[2][..8], &[0x02, 0x07, 5, 1, 68, 0, 2, 0]);
        assert_eq!(&pages[0][8..], &image[..1016]);
        assert_eq!(&pages[2][8..76], &image[2032..]);
        assert!(
            pages[2][76..].iter().all(|byte| *byte == 0),
            "the last page is zero padded to a full report"
        );
    }

    #[test]
    fn brightness_is_three_fields_padded_to_what_the_caller_asks_for() {
        let feature = brightness(FEATURE_REPORT_SIZE, 65);
        assert_eq!(feature.len(), 32);
        assert_eq!(&feature[..4], &[0x03, 0x08, 65, 0]);

        assert_eq!(brightness(OUTPUT_REPORT_SIZE, 250)[2], 100, "capped at 100");
    }

    #[test]
    fn show_logo_and_the_key_stream_reset_have_the_lengths_of_their_report_kinds() {
        assert_eq!(show_logo().len(), 32);
        assert_eq!(&show_logo()[..3], &[0x03, 0x02, 0]);
        assert_eq!(key_stream_reset().len(), 1024);
        assert_eq!(&key_stream_reset()[..3], &[0x02, 0, 0]);
    }

    fn input_report(command: u8, payload: &[u8]) -> Vec<u8> {
        let mut report = vec![0_u8; 512];
        report[..4].copy_from_slice(&[0x01, command, payload.len() as u8, 0]);
        report[4..4 + payload.len()].copy_from_slice(payload);
        report
    }

    #[test]
    fn keys_are_read_for_exactly_the_count_the_model_has() {
        // The Neo reports eight keys and then two touch sensors in the same payload.
        let mut payload = [0_u8; 10];
        payload[2] = 1;
        payload[8] = 1;
        let neo = decode_input(&input_report(0, &payload), 8, &[]);
        assert_eq!(
            neo,
            Input::Keys(vec![false, false, true, false, false, false, false, false])
        );

        // The XL reports all thirty-two.
        let mut payload = [0_u8; 32];
        payload[31] = 1;
        let Input::Keys(xl) = decode_input(&input_report(0, &payload), 32, STREAM_DECK_XL.dials)
        else {
            panic!("an XL key report decodes as keys");
        };
        assert_eq!(xl.len(), 32);
        assert!(xl[31] && !xl[30]);
    }

    #[test]
    fn dial_reports_follow_the_models_own_dials() {
        let dials = STREAM_DECK_PLUS.dials;

        let press = input_report(3, &[DIAL_PRESS, 1, 0, 0, 1]);
        assert_eq!(
            decode_input(&press, 8, dials),
            Input::DialPresses(vec![(0, true), (1, false), (2, false), (3, true)])
        );

        let turn = input_report(3, &[DIAL_TURN, 0xff, 0, 2, 0]);
        assert_eq!(
            decode_input(&turn, 8, dials),
            Input::DialTurns(vec![(0, -1), (1, 0), (2, 2), (3, 0)])
        );
    }

    #[test]
    fn a_dial_report_is_sized_by_the_models_own_dials() {
        assert_eq!(dial_report_size(STREAM_DECK_STUDIO.dials), 7);
        assert_eq!(dial_report_size(STREAM_DECK_XL.dials), 5);
    }

    #[test]
    fn reports_that_are_short_foreign_or_unknown_say_so_instead_of_guessing() {
        assert_eq!(decode_input(&[0x01], 32, &[]), Input::Unidentified);
        assert_eq!(
            decode_input(&[0x01, 0x00, 0x20, 0x00, 1, 1], 32, &[]),
            Input::Truncated { report: 0 }
        );
        assert_eq!(
            decode_input(
                &[0x01, 0x03, 0x01, 0x00, DIAL_PRESS],
                8,
                STREAM_DECK_PLUS.dials
            ),
            Input::Truncated { report: 3 }
        );
        assert_eq!(
            decode_input(&input_report(2, &[0; 8]), 8, &[]),
            Input::Unhandled { report: 2 }
        );
        assert_eq!(
            decode_input(&[0x05, 0x00, 0x20, 0x00], 32, &[]),
            Input::Unhandled { report: 5 }
        );
    }

    #[test]
    fn an_nfc_report_carries_the_tag_it_declares() {
        let mut report = vec![0x01, 0x04, 3, 0];
        report.extend_from_slice(b"abc!");
        assert_eq!(
            decode_input(&report, 32, &[]),
            Input::NfcTag("abc".to_string())
        );
        assert_eq!(
            decode_input(&[0x01, 0x04, 9, 0, b'a'], 32, &[]),
            Input::Truncated { report: 4 }
        );
    }
}
