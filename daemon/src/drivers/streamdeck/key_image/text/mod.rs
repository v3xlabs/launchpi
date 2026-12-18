use cairo::{Context as CairoContext, Format as CairoFormat, ImageSurface};
use pango::{Alignment as PangoAlignment, EllipsizeMode, FontDescription, WrapMode};
use pangocairo::functions::{create_layout, show_layout};
use tracing::warn;

use crate::panels::rendered_state::{Anchor9, ResolvedLayer};

use super::{anchor_axes, Canvas, DESIGN_SIDE};

const KEY_TEXT_PADDING: f32 = 6.0;
const KEY_TEXT_MAX_PX: f32 = 40.0;
const KEY_TEXT_MIN_PX: f32 = 8.0;
const PANGO_SCALE: i32 = 1024;

impl Canvas {
    fn scaled_px(&self, distance: f32) -> f32 {
        distance * self.side as f32 / DESIGN_SIDE as f32
    }

    pub(super) fn text_vertical_bounds(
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

    pub(super) fn draw_text(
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
}

fn set_text_size(layout: &pango::Layout, font_family: &str, size: f64) {
    let mut description = FontDescription::from_string(font_family);
    description.set_absolute_size(size * f64::from(PANGO_SCALE));
    layout.set_font_description(Some(&description));
}

#[cfg(test)]
mod tests;
