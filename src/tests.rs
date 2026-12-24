extern crate std;

use std::vec::Vec;

use super::*;

fn held<const B: usize, const L: usize>(ring: &FlexRing<B, L>) -> Vec<Vec<u8>> {
    ring.iter().map(|line| line.bytes().collect()).collect()
}

fn ids<'a>(lines: impl Iterator<Item = Line<'a>>) -> Vec<u32> {
    lines.map(|line| line.id().get()).collect()
}

#[test]
fn an_empty_ring_has_no_lines() {
    let ring = FlexRing::<40, 5>::new();
    assert!(ring.is_empty() && ring.first().is_none() && ring.last().is_none());
    assert_eq!(
        (ring.len(), ring.bytes_used(), ring.iter().count()),
        (0, 0, 0)
    );
}

#[test]
fn ids_start_at_one_and_grow_by_one() {
    let mut ring = FlexRing::<40, 5>::new();
    let ids: Vec<u32> = (0..3).map(|_| ring.push(b"ab").unwrap().get()).collect();
    assert_eq!(ids, [1, 2, 3]);
    assert!(!ring.is_empty());
}

#[test]
fn empty_and_too_long_lines_are_refused_and_change_nothing() {
    let mut ring = FlexRing::<41, 5>::new();
    assert_eq!(ring.push(b""), Err(PushError::Empty));
    assert_eq!(ring.push(&[b'x'; 21]), Err(PushError::TooLong { max: 20 }));
    assert!(ring.is_empty());
    assert_eq!(ring.push(&[b'x'; 20]).map(Id::get), Ok(1));
}

#[test]
fn a_one_byte_line_reads_back_as_one_byte() {
    let mut ring = FlexRing::<40, 5>::new();
    ring.push(b"a").unwrap();
    let line = ring.first().unwrap();
    assert_eq!(line.len(), 1);
    assert!(line == b"a"[..]);
}

#[test]
fn past_lines_the_newest_lines_are_kept_in_order() {
    let mut ring = FlexRing::<100, 5>::new();
    for digit in b'0'..b'8' {
        ring.push(&[digit]).unwrap();
    }
    assert_eq!(held(&ring), [b"3", b"4", b"5", b"6", b"7"]);
    assert_eq!(ring.bytes_used(), 5);
}

#[test]
fn a_full_ring_drops_the_oldest_and_gives_a_line_split_at_the_end_in_two_parts() {
    let mut ring = FlexRing::<10, 10>::new();
    ring.push(b"aaaa").unwrap();
    ring.push(b"bbbb").unwrap();
    ring.push(b"cccc").unwrap();
    assert_eq!(held(&ring), [b"bbbb", b"cccc"]);
    assert_eq!(ring.last().unwrap().parts(), (&b"cc"[..], &b"cc"[..]));
    assert_eq!(ring.bytes_used(), 8);
}

#[test]
fn lines_go_on_after_one_that_ended_at_the_last_byte() {
    let mut ring = FlexRing::<10, 10>::new();
    ring.push(b"aaaaa").unwrap();
    ring.push(b"bbbbb").unwrap();
    ring.push(b"cc").unwrap();
    assert_eq!(held(&ring), [&b"bbbbb"[..], b"cc"]);
    assert_eq!(ring.last().unwrap().parts(), (&b"cc"[..], &b""[..]));
}

#[test]
fn appending_extends_only_the_last_line() {
    let mut ring = FlexRing::<40, 5>::new();
    let one = ring.push(b"one").unwrap();
    let two = ring.push(b"two").unwrap();
    assert_eq!(ring.append(one, b"x"), Err(AppendError::NotLast));
    assert_eq!(ring.append(two, b""), Err(AppendError::Empty));
    ring.append(two, b"-more").unwrap();
    assert_eq!(held(&ring), [&b"one"[..], b"two-more"]);
    assert_eq!(ring.bytes_used(), 11);
}

#[test]
fn appending_across_the_end_drops_older_lines() {
    let mut ring = FlexRing::<10, 10>::new();
    ring.push(b"aaa").unwrap();
    ring.push(b"bbb").unwrap();
    let c = ring.push(b"cc").unwrap();
    ring.append(c, b"ddd").unwrap();
    assert_eq!(held(&ring), [&b"bbb"[..], b"ccddd"]);
    assert_eq!(ring.last().unwrap().parts(), (&b"ccdd"[..], &b"d"[..]));
}

#[test]
fn appending_past_half_the_ring_or_to_an_empty_ring_is_refused() {
    let mut ring = FlexRing::<10, 10>::new();
    assert_eq!(ring.append(Id::FIRST, b"a"), Err(AppendError::NotLast));
    let id = ring.push(b"aaa").unwrap();
    assert_eq!(
        ring.append(id, b"bbb"),
        Err(AppendError::TooLong { max: 5 })
    );
    ring.append(id, b"bb").unwrap();
    assert_eq!(held(&ring), [b"aaabb"]);
}

#[test]
fn after_gives_the_lines_that_follow_and_all_of_them_to_a_reader_that_fell_behind() {
    let mut ring = FlexRing::<10, 10>::new();
    let a = ring.push(b"aaaa").unwrap();
    let b = ring.push(b"bbbb").unwrap();
    let c = ring.push(b"cccc").unwrap();
    assert_eq!(ids(ring.after(b)), [3]);
    assert_eq!(ids(ring.after(a)), [2, 3]);
    assert_eq!(ids(ring.after(c)), Vec::<u32>::new());
    assert_eq!(ids(ring.after(c.next())), Vec::<u32>::new());
    assert_eq!(ring.after(a).len(), 2);
}

