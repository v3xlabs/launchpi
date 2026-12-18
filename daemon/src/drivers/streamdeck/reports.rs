/// An output report is always this long, zero padded: a key image page is exactly one.
pub const OUTPUT_REPORT_SIZE: usize = 1024;
/// A feature report is always this long, zero padded.
pub const FEATURE_REPORT_SIZE: usize = 32;
const IMAGE_REPORT_HEADER_SIZE: usize = 8;
/// What one key image page carries after its header.
const IMAGE_PAGE_PAYLOAD_SIZE: usize = OUTPUT_REPORT_SIZE - IMAGE_REPORT_HEADER_SIZE;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
