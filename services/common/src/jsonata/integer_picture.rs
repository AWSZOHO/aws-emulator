// SPDX-License-Identifier: CC0-1.0

//! The INTEGER PICTURE a whole number is written by.
//!
//! `$formatInteger(number, picture)` is the language's own integer formatting, defined by
//! reference to the `format-integer` function of XPath: the picture states which SEQUENCE
//! the number is written in rather than how many digits it has — `1` the decimal digits,
//! `w` the English words for the number, `W` those words in capitals, `Ww` each of them
//! capitalised, `i` and `I` the roman numerals, `a` and `A` the letters of the alphabet —
//! and a `;o` after it asks for the ORDINAL of the number instead of its cardinal. A
//! picture written as digits may also carry grouping separators (`#,##0`), which say how
//! the digits are grouped.
//!
//! The words themselves come from the maintained speller ([`::num2words`]) rather than from
//! a word list written here; the other sequences are the notation's own, each a table of a
//! dozen entries or fewer.
//!
//! A picture this reading does not place is a picture no number is written by: nothing is
//! answered for it, rather than a number written in a sequence that was guessed.
//!
//! Nothing here is bounded by anything of its own: the picture is part of the expression,
//! bounded in bytes before it is parsed, and the result is as long as the words of one
//! whole number.

/// `number` written by `picture`, or `None` for a picture the notation does not place.
pub(super) fn formatted(number: i64, picture: &str) -> Option<String> {
    let (written, modifier) = match picture.split_once(MODIFIER) {
        Some((written, modifier)) => (written, modifier),
        None => (picture, ""),
    };
    // The modifier asks for the ordinal of the number ("1;o" is "1st"); any other modifier
    // asks for the cardinal, which is what a picture carrying none asks for.
    let ordinal = modifier
        .trim_start_matches('(')
        .starts_with(ORDINAL_MODIFIER);
    match written {
        WORDS_LOWER => words(number, ordinal).map(|words| words.to_lowercase()),
        WORDS_UPPER => words(number, ordinal).map(|words| words.to_uppercase()),
        WORDS_TITLE => words(number, ordinal).map(|words| capitalised(&words)),
        ROMAN_LOWER => roman(number).map(|roman| roman.to_lowercase()),
        ROMAN_UPPER => roman(number),
        ALPHABET_LOWER => alphabetic(number).map(|letters| letters.to_lowercase()),
        ALPHABET_UPPER => alphabetic(number).map(|letters| letters.to_uppercase()),
        digits => decimal(number, digits, ordinal),
    }
}

/// What separates a picture from the modifier after it, and the modifier that asks for an
/// ordinal.
const MODIFIER: char = ';';
const ORDINAL_MODIFIER: &str = "o";

/// The pictures that name a sequence rather than a digit pattern.
const WORDS_LOWER: &str = "w";
const WORDS_UPPER: &str = "W";
const WORDS_TITLE: &str = "Ww";
const ROMAN_LOWER: &str = "i";
const ROMAN_UPPER: &str = "I";
const ALPHABET_LOWER: &str = "a";
const ALPHABET_UPPER: &str = "A";

/// The English words `number` is spelled as, as its cardinal or as its ordinal.
fn words(number: i64, ordinal: bool) -> Option<String> {
    let spelled = ::num2words::Num2Words::new(number).lang(::num2words::Lang::English);
    let spelled = match ordinal {
        true => spelled.ordinal(),
        false => spelled.cardinal(),
    };
    spelled.to_words().ok()
}

/// `words` with the first letter of each of them capitalised, which is what the `Ww`
/// picture writes.
fn capitalised(words: &str) -> String {
    let mut written = String::with_capacity(words.len());
    let mut opening = true;
    for character in words.chars() {
        match opening {
            true => written.extend(character.to_uppercase()),
            false => written.push(character),
        }
        opening = !character.is_alphabetic();
    }
    written
}

