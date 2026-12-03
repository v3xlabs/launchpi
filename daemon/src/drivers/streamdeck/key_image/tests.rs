use super::*;
use crate::{
    drivers::streamdeck::model::{STREAM_DECK_MK2, STREAM_DECK_PLUS, STREAM_DECK_XL},
    panels::rendered_state::{Layer, RenderedState},
    rendering::context::RenderContext,
    variables::VariableStore,
};

const STUDIO_KEY_IMAGE_SIZE: usize = STUDIO_KEY_IMAGE.side;

fn label(text: &str) -> ResolvedLayer {
    ResolvedLayer::Text {
        text: text.to_string(),
        color: RgbaColor::opaque(255, 255, 255),
        anchor: Anchor9::Center,
        font_family: "sans-serif".to_string(),
        font_size: None,
    }
}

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

fn top_image(scale_percent: u8) -> ResolvedLayer {
    ResolvedLayer::Image {
        image: AssetId("mdi:clock-outline".to_string()),
        fit: Fit::Contain,
        anchor: Anchor9::TopCenter,
        scale_percent,
        tint: None,
    }
}

fn rendering(layers: Vec<ResolvedLayer>) -> KeyRendering {
    KeyRendering {
        key_index: 0,
        layers,
        is_dimmed: false,
    }
}

