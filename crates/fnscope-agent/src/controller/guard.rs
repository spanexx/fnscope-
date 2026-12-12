//! Loop-guard arithmetic for repeated and alternating calls.

/// Number of identical trailing call signatures.
pub(super) fn trailing_repeat(signatures: &[String]) -> usize {
    let Some(last) = signatures.last() else {
        return 0;
    };
    signatures
        .iter()
        .rev()
        .take_while(|entry| *entry == last)
        .count()
}

/// True when the tail alternates A,B,A,B for 	hreshold entries.
pub(super) fn alternating(signatures: &[String], threshold: usize) -> bool {
    if threshold < 4 || signatures.len() < threshold {
        return false;
    }
    let tail = &signatures[signatures.len() - threshold..];
    (0..threshold.saturating_sub(2)).all(|index| tail[index] == tail[index + 2])
}
