//! Little-endian reader/writer and message framing for the C++ byte format.
//!
//! The core's output buffer is a sequence of frames: a `u32` payload length
//! followed by the payload, whose first byte is the message id
//! (upstream: `duel::generate_buffer`).

use std::fmt;

/// Error produced when decoding runs past the end of the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Truncated;

impl fmt::Display for Truncated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("buffer ended before the value was complete")
    }
}
impl std::error::Error for Truncated {}

/// Appends little-endian values to a byte vector.
#[derive(Debug, Default, Clone)]
pub struct Writer(Vec<u8>);

impl Writer {
    /// Creates an empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Writes a `u8`.
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    /// Writes a little-endian `u16`.
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    /// Writes a little-endian `i16`.
    pub fn i16(&mut self, v: i16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    /// Writes a little-endian `u64`.
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    /// Writes a little-endian `u32`.
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    /// Writes raw bytes.
    pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.0.extend_from_slice(v);
        self
    }
    /// Finishes and returns the bytes.
    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

/// Reads little-endian values from a byte slice.
#[derive(Debug, Clone)]
pub struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// Creates a reader over `data`.
    #[must_use]
    pub const fn new(data: &'a [u8]) -> Self {
        Self(data)
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Truncated> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Truncated)?;
        self.0 = rest;
        Ok(*head)
    }
    /// Reads a `u8`.
    ///
    /// # Errors
    /// [`Truncated`] if no bytes remain.
    pub fn u8(&mut self) -> Result<u8, Truncated> {
        self.take::<1>().map(|b| b[0])
    }
    /// Reads a little-endian `u16`.
    ///
    /// # Errors
    /// [`Truncated`] if fewer than two bytes remain.
    pub fn u16(&mut self) -> Result<u16, Truncated> {
        self.take().map(u16::from_le_bytes)
    }
    /// Reads a little-endian `u32`.
    ///
    /// # Errors
    /// [`Truncated`] if fewer than four bytes remain.
    pub fn u32(&mut self) -> Result<u32, Truncated> {
        self.take().map(u32::from_le_bytes)
    }
    /// Reads a little-endian `u64`.
    ///
    /// # Errors
    /// [`Truncated`] if fewer than eight bytes remain.
    pub fn u64(&mut self) -> Result<u64, Truncated> {
        self.take().map(u64::from_le_bytes)
    }
    /// Reads `n` raw bytes.
    ///
    /// # Errors
    /// [`Truncated`] if fewer than `n` bytes remain.
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], Truncated> {
        if self.0.len() < n {
            return Err(Truncated);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    /// The unread bytes.
    #[must_use]
    pub const fn rest(&self) -> &'a [u8] {
        self.0
    }
    /// True when everything has been consumed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Splits a core output buffer into message payloads.
///
/// # Errors
/// [`Truncated`] if a frame header or body is cut short.
pub fn frames(buf: &[u8]) -> Result<Vec<&[u8]>, Truncated> {
    let mut r = Reader::new(buf);
    let mut out = Vec::new();
    while !r.is_empty() {
        let len = r.u32()? as usize;
        let rest = r.rest();
        if rest.len() < len {
            return Err(Truncated);
        }
        let (body, tail) = rest.split_at(len);
        out.push(body);
        r = Reader::new(tail);
    }
    Ok(out)
}

/// Appends one framed payload to `out`.
///
/// # Panics
/// Panics if the payload is 4 GiB or larger.
/// Upstream: `duel::write_buffer`.
pub fn push_frame(out: &mut Vec<u8>, payload: &[u8]) {
    out.extend_from_slice(
        &u32::try_from(payload.len())
            .expect("frame too large")
            .to_le_bytes(),
    );
    out.extend_from_slice(payload);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_round_trip() {
        let mut w = Writer::new();
        w.u8(1).u16(0x0302).u32(0x0706_0504);
        let bytes = w.finish();
        assert_eq!(bytes, [1, 2, 3, 4, 5, 6, 7]);
        let mut r = Reader::new(&bytes);
        assert_eq!(
            (r.u8(), r.u16(), r.u32()),
            (Ok(1), Ok(0x0302), Ok(0x0706_0504))
        );
        assert_eq!(r.u8(), Err(Truncated));
    }

    #[test]
    fn framing_round_trips_and_detects_truncation() {
        let mut buf = Vec::new();
        push_frame(&mut buf, &[4, 9]);
        push_frame(&mut buf, &[1]);
        assert_eq!(frames(&buf).unwrap(), vec![&[4u8, 9][..], &[1u8][..]]);
        assert_eq!(frames(&buf[..buf.len() - 1]), Err(Truncated));
    }
}