fn decode(jpeg: &[u8]) -> image::RgbImage {
    image::load_from_memory(jpeg)
        .expect("the device is sent a jpeg")
        .to_rgb8()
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
fn a_border_paints_the_edge_and_leaves_the_centre_alone() {
    let mut canvas = Canvas::new(STUDIO_KEY_IMAGE_SIZE);
    canvas.draw_border((10, 20, 30), 4);

    let at = |x: usize, y: usize| {
        let offset = (y * STUDIO_KEY_IMAGE_SIZE + x) * 3;
        (
            canvas.pixels[offset],
            canvas.pixels[offset + 1],
            canvas.pixels[offset + 2],
        )
    };
    assert_eq!(at(0, 0), (10, 20, 30));
    assert_eq!(
        at(STUDIO_KEY_IMAGE_SIZE - 1, STUDIO_KEY_IMAGE_SIZE - 1),
        (10, 20, 30)
    );
    assert_eq!(at(3, 50), (10, 20, 30), "the frame is four pixels deep");
    assert_eq!(at(4, 50), (0, 0, 0), "and no deeper");
    assert_eq!(at(48, 48), (0, 0, 0));
}

#[test]
fn bottom_text_reserves_space_below_a_top_image() {
    let bounds = Canvas::new(STUDIO_KEY_IMAGE_SIZE)
        .text_vertical_bounds(&[top_image(40)], Anchor9::BottomCenter);

    assert_eq!(bounds, (48, STUDIO_KEY_IMAGE_SIZE));
}

#[test]
fn a_translucent_fill_darkens_what_is_underneath_rather_than_replacing_it() {
    let mut canvas = Canvas::new(STUDIO_KEY_IMAGE_SIZE);
    canvas.pixels.fill(200);
    canvas.draw_fill(&RgbaColor {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 128,
    });

    let offset = (10 * STUDIO_KEY_IMAGE_SIZE + 10) * 3;
    assert_eq!(
        &canvas.pixels[offset..offset + 3],
        &[100, 100, 100],
        "a scrim has to leave the picture visible, not replace it"
    );
}

#[test]
fn a_badge_sits_in_the_corner_its_anchor_names() {
    let canvas = Canvas::new(STUDIO_KEY_IMAGE_SIZE);
    assert_eq!(
        canvas.anchored_origin(32, Anchor9::TopStart),
        (OVERLAY_INSET, OVERLAY_INSET)
    );
    assert_eq!(
        canvas.anchored_origin(32, Anchor9::BottomEnd),
        (
            STUDIO_KEY_IMAGE_SIZE - 32 - OVERLAY_INSET,
            STUDIO_KEY_IMAGE_SIZE - 32 - OVERLAY_INSET
        )
    );
    assert_eq!(canvas.anchored_origin(32, Anchor9::Center), (32, 32));
}

#[test]
fn renders_a_jpeg_for_a_stack() {
    let image = render_key(
        &rendering(vec![
            ResolvedLayer::Fill {
                color: RgbaColor::opaque(10, 20, 30),
            },
            label("Hello"),
            ResolvedLayer::Bar {
                value: 1,
                maximum: 2,
                color: RgbaColor::opaque(255, 255, 255),
                edge: Edge::Bottom,
                thickness: 6,
            },
            ResolvedLayer::Border {
                color: RgbaColor::opaque(255, 0, 0),
                width: 2,
            },
        ]),
        None,
    )
    .expect("key rendering should encode");

    assert!(image.starts_with(&[0xff, 0xd8]));
    assert!(image.ends_with(&[0xff, 0xd9]));
}

#[test]
fn flips_xl_pixels_by_180_degrees() {
    let mut pixels = vec![1, 0, 0, 2, 0, 0, 3, 0, 0, 4, 0, 0];

    flip_pixels_180(&mut pixels, 2, 2);

    assert_eq!(pixels, vec![4, 0, 0, 3, 0, 0, 2, 0, 0, 1, 0, 0]);
}

#[test]
fn a_held_key_renders_darker_with_a_frame_that_shows_on_black() {
    let variables = VariableStore::default();
    let context = RenderContext::new(&variables);
    let pixel = |face: RgbaColor, is_pressed: bool, x: u32, y: u32| {
        let state = RenderedState {
            layers: vec![Layer::Fill { color: face.into() }],
            is_pressed: false,
        };
        let held = KeyRendering {
            key_index: 0,
            layers: context
                .resolve_states(&state, None, is_pressed, None)
                .layers,
            is_dimmed: false,
        };
        let jpeg = render_key(&held, None).expect("a key encodes");
        *decode(&jpeg).get_pixel(x, y)
    };
    let middle = u32::try_from(STUDIO_KEY_IMAGE_SIZE / 2).expect("a key is small");

    let orange = RgbaColor::opaque(200, 100, 50);
    let released = pixel(orange.clone(), false, middle, middle).0;
    let held = pixel(orange, true, middle, middle).0;
    assert!(
        held[0] < released[0] - 40 && held[1] < released[1] - 20 && held[0] > held[1] + 30,
        "a held key is darker than it was but still the same colour: {released:?} then {held:?}"
    );

    let black = RgbaColor::opaque(0, 0, 0);
    let inside = pixel(black.clone(), true, middle, middle).0;
    let edge = pixel(black, true, 1, middle).0;
    assert!(inside.iter().all(|channel| *channel < 10), "{inside:?}");
    assert!(
        edge.iter().all(|channel| *channel > 60),
        "a frame has to show on a black key, got {edge:?}"
    );
}

#[test]
fn each_model_gets_a_jpeg_as_wide_as_its_own_keys() {
    let key = rendering(vec![ResolvedLayer::Fill {
        color: RgbaColor::opaque(10, 20, 30),
    }]);

    for model in [STREAM_DECK_MK2, STREAM_DECK_XL, STREAM_DECK_PLUS] {
        let face = model.key_face();
        let jpeg = render_key_image(&key, face, None).expect("a key encodes");
        let decoded = decode(&jpeg);
        assert_eq!(
            (decoded.width() as usize, decoded.height() as usize),
            (face.side, face.side),
            "{}",
            model.name
        );
    }
}

#[test]
fn a_rotated_face_turns_the_key_half_a_revolution_and_a_plain_one_does_not() {
    // A white bar along the bottom edge on black. The Plus draws it where it was told to; the XL
    // mounts its screen upside down, so the same key reaches it with the bar along the top.
    let key = rendering(vec![ResolvedLayer::Bar {
        value: 1,
        maximum: 1,
        color: RgbaColor::opaque(255, 255, 255),
        edge: Edge::Bottom,
        thickness: 12,
    }]);
    let is_bright = |jpeg: &[u8], y_from_top: u32| {
        let side = decode(jpeg).width();
        decode(jpeg).get_pixel(side / 2, y_from_top).0[0] > 200
    };

    let plus = STREAM_DECK_PLUS.key_face();
    let plain = render_key_image(&key, plus, None).expect("a key encodes");
    assert!(is_bright(&plain, u32::try_from(plus.side).unwrap() - 3));
    assert!(!is_bright(&plain, 2));

    let xl = STREAM_DECK_XL.key_face();
    let rotated = render_key_image(&key, xl, None).expect("a key encodes");
    assert!(is_bright(&rotated, 2));
    assert!(!is_bright(&rotated, u32::try_from(xl.side).unwrap() - 3));
}

#[test]
fn distances_scale_with_the_key_so_a_label_keeps_its_place_on_every_model() {
    let studio = Canvas::new(96);
    let plus = Canvas::new(120);
    let mk2 = Canvas::new(72);

    assert_eq!(
        studio.scaled(OVERLAY_INSET),
        4,
        "the studio is the design size"
    );
    assert_eq!(plus.scaled(OVERLAY_INSET), 5);
    assert_eq!(mk2.scaled(OVERLAY_INSET), 3);
    assert_eq!(plus.anchored_origin(32, Anchor9::TopStart), (5, 5));
    assert_eq!(mk2.anchored_origin(24, Anchor9::BottomEnd), (45, 45));
    assert_eq!(
        mk2.text_vertical_bounds(&[top_image(40)], Anchor9::BottomCenter)
            .1,
        72
    );
}
