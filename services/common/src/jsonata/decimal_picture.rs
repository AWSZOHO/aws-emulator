// SPDX-License-Identifier: CC0-1.0

//! The DECIMAL PICTURE a number is formatted by, and the plain rendering of one.
//!
//! `$formatNumber(number, picture [, options])` is the language's own numeric formatting,
//! defined by reference to the `format-number` function of XPath: the picture is a
//! sub-language of its own, in which `0` is a digit the result always writes, `#` one it
//! writes only where the number has it, `,` separates groups of digits, `.` separates the
//! integer part from the fraction, `%` and `‰` scale the number by a hundred and by a
//! thousand, `e` opens an exponent, and a `;` splits the picture into the one a positive
//! number is written by and the one a negative number is.
//!
//! This is that sub-language, read once: the picture is split into its two sub-pictures,
//! each sub-picture into the prefix, the integer digits, the fraction digits, the exponent
//! and the suffix, and the number is then written by what they say. Every symbol the
//! reading looks for can be CHOSEN by a call (the `options` the language's third parameter
//! takes), so the characters are parameters of the reading rather than constants of it.
//!
//! Nothing here is bounded by anything of its own: a picture is part of the expression,
//! which is bounded in bytes before it is parsed at all, and the result is as long as the
//! digits of one double plus that picture.

/// The symbols a picture is read with: the language's own defaults, as a call's `options`
/// may replace each.
///
/// Each is one character, which is what the `decimal-format` properties a call may choose
/// are, and each is named here exactly as that property is named in the object a call hands
/// in. The two properties that name a WORD rather than a character — what an infinite
/// number and what a number that is not one are written as — are the notation's own
/// ([`INFINITE`], [`NOT_A_NUMBER`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct Symbols {
    /// What separates the integer part from the fraction (`decimal-separator`).
    pub(super) decimal: char,
    /// What separates groups of digits (`grouping-separator`).
    pub(super) grouping: char,
    /// What marks a number scaled by a hundred (`percent`).
    pub(super) percent: char,
    /// What marks a number scaled by a thousand (`per-mille`).
    pub(super) per_mille: char,
    /// The digit zero, whose nine successors are the other digits (`zero-digit`).
    pub(super) zero: char,
    /// What stands for a digit the result writes only where the number has one (`digit`).
    pub(super) digit: char,
    /// What splits the picture into its two sub-pictures (`pattern-separator`).
    pub(super) pattern: char,
    /// What marks a negative number written by a picture that carries one sub-picture
    /// (`minus-sign`).
    pub(super) minus: char,
}

impl Default for Symbols {
    /// The defaults the language's own `decimal-format` declares.
    fn default() -> Self {
        Self {
            decimal: '.',
            grouping: ',',
            percent: '%',
            per_mille: '\u{2030}',
            zero: '0',
            digit: '#',
            pattern: ';',
            minus: '-',
        }
    }
}

/// What an infinite number, and a number that is not one, are written as.
const INFINITE: &str = "Infinity";
const NOT_A_NUMBER: &str = "NaN";

/// `number` written by `picture`, or `None` for a picture the notation does not admit.
///
/// The sub-picture a number is written by is the first where the number is positive or the
/// picture carries only one, and the second where it is negative and the picture carries
/// two. A negative number written by a single sub-picture is that writing with the minus
/// sign in front of it, which is what the notation says of a picture that states no
/// negative form of its own.
pub(super) fn formatted(number: f64, picture: &str, symbols: &Symbols) -> Option<String> {
    let mut sub: Vec<&str> = picture.split(symbols.pattern).collect();
    if sub.len() > 2 {
        return None;
    }
    let stated = sub.len();
    let negative = number.is_sign_negative();
    let chosen = match (negative, stated) {
        (true, 2) => sub.remove(1),
        _ => sub[0],
    };
    let read = read(chosen, symbols)?;
    if number.is_nan() {
        return Some(NOT_A_NUMBER.to_string());
    }
    let mut written = String::new();
    // The minus sign the notation adds where the picture states no negative sub-picture of
    // its own.
    if negative && stated == 1 {
        written.push(symbols.minus);
    }
    written.push_str(&read.prefix);
    // The number the digits are written from: the figure the picture SCALES, since a picture
    // carrying one of the scaling marks writes a hundred or a thousand times the number.
    // A figure that is not finite — one the scaling itself carried past what a double holds
    // included — is written as the word the notation writes for it, since no digit position
    // names it.
    let scaled = number.abs() * read.scale;
    if !scaled.is_finite() {
        written.push_str(INFINITE);
        written.push_str(&read.suffix);
        return Some(written);
    }
    match read.exponent {
        Some(exponent) => written.push_str(&scientific(scaled, &read, exponent, symbols)),
        None => written.push_str(&digits(scaled, &read, symbols)),
    }
    written.push_str(&read.suffix);
    Some(written)
}

