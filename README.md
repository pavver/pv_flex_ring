# pv_flex_ring

A ring of byte lines of different lengths, in a fixed space. Built for logs and events on small devices: the whole
ring is one value of a size known at build time, so it can live in a `static` and never allocates.

- `no_std`, no dependencies, `#![forbid(unsafe_code)]`.
- Lines lie one after another in `BYTES` bytes, oldest first; a new line drops the oldest ones when it does not fit,
  or when `LINES` lines are held. A line takes at most half the ring.
- Every line has an `Id` that grows by one per line (starting at 1, skipping 0 when it wraps).
- A line can grow while it is the last one (`append`).
- Reading borrows: a line comes as two slices, because it may run past the ring's end and go on from its start.
  `copy_to` gives it in one piece.

A Rust take on [Component-FlexibleCircularBuffer](https://github.com/pavver/Component-FlexibleCircularBuffer)
(C++, ESP-IDF), with the same rules.

## Use

```rust
use pv_flex_ring::{FlexRing, PushError};

static EVENTS: std::sync::Mutex<FlexRing<4096, 64>> = std::sync::Mutex::new(FlexRing::new());

/// Refused: an empty event, or one longer than half the ring.
fn log(event: &[u8]) -> Result<(), PushError> {
    EVENTS.lock().unwrap().push(event).map(|_| ())
}

/// Sends what is held; once the server took it, it is dropped.
fn send(post: impl Fn(&[u8]) -> bool) {
    let mut ring = EVENTS.lock().unwrap();
    let mut batch = [0u8; 4096];
    let mut taken = 0;
    let mut sent = None;
    for line in ring.iter() {
        let Ok(copy) = line.copy_to(&mut batch[taken..]) else { break };
        taken += copy.len();
        sent = Some(line.id());
    }
    if let Some(last) = sent {
        if post(&batch[..taken]) {
            ring.drop_through(last);
        }
    }
}
# log(b"boot").unwrap();
# send(|batch| batch == b"boot");
# assert!(EVENTS.lock().unwrap().is_empty());
```

| Method | What it does |
| :--- | :--- |
| `push(&[u8]) -> Result<Id, PushError>` | Adds a line; refuses an empty one or one longer than `MAX_LINE` (half the ring). |
| `append(Id, &[u8]) -> Result<(), AppendError>` | Adds bytes to the last line, which must be `Id`. |
| `iter()`, `first()`, `last()`, `get(Id)` | Read the lines held. |
| `after(Id)` | The lines after `Id`; all of them when `Id` was already dropped (a reader that fell behind). |
| `drop_through(Id)` | Drops the lines up to and including `Id`. |
| `clear()`, `len()`, `is_empty()`, `bytes_used()` | |

## Threads

Writing takes `&mut self` and reading `&self`, so a line is never read half written. Between threads, keep the ring
behind a mutex and read while holding it.

## Checks

```sh
cargo test                                   # unit tests, and the ring against a plain list (proptest)
cargo clippy --all-targets -- -D warnings
cargo build --target riscv32imc-unknown-none-elf   # builds without std
cargo +nightly miri test --lib               # undefined behaviour (there is no unsafe, but the check is cheap)
cargo +nightly fuzz run ops                  # any input keeps the ring's promises
cargo mutants                                # every mutant caught but the equivalent one (Line::is_empty)
```

CI runs all but fuzzing and mutants on each push.

## License

MIT
