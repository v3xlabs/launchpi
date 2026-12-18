use std::time::{Duration, Instant};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::timeout,
};
use tracing::warn;

/// A stuck socket write used to hang the connection task forever, silently. Fail instead, so the
/// monitor logs it and reconnects.
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Past this, the device is not draining its socket fast enough to keep up with the render queue.
pub(super) const SLOW_WRITE_WARNING: Duration = Duration::from_millis(250);
pub(super) const LEGACY_PACKET_SIZE: usize = 512;
pub(super) const LEGACY_RESPONSE_SIZE: usize = 1024;
pub(super) const CORA_MAGIC: [u8; 4] = [0x43, 0x93, 0x8a, 0x41];
const CORA_HEADER_SIZE: usize = 16;
const MAX_CORA_PAYLOAD_SIZE: usize = 1024 * 1024;
pub(super) const CORA_ACK_NAK: u16 = 0x0200;
pub(super) const CORA_VERBATIM: u16 = 0x8000;
pub(super) const CORA_WRITE: u8 = 0x00;
pub(super) const CORA_SEND_REPORT: u8 = 0x01;
pub(super) const CORA_GET_REPORT: u8 = 0x02;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TransportMode {
    Cora,
    Legacy,
}
/// A report the read loop owes the device. The two loops own opposite halves of the socket, so the
/// reader hands its acknowledgements to the writer instead of writing them itself.
pub(super) struct OutboundReport {
    pub(super) what: &'static str,
    pub(super) bytes: Vec<u8>,
}

pub(super) struct CoraHeader {
    pub(super) flags: u16,
    pub(super) hid_operation: u8,
    pub(super) message_id: u32,
    pub(super) payload_size: usize,
}

impl CoraHeader {
    pub(super) async fn read<R: AsyncRead + Unpin>(stream: &mut R) -> Result<Self, String> {
        let mut header = [0_u8; CORA_HEADER_SIZE - CORA_MAGIC.len()];
        stream
            .read_exact(&mut header)
            .await
            .map_err(|error| error.to_string())?;
        let flags = u16::from_le_bytes([header[0], header[1]]);
        let hid_operation = header[2];
        let message_id = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let payload_size =
            u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
        if payload_size > MAX_CORA_PAYLOAD_SIZE {
            return Err(format!(
                "Cora payload of {payload_size} bytes exceeded {MAX_CORA_PAYLOAD_SIZE} (flags {flags:#06x}, operation {hid_operation:#04x}, message {message_id}) - the read stream is out of frame"
            ));
        }
        Ok(Self {
            flags,
            hid_operation,
            message_id,
            payload_size,
        })
    }

    pub(super) fn is_verbatim(&self) -> bool {
        self.flags & CORA_VERBATIM != 0
    }

    pub(super) async fn read_payload<R: AsyncRead + Unpin>(
        &self,
        stream: &mut R,
    ) -> Result<Vec<u8>, String> {
        let mut payload = vec![0_u8; self.payload_size];
        stream
            .read_exact(&mut payload)
            .await
            .map_err(|error| error.to_string())?;
        Ok(payload)
    }
}

pub(super) async fn read_legacy_packet<R: AsyncRead + Unpin>(
    stream: &mut R,
    first_bytes: [u8; 4],
) -> Result<[u8; LEGACY_PACKET_SIZE], String> {
    let mut packet = [0_u8; LEGACY_PACKET_SIZE];
    packet[..first_bytes.len()].copy_from_slice(&first_bytes);
    stream
        .read_exact(&mut packet[first_bytes.len()..])
        .await
        .map_err(|error| error.to_string())?;
    Ok(packet)
}

pub(super) async fn write_all_timed<W: AsyncWrite + Unpin>(
    stream: &mut W,
    bytes: &[u8],
    what: &str,
) -> Result<(), String> {
    let started = Instant::now();
    let result = timeout(WRITE_TIMEOUT, stream.write_all(bytes)).await;
    let elapsed = started.elapsed();

    match result {
        Ok(Ok(())) => {
            if elapsed > SLOW_WRITE_WARNING {
                warn!(
                    what,
                    bytes = bytes.len(),
                    elapsed_ms = elapsed.as_millis(),
                    "slow write to the Stream Deck"
                );
            }
            Ok(())
        }
        Ok(Err(error)) => Err(format!("{what} write failed: {error}")),
        Err(_) => Err(format!(
            "{what} write blocked for more than {}s ({} bytes)",
            WRITE_TIMEOUT.as_secs(),
            bytes.len()
        )),
    }
}
pub(super) async fn send_report<W: AsyncWrite + Unpin>(
    stream: &mut W,
    transport: TransportMode,
    report: &[u8],
) -> Result<(), String> {
    match transport {
        TransportMode::Legacy => write_all_timed(stream, report, "report").await,
        TransportMode::Cora => {
            write_cora_message(stream, CORA_VERBATIM, CORA_WRITE, 0, report).await
        }
    }
}

pub(super) fn frame_cora_message(
    flags: u16,
    hid_operation: u8,
    message_id: u32,
    payload: &[u8],
) -> Vec<u8> {
    let mut packet = Vec::with_capacity(CORA_HEADER_SIZE + payload.len());
    packet.extend_from_slice(&CORA_MAGIC);
    packet.extend_from_slice(&flags.to_le_bytes());
    packet.push(hid_operation);
    packet.push(0);
    packet.extend_from_slice(&message_id.to_le_bytes());
    packet.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    packet.extend_from_slice(payload);
    packet
}

pub(super) async fn write_cora_message<W: AsyncWrite + Unpin>(
    stream: &mut W,
    flags: u16,
    hid_operation: u8,
    message_id: u32,
    payload: &[u8],
) -> Result<(), String> {
    let packet = frame_cora_message(flags, hid_operation, message_id, payload);
    write_all_timed(stream, &packet, "Cora frame").await
}
