use std::collections::BTreeMap;

use crate::{
    panels::rendered_state::RgbaColor,
    surfaces::command::{KeyRendering, SurfaceCommand},
};

/// The device is the slow end of the pipeline: every report is a padded kilobyte and one dial spin
/// produces dozens a second. A render that has already been superseded is worthless, so only the
/// newest state per key and per dial is kept for the wire.
#[derive(Default)]
pub struct RenderQueue {
    keys: BTreeMap<u8, KeyRendering>,
    dials: BTreeMap<u8, (RgbaColor, u8)>,
}

impl RenderQueue {
    pub fn push(&mut self, command: SurfaceCommand) {
        match command {
            SurfaceCommand::RenderKey(rendering) => {
                self.keys.insert(rendering.key_index, rendering);
            }
            SurfaceCommand::RenderDialColor {
                dial_index,
                color,
                lit_segments,
            } => {
                self.dials.insert(dial_index, (color, lit_segments));
            }
        }
    }

    /// Everything waiting for the dials, by dial index, each with its colour and lit segments.
    pub fn take_dials(&mut self) -> BTreeMap<u8, (RgbaColor, u8)> {
        std::mem::take(&mut self.dials)
    }

    /// Everything waiting for the keys, in key order.
    pub fn take_keys(&mut self) -> BTreeMap<u8, KeyRendering> {
        std::mem::take(&mut self.keys)
    }
}
