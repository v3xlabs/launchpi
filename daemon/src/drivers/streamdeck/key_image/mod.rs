use std::sync::Arc;

use cairo::{Context as CairoContext, Format as CairoFormat, ImageSurface};
use jpeg_encoder::{ColorType, Encoder};
use pango::{Alignment as PangoAlignment, EllipsizeMode, FontDescription, WrapMode};
use pangocairo::functions::{create_layout, show_layout};
use tracing::warn;

use crate::{
    assets::AssetStore,
    drivers::streamdeck::model::{KeyImage, STUDIO_KEY_IMAGE},
    identifiers::AssetId,
    panels::rendered_state::{Anchor9, Edge, Fit, ResolvedLayer, RgbaColor},
    surfaces::command::KeyRendering,
};

/// Every distance below is designed on a key this many pixels wide, which is what the editor
/// preview shows. A model with another key size stretches them by `side / DESIGN_SIDE`, so a label
/// sits in the same place relative to its key whichever deck draws it.
const DESIGN_SIDE: usize = 96;
const KEY_TEXT_PADDING: f32 = 6.0;
const KEY_TEXT_MAX_PX: f32 = 40.0;
const KEY_TEXT_MIN_PX: f32 = 8.0;
const PANGO_SCALE: i32 = 1024;

/// Keeps a badge off the bezel at every anchor.
const OVERLAY_INSET: usize = 4;

/// JPEG quality of a key image. Higher spends report pages the device has to receive for detail
/// that a key this small does not show.
const JPEG_QUALITY: u8 = 85;

/// The editor preview. It always shows the Studio's key, whichever deck the panel ends up on.
pub fn render_key(
    rendering: &KeyRendering,
    assets: Option<&Arc<AssetStore>>,
) -> Result<Vec<u8>, String> {
    render_key_image(rendering, STUDIO_KEY_IMAGE, assets)
}

/// The JPEG a deck with this key face is sent for one key: square, `face.side` pixels wide, and
/// turned half a revolution when the face says its screen is mounted upside down.
pub fn render_key_image(
    rendering: &KeyRendering,
    face: KeyImage,
    assets: Option<&Arc<AssetStore>>,
) -> Result<Vec<u8>, String> {
    let mut canvas = Canvas::new(face.side);

    for layer in &rendering.layers {
        canvas.draw_layer(layer, &rendering.layers, assets);
    }

    if face.is_rotated {
        flip_pixels_180(&mut canvas.pixels, face.side, face.side);
    }

    let side = u16::try_from(face.side).map_err(|error| error.to_string())?;
    let mut encoded = Vec::new();
    Encoder::new(&mut encoded, JPEG_QUALITY)
        .encode(&canvas.pixels, side, side, ColorType::Rgb)
        .map_err(|error| error.to_string())?;

    Ok(encoded)
}

/// The alpha-weighted colour a layer paints with.
pub fn rgb(color: &RgbaColor) -> (u8, u8, u8) {
    let alpha = u16::from(color.alpha);
    (
        (u16::from(color.red) * alpha / u16::from(u8::MAX)) as u8,
        (u16::from(color.green) * alpha / u16::from(u8::MAX)) as u8,
        (u16::from(color.blue) * alpha / u16::from(u8::MAX)) as u8,
    )
}

/// One key being drawn: packed RGB, `side` pixels square.
struct Canvas {
    side: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(side: usize) -> Self {
        Self {
            side,
            pixels: vec![0_u8; side * side * 3],
        }
    }

    /// A distance designed on the 96 px key, in this canvas's pixels.
    fn scaled(&self, distance: usize) -> usize {
        (distance * self.side + DESIGN_SIDE / 2) / DESIGN_SIDE
    }

    fn scaled_px(&self, distance: f32) -> f32 {
        distance * self.side as f32 / DESIGN_SIDE as f32
    }

    /// Where a square of `size` sits for each of the nine anchors, inset from the edge so a badge
    /// never touches the bezel.
    fn anchored_origin(&self, size: usize, anchor: Anchor9) -> (usize, usize) {
        let inset = self.scaled(OVERLAY_INSET);
        let far = self.side.saturating_sub(size + inset);
        let middle = self.side.saturating_sub(size) / 2;
        let (horizontal, vertical) = anchor_axes(anchor);
        let place = |axis: u8| match axis {
            0 => inset,
            1 => middle,
            _ => far,
        };
        (place(horizontal), place(vertical))
    }

