//! Frame-level transport over any byte stream.

use cad_protocol::envelope::Envelope;
use cad_protocol::framing::{Frame, FrameError, read_frame, write_frame};
use std::io::{Read, Write};

pub trait FrameReader: Send {
    fn read(&mut self) -> Result<Frame, FrameError>;
}

pub trait FrameWriter: Send {
    fn write(&mut self, envelope: &Envelope, attachments: &[&[u8]]) -> Result<(), FrameError>;
}

/// Adapter from any `Read` (the child's stdout, a pipe, a cursor).
pub struct ReadFrames<R: Read + Send>(pub R);

impl<R: Read + Send> FrameReader for ReadFrames<R> {
    fn read(&mut self) -> Result<Frame, FrameError> {
        read_frame(&mut self.0)
    }
}

/// Adapter from any `Write` (the child's stdin, a pipe).
pub struct WriteFrames<W: Write + Send>(pub W);

impl<W: Write + Send> FrameWriter for WriteFrames<W> {
    fn write(&mut self, envelope: &Envelope, attachments: &[&[u8]]) -> Result<(), FrameError> {
        write_frame(&mut self.0, envelope, attachments)
    }
}
