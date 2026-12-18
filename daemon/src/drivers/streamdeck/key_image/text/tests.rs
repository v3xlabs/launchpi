use cairo::{Context as CairoContext, Format as CairoFormat, ImageSurface};

use super::{
    super::tests::{label, top_image, STUDIO_KEY_IMAGE_SIZE},
    Anchor9, Canvas, KEY_TEXT_MIN_PX, KEY_TEXT_PADDING, PANGO_SCALE,
};

fn key_text_layout(text: &str, font_size: Option<u8>) -> pango::Layout {
    key_text_layout_in(text, Anchor9::Center, font_size, (0, STUDIO_KEY_IMAGE_SIZE))
}

fn key_text_layout_in(
    text: &str,
    anchor: Anchor9,
    font_size: Option<u8>,
    bounds: (usize, usize),
) -> pango::Layout {
    let surface = ImageSurface::create(CairoFormat::ARgb32, 96, 96)
        .expect("a 96 px surface should always be created");
    let context = CairoContext::new(&surface).expect("a cairo context should be created");
    Canvas::new(STUDIO_KEY_IMAGE_SIZE).fitted_layout(
        &context,
        text,
        anchor,
        "sans-serif",
        font_size,
        bounds,
    )
}

fn text_size_px(layout: &pango::Layout) -> i32 {
    layout
        .font_description()
        .expect("a fitted layout has a font")
        .size()
        / PANGO_SCALE
}

fn ends_with_ellipsis(layout: &pango::Layout) -> bool {
    layout.is_ellipsized() || layout.text().ends_with('\u{2026}')
}

fn inner_key_size() -> i32 {
    (STUDIO_KEY_IMAGE_SIZE as f32 - KEY_TEXT_PADDING * 2.0).round() as i32
}

fn words_split_across_lines<'text>(layout: &pango::Layout, text: &'text str) -> Vec<&'text str> {
    let lines: Vec<(i32, i32)> = layout
        .lines()
        .iter()
        .map(|line| (line.start_index(), line.start_index() + line.length()))
        .collect();
    text.split_whitespace()
        .filter(|word| {
            let start = (word.as_ptr() as usize - text.as_ptr() as usize) as i32;
            let end = start + word.len() as i32;
            !lines
                .iter()
                .any(|&(line_start, line_end)| line_start <= start && end <= line_end)
        })
        .collect()
}

#[test]
fn auto_sized_labels_keep_words_whole_inside_the_key() {
    for text in [
        "Livingroom Plain",
        "Skadis LED Strip A Light",
        "Dining Light 1 Light\non",
        "one two three",
    ] {
        let layout = key_text_layout(text, None);
        let (width, height) = layout.pixel_size();

        assert_eq!(words_split_across_lines(&layout, text), Vec::<&str>::new());
        assert!(width <= inner_key_size(), "{text:?} is {width} px wide");
        assert!(height <= inner_key_size(), "{text:?} is {height} px tall");
        assert!(
            !ends_with_ellipsis(&layout),
            "{text:?} fits and needs no ellipsis"
        );
    }
}

#[test]
fn a_word_wider_than_the_key_breaks_only_at_the_minimum_size() {
    let layout = key_text_layout("Supercalifragilisticexpialidocious", None);

    assert_eq!(text_size_px(&layout), KEY_TEXT_MIN_PX as i32);
    assert!(layout.pixel_size().0 <= inner_key_size());
    assert!(layout.line_count() > 1);
}

#[test]
fn text_that_does_not_fit_at_the_minimum_size_ends_with_an_ellipsis() {
    let text = "the quick brown fox jumps over the lazy dog ".repeat(12);
    let layout = key_text_layout(text.trim(), None);

    assert_eq!(text_size_px(&layout), KEY_TEXT_MIN_PX as i32);
    assert!(ends_with_ellipsis(&layout));
    assert!(layout.pixel_size().1 <= inner_key_size());
}

#[test]
fn a_label_below_an_icon_that_loses_its_last_line_ends_with_an_ellipsis() {
    let icon_and_label = [top_image(50), label("")];
    let bounds = Canvas::new(STUDIO_KEY_IMAGE_SIZE)
        .text_vertical_bounds(&icon_and_label, Anchor9::BottomCenter);
    let layout = key_text_layout_in(
        "Skadis LED Strip A Light\non",
        Anchor9::BottomCenter,
        None,
        bounds,
    );

    assert!(ends_with_ellipsis(&layout));
    assert!(layout.pixel_size().1 <= (bounds.1 - bounds.0) as i32 - 2 * KEY_TEXT_PADDING as i32);
}

#[test]
fn an_explicit_font_size_is_not_searched() {
    let layout = key_text_layout("Livingroom Plain", Some(30));

    assert_eq!(text_size_px(&layout), 30);
}

#[test]
fn bottom_text_reserves_space_below_a_top_image() {
    let bounds = Canvas::new(STUDIO_KEY_IMAGE_SIZE)
        .text_vertical_bounds(&[top_image(40)], Anchor9::BottomCenter);

    assert_eq!(bounds, (48, STUDIO_KEY_IMAGE_SIZE));
}