/// `number` written as a ROMAN numeral, or `None` for a figure the numerals do not write:
/// they carry no zero and no sign, and nothing above the thousands they repeat.
fn roman(number: i64) -> Option<String> {
    if !(1..=MOST_ROMAN).contains(&number) {
        return None;
    }
    let mut left = number;
    let mut written = String::new();
    for (figure, numeral) in ROMAN_NUMERALS {
        while left >= *figure {
            written.push_str(numeral);
            left -= figure;
        }
    }
    Some(written)
}

/// The largest figure the roman numerals here write, which is as far as repeating the
/// thousands reaches.
const MOST_ROMAN: i64 = 3999;

/// Each roman numeral and the figure it writes, largest first, with the four subtractive
/// pairs the notation writes.
const ROMAN_NUMERALS: &[(i64, &str)] = &[
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];

/// `number` written as the letters of the alphabet count — `a` to `z`, then `aa` — or
/// `None` for a figure that sequence does not reach: it begins at one and has no sign.
fn alphabetic(number: i64) -> Option<String> {
    if number < 1 {
        return None;
    }
    let mut left = number;
    let mut written: Vec<char> = Vec::new();
    while left > 0 {
        let place = (left - 1) % LETTERS;
        written.push(
            char::from_u32(u32::from(b'a') + u32::try_from(place).ok()?).unwrap_or('a'),
        );
        left = (left - 1) / LETTERS;
    }
    Some(written.iter().rev().collect())
}

/// How many letters the alphabet the sequence above counts in carries.
const LETTERS: i64 = 26;

/// `number` written by a DIGIT pattern: at least as many digits as the pattern writes
/// mandatory ones, grouped as its separators say, with the ordinal suffix where the
/// modifier asked for one.
///
/// `None` for a pattern carrying no digit position at all, which is no digit pattern.
fn decimal(number: i64, pattern: &str, ordinal: bool) -> Option<String> {
    let mandatory = pattern.chars().filter(char::is_ascii_digit).count();
    if mandatory == 0 && !pattern.chars().any(|held| held == OPTIONAL_DIGIT) {
        return None;
    }
    let digits = number.unsigned_abs().to_string();
    let digits = match digits.len() < mandatory {
        true => format!("{}{digits}", "0".repeat(mandatory - digits.len())),
        false => digits,
    };
    let grouped = grouped(&digits, pattern);
    let sign = match number < 0 {
        true => "-",
        false => "",
    };
    match ordinal {
        true => Some(format!("{sign}{grouped}{}", suffix(number))),
        false => Some(format!("{sign}{grouped}")),
    }
}

/// What a digit pattern writes an OPTIONAL digit position as.
const OPTIONAL_DIGIT: char = '#';

/// `digits` separated as the grouping `pattern` states: by the separator it writes, every
/// so many digits, counted from the last one.
fn grouped(digits: &str, pattern: &str) -> String {
    let positions: Vec<char> = pattern.chars().collect();
    let Some(separator) = positions
        .iter()
        .find(|held| !held.is_ascii_digit() && **held != OPTIONAL_DIGIT)
    else {
        return digits.to_string();
    };
    let Some(at) = positions.iter().rposition(|held| held == separator) else {
        return digits.to_string();
    };
    let group = positions[at + 1..].len();
    if group == 0 {
        return digits.to_string();
    }
    let written: Vec<char> = digits.chars().collect();
    let mut grouped = String::new();
    for (at, digit) in written.iter().enumerate() {
        if at > 0 && (written.len() - at).is_multiple_of(group) {
            grouped.push(*separator);
        }
        grouped.push(*digit);
    }
    grouped
}

/// The ORDINAL suffix `number` is written with: the English `st`, `nd`, `rd` and `th`,
/// where the teens take `th` whatever their last digit is.
fn suffix(number: i64) -> &'static str {
    let figure = number.unsigned_abs();
    if (11..=13).contains(&(figure % 100)) {
        return "th";
    }
    match figure % 10 {
        1 => "st",
        2 => "nd",
        3 => "rd",
        _ => "th",
    }
}

