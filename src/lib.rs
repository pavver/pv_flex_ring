//! A ring of byte lines of different lengths, in a fixed space.
//!
//! [`FlexRing`] holds lines one after another in `BYTES` bytes, oldest
//! first. A new line takes the room of the oldest ones when it does not fit,
//! or when `LINES` lines are already held. Nothing is allocated: the whole
//! ring is one value, so it can live in a `static` and its size is known
//! when the program is built.
//!
//! Each line gets an [`Id`] that grows by one per line. A reader keeps the
//! id of the last line it handled and goes on with [`FlexRing::after`]; once
//! the lines are handled for good (sent to a server, say), the writer drops
//! them with [`FlexRing::drop_through`].
//!
//! ```
//! use pv_flex_ring::FlexRing;
//!
//! let mut ring = FlexRing::<16, 4>::new();
//! let first = ring.push(b"boot").unwrap();
//! ring.push(b"wifi up").unwrap();
//! ring.push(b"bms lost").unwrap(); // 19 bytes: "boot" makes room
//!
//! let held: Vec<Vec<u8>> = ring.iter().map(|line| line.bytes().collect()).collect();
//! assert_eq!(held, [b"wifi up".to_vec(), b"bms lost".to_vec()]);
//! assert!(ring.get(first).is_none());
//! ```
//!
//! The ring takes `&mut self` to write and `&self` to read, so a reader never
//! sees a line half written. Between threads, put it behind a mutex and read
//! while holding it ([`Line::copy_to`] copies a line out).
#![no_std]
#![forbid(unsafe_code)]

mod line;

use core::fmt;
use core::num::NonZeroU32;

pub use line::{Line, Lines, TooSmall};

/// Names one line: ids grow by one per line, start at 1 and skip 0 when
/// they wrap around.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id(NonZeroU32);

impl Id {
    const FIRST: Id = Id(NonZeroU32::MIN);

    /// The number behind the id, never 0.
    pub fn get(self) -> u32 {
        self.0.get()
    }

    fn next(self) -> Id {
        Id(self.0.checked_add(1).unwrap_or(NonZeroU32::MIN))
    }

    /// Whether this id came before `other`: within half the id space, so a
    /// wrap does not reverse the order.
    fn is_before(self, other: Id) -> bool {
        (self.get().wrapping_sub(other.get()) as i32) < 0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Why [`FlexRing::push`] refused a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushError {
    /// The line has no bytes.
    Empty,
    /// The line is longer than half the ring.
    TooLong { max: usize },
}

/// Why [`FlexRing::append`] refused the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppendError {
    /// No bytes to add.
    Empty,
    /// The id is not the last line's: a newer line came, or the ring is empty.
    NotLast,
    /// The line would grow longer than half the ring.
    TooLong { max: usize },
}

impl fmt::Display for PushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PushError::Empty => f.write_str("the line is empty"),
            PushError::TooLong { max } => write!(f, "the line is longer than {max} bytes"),
        }
    }
}

impl fmt::Display for AppendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppendError::Empty => f.write_str("nothing to append"),
            AppendError::NotLast => f.write_str("the line is not the last one"),
            AppendError::TooLong { max } => write!(f, "the line would be longer than {max} bytes"),
        }
    }
}

impl core::error::Error for PushError {}
impl core::error::Error for AppendError {}

/// Where a line lies: from `start` on for `len` bytes, going on from the
/// ring's start when it reaches the end.
#[derive(Debug, Clone, Copy)]
struct Marker {
    start: u16,
    len: u16,
    id: Id,
}

impl Marker {
    const UNUSED: Marker = Marker {
        start: 0,
        len: 0,
        id: Id::FIRST,
    };
}

/// Lines of different lengths in `BYTES` bytes, at most `LINES` of them;
/// one line takes at most half the bytes. See the crate docs.
#[derive(Debug, Clone)]
pub struct FlexRing<const BYTES: usize, const LINES: usize> {
    bytes: [u8; BYTES],
    lines: [Marker; LINES],
    /// Slot in `lines` of the first line.
    first: usize,
    /// Lines held, from `first` on.
    count: usize,
    /// Bytes the lines take.
    used: usize,
    /// Where the next line starts: right after the last one.
    write: usize,
    /// The last id given; `None` before the first line.
    last_id: Option<Id>,
}

impl<const BYTES: usize, const LINES: usize> Default for FlexRing<BYTES, LINES> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const BYTES: usize, const LINES: usize> FlexRing<BYTES, LINES> {
    /// The longest line: half the ring.
    pub const MAX_LINE: usize = BYTES / 2;

    /// An empty ring. `BYTES` is 2 to 65536 and `LINES` at least 1: other
    /// sizes fail to build when the ring is made in a `const` or `static`,
    /// and panic here otherwise.
    pub const fn new() -> Self {
        assert!(BYTES >= 2 && BYTES <= 1 << 16, "BYTES must be 2..=65536");
        assert!(LINES >= 1, "LINES must be at least 1");
        Self {
            bytes: [0; BYTES],
            lines: [Marker::UNUSED; LINES],
            first: 0,
            count: 0,
            used: 0,
            write: 0,
            last_id: None,
        }
    }