/// ONE sub-picture, read into what it says about the result.
#[derive(Debug)]
struct Read {
    /// The text written in front of the digits.
    prefix: String,
    /// The text written after them.
    suffix: String,
    /// The fewest digits the integer part writes, which is how many of its digits the
    /// picture wrote as the zero digit.
    integer_minimum: usize,
    /// The fewest digits the fraction writes.
    fraction_minimum: usize,
    /// The most digits it writes, which is how many digit positions the picture wrote after
    /// the decimal separator.
    fraction_maximum: usize,
    /// How many digits one group holds, or `None` for a picture that separates none.
    grouping: Option<usize>,
    /// What the number is scaled by: a hundred for a percent, a thousand for a per-mille,
    /// and one otherwise.
    scale: f64,
    /// The fewest digits an exponent writes, for a picture that carries one.
    exponent: Option<usize>,
}

/// `sub` read into [`Read`], or `None` for a sub-picture the notation does not admit: one
/// carrying no digit position at all, more than one decimal separator, or a digit position
/// the notation does not allow where it is written.
fn read(sub: &str, symbols: &Symbols) -> Option<Read> {
    let active = |character: char| {
        character == symbols.digit
            || character == symbols.decimal
            || character == symbols.grouping
            || is_digit(character, symbols)
            || character == EXPONENT
    };
    let written: Vec<char> = sub.chars().collect();
    let from = written.iter().position(|character| active(*character))?;
    let to = written.iter().rposition(|character| active(*character))?;
    let prefix: String = written[..from].iter().collect();
    let suffix: String = written[to + 1..].iter().collect();
    // The exponent, which is everything after an `e` the mantissa is followed by: it is a
    // digit position of its own, so it is read off before the mantissa is.
    let mantissa: String = written[from..=to].iter().collect();
    let (mantissa, exponent) = match mantissa.split_once(EXPONENT) {
        Some((mantissa, exponent)) if exponent.chars().all(|digit| is_digit(digit, symbols)) => {
            (mantissa.to_string(), Some(exponent.chars().count()))
        }
        Some(_) => return None,
        None => (mantissa, None),
    };
    let (integer, fraction) = match mantissa.split_once(symbols.decimal) {
        Some((integer, fraction)) => (integer.to_string(), Some(fraction.to_string())),
        None => (mantissa, None),
    };
    if fraction
        .as_deref()
        .is_some_and(|fraction| fraction.contains(symbols.decimal))
    {
        return None;
    }
    let grouped: Vec<char> = integer.chars().collect();
    let grouping = grouped
        .iter()
        .rposition(|character| *character == symbols.grouping)
        .map(|at| grouped[at + 1..].len());
    Some(Read {
        prefix,
        suffix,
        integer_minimum: grouped
            .iter()
            .filter(|character| is_digit(**character, symbols))
            .count(),
        fraction_minimum: fraction
            .as_deref()
            .map(|fraction| {
                fraction
                    .chars()
                    .filter(|character| is_digit(*character, symbols))
                    .count()
            })
            .unwrap_or_default(),
        fraction_maximum: fraction
            .as_deref()
            .map(|fraction| fraction.chars().count())
            .unwrap_or_default(),
        grouping: grouping.filter(|group| *group > 0),
        scale: scale(&prefix_and_suffix(&written[..from], &written[to + 1..]), symbols),
        exponent,
    })
}

/// The prefix and the suffix together, which is where a picture writes the mark that
/// scales the number.
fn prefix_and_suffix(prefix: &[char], suffix: &[char]) -> String {
    prefix.iter().chain(suffix.iter()).collect()
}

/// What a picture whose prefix or suffix carries one of the scaling marks scales the number
/// by.
fn scale(around: &str, symbols: &Symbols) -> f64 {
    if around.contains(symbols.percent) {
        return 100.0;
    }
    if around.contains(symbols.per_mille) {
        return 1000.0;
    }
    1.0
}

