//! The ring against a plain list: random pushes, appends, drops and reads
//! must leave both holding the same lines.

use std::collections::VecDeque;

use proptest::prelude::*;
use pv_flex_ring::{AppendError, FlexRing, Id, PushError};

#[derive(Debug, Clone)]
enum Op {
    Push(Vec<u8>),
    /// Append to the last line, or to an older one when `stale`.
    Append {
        data: Vec<u8>,
        stale: bool,
    },
    /// Drop through the line this far into the list (past its end: all).
    DropThrough(usize),
    /// Read on after the line this far into the list.
    After(usize),
}

fn op(max: usize) -> impl Strategy<Value = Op> {
    let data = prop::collection::vec(any::<u8>(), 0..=max + 2);
    prop_oneof![
        5 => data.clone().prop_map(Op::Push),
        2 => (data, any::<bool>()).prop_map(|(data, stale)| Op::Append { data, stale }),
        1 => (0usize..10).prop_map(Op::DropThrough),
        1 => (0usize..10).prop_map(Op::After),
    ]
}

/// What the ring should hold: lines with their ids, oldest first.
#[derive(Default)]
struct Model {
    lines: VecDeque<(Id, Vec<u8>)>,
}

impl Model {
    fn used(&self) -> usize {
        self.lines.iter().map(|(_, data)| data.len()).sum()
    }
}

fn check<const B: usize, const L: usize>(ops: Vec<Op>) -> Result<(), TestCaseError> {
    let mut ring = FlexRing::<B, L>::new();
    let mut model = Model::default();
    let mut last_id: Option<Id> = None;
    let max = B / 2;
    for op in ops {
        match op {
            Op::Push(data) => {
                let got = ring.push(&data);
                if data.is_empty() {
                    prop_assert_eq!(got, Err(PushError::Empty));
                } else if data.len() > max {
                    prop_assert_eq!(got, Err(PushError::TooLong { max }));
                } else {
                    let id = got.expect("a line that fits is taken");
                    if let Some(last) = last_id {
                        prop_assert_eq!(id.get(), last.get().wrapping_add(1));
                    }
                    last_id = Some(id);
                    while model.used() + data.len() > B || model.lines.len() == L {
                        model.lines.pop_front();
                    }
                    model.lines.push_back((id, data));
                }
            }
            Op::Append { data, stale } => {
                let target = match (stale, model.lines.len()) {
                    (true, n) if n >= 2 => Some(model.lines[0].0),
                    (_, n) if n >= 1 => Some(model.lines[n - 1].0),
                    _ => None,
                };
                let Some(id) = target.or(last_id) else {
                    continue;
                };
                let got = ring.append(id, &data);
                let is_last = model.lines.back().is_some_and(|(last, _)| *last == id);
                if data.is_empty() {
                    prop_assert_eq!(got, Err(AppendError::Empty));
                } else if !is_last {
                    prop_assert_eq!(got, Err(AppendError::NotLast));
                } else if model.lines.back().map_or(0, |(_, d)| d.len()) + data.len() > max {
                    prop_assert_eq!(got, Err(AppendError::TooLong { max }));
                } else {
                    prop_assert_eq!(got, Ok(()));
                    while model.used() + data.len() > B {
                        model.lines.pop_front();
                    }
                    model
                        .lines
                        .back_mut()
                        .expect("the last line stays")
                        .1
                        .extend(&data);
                }
            }
            Op::DropThrough(n) => {
                let Some(id) = model.lines.get(n).map(|(id, _)| *id).or(last_id) else {
                    continue;
                };
                ring.drop_through(id);
                while model
                    .lines
                    .front()
                    .is_some_and(|(first, _)| first.get() <= id.get())
                {
                    model.lines.pop_front();
                }
            }
            Op::After(n) => {
                let Some(&(id, _)) = model.lines.get(n) else {
                    continue;
                };
                let got: Vec<u32> = ring.after(id).map(|line| line.id().get()).collect();
                let want: Vec<u32> = model
                    .lines
                    .iter()
                    .skip(n + 1)
                    .map(|(id, _)| id.get())
                    .collect();
                prop_assert_eq!(got, want);
            }
        }
        let held: Vec<(Id, Vec<u8>)> = ring
            .iter()
            .map(|line| (line.id(), line.bytes().collect()))
            .collect();
        prop_assert_eq!(&held, &model.lines.iter().cloned().collect::<Vec<_>>());
        prop_assert_eq!(ring.bytes_used(), model.used());
        prop_assert!(ring.bytes_used() <= B && ring.len() <= L);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn a_small_ring(ops in prop::collection::vec(op(4), 0..80)) { check::<8, 3>(ops)?; }

    #[test]
    fn an_odd_ring(ops in prop::collection::vec(op(8), 0..80)) { check::<17, 5>(ops)?; }

    #[test]
    fn a_ring_of_one_line(ops in prop::collection::vec(op(8), 0..40)) { check::<16, 1>(ops)?; }

    #[test]
    fn a_ring_with_many_lines(ops in prop::collection::vec(op(32), 0..120)) { check::<64, 16>(ops)?; }
}