    fn draw_layer(
        &mut self,
        layer: &ResolvedLayer,
        layers: &[ResolvedLayer],
        assets: Option<&Arc<AssetStore>>,
    ) {
        match layer {
            ResolvedLayer::Fill { color } => self.draw_fill(color),
            ResolvedLayer::Image {
                image,
                fit,
                anchor,
                scale_percent,
                tint,
            } => self.draw_image(image, *fit, *anchor, *scale_percent, tint.as_ref(), assets),
            ResolvedLayer::Text {
                text,
                color,
                anchor,
                font_family,
                font_size,
            } => self.draw_text(
                text,
                rgb(color),
                *anchor,
                font_family,
                *font_size,
                self.text_vertical_bounds(layers, *anchor),
            ),
            ResolvedLayer::Bar {
                value,
                maximum,
                color,
                edge,
                thickness,
            } => self.draw_bar(*value, *maximum, rgb(color), *edge, usize::from(*thickness)),
            ResolvedLayer::Border { color, width } => {
                self.draw_border(rgb(color), usize::from(*width))
            }
        }
    }

    /// Blended rather than written, so a translucent fill over a picture is a scrim.
    fn draw_fill(&mut self, color: &RgbaColor) {
        let coverage = f32::from(color.alpha) / 255.0;
        let color = (color.red, color.green, color.blue);
        for y in 0..self.side {
            for x in 0..self.side {
                self.blend_pixel(x as i32, y as i32, color, coverage);
            }
        }
    }

    /// `Cover` crops to fill its square and is opaque; `Contain` keeps the whole picture and its
    /// transparency. A tint multiplies through, which turns a white-on-transparent glyph into a
    /// coloured one and leaves a photograph looking like a photograph.
    fn draw_image(
        &mut self,
        image: &AssetId,
        fit: Fit,
        anchor: Anchor9,
        scale_percent: u8,
        tint: Option<&RgbaColor>,
        assets: Option<&Arc<AssetStore>>,
    ) {
        let Some(store) = assets else {
            return;
        };
        let size = (self.side * usize::from(scale_percent) / 100).max(1);
        let (left, top) = self.anchored_origin(size, anchor);
        let tint = tint.map(rgb);
        let shade = |channel: u8, tint: u8| ((u16::from(channel) * u16::from(tint)) / 255) as u8;
        let recolour = |color: (u8, u8, u8)| match tint {
            Some(tint) => (
                shade(color.0, tint.0),
                shade(color.1, tint.1),
                shade(color.2, tint.2),
            ),
            None => color,
        };

        match fit {
            Fit::Cover => {
                let Some(art) = store.decoded(image, size as u32) else {
                    return;
                };
                for (x, y, pixel) in art.enumerate_pixels() {
                    self.blend_pixel(
                        (left + x as usize) as i32,
                        (top + y as usize) as i32,
                        recolour((pixel[0], pixel[1], pixel[2])),
                        1.0,
                    );
                }
            }
            Fit::Contain => {
                let Some(art) = store.decoded_rgba(image, size as u32) else {
                    return;
                };
                for (x, y, pixel) in art.enumerate_pixels() {
                    self.blend_pixel(
                        (left + x as usize) as i32,
                        (top + y as usize) as i32,
                        recolour((pixel[0], pixel[1], pixel[2])),
                        f32::from(pixel[3]) / 255.0,
                    );
                }
            }
        }
    }

    /// A bar along one edge. Horizontal bars grow from the start edge and vertical ones from the
    /// bottom, which is the direction each reads as "more" on a key.
    fn draw_bar(
        &mut self,
        value: u16,
        maximum: u16,
        color: (u8, u8, u8),
        edge: Edge,
        thickness: usize,
    ) {
        if maximum == 0 || thickness == 0 {
            return;
        }
        let side = self.side;
        let fraction = f64::from(value.min(maximum)) / f64::from(maximum);
        let filled = (fraction * side as f64).round() as usize;
        let thickness = self.scaled(thickness).min(side);

        let (columns, rows) = match edge {
            Edge::Top => (0..filled, 0..thickness),
            Edge::Bottom => (0..filled, side - thickness..side),
            Edge::Start => (0..thickness, side - filled..side),
            Edge::End => (side - thickness..side, side - filled..side),
        };
        for y in rows {
            for x in columns.clone() {
                self.set_pixel(x, y, color);
            }
        }
    }

