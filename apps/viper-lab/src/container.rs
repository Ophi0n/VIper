//! Synthetic compute containers used by Verify and Synth.

#[cfg(test)]
pub(crate) fn container(code: &[u32]) -> Vec<u8> {
    container_with_lds(code, 0)
}

/// With `granules` of 512 bytes of LDS per group.
pub(crate) fn container_with_lds(code: &[u32], granules: u32) -> Vec<u8> {
    container_with_words(code, granules, &[])
}

pub(crate) fn container_with_words(code: &[u32], granules: u32, words: &[(usize, u32)]) -> Vec<u8> {
    viper_capture::synthetic::console_compute(code, granules, &[(3, 0)], words)
}