#[test]
fn drop_through_drops_the_lines_handled_and_keeps_the_rest() {
    let mut ring = FlexRing::<40, 8>::new();
    let pushed: Vec<Id> = (0..5).map(|_| ring.push(b"xy").unwrap()).collect();
    ring.drop_through(Id::FIRST.next().next().next().next().next().next());
    assert!(ring.is_empty(), "an id past the last drops everything");
    let more: Vec<Id> = (0..3).map(|_| ring.push(b"xy").unwrap()).collect();
    ring.drop_through(pushed[0]);
    assert_eq!(ring.len(), 3, "an id before the first drops nothing");
    ring.drop_through(more[1]);
    assert_eq!(ids(ring.iter()), [more[2].get()]);
    assert_eq!(ring.bytes_used(), 2);
}

#[test]
fn clear_drops_every_line_and_ids_go_on() {
    let mut ring = FlexRing::<40, 8>::new();
    ring.push(b"a").unwrap();
    ring.push(b"b").unwrap();
    ring.clear();
    assert!(ring.is_empty() && ring.bytes_used() == 0);
    assert_eq!(ring.push(b"c").map(Id::get), Ok(3));
}

#[test]
fn get_finds_a_line_held_and_not_one_dropped() {
    let mut ring = FlexRing::<10, 10>::new();
    let a = ring.push(b"aaaa").unwrap();
    let b = ring.push(b"bbbb").unwrap();
    ring.push(b"cccc").unwrap();
    assert!(ring.get(a).is_none());
    assert!(ring.get(b).unwrap() == b"bbbb"[..]);
}

#[test]
fn ids_skip_zero_when_they_wrap_and_keep_their_order() {
    let mut ring = FlexRing::<40, 8>::new();
    ring.last_id = NonZeroU32::new(u32::MAX - 1).map(Id);
    let before = ring.push(b"a").unwrap();
    let wrapped = ring.push(b"b").unwrap();
    assert_eq!((before.get(), wrapped.get()), (u32::MAX, 1));
    assert_eq!(ids(ring.after(before)), [1]);
    ring.drop_through(before);
    assert_eq!(ids(ring.iter()), [1]);
}

#[test]
fn copy_to_gives_the_line_in_one_piece_or_says_how_much_room_it_needs() {
    let mut ring = FlexRing::<10, 10>::new();
    ring.push(b"aaaa").unwrap();
    ring.push(b"bbbb").unwrap();
    ring.push(b"cdef").unwrap();
    let line = ring.last().unwrap();
    let mut out = [0u8; 6];
    assert_eq!(line.copy_to(&mut out), Ok(&b"cdef"[..]));
    assert_eq!(line.copy_to(&mut out[..3]), Err(TooSmall { needed: 4 }));
}

#[test]
fn a_line_equals_only_the_same_bytes() {
    let mut ring = FlexRing::<10, 10>::new();
    ring.push(b"abc").unwrap();
    let line = ring.first().unwrap();
    assert!(line == b"abc"[..]);
    assert!(!(line == b"abd"[..]) && !(line == b"ab"[..]) && !(line == b"abcd"[..]));
    assert!(!line.is_empty());
}

#[test]
fn the_ring_can_be_made_in_a_static() {
    static RING: FlexRing<64, 4> = FlexRing::new();
    assert!(RING.is_empty());
    assert!(FlexRing::<64, 4>::default().is_empty());
}

#[test]
#[should_panic(expected = "LINES must be at least 1")]
fn a_ring_with_no_lines_is_refused() {
    let _ = FlexRing::<8, 0>::new();
}

#[test]
#[should_panic(expected = "BYTES must be 2..=65536")]
fn a_ring_of_one_byte_is_refused() {
    let _ = FlexRing::<1, 1>::new();
}

#[test]
fn the_largest_ring_takes_a_line_of_half_its_bytes() {
    let mut ring = std::boxed::Box::new(FlexRing::<65536, 4>::new());
    let half = std::vec![7u8; 32768];
    for _ in 0..3 {
        ring.push(&half).unwrap();
    }
    assert_eq!((ring.len(), ring.bytes_used()), (2, 65536));
    assert!(ring.last().unwrap() == half[..]);
}

#[test]
fn errors_say_what_went_wrong() {
    use std::string::ToString;
    assert_eq!(
        PushError::TooLong { max: 5 }.to_string(),
        "the line is longer than 5 bytes"
    );
    assert_eq!(PushError::Empty.to_string(), "the line is empty");
    assert_eq!(
        AppendError::NotLast.to_string(),
        "the line is not the last one"
    );
    assert_eq!(AppendError::Empty.to_string(), "nothing to append");
    assert_eq!(
        AppendError::TooLong { max: 5 }.to_string(),
        "the line would be longer than 5 bytes"
    );
    assert_eq!(TooSmall { needed: 3 }.to_string(), "the line needs 3 bytes");
    assert_eq!(Id::FIRST.to_string(), "1");
}
