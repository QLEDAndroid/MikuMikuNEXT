//! Deterministic adversarial-corpus harness shared by every parser's tests.
//!
//! Each parser must return `Ok`/`Err` — never panic — for truncated, bit-flipped,
//! and hostile-count variants of a valid seed. Allocation hints are bounded by the
//! input size (`SafeReader::bounded_capacity`), so hostile counts cannot OOM.

use std::panic::{catch_unwind, AssertUnwindSafe};

const HOSTILE_U32: [u32; 8] = [
    0x7FFF_FFFF,
    0xFFFF_FFFF,
    0x8000_0000,
    0x1000_0000,
    0x00FF_FFFF,
    0x0001_0000,
    1,
    0,
];
const MAX_MUTATED_OFFSETS: usize = 3072;

fn run(label: &str, case: &str, input: &[u8], parse: &dyn Fn(&[u8])) {
    if catch_unwind(AssertUnwindSafe(|| parse(input))).is_err() {
        panic!(
            "{label}: parser panicked on {case} (len {}, head {:02x?})",
            input.len(),
            &input[..input.len().min(32)]
        );
    }
}

fn lcg(state: &mut u64) -> u8 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*state >> 33) as u8
}

/// Feeds truncations, hostile counts, byte flips, and garbage tails derived from
/// `seed` into `parse`, asserting that nothing panics.
pub(crate) fn hammer(label: &str, seed: &[u8], parse: &dyn Fn(&[u8])) {
    assert!(!seed.is_empty(), "{label}: empty seed");

    run(label, "seed", seed, parse);
    run(label, "empty", &[], parse);

    for len in 0..seed.len() {
        run(label, &format!("truncate {len}"), &seed[..len], parse);
    }

    let span = seed.len().min(MAX_MUTATED_OFFSETS);
    let mut buf = seed.to_vec();
    for off in 0..span {
        let original = buf[off];
        for value in [0x00, 0x7F, 0x80, 0xFF] {
            buf[off] = value;
            run(label, &format!("byte {off}={value:#x}"), &buf, parse);
        }
        buf[off] = original;

        if off + 4 <= buf.len() {
            let saved: [u8; 4] = buf[off..off + 4].try_into().unwrap();
            for value in HOSTILE_U32 {
                buf[off..off + 4].copy_from_slice(&value.to_le_bytes());
                run(label, &format!("u32 {off}={value:#x}"), &buf, parse);
            }
            buf[off..off + 4].copy_from_slice(&saved);
        }
    }

    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    for round in 0..64 {
        let keep = seed.len().min(8 + round * 4);
        let mut input = seed[..keep].to_vec();
        for _ in 0..(round * 16) {
            input.push(lcg(&mut state));
        }
        run(label, &format!("garbage tail {round}"), &input, parse);

        let mut flipped = seed.to_vec();
        for _ in 0..4 {
            let at = usize::from(lcg(&mut state)) * 7 % flipped.len();
            flipped[at] = lcg(&mut state);
        }
        run(label, &format!("random flips {round}"), &flipped, parse);
    }
}
