//! Machine words as the specification numbers their bits: bit `n` is bit `n % 32` of
//! dword `n / 32`, and a field's value is spread over its ranges, low bits first.

use super::spec::Field;

/// Hexadecimal digits, the most significant first, as dwords, the first dword first.
pub fn words_of_hex(hex: &str) -> Vec<u32> {
    let digits: Vec<u32> = hex.chars().rev().filter_map(|c| c.to_digit(16)).collect();
    digits
        .chunks(8)
        .map(|c| c.iter().rev().fold(0, |w, &d| w << 4 | d))
        .collect()
}

pub fn hex_of_words(words: &[u32], bits: u32) -> String {
    let digits = (bits / 4) as usize;
    let all: String = words.iter().rev().map(|w| format!("{w:08x}")).collect();
    all[all.len() - digits..].to_owned()
}

pub fn put(words: &mut [u32], offset: u32, bits: u32, value: u32) {
    for i in 0..bits {
        let at = offset + i;
        let (word, bit) = ((at / 32) as usize, at % 32);
        words[word] = words[word] & !(1 << bit) | (value >> i & 1) << bit;
    }
}

#[cfg(test)]
pub fn get(words: &[u32], offset: u32, bits: u32) -> u32 {
    (0..bits).fold(0, |v, i| {
        let at = offset + i;
        let word = words.get((at / 32) as usize).copied().unwrap_or(0);
        v | (word >> (at % 32) & 1) << i
    })
}

pub fn width(field: &Field) -> u32 {
    field.ranges.iter().map(|r| r[1]).sum()
}

pub fn set_field(words: &mut [u32], field: &Field, value: u32) {
    let mut shift = 0;
    for &[offset, bits] in &field.ranges {
        put(words, offset, bits, value.checked_shr(shift).unwrap_or(0));
        shift += bits;
    }
}

#[cfg(test)]
pub fn field_value(words: &[u32], field: &Field) -> u32 {
    let mut shift = 0;
    field.ranges.iter().fold(0, |v, &[offset, bits]| {
        let part = get(words, offset, bits).checked_shl(shift).unwrap_or(0);
        shift += bits;
        v | part
    })
}