/// `number` written as the digits `read` says, with the groups it separates.
fn digits(number: f64, read: &Read, symbols: &Symbols) -> String {
    let rounded = format!("{:.*}", read.fraction_maximum, number);
    let (integer, fraction) = match rounded.split_once('.') {
        Some((integer, fraction)) => (integer.to_string(), fraction.to_string()),
        None => (rounded, String::new()),
    };
    // The fraction keeps every digit the number has up to the most the picture writes, and
    // the zeros past the fewest it writes are dropped.
    let fraction = fraction.trim_end_matches('0');
    let fraction = match fraction.chars().count() < read.fraction_minimum {
        true => format!(
            "{fraction}{}",
            "0".repeat(read.fraction_minimum - fraction.chars().count())
        ),
        false => fraction.to_string(),
    };
    let integer = match integer.chars().count() < read.integer_minimum {
        true => format!(
            "{}{integer}",
            "0".repeat(read.integer_minimum - integer.chars().count())
        ),
        false => integer,
    };
    // A picture whose integer part writes no digit at all drops the leading zero of a
    // number below one, which is what `#.##` says.
    let integer = match read.integer_minimum == 0 && integer == "0" {
        true => String::new(),
        false => integer,
    };
    let mut written = grouped(&integer, read.grouping, symbols);
    if !fraction.is_empty() {
        written.push(symbols.decimal);
        written.push_str(&fraction);
    }
    in_digits(&written, symbols)
}

/// `number` written in the scientific notation a picture carrying an exponent asks for.
///
/// The power is computed from the figure's own base-ten logarithm rather than by dividing
/// until the mantissa is in range, so the normalisation is one step whatever the figure is
/// and no loop can fail to end on a figure at the ends of what a double holds.
///
/// The mandatory digits the picture writes in front of the point are held to the
/// significant digits a double carries ([`MOST_MANTISSA_DIGITS`]): a picture naming more
/// names a mantissa no number of this language holds, and the figure that range is read
/// against has to stay a finite one for the power to be a figure at all.
fn scientific(number: f64, read: &Read, exponent: usize, symbols: &Symbols) -> String {
    // The range the mantissa is brought into, which is one digit for every picture that
    // carries an exponent at all.
    let digits_written = read.integer_minimum.clamp(1, MOST_MANTISSA_DIGITS);
    let least = 10_f64.powi(i32::try_from(digits_written).unwrap_or(1) - 1);
    let power = match number == 0.0 {
        true => 0,
        false => {
            // Both logarithms are of a finite figure inside the range a double's own
            // exponent reaches, so the difference is a figure of a few hundred at most.
            let magnitude = (number.abs().log10().floor() as i32)
                .saturating_sub(least.log10().floor() as i32);
            // The logarithm of a figure at the edge of a power of ten can fall on either
            // side of it, so the one step that may be needed is taken.
            let scaled = number / 10_f64.powi(magnitude);
            match scaled.abs() {
                scaled if scaled >= least * 10.0 => magnitude.saturating_add(1),
                scaled if scaled < least => magnitude.saturating_sub(1),
                _ => magnitude,
            }
        }
    };
    let mantissa = match power == 0 {
        true => number,
        false => number / 10_f64.powi(power),
    };
    // A mantissa the normalisation could not bring into range is no figure the digits of a
    // picture name, so the word the notation writes for one is written instead.
    if !mantissa.is_finite() {
        return INFINITE.to_string();
    }
    let digits = digits(mantissa, read, symbols);
    let sign = match power < 0 {
        true => symbols.minus.to_string(),
        false => String::new(),
    };
    let written = format!("{:0>width$}", power.abs(), width = exponent);
    format!("{digits}{EXPONENT}{sign}{}", in_digits(&written, symbols))
}

/// The significant digits a double carries, which is as many as a mantissa written in front
/// of an exponent can name.
const MOST_MANTISSA_DIGITS: usize = 17;

/// `integer` with its digits separated into groups of `grouping`.
fn grouped(integer: &str, grouping: Option<usize>, symbols: &Symbols) -> String {
    let Some(group) = grouping else {
        return integer.to_string();
    };
    let digits: Vec<char> = integer.chars().collect();
    let mut written = String::new();
    for (at, digit) in digits.iter().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(group) {
            written.push(symbols.grouping);
        }
        written.push(*digit);
    }
    written
}

/// `written` with every ASCII digit written as the digit the symbols say, for a call that
/// chose a zero digit of another script.
fn in_digits(written: &str, symbols: &Symbols) -> String {
    if symbols.zero == '0' {
        return written.to_string();
    }
    written
        .chars()
        .map(|character| match character.to_digit(10) {
            Some(digit) => ::std::char::from_u32(symbols.zero as u32 + digit)
                .unwrap_or(character),
            None => character,
        })
        .collect()
}

