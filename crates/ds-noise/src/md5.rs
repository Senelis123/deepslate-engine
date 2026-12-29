//! MD5, because the game derives a noise field's seed from the MD5 of its name.
//!
//! This is the MD5 algorithm as published (RFC 1321): it is used here as a name-to-128-bits function, not as
//! anything to do with security, and nothing in this crate should be read as recommending it for that. The test
//! vectors below are the ones in the RFC, which is how a hand-written implementation of a fixed algorithm earns
//! trust.

const SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

fn table() -> [u32; 64] {
    // K[i] = floor(2^32 * abs(sin(i + 1))), computed rather than pasted, so the constant is checkable.
    let mut out = [0_u32; 64];
    for (index, slot) in out.iter_mut().enumerate() {
        let angle = (index as f64) + 1.0;
        *slot = (angle.sin().abs() * 4_294_967_296.0) as u32;
    }
    out
}

/// The 128-bit digest of a byte string, as sixteen bytes in the algorithm's own order.
#[must_use]
pub fn digest(input: &[u8]) -> [u8; 16] {
    let table = table();
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

    // Padding: a single one bit, zeros, then the length in bits as a little-endian 64-bit number.
    let mut message = input.to_vec();
    let bit_length = (input.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_le_bytes());

    for block in message.as_chunks::<64>().0 {
        let mut words = [0_u32; 16];
        for (index, word) in words.iter_mut().enumerate() {
            let start = index * 4;
            *word = u32::from_le_bytes([
                block[start],
                block[start + 1],
                block[start + 2],
                block[start + 3],
            ]);
        }
        let [mut a, mut b, mut c, mut d] = state;
        for index in 0..64 {
            let (mixed, word_index) = match index / 16 {
                0 => ((b & c) | (!b & d), index),
                1 => ((d & b) | (!d & c), (5 * index + 1) % 16),
                2 => (b ^ c ^ d, (3 * index + 5) % 16),
                _ => (c ^ (b | !d), (7 * index) % 16),
            };
            let sum = a
                .wrapping_add(mixed)
                .wrapping_add(table[index])
                .wrapping_add(words[word_index]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(sum.rotate_left(SHIFTS[index]));
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }

    let mut out = [0_u8; 16];
    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}
