//! Fitting text into fixed-capacity heapless strings.

use heapless::String;

/// The longest prefix of `text` that fits `N` bytes, cut on a char boundary.
pub(crate) fn truncated<const N: usize>(text: &str) -> String<N> {
    let mut out = String::new();
    for character in text.chars() {
        if out.push(character).is_err() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four ASCII bytes and the two-byte 'ä', six bytes in all.
    const MOCK_TEXT_ENDING_IN_UMLAUT: &str = "abcdä";

    #[test]
    fn truncation_drops_a_char_that_does_not_fit() {
        // act
        let text: String<5> = truncated(MOCK_TEXT_ENDING_IN_UMLAUT);

        // assert
        assert_eq!(text.as_str(), "abcd");
    }

    #[test]
    fn truncation_keeps_a_char_that_fits_exactly() {
        // act
        let text: String<6> = truncated(MOCK_TEXT_ENDING_IN_UMLAUT);

        // assert
        assert_eq!(text.as_str(), "abcdä");
    }
}
