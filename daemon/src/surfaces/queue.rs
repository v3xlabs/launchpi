use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use tokio::sync::Notify;

use crate::{
    panels::rendered_state::RgbaColor,
    surfaces::command::{KeyRendering, SurfaceCommand},
};

/// The newest state per key and per dial: a render that has been superseded is worthless.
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

    fn pop(&mut self) -> Option<SurfaceCommand> {
        if let Some((_, rendering)) = self.keys.pop_first() {
            return Some(SurfaceCommand::RenderKey(rendering));
        }
        self.dials
            .pop_first()
            .map(
                |(dial_index, (color, lit_segments))| SurfaceCommand::RenderDialColor {
                    dial_index,
                    color,
                    lit_segments,
                },
            )
    }
}

#[derive(Default)]
pub struct CommandQueue {
    pending: Mutex<RenderQueue>,
    wake: Notify,
    is_closed: AtomicBool,
}

impl CommandQueue {
    pub fn push(&self, command: SurfaceCommand) {
        self.pending.lock().unwrap().push(command);
        self.wake.notify_one();
    }

    pub fn receiver(self: &Arc<Self>) -> Commands {
        Commands(self.clone())
    }

    pub fn close(&self) {
        self.is_closed.store(true, Ordering::Release);
        self.wake.notify_one();
    }
}

pub struct Commands(Arc<CommandQueue>);

impl Commands {
    pub async fn recv(&mut self) -> Option<SurfaceCommand> {
        loop {
            if self.0.is_closed.load(Ordering::Acquire) {
                return None;
            }
            if let Some(command) = self.try_recv() {
                return Some(command);
            }
            self.0.wake.notified().await;
        }
    }

    pub fn try_recv(&mut self) -> Option<SurfaceCommand> {
        self.0.pending.lock().unwrap().pop()
    }
}
