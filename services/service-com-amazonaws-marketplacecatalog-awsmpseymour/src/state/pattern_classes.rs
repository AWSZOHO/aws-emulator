// SPDX-License-Identifier: CC0-1.0

//! How this crate reads the CHARACTER CLASSES of a `@pattern` it spells out as a
//! predicate.
//!
//! A pattern this service publishes is written with two kinds of class: the
//! shorthand ones (`\w`, `\s`, `\S`) and the Unicode property ones a pattern
//! writes out in full (`Tag$Key`'s `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`). The
//! shorthand classes are the ASCII ones — a pattern that means the Unicode
//! class says so with `\p{...}`, as `Tag$Key` does — so every predicate here
//! reads them the same narrow way, and reads a `\p{...}` class as the Unicode
//! property it names. That keeps one value from being judged by two readings of
//! the same pattern: a predicate spelling out `\w` as ASCII while spelling out
//! the `\s` beside it as the Unicode `White_Space` property accepts a value
//! against a wider class than the pattern the caller was told to satisfy, and
//! one spelling out `\S` as the complement of that wider class refuses a value
//! the same pattern admits.

/// Whether `c` is a `\w`: an ASCII letter, an ASCII digit or an underscore.
pub(crate) fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `c` is a `\s`: a space or one of the ASCII controls that end a line
/// or separate columns — a horizontal tab, a line feed, a vertical tab, a form
/// feed and a carriage return.
pub(crate) fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// Whether `c` is a `\S`: anything that is not a `\s` ([`is_space`]), which is
/// what the complement of a class is.
pub(crate) fn is_non_space(c: char) -> bool {
    !is_space(c)
}

/// Whether `c` is a line terminator — a character `.` does not match, which is
/// what makes `^(.)+$` a single-line value.
///
/// This is the one class of the dialect that is not the ASCII controls alone:
/// the characters `.` excludes are the line feed, the carriage return and the
/// three further code points that terminate a line (a next line, and the line
/// and paragraph separators). A `\s` is a different class and reads differently
/// ([`is_space`]).
pub(crate) fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character the shorthand classes are read over, with the class each
    /// one belongs to: the ASCII word characters and ASCII whitespace the
    /// classes name, and the non-ASCII letters, digits and separators they do
    /// not.
    ///
    /// `(the name of the case, the character, whether it is a word character,
    /// whether it is a whitespace character)`.
    const CASES: &[(&str, char, bool, bool)] = &[
        ("an ASCII letter", 'a', true, false),
        ("an ASCII digit", '7', true, false),
        ("an underscore", '_', true, false),
        ("a hyphen", '-', false, false),
        ("a space", ' ', false, true),
        ("a horizontal tab", '\t', false, true),
        ("a line feed", '\n', false, true),
        ("a vertical tab", '\u{b}', false, true),
        ("a form feed", '\u{c}', false, true),
        ("a carriage return", '\r', false, true),
        ("a next line (U+0085)", '\u{85}', false, false),
        ("a no-break space (U+00A0)", '\u{a0}', false, false),
        ("an ogham space mark (U+1680)", '\u{1680}', false, false),
        ("a line separator (U+2028)", '\u{2028}', false, false),
        ("a paragraph separator (U+2029)", '\u{2029}', false, false),
        ("an ideographic space (U+3000)", '\u{3000}', false, false),
        ("a non-ASCII letter (U+00E9)", '\u{e9}', false, false),
        ("a non-ASCII digit (U+0660)", '\u{660}', false, false),
    ];

    /// The shorthand classes are read the ASCII way, and `\S` is the complement
    /// of `\s` whichever side of the class a character falls on.
    #[test]
    fn shorthand_classes_are_read_as_ascii() {
        for (case, c, word, space) in CASES {
            assert_eq!(
                is_word(*c),
                *word,
                "case {case:?}: expected is_word == {word}, got {:?}",
                is_word(*c)
            );
            assert_eq!(
                is_space(*c),
                *space,
                "case {case:?}: expected is_space == {space}, got {:?}",
                is_space(*c)
            );
            assert_eq!(
                is_non_space(*c),
                !*space,
                "case {case:?}: \\S is the complement of \\s, got {:?}",
                is_non_space(*c)
            );
        }
    }
}