/// The number `text` names when it is written as `picture` describes, or `None` when the
/// text is not written in that sequence at all.
///
/// The reverse of [`formatted`], over the same sequences: the digits of a number with the
/// grouping separators its pattern writes, the English words for it, the roman numerals and
/// the letters of the alphabet — each as the cardinal the picture names or, where the
/// picture asks for one, as the ordinal.
pub(super) fn number(text: &str, picture: &str) -> Option<i64> {
    let written = picture.split_once(MODIFIER).map_or(picture, |(written, _)| written);
    let text = text.trim();
    match written {
        WORDS_LOWER | WORDS_UPPER | WORDS_TITLE => worded(text),
        ROMAN_LOWER | ROMAN_UPPER => roman_figure(text),
        ALPHABET_LOWER | ALPHABET_UPPER => alphabetic_figure(text),
        _ => decimal_figure(text, written),
    }
}

/// The number the English words `text` name, as a cardinal or as the ordinal of one.
///
/// The words are read as the language writes them: the units and the teens name
/// themselves, a ten names its own figure, `hundred` multiplies what came before it and
/// each larger scale closes the group in front of it. A word none of them names is no
/// number at all, so nothing is answered for text that merely contains one.
fn worded(text: &str) -> Option<i64> {
    let written = text.to_lowercase().replace(['-', ','], " ");
    let mut total = 0_i64;
    let mut group = 0_i64;
    let mut read = false;
    for word in written.split_whitespace() {
        if word == JOINING_WORD {
            continue;
        }
        let cardinal = cardinal_word(word)?;
        read = true;
        match cardinal {
            Word::Figure(figure) => group = group.checked_add(figure)?,
            Word::Hundred => group = group.max(1).checked_mul(100)?,
            Word::Scale(scale) => {
                total = total.checked_add(group.max(1).checked_mul(scale)?)?;
                group = 0;
            }
        }
    }
    match read {
        true => total.checked_add(group),
        false => None,
    }
}

/// What one word of a spelled number names.
#[derive(Debug, Clone, Copy)]
enum Word {
    /// A figure of its own: a unit, a teen or a ten.
    Figure(i64),
    /// The hundreds, which multiply the figure in front of them.
    Hundred,
    /// A larger scale, which closes the group in front of it.
    Scale(i64),
}

/// The word that joins the parts of a spelled number without naming a figure.
const JOINING_WORD: &str = "and";

/// What `word` names, with an ORDINAL word read as the cardinal it is the ordinal of.
///
/// The ordinals are written as the cardinal with a suffix, bar the few the language writes
/// another way ([`IRREGULAR_ORDINALS`]), so one reading covers both: the suffix is taken
/// off and the cardinal is looked up.
fn cardinal_word(word: &str) -> Option<Word> {
    let cardinal = IRREGULAR_ORDINALS
        .iter()
        .find(|(ordinal, _)| *ordinal == word)
        .map(|(_, cardinal)| (*cardinal).to_string())
        .or_else(|| word.strip_suffix("ieth").map(|ten| format!("{ten}y")))
        .or_else(|| word.strip_suffix("th").map(ToString::to_string))
        .unwrap_or_else(|| word.to_string());
    for (named, figure) in NUMBER_WORDS {
        if *named == cardinal || *named == word {
            return Some(match *figure {
                100 => Word::Hundred,
                scale if scale >= 1000 => Word::Scale(scale),
                figure => Word::Figure(figure),
            });
        }
    }
    None
}

/// The ordinals the language does not write as the cardinal with a suffix, each with the
/// cardinal it is the ordinal of.
const IRREGULAR_ORDINALS: &[(&str, &str)] = &[
    ("first", "one"),
    ("second", "two"),
    ("third", "three"),
    ("fifth", "five"),
    ("eighth", "eight"),
    ("ninth", "nine"),
    ("twelfth", "twelve"),
];

