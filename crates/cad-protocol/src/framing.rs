//! Frame layout (all integers little-endian):
//!
//! ```text
//! u32 header_len
//! header_len bytes of UTF-8 JSON (an `Envelope`)
//! for each entry in envelope.attachments, in order: entry.len bytes
//! ```
//!
//! No magic and no checksum: the transport is an inherited pipe to a child
//! process we spawned. The sentinel line that precedes the first
//! frame is handled by `cad-kernel`, not here.

use crate::envelope::Envelope;
use std::io::{self, Read, Write};
use thiserror::Error;

/// Refuse headers larger than this, a length no message has. Most are a few
/// KB, but a drawing's lines are sent and saved in one: three views of a
/// building with their hidden lines came to 151 MB, and at 64 MB, the limit
/// before, that drawing could not be saved.
pub const MAX_HEADER_LEN: u32 = 1024 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FrameError {
    #[error("i/o: {0}")]
    Io(#[from] io::Error),
    #[error("header too large: {0} bytes")]
    HeaderTooLarge(u32),
    #[error("header is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("attachment {name} declared {declared} bytes but {actual} were read")]
    AttachmentLength {
        name: String,
        declared: u64,
        actual: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub envelope: Envelope,
    /// One buffer per `envelope.attachments()` entry, same order.
    pub attachments: Vec<Vec<u8>>,
}

impl Frame {
    pub fn new(envelope: Envelope) -> Self {
        Self {
            envelope,
            attachments: Vec::new(),
        }
    }
}

/// Serialises a frame. `attachments` must match `envelope.attachments()` in
/// count and byte length; this is checked.
pub fn encode_frame(envelope: &Envelope, attachments: &[&[u8]]) -> Result<Vec<u8>, FrameError> {
    let metas = envelope.attachments();
    assert_eq!(
        metas.len(),
        attachments.len(),
        "attachment count must match envelope metadata"
    );
    for (meta, bytes) in metas.iter().zip(attachments) {
        if meta.len != bytes.len() as u64 {
            return Err(FrameError::AttachmentLength {
                name: meta.name.clone(),
                declared: meta.len,
                actual: bytes.len(),
            });
        }
    }
    let header = serde_json::to_vec(envelope)?;
    let header_len =
        u32::try_from(header.len()).map_err(|_| FrameError::HeaderTooLarge(u32::MAX))?;
    if header_len > MAX_HEADER_LEN {
        return Err(FrameError::HeaderTooLarge(header_len));
    }
    let total = 4 + header.len() + attachments.iter().map(|a| a.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&header);
    for bytes in attachments {
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

pub fn write_frame<W: Write>(
    writer: &mut W,
    envelope: &Envelope,
    attachments: &[&[u8]],
) -> Result<(), FrameError> {
    let bytes = encode_frame(envelope, attachments)?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

/// Reads one frame. Blocks until a whole frame is available. An EOF before the
/// first byte yields `io::ErrorKind::UnexpectedEof`.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<Frame, FrameError> {
    let mut len_bytes = [0u8; 4];
    reader.read_exact(&mut len_bytes)?;
    let header_len = u32::from_le_bytes(len_bytes);
    if header_len > MAX_HEADER_LEN {
        return Err(FrameError::HeaderTooLarge(header_len));
    }
    let mut header = vec![0u8; header_len as usize];
    reader.read_exact(&mut header)?;
    let envelope: Envelope = serde_json::from_slice(&header)?;
    let mut attachments = Vec::with_capacity(envelope.attachments().len());
    for meta in envelope.attachments() {
        let mut buf = vec![0u8; meta.len as usize];
        reader.read_exact(&mut buf)?;
        attachments.push(buf);
    }
    Ok(Frame {
        envelope,
        attachments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::{AttachmentMeta, DType};
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn round_trips_with_attachments() {
        let positions: Vec<f32> = vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        let bytes: &[u8] = bytemuck::cast_slice(&positions);
        let env = Envelope::Response {
            id: 1,
            result: json!({"faces": []}),
            attachments: vec![AttachmentMeta {
                name: "positions".into(),
                dtype: DType::F32,
                shape: vec![2, 3],
                len: bytes.len() as u64,
            }],
        };
        let encoded = encode_frame(&env, &[bytes]).unwrap();
        let mut cursor = Cursor::new(encoded);
        let frame = read_frame(&mut cursor).unwrap();
        assert_eq!(frame.envelope, env);
        assert_eq!(frame.attachments.len(), 1);
        let back: Vec<f32> = bytemuck::pod_collect_to_vec(&frame.attachments[0]);
        assert_eq!(back, positions);
        assert_eq!(cursor.position() as usize, cursor.get_ref().len());
    }

    #[test]
    fn two_frames_back_to_back() {
        let a = Envelope::Request {
            id: 1,
            method: "kernel.hello".into(),
            params: json!({}),
            attachments: vec![],
        };
        let b = Envelope::Event {
            event: "log".into(),
            params: json!({"level": "info", "message": "hi"}),
            attachments: vec![],
        };
        let mut buf = Vec::new();
        write_frame(&mut buf, &a, &[]).unwrap();
        write_frame(&mut buf, &b, &[]).unwrap();
        let mut cursor = Cursor::new(buf);
        assert_eq!(read_frame(&mut cursor).unwrap().envelope, a);
        assert_eq!(read_frame(&mut cursor).unwrap().envelope, b);
        let eof = read_frame(&mut cursor).unwrap_err();
        assert!(matches!(eof, FrameError::Io(e) if e.kind() == io::ErrorKind::UnexpectedEof));
    }

    #[test]
    fn rejects_length_mismatch() {
        let env = Envelope::Response {
            id: 1,
            result: json!(null),
            attachments: vec![AttachmentMeta {
                name: "x".into(),
                dtype: DType::U8,
                shape: vec![4],
                len: 4,
            }],
        };
        let err = encode_frame(&env, &[&[1, 2, 3]]).unwrap_err();
        assert!(matches!(err, FrameError::AttachmentLength { .. }));
    }
}