    /// Adds a line after the last one, dropping the oldest lines while it
    /// does not fit or `LINES` are held. Gives the new line's id.
    pub fn push(&mut self, data: &[u8]) -> Result<Id, PushError> {
        if data.is_empty() {
            return Err(PushError::Empty);
        }
        if data.len() > Self::MAX_LINE {
            return Err(PushError::TooLong {
                max: Self::MAX_LINE,
            });
        }
        // With the line within half the ring, either holds only while lines are held.
        while self.used + data.len() > BYTES || self.count == LINES {
            self.drop_first();
        }
        let id = self.last_id.map_or(Id::FIRST, Id::next);
        // `new` keeps BYTES within 2^16, so both fit in u16.
        let marker = Marker {
            start: self.write as u16,
            len: data.len() as u16,
            id,
        };
        self.copy_in(self.write, data);
        self.lines[self.slot(self.count)] = marker;
        self.count += 1;
        self.used += data.len();
        self.write = self.end_of(marker);
        self.last_id = Some(id);
        Ok(id)
    }

    /// Adds `data` to the end of the last line, which must be `id`; older
    /// lines are dropped to make room.
    pub fn append(&mut self, id: Id, data: &[u8]) -> Result<(), AppendError> {
        if data.is_empty() {
            return Err(AppendError::Empty);
        }
        let last = match self.count.checked_sub(1) {
            Some(n) if self.lines[self.slot(n)].id == id => self.slot(n),
            _ => return Err(AppendError::NotLast),
        };
        let had = usize::from(self.lines[last].len);
        if had + data.len() > Self::MAX_LINE {
            return Err(AppendError::TooLong {
                max: Self::MAX_LINE,
            });
        }
        // The last line stays within half the ring: only older lines go.
        while self.used + data.len() > BYTES {
            self.drop_first();
        }
        let at = (usize::from(self.lines[last].start) + had) % BYTES;
        self.copy_in(at, data);
        self.lines[last].len += data.len() as u16;
        self.used += data.len();
        self.write = self.end_of(self.lines[last]);
        Ok(())
    }

    /// Drops every line up to and including `id`: the ones handled for good.
    /// Lines after it stay; an id older than the first line drops nothing.
    pub fn drop_through(&mut self, id: Id) {
        while self.count > 0 && !id.is_before(self.lines[self.first].id) {
            self.drop_first();
        }
    }

    /// Drops every line. Ids go on from the last one given.
    pub fn clear(&mut self) {
        while self.count > 0 {
            self.drop_first();
        }
    }

    /// The oldest line held.
    pub fn first(&self) -> Option<Line<'_>> {
        self.iter().next()
    }

    /// The newest line held.
    pub fn last(&self) -> Option<Line<'_>> {
        self.count.checked_sub(1).map(|n| self.line(n))
    }

    /// The line `id`, if it is still held.
    pub fn get(&self, id: Id) -> Option<Line<'_>> {
        self.position(id).map(|n| self.line(n))
    }

    /// Every line, oldest first.
    pub fn iter(&self) -> Lines<'_, BYTES, LINES> {
        Lines::new(self, 0)
    }

    /// The lines after `id`. When `id` was already dropped, all the lines
    /// held: a reader that fell behind goes on with what is left.
    pub fn after(&self, id: Id) -> Lines<'_, BYTES, LINES> {
        let from = match self.position(id) {
            Some(n) => n + 1,
            // On an empty ring both give no lines.
            None if id.is_before(self.lines[self.first].id) => 0,
            None => self.count,
        };
        Lines::new(self, from)
    }

    /// How many lines are held.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether no line is held.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// How many bytes the lines take, at most `BYTES`.
    pub fn bytes_used(&self) -> usize {
        self.used
    }

    /// The n-th line held, counted from the first; `n < self.count`.
    fn line(&self, n: usize) -> Line<'_> {
        let marker = self.lines[self.slot(n)];
        let start = usize::from(marker.start);
        let len = usize::from(marker.len);
        let head_len = len.min(BYTES - start);
        Line::new(
            marker.id,
            &self.bytes[start..start + head_len],
            &self.bytes[..len - head_len],
        )
    }

    /// Where line `id` is among the lines held, counted from the first.
    fn position(&self, id: Id) -> Option<usize> {
        (0..self.count).find(|&n| self.lines[self.slot(n)].id == id)
    }

    /// Slot in `lines` of the n-th line, counted from the first.
    fn slot(&self, n: usize) -> usize {
        (self.first + n) % LINES
    }

    fn end_of(&self, marker: Marker) -> usize {
        (usize::from(marker.start) + usize::from(marker.len)) % BYTES
    }

    fn drop_first(&mut self) {
        self.used -= usize::from(self.lines[self.first].len);
        self.first = self.slot(1);
        self.count -= 1;
    }

    /// Writes `data` from `start` on, going on from the ring's start when it
    /// reaches the end.
    fn copy_in(&mut self, start: usize, data: &[u8]) {
        let (head, tail) = data.split_at(data.len().min(BYTES - start));
        self.bytes[start..start + head.len()].copy_from_slice(head);
        self.bytes[..tail.len()].copy_from_slice(tail);
    }
}

#[cfg(test)]
mod tests;

/// The README's example runs as a doc test.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