/// Every word a spelled number is written with, and the figure it names.
const NUMBER_WORDS: &[(&str, i64)] = &[
    ("zero", 0),
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("seventy", 70),
    ("eighty", 80),
    ("ninety", 90),
    ("hundred", 100),
    ("thousand", 1_000),
    ("million", 1_000_000),
    ("billion", 1_000_000_000),
    ("trillion", 1_000_000_000_000),
];

/// The figure the roman numeral `text` writes, read subtractively: a numeral smaller than
/// the one after it is taken off rather than added.
fn roman_figure(text: &str) -> Option<i64> {
    let written = text.to_uppercase();
    let figures: Option<Vec<i64>> = written
        .chars()
        .map(|numeral| {
            ROMAN_NUMERALS
                .iter()
                .find(|(_, written)| written.chars().count() == 1 && written.starts_with(numeral))
                .map(|(figure, _)| *figure)
        })
        .collect();
    let figures = figures?;
    if figures.is_empty() {
        return None;
    }
    let mut read = 0_i64;
    for (at, figure) in figures.iter().enumerate() {
        match figures.get(at + 1) {
            Some(next) if next > figure => read -= figure,
            _ => read += figure,
        }
    }
    Some(read)
}

/// The figure the letters `text` count to, which the letters of the alphabet count in.
fn alphabetic_figure(text: &str) -> Option<i64> {
    let written = text.to_lowercase();
    if written.is_empty() || !written.chars().all(|letter| letter.is_ascii_lowercase()) {
        return None;
    }
    let mut read = 0_i64;
    for letter in written.chars() {
        let place = i64::from(letter as u8 - b'a') + 1;
        read = read.checked_mul(LETTERS)?.checked_add(place)?;
    }
    Some(read)
}

/// The figure the digits of `text` spell, where the text is WRITTEN as the digit pattern
/// `pattern` describes: its digits, the grouping separators that pattern writes, a leading
/// minus sign, and the ordinal suffix an ordinal is written with. A text carrying anything
/// else is not written in that sequence and names no number.
fn decimal_figure(text: &str, pattern: &str) -> Option<i64> {
    let separators: Vec<char> = pattern
        .chars()
        .filter(|held| !held.is_ascii_digit() && *held != OPTIONAL_DIGIT)
        .collect();
    let written = text.trim();
    let negative = written.starts_with(SIGN);
    let figure = written
        .strip_prefix(SIGN)
        .unwrap_or(written)
        .trim_end_matches(|held: char| held.is_ascii_alphabetic());
    if figure.is_empty()
        || !figure
            .chars()
            .all(|held| held.is_ascii_digit() || separators.contains(&held))
    {
        return None;
    }
    let digits: String = figure.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let read = digits.parse::<i64>().ok()?;
    match negative {
        true => Some(-read),
        false => Some(read),
    }
}

