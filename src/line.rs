//! A line read from the ring, and the lines one after another.

use core::fmt;
use core::iter::FusedIterator;

use crate::{FlexRing, Id};

/// One line, borrowed from the ring: its bytes may run past the ring's end
/// and go on from its start, so they come in two parts.
#[derive(Debug, Clone, Copy)]
pub struct Line<'a> {
    id: Id,
    head: &'a [u8],
    tail: &'a [u8],
}

/// [`Line::copy_to`] was given less room than the line takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooSmall {
    /// The bytes the line takes.
    pub needed: usize,
}

impl fmt::Display for TooSmall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the line needs {} bytes", self.needed)
    }
}

impl core::error::Error for TooSmall {}

impl<'a> Line<'a> {
    pub(crate) fn new(id: Id, head: &'a [u8], tail: &'a [u8]) -> Self {
        Self { id, head, tail }
    }

    pub fn id(&self) -> Id {
        self.id
    }

    /// The bytes the line takes, at least 1.
    pub fn len(&self) -> usize {
        self.head.len() + self.tail.len()
    }

    /// Always false: an empty line is never stored. For the `len` lint.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes up to the ring's end, and the rest from its start (often
    /// empty).
    pub fn parts(&self) -> (&'a [u8], &'a [u8]) {
        (self.head, self.tail)
    }

    /// The bytes in order.
    pub fn bytes(&self) -> impl Iterator<Item = u8> + 'a {
        self.head.iter().chain(self.tail).copied()
    }

    /// Copies the line to the start of `out` and gives that part of it.
    pub fn copy_to<'b>(&self, out: &'b mut [u8]) -> Result<&'b [u8], TooSmall> {
        let needed = self.len();
        let out = out.get_mut(..needed).ok_or(TooSmall { needed })?;
        let (head, tail) = out.split_at_mut(self.head.len());
        head.copy_from_slice(self.head);
        tail.copy_from_slice(self.tail);
        Ok(out)
    }
}

impl PartialEq<[u8]> for Line<'_> {
    fn eq(&self, other: &[u8]) -> bool {
        self.len() == other.len() && self.bytes().eq(other.iter().copied())
    }
}

/// Lines of a ring in order, from [`FlexRing::iter`] or [`FlexRing::after`].
#[derive(Debug, Clone)]
pub struct Lines<'a, const BYTES: usize, const LINES: usize> {
    ring: &'a FlexRing<BYTES, LINES>,
    /// The next line to give, counted from the ring's first.
    next: usize,
}

impl<'a, const BYTES: usize, const LINES: usize> Lines<'a, BYTES, LINES> {
    pub(crate) fn new(ring: &'a FlexRing<BYTES, LINES>, next: usize) -> Self {
        Self { ring, next }
    }
}

impl<'a, const BYTES: usize, const LINES: usize> Iterator for Lines<'a, BYTES, LINES> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Line<'a>> {
        if self.next >= self.ring.len() {
            return None;
        }
        self.next += 1;
        Some(self.ring.line(self.next - 1))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.ring.len().saturating_sub(self.next);
        (left, Some(left))
    }
}

impl<const BYTES: usize, const LINES: usize> ExactSizeIterator for Lines<'_, BYTES, LINES> {}
impl<const BYTES: usize, const LINES: usize> FusedIterator for Lines<'_, BYTES, LINES> {}
