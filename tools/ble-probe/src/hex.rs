//! Hex helpers for service-data payloads.

use anyhow::{bail, Result};

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Decodes a hex string into bytes.
///
/// Accepts upper- or lowercase digits and ignores ASCII whitespace and `:` separators, so payloads
/// can be pasted straight from a sniffer or `bluetoothctl`.
pub fn decode(input: &str) -> Result<Vec<u8>> {
    let digits: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace() && *byte != b':')
        .collect();
    if !digits.len().is_multiple_of(2) {
        bail!("odd number of hex digits ({})", digits.len());
    }
    digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Ok((nibble(pair[0])? << 4) | nibble(pair[1])?))
        .collect()
}

/// Encodes bytes as lowercase hex without separators.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn nibble(digit: u8) -> Result<u8> {
    match digit {
        b'0'..=b'9' => Ok(digit - b'0'),
        b'a'..=b'f' => Ok(digit - b'a' + 10),
        b'A'..=b'F' => Ok(digit - b'A' + 10),
        other => bail!("invalid hex digit {:?}", other as char),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn decodes_lowercase_and_uppercase() {
        assert_eq!(decode("00ffA1").unwrap(), vec![0x00, 0xff, 0xa1]);
    }

    #[test]
    fn ignores_whitespace_and_colons() {
        assert_eq!(decode("01 02:0a\nff").unwrap(), vec![1, 2, 0x0a, 0xff]);
    }

    #[test]
    fn decodes_empty_input() {
        assert_eq!(decode("").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn rejects_odd_digit_count() {
        let err = decode("abc").unwrap_err();
        assert!(err.to_string().contains("odd number"), "{err}");
    }

    #[test]
    fn rejects_non_hex_characters() {
        let err = decode("zz").unwrap_err();
        assert!(err.to_string().contains("invalid hex digit"), "{err}");
    }

    #[test]
    fn encode_round_trips_through_decode() {
        let bytes: Vec<u8> = (0u8..=255).collect();
        assert_eq!(decode(&encode(&bytes)).unwrap(), bytes);
        assert_eq!(encode(&[0x00, 0x0f, 0xff]), "000fff");
    }
}