/// What a negative figure is written with.
const SIGN: char = '-';

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a whole number is written in the SEQUENCE its picture names.
    ///
    /// The rows span the sequences the notation states and the edges of each: the digit
    /// pattern with and without mandatory digits and grouping, the words as cardinals and
    /// as ordinals in each case the notation writes, the roman numerals including the
    /// subtractive pairs, and the letters of the alphabet past the first of them.
    #[test]
    fn a_number_is_written_in_the_sequence_its_picture_names() {
        // (case, the number, the picture, what it is written as)
        let rows: [(&str, i64, &str, &str); 17] = [
            ("the decimal digits", 12, "1", "12"),
            ("more mandatory digits than the number has", 12, "0001", "0012"),
            ("a grouped number", 1_234_567, "#,##0", "1,234,567"),
            ("a negative number", -12, "1", "-12"),
            ("an ordinal of the digits", 12, "1;o", "12th"),
            ("an ordinal that takes st", 21, "1;o", "21st"),
            ("an ordinal that takes nd", 22, "1;o", "22nd"),
            ("an ordinal that takes rd", 23, "1;o", "23rd"),
            ("a teen, which takes th whatever its last digit is", 13, "1;o", "13th"),
            ("the words of a number", 12, "w", "twelve"),
            ("the words in capitals", 12, "W", "TWELVE"),
            ("the words each capitalised", 12, "Ww", "Twelve"),
            ("the ordinal words of a number", 12, "w;o", "twelfth"),
            ("the roman numerals", 12, "I", "XII"),
            ("the roman numerals in lower case", 12, "i", "xii"),
            ("a roman numeral written subtractively", 1999, "I", "MCMXCIX"),
            ("the letters of the alphabet past the first of them", 27, "a", "aa"),
        ];
        for (case, number, picture, expected) in rows {
            let written = formatted(number, picture);
            assert_eq!(
                written.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?} from {picture:?}, got {written:?}"
            );
        }
    }

    /// RULE: the number a text names is read back out of the SEQUENCE its picture names,
    /// which is the reverse of writing it in that sequence.
    ///
    /// The rows span the same sequences, each read as the cardinal and as the ordinal the
    /// picture names, and the text that names no number in the sequence asked for.
    #[test]
    fn a_number_is_read_back_out_of_the_sequence_its_picture_names() {
        // (case, the text, the picture, the number it names)
        let rows: [(&str, &str, &str, Option<i64>); 17] = [
            ("the decimal digits", "12", "1", Some(12)),
            ("a grouped number", "1,234,567", "#,##0", Some(1_234_567)),
            ("a negative number", "-12", "1", Some(-12)),
            ("an ordinal of the digits", "12th", "1;o", Some(12)),
            ("the words of a number", "twelve", "w", Some(12)),
            ("the words in capitals", "TWELVE", "W", Some(12)),
            ("the words each capitalised", "Twelve", "Ww", Some(12)),
            ("the ordinal words of a number", "twelfth", "w;o", Some(12)),
            (
                "the words of a number carrying every scale",
                "two thousand, seven hundred and eighty-nine",
                "w",
                Some(2789),
            ),
            ("an ordinal word written with a suffix", "twentieth", "w;o", Some(20)),
            ("the roman numerals", "XII", "I", Some(12)),
            ("a roman numeral written subtractively", "MCMXCIX", "I", Some(1999)),
            ("the letters of the alphabet", "aa", "a", Some(27)),
            ("text naming no number in the sequence asked for", "twelve", "I", None),
            (
                // The text has to be WRITTEN as the pattern describes: text carrying
                // anything the pattern does not write names no number in it.
                "text carrying characters the digit pattern does not write",
                "abc12xyz",
                "1",
                None,
            ),
            (
                "a separator the digit pattern does not write",
                "1.234",
                "#,##0",
                None,
            ),
            ("text carrying no digit at all", "-", "1", None),
        ];
        for (case, text, picture, expected) in rows {
            let read = number(text, picture);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} from {text:?} by {picture:?}, got {read:?}"
            );
        }
    }

    /// RULE: a picture whose sequence does not reach the number writes nothing for it, so
    /// no number is written in a sequence that was guessed.
    #[test]
    fn a_sequence_that_does_not_reach_the_number_writes_nothing() {
        // (case, the number, the picture)
        let rows: [(&str, i64, &str); 4] = [
            ("zero in the roman numerals, which carry none", 0, "I"),
            ("a figure past the roman numerals", 4000, "I"),
            ("zero in the letters of the alphabet", 0, "a"),
            ("a picture carrying no digit position at all", 12, "x"),
        ];
        for (case, number, picture) in rows {
            let written = formatted(number, picture);
            assert!(
                written.is_none(),
                "case {case:?}: expected {picture:?} to write nothing, got {written:?}"
            );
        }
    }
}
