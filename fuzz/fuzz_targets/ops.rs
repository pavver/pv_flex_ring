//! Any sequence of pushes, appends and drops keeps the ring's promises:
//! within its sizes, ids in order, every line readable and whole.
#![no_main]

use libfuzzer_sys::fuzz_target;
use pv_flex_ring::FlexRing;

const BYTES: usize = 61;
const LINES: usize = 7;

fuzz_target!(|data: &[u8]| {
    let mut ring = FlexRing::<BYTES, LINES>::new();
    let mut input = data;
    while let [op, len, rest @ ..] = input {
        let len = usize::from(*len) % (BYTES / 2 + 4);
        let (bytes, rest) = rest.split_at(len.min(rest.len()));
        input = rest;
        let last = ring.last().map(|line| line.id());
        match op % 4 {
            0 | 1 => {
                let _ = ring.push(bytes);
            }
            2 => {
                if let Some(id) = last {
                    let _ = ring.append(id, bytes);
                }
            }
            _ => {
                if let Some(line) = ring.iter().nth(bytes.len() % LINES) {
                    let id = line.id();
                    ring.drop_through(id);
                    assert!(ring.first().is_none_or(|first| first.id().get() > id.get()));
                }
            }
        }

        assert!(ring.len() <= LINES && ring.bytes_used() <= BYTES);
        let lines: Vec<_> = ring.iter().collect();
        assert_eq!(lines.len(), ring.len());
        assert_eq!(lines.iter().map(|line| line.len()).sum::<usize>(), ring.bytes_used());
        let mut copy = [0u8; BYTES];
        for (n, line) in lines.iter().enumerate() {
            assert!(!line.is_empty() && line.len() <= FlexRing::<BYTES, LINES>::MAX_LINE);
            assert_eq!(line.copy_to(&mut copy).map(|c| c.len()), Ok(line.len()));
            assert!(ring.get(line.id()).is_some());
            if let Some(next) = lines.get(n + 1) {
                assert_eq!(next.id().get(), line.id().get() + 1);
                assert_eq!(ring.after(line.id()).next().map(|l| l.id()), Some(next.id()));
            }
        }
    }
});