    /// An inset frame drawn over everything else. Inset rather than outset because the key image
    /// *is* the key: there is no margin to grow into.
    fn draw_border(&mut self, color: (u8, u8, u8), width: usize) {
        let side = self.side;
        let width = self.scaled(width).min(side / 2);
        for y in 0..side {
            let is_edge_row = y < width || y >= side - width;
            for x in 0..side {
                if is_edge_row || x < width || x >= side - width {
                    self.set_pixel(x, y, color);
                }
            }
        }
    }

    fn text_vertical_bounds(
        &self,
        layers: &[ResolvedLayer],
        text_anchor: Anchor9,
    ) -> (usize, usize) {
        let (_, text_vertical) = anchor_axes(text_anchor);
        let padding = self.scaled_px(KEY_TEXT_PADDING) as usize;
        let mut top = 0;
        let mut bottom = self.side;

        for layer in layers {
            let ResolvedLayer::Image {
                anchor,
                scale_percent,
                ..
            } = layer
            else {
                continue;
            };
            let (_, image_vertical) = anchor_axes(*anchor);
            let size = (self.side * usize::from(*scale_percent) / 100).max(1);
            let (_, image_top) = self.anchored_origin(size, *anchor);

            match (text_vertical, image_vertical) {
                (2, 0) => top = top.max(image_top + size + padding),
                (0, 2) => bottom = bottom.min(image_top.saturating_sub(padding)),
                _ => {}
            }
        }

        (top.min(bottom), bottom)
    }

    fn fitted_layout(
        &self,
        context: &CairoContext,
        text: &str,
        anchor: Anchor9,
        font_family: &str,
        font_size: Option<u8>,
        (top_bound, bottom_bound): (usize, usize),
    ) -> pango::Layout {
        let padding = self.scaled_px(KEY_TEXT_PADDING);
        let layout = create_layout(context);
        let max_width = (self.side as f32 - padding * 2.0).round() as i32;
        let max_height = (bottom_bound.saturating_sub(top_bound) as f32 - padding * 2.0)
            .max(1.0)
            .round() as i32;
        layout.set_text(text);
        layout.set_width(max_width * PANGO_SCALE);
        layout.set_alignment(match anchor_axes(anchor).0 {
            0 => PangoAlignment::Left,
            1 => PangoAlignment::Center,
            _ => PangoAlignment::Right,
        });
        match font_size {
            Some(size) => {
                layout.set_wrap(WrapMode::WordChar);
                set_text_size(
                    &layout,
                    font_family,
                    f64::from(self.scaled_px(f32::from(size))),
                );
            }
            None => self.fit_text_size(&layout, font_family, max_width, max_height),
        }
        layout
    }