/// Whether `character` is one of the ten digits the symbols say, which is what a picture
/// writes a MANDATORY digit position as.
fn is_digit(character: char, symbols: &Symbols) -> bool {
    let zero = symbols.zero as u32;
    (character as u32) >= zero && (character as u32) < zero + 10
}

/// What opens the exponent of a picture that carries one.
const EXPONENT: char = 'e';

/// `number` as the LANGUAGE writes one plainly, for a message that names it: a whole number
/// with no fractional part, and every other number as its own digits.
pub(super) fn plain(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        return format!("{number:.0}");
    }
    format!("{number}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a number is written by what its picture says, position by position.
    ///
    /// The rows span what the notation states: the mandatory and the optional digit, the
    /// grouping separator, the fraction's fewest and most digits, the two scaling marks,
    /// the negative sub-picture, the exponent, and the number a picture writes a name for.
    /// Every expected value is the one the notation's own definition gives.
    #[test]
    fn a_number_is_written_by_its_picture() {
        // (case, the number, the picture, what it is written as)
        let rows: [(&str, f64, &str, &str); 20] = [
            ("a grouped number with two fraction digits", 1234.5, "#,##0.00", "1,234.50"),
            ("a number shorter than the mandatory digits", 7.0, "0000", "0007"),
            ("optional digits the number does not have", 7.0, "####", "7"),
            ("a fraction rounded to the digits written", 1.239, "0.00", "1.24"),
            ("a fraction shorter than the digits written", 1.2, "0.00", "1.20"),
            ("optional fraction digits the number lacks", 1.2, "0.##", "1.2"),
            ("a number below one with no integer digit", 0.25, "#.##", ".25"),
            ("a number below one with a mandatory digit", 0.25, "0.##", "0.25"),
            ("a percent", 0.456, "0.0%", "45.6%"),
            ("a per-mille", 0.456, "0.0\u{2030}", "456.0\u{2030}"),
            ("a negative number with one sub-picture", -1234.5, "#,##0.00", "-1,234.50"),
            (
                "a negative number with a sub-picture of its own",
                -1234.5,
                "#,##0.00;(#,##0.00)",
                "(1,234.50)",
            ),
            ("a positive number with two sub-pictures", 1234.5, "#,##0.00;(#,##0.00)", "1,234.50"),
            ("an exponent", 12345.6, "0.00e0", "1.23e4"),
            ("a negative exponent", 0.0123, "0.00e0", "1.23e-2"),
            ("a number that is not one", f64::NAN, "0.00", "NaN"),
            ("an infinite number", f64::INFINITY, "0.00", "Infinity"),
            (
                // The SCALING itself can carry a finite figure past what a double holds,
                // which is the same answer.
                "a figure the scaling carries past what a double holds",
                1e308,
                "0.00e0%",
                "Infinity%",
            ),
            ("the figure at the edge of a power of ten", 1000.0, "0.00e0", "1.00e3"),
            ("zero written with an exponent", 0.0, "0.00e0", "0.00e0"),
        ];
        let symbols = Symbols::default();
        for (case, number, picture, expected) in rows {
            let written = formatted(number, picture, &symbols);
            assert_eq!(
                written.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?} from {picture:?}, got {written:?}"
            );
        }
    }

    /// RULE: the symbols the reading is made with are the ones a call CHOSE, so a picture
    /// written with other characters is read by them.
    #[test]
    fn a_picture_is_read_with_the_symbols_a_call_chose() {
        let symbols = Symbols {
            decimal: ',',
            grouping: '.',
            ..Symbols::default()
        };
        let written = formatted(1234.5, "#.##0,00", &symbols);
        assert_eq!(
            written.as_deref(),
            Some("1.234,50"),
            "a picture written with the chosen separators must be read by them, got {written:?}"
        );
    }

    /// RULE: a picture the notation does not admit is no formatting at all.
    #[test]
    fn a_picture_the_notation_does_not_admit_is_refused() {
        // (case, the picture)
        let rows: [(&str, &str); 4] = [
            ("a picture carrying no digit position", "abc"),
            ("a picture of three sub-pictures", "0.0;0.0;0.0"),
            ("a picture carrying two decimal separators", "0.0.0"),
            ("an exponent that is no digit position", "0.0e#"),
        ];
        let symbols = Symbols::default();
        for (case, picture) in rows {
            let written = formatted(1.0, picture, &symbols);
            assert!(
                written.is_none(),
                "case {case:?}: expected {picture:?} to be refused, got {written:?}"
            );
        }
    }
}