    fn draw_text(
        &mut self,
        text: &str,
        color: (u8, u8, u8),
        anchor: Anchor9,
        font_family: &str,
        font_size: Option<u8>,
        (top_bound, bottom_bound): (usize, usize),
    ) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }

        let side = self.side;
        let padding = self.scaled_px(KEY_TEXT_PADDING);
        let mut surface = match ImageSurface::create(CairoFormat::ARgb32, side as i32, side as i32)
        {
            Ok(surface) => surface,
            Err(error) => {
                warn!(%error, "unable to create text surface");
                return;
            }
        };
        let context = match CairoContext::new(&surface) {
            Ok(context) => context,
            Err(error) => {
                warn!(%error, "unable to create text context");
                return;
            }
        };
        let layout = self.fitted_layout(
            &context,
            text,
            anchor,
            font_family,
            font_size,
            (top_bound, bottom_bound),
        );
        let (_, logical) = layout.pixel_extents();
        let (horizontal, vertical) = anchor_axes(anchor);
        let left = match horizontal {
            0 => padding,
            1 => (side as f32 - logical.width() as f32) / 2.0,
            _ => side as f32 - padding - logical.width() as f32,
        };
        let top = match vertical {
            0 => top_bound as f32 + padding,
            1 => (top_bound as f32 + bottom_bound as f32 - logical.height() as f32) / 2.0,
            _ => bottom_bound as f32 - padding - logical.height() as f32,
        };
        context.set_source_rgb(
            f64::from(color.0) / f64::from(u8::MAX),
            f64::from(color.1) / f64::from(u8::MAX),
            f64::from(color.2) / f64::from(u8::MAX),
        );
        context.move_to(
            f64::from(left - logical.x() as f32),
            f64::from(top - logical.y() as f32),
        );
        show_layout(&context, &layout);
        drop(context);
        surface.flush();
        let stride = surface.stride() as usize;
        let Ok(data) = surface.data() else {
            return;
        };
        for y in 0..side {
            for x in 0..side {
                let offset = y * stride + x * 4;
                let alpha_byte = data[offset + 3];
                if alpha_byte == 0 {
                    continue;
                }
                let unpremultiply = |channel: u8| {
                    (u16::from(channel) * u16::from(u8::MAX) / u16::from(alpha_byte)) as u8
                };
                self.blend_pixel(
                    x as i32,
                    y as i32,
                    (
                        unpremultiply(data[offset + 2]),
                        unpremultiply(data[offset + 1]),
                        unpremultiply(data[offset]),
                    ),
                    f32::from(alpha_byte) / f32::from(u8::MAX),
                );
            }
        }
    }

    /// Leaves `layout` at the largest size where whole words fit the key. At the minimum size a
    /// word that is wider than the key breaks across lines, and text taller than the key ends in
    /// an ellipsis.
    fn fit_text_size(
        &self,
        layout: &pango::Layout,
        font_family: &str,
        max_width: i32,
        max_height: i32,
    ) {
        let largest = self.scaled_px(KEY_TEXT_MAX_PX).floor() as u8;
        let smallest = self.scaled_px(KEY_TEXT_MIN_PX).ceil() as u8;
        layout.set_wrap(WrapMode::Word);
        for size in (smallest..=largest).rev() {
            set_text_size(layout, font_family, f64::from(size));
            let (width, height) = layout.pixel_size();
            if width <= max_width && height <= max_height {
                return;
            }
        }
        layout.set_wrap(WrapMode::WordChar);
        layout.set_height(max_height * PANGO_SCALE);
        layout.set_ellipsize(EllipsizeMode::End);
        let text = layout.text();
        let shown = layout
            .lines()
            .last()
            .map_or(0, |line| (line.start_index() + line.length()) as usize);
        // Pango ellipsizes inside one paragraph and drops the paragraphs after the last shown line
        // without a mark, so the cut text gets its own ellipsis.
        if !layout.is_ellipsized() && shown < text.len() {
            layout.set_text(&format!("{}\u{2026}", text[..shown].trim_end()));
        }
    }

    fn set_pixel(&mut self, x: usize, y: usize, color: (u8, u8, u8)) {
        if x >= self.side || y >= self.side {
            return;
        }
        let offset = (y * self.side + x) * 3;
        self.pixels[offset..offset + 3].copy_from_slice(&[color.0, color.1, color.2]);
    }

    fn blend_pixel(&mut self, x: i32, y: i32, color: (u8, u8, u8), coverage: f32) {
        if x < 0 || y < 0 || x >= self.side as i32 || y >= self.side as i32 {
            return;
        }
        let coverage = coverage.clamp(0.0, 1.0);
        let offset = (y as usize * self.side + x as usize) * 3;
        let channels = [color.0, color.1, color.2];
        for (index, channel) in channels.into_iter().enumerate() {
            let background = f32::from(self.pixels[offset + index]);
            let blended = background + (f32::from(channel) - background) * coverage;
            self.pixels[offset + index] = blended.round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// An anchor as two independent axes, each 0 for the start edge, 1 for the middle and 2 for the
/// end, so placing along one axis never has to enumerate all nine.
fn anchor_axes(anchor: Anchor9) -> (u8, u8) {
    match anchor {
        Anchor9::TopStart => (0, 0),
        Anchor9::TopCenter => (1, 0),
        Anchor9::TopEnd => (2, 0),
        Anchor9::CenterStart => (0, 1),
        Anchor9::Center => (1, 1),
        Anchor9::CenterEnd => (2, 1),
        Anchor9::BottomStart => (0, 2),
        Anchor9::BottomCenter => (1, 2),
        Anchor9::BottomEnd => (2, 2),
    }
}

fn flip_pixels_180(pixels: &mut [u8], width: usize, height: usize) {
    let pixel_count = width * height;
    for pixel_index in 0..pixel_count / 2 {
        let opposite_index = pixel_count - pixel_index - 1;
        for channel in 0..3 {
            pixels.swap(pixel_index * 3 + channel, opposite_index * 3 + channel);
        }
    }
}

fn set_text_size(layout: &pango::Layout, font_family: &str, size: f64) {
    let mut description = FontDescription::from_string(font_family);
    description.set_absolute_size(size * f64::from(PANGO_SCALE));
    layout.set_font_description(Some(&description));
}

#[cfg(test)]
mod tests;
