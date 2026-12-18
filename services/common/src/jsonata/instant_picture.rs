// SPDX-License-Identifier: CC0-1.0

//! The PICTURE a timestamp is written by, read back into the instant it names.
//!
//! `$toMillis(timestamp, picture)` reads a timestamp whose format the picture describes,
//! and the notation is the one the language describes `$fromMillis` by as well: a
//! component of the instant is written `[` a letter, then how it is presented, `]` — `Y`
//! the year, `M` the month, `D` the day of the month, `H` the hour of the day, `h` the hour
//! of the half-day, `P` which half-day, `m` the minute, `s` the second, `f` the fraction, `F`
//! the day of the week, `Z` and `z` the timezone the instant is written in — and everything
//! outside the brackets is text the timestamp writes exactly as the picture does. A `[[`
//! writes one bracket.
//!
//! The engine ([`::jsonata_rs`]) binds `$toMillis` and reads only the ISO 8601 form with
//! it, answering NOTHING at all for a timestamp written any other way whatever picture the
//! call gives, so the picture is read here.
//!
//! A picture carrying a component this reading does not place in an instant is a picture no
//! instant is read by: nothing is answered for it, rather than an instant assembled out of
//! the components that were understood.
//!
//! Nothing here is bounded by anything of its own: the picture is part of the expression,
//! bounded in bytes before it is parsed, and the timestamp is one string of a document the
//! seam already bounds.

/// The instant `text` names when it is written as `picture` describes, in milliseconds
/// since the Unix epoch, or `None` when the text is not written that way at all.
pub(super) fn epoch_millis(text: &str, picture: &str) -> Option<i64> {
    let items = items(picture)?;
    let mut read = Instant::default();
    let mut left = text;
    for item in &items {
        left = match item {
            Item::Literal(written) => left.strip_prefix(written.as_str())?,
            Item::Component(component) => read.take(component, left)?,
        };
    }
    if !left.is_empty() {
        return None;
    }
    read.millis()
}

/// One item of a picture: text the timestamp writes as it stands, or a component of the
/// instant it carries.
#[derive(Debug)]
enum Item {
    Literal(String),
    Component(Component),
}

/// One component of the instant a picture names: which part of it, and how that part is
/// written.
#[derive(Debug)]
struct Component {
    /// The part of the instant, as the notation's own letter for it.
    part: char,
    /// How many digits the part is written with, where it is written as digits: the width
    /// the picture's own digit pattern states.
    digits: usize,
    /// Whether the part is written as a NAME rather than as digits, which the notation
    /// writes `N`, `n` or `Nn`.
    named: bool,
}

/// `picture` read into its items, or `None` for a picture the notation does not admit: a
/// bracket that does not close, or a component written with no letter at all.
fn items(picture: &str) -> Option<Vec<Item>> {
    let written: Vec<char> = picture.chars().collect();
    let mut items: Vec<Item> = Vec::new();
    let mut literal = String::new();
    let mut at = 0_usize;
    while at < written.len() {
        match written[at] {
            OPENING if written.get(at + 1) == Some(&OPENING) => {
                literal.push(OPENING);
                at += 2;
            }
            CLOSING if written.get(at + 1) == Some(&CLOSING) => {
                literal.push(CLOSING);
                at += 2;
            }
            OPENING => {
                let closes = written[at..].iter().position(|written| *written == CLOSING)?;
                let named: String = written[at + 1..at + closes].iter().collect();
                if !literal.is_empty() {
                    items.push(Item::Literal(::std::mem::take(&mut literal)));
                }
                items.push(Item::Component(component(&named)?));
                at += closes + 1;
            }
            character => {
                literal.push(character);
                at += 1;
            }
        }
    }
    if !literal.is_empty() {
        items.push(Item::Literal(literal));
    }
    Some(items)
}

/// What opens and closes a component of a picture.
const OPENING: char = '[';
const CLOSING: char = ']';

/// One component's own text, read into the part it names and how that part is written.
///
/// The notation allows whitespace inside a component (it is what lets a long picture be
/// written over several lines), so it is dropped before the text is read. A width modifier
/// — the `,3-5` the notation writes after the presentation — states how many digits are
/// written where the presentation itself does not, so it is read as that width.
fn component(written: &str) -> Option<Component> {
    let written: String = written.chars().filter(|held| !held.is_whitespace()).collect();
    let mut characters = written.chars();
    let part = characters.next()?;
    let presentation: String = characters.collect();
    let (presentation, width) = match presentation.split_once(WIDTH) {
        Some((presentation, width)) => (presentation.to_string(), Some(width.to_string())),
        None => (presentation, None),
    };
    let named = presentation
        .chars()
        .all(|held| NAME_PRESENTATIONS.contains(&held))
        && !presentation.is_empty();
    let digits = match presentation.chars().filter(char::is_ascii_digit).count() {
        0 => width
            .and_then(|width| {
                width
                    .split('-')
                    .next()
                    .and_then(|least| least.parse::<usize>().ok())
            })
            .unwrap_or(0),
        counted => counted,
    };
    Some(Component {
        part,
        digits,
        named,
    })
}

/// What the notation writes a width modifier after, and the presentations that write a
/// part as a NAME.
const WIDTH: char = ',';
const NAME_PRESENTATIONS: &[char] = &['N', 'n'];

/// The parts of an instant a picture may name, read out of a timestamp.
#[derive(Debug, Default)]
struct Instant {
    year: Option<i32>,
    month: Option<u32>,
    day: Option<u32>,
    hour: Option<u32>,
    minute: Option<u32>,
    second: Option<u32>,
    fraction: Option<u32>,
    /// Whether the hour named is one of the second half-day, for a timestamp written on a
    /// twelve-hour clock.
    afternoon: Option<bool>,
    /// The offset from UTC the timestamp is written at, in minutes.
    offset: Option<i32>,
}

impl Instant {
    /// Read `component` off the front of `text`, and answer what is left of it.
    fn take<'t>(&mut self, component: &Component, text: &'t str) -> Option<&'t str> {
        match component.part {
            YEAR => {
                let (read, left) = figure(text, component.digits, 6)?;
                self.year = Some(i32::try_from(read).ok()?);
                Some(left)
            }
            MONTH if component.named => {
                let (read, left) = name(text, MONTH_NAMES)?;
                self.month = Some(read);
                Some(left)
            }
            MONTH => {
                let (read, left) = figure(text, component.digits, 2)?;
                self.month = Some(held(read, 1..=12)?);
                Some(left)
            }
            DAY => {
                let (read, left) = figure(text, component.digits, 2)?;
                self.day = Some(held(read, 1..=31)?);
                Some(left)
            }
            // Each hour is held to the range its OWN clock writes, so a figure outside it
            // names no hour of a day rather than one the arithmetic below would carry past
            // what the figure holds.
            HOUR_OF_DAY => {
                let (read, left) = figure(text, component.digits, 2)?;
                self.hour = Some(held(read, 0..=23)?);
                Some(left)
            }
            HOUR_OF_HALF_DAY => {
                let (read, left) = figure(text, component.digits, 2)?;
                self.hour = Some(held(read, 1..=12)?);
                Some(left)
            }
            MINUTE => {
                let (read, left) = figure(text, component.digits, 2)?;
                self.minute = Some(held(read, 0..=59)?);
                Some(left)
            }
            SECOND => {
                let (read, left) = figure(text, component.digits, 2)?;
                // A leap second is the sixty-first of its minute, which the calendar this
                // reads against carries as the one past the last.
                self.second = Some(held(read, 0..=60)?);
                Some(left)
            }
            FRACTION => {
                let (read, digits, left) = fraction(text, component.digits)?;
                // The digits are a FRACTION of a second, so what they name depends on how
                // many of them the TEXT wrote: one digit is a tenth, three a thousandth.
                let scale = 10_u64.pow(3 - u32::try_from(digits).ok()?.min(3));
                self.fraction = Some(held(read * scale, 0..=999)?);
                Some(left)
            }
            HALF_DAY => {
                let (afternoon, left) = half_day(text)?;
                self.afternoon = Some(afternoon);
                Some(left)
            }
            // The day of the WEEK is named by the date itself, so a timestamp carrying it
            // carries nothing the instant is not already read from: the name is read off
            // and dropped.
            DAY_OF_WEEK if component.named => {
                let (_, left) = name(text, DAY_NAMES)?;
                Some(left)
            }
            TIMEZONE | TIMEZONE_NAMED => {
                let (offset, left) = offset(text)?;
                self.offset = Some(offset);
                Some(left)
            }
            _ => None,
        }
    }

    /// The instant the parts read name, in milliseconds since the Unix epoch.
    ///
    /// A part the picture does not name is the least value it can hold — the first month,
    /// the first day, midnight — which is what a timestamp written without it names. A
    /// timestamp naming no YEAR names no instant at all.
    fn millis(&self) -> Option<i64> {
        let hour = match (self.hour, self.afternoon) {
            // Twelve on a twelve-hour clock is the hour the day's halves begin with: noon
            // in the afternoon, midnight in the morning.
            (Some(12), Some(false)) => 0,
            (Some(hour), Some(false)) => hour,
            (Some(12), Some(true)) => 12,
            (Some(hour), Some(true)) => hour.checked_add(12)?,
            (Some(hour), None) => hour,
            (None, _) => 0,
        };
        let date = ::chrono::NaiveDate::from_ymd_opt(
            self.year?,
            self.month.unwrap_or(1),
            self.day.unwrap_or(1),
        )?;
        let instant = date.and_hms_milli_opt(
            hour,
            self.minute.unwrap_or(0),
            self.second.unwrap_or(0),
            self.fraction.unwrap_or(0),
        )?;
        let offset = i64::from(self.offset.unwrap_or(0)) * 60 * 1000;
        instant.and_utc().timestamp_millis().checked_sub(offset)
    }
}

/// The letters the notation names each part of an instant with.
const YEAR: char = 'Y';
const MONTH: char = 'M';
const DAY: char = 'D';
const HOUR_OF_DAY: char = 'H';
const HOUR_OF_HALF_DAY: char = 'h';
const HALF_DAY: char = 'P';
const MINUTE: char = 'm';
const SECOND: char = 's';
const FRACTION: char = 'f';
const DAY_OF_WEEK: char = 'F';
const TIMEZONE: char = 'Z';
const TIMEZONE_NAMED: char = 'z';

/// The figure at the front of `text`: exactly `written` digits where the picture states a
/// width, and at most `most` of them where it states none.
///
/// A width the picture states is held to `most` as well, since no part of an instant is
/// written with more digits than that: a picture naming a wider one names a figure no part
/// of an instant holds, and the figure a caller's text then wrote is read as the part's own
/// width rather than as the figure that width would admit.
fn figure(text: &str, written: usize, most: usize) -> Option<(u64, &str)> {
    let digits: String = match written.min(most) {
        0 | 1 => text.chars().take(most).take_while(char::is_ascii_digit).collect(),
        written => {
            let taken: String = text.chars().take(written).collect();
            match taken.chars().count() == written && taken.chars().all(|held| held.is_ascii_digit())
            {
                true => taken,
                false => return None,
            }
        }
    };
    if digits.is_empty() {
        return None;
    }
    let read = digits.parse::<u64>().ok()?;
    Some((read, text.get(digits.len()..)?))
}

/// The fraction of a second at the front of `text`, with HOW MANY digits were read: the
/// scale the digits name follows from that count rather than from the picture's own width,
/// because a picture that states none (`[f]`) reads however many the text wrote.
fn fraction(text: &str, written: usize) -> Option<(u64, usize, &str)> {
    let digits: String = match written {
        0 => text.chars().take(3).take_while(char::is_ascii_digit).collect(),
        written => {
            let taken: String = text.chars().take(written.min(3)).collect();
            match taken.chars().count() == written.min(3)
                && taken.chars().all(|held| held.is_ascii_digit())
            {
                true => taken,
                false => return None,
            }
        }
    };
    if digits.is_empty() {
        return None;
    }
    let read = digits.parse::<u64>().ok()?;
    Some((read, digits.len(), text.get(digits.len()..)?))
}

/// `read` as the part of an instant it names, or `None` for a figure outside the range that
/// part holds — which names no instant rather than one the figure was folded into.
fn held(read: u64, range: ::std::ops::RangeInclusive<u32>) -> Option<u32> {
    let read = u32::try_from(read).ok()?;
    range.contains(&read).then_some(read)
}

/// The name at the front of `text`, as the ONE-BASED place of it in `names`: the whole name
/// or the three-letter abbreviation of it, read without regard to case, as the notation
/// writes a name in either form.
fn name<'t>(text: &'t str, names: &[&str]) -> Option<(u32, &'t str)> {
    for (at, named) in names.iter().enumerate() {
        for written in [*named, named.get(..ABBREVIATED).unwrap_or(named)] {
            // Read with `get`, never by indexing: the text is a caller's, so a name whose
            // length falls inside a character of it must answer "not this name" rather
            // than end the evaluation.
            if text
                .get(..written.len())
                .is_some_and(|front| front.eq_ignore_ascii_case(written))
            {
                return Some((u32::try_from(at + 1).ok()?, text.get(written.len()..)?));
            }
        }
    }
    None
}

/// How many letters an abbreviated name is written with.
const ABBREVIATED: usize = 3;

/// The names of the months and of the days of the week, in the order the notation numbers
/// them: the month names from January, the day names from Monday, which is the day the
/// notation numbers first.
const MONTH_NAMES: &[&str] = &[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAY_NAMES: &[&str] = &[
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Which half of the day the front of `text` names, written in either case.
fn half_day(text: &str) -> Option<(bool, &str)> {
    for (written, afternoon) in HALF_DAYS {
        if text
            .get(..written.len())
            .is_some_and(|front| front.eq_ignore_ascii_case(written))
        {
            return Some((*afternoon, text.get(written.len()..)?));
        }
    }
    None
}

/// How each half of the day is written, and whether it is the second.
const HALF_DAYS: &[(&str, bool)] = &[
    ("a.m.", false),
    ("p.m.", true),
    ("am", false),
    ("pm", true),
];

/// The offset from UTC the front of `text` is written at, in minutes: `Z` for the instant
/// written in UTC itself, and a sign followed by hours and optionally minutes otherwise.
fn offset(text: &str) -> Option<(i32, &str)> {
    if let Some(left) = text.strip_prefix(UTC_DESIGNATOR) {
        return Some((0, left));
    }
    let sign = match text.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let written: String = text
        .get(1..)
        .unwrap_or_default()
        .chars()
        .take_while(|held| held.is_ascii_digit() || *held == ':')
        .collect();
    let digits: String = written.chars().filter(char::is_ascii_digit).collect();
    let (hours, minutes) = match digits.len() {
        1 | 2 => (digits.parse::<i32>().ok()?, 0),
        3 => (
            digits.get(..1)?.parse::<i32>().ok()?,
            digits.get(1..)?.parse::<i32>().ok()?,
        ),
        4 => (
            digits.get(..2)?.parse::<i32>().ok()?,
            digits.get(2..)?.parse::<i32>().ok()?,
        ),
        _ => return None,
    };
    Some((
        sign * (hours * 60 + minutes),
        text.get(1 + written.len()..)?,
    ))
}

/// What a timestamp written in UTC itself carries where its offset is written.
const UTC_DESIGNATOR: char = 'Z';

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a timestamp written as its picture describes names the instant its components
    /// name, whatever order and form the picture writes them in.
    ///
    /// The rows span the components the notation names and the forms each is written in:
    /// the year, the month as digits and as a name, the day, the two clocks and the
    /// half-day, the minute, the second, the fraction, the day of the week the date itself
    /// names, and the offset a timestamp is written at.
    #[test]
    fn a_timestamp_written_as_its_picture_names_its_instant() {
        // (case, the timestamp, the picture, the milliseconds it names)
        let rows: [(&str, &str, &str, i64); 13] = [
            ("a day written the other way round", "13/04/2020", "[D01]/[M01]/[Y0001]", 1_586_736_000_000),
            ("the same day in the order the ISO form writes", "2020-04-13", "[Y0001]-[M01]-[D01]", 1_586_736_000_000),
            ("a month written as its name", "13 April 2020", "[D01] [MNn] [Y0001]", 1_586_736_000_000),
            ("a month written as its abbreviation", "13 Apr 2020", "[D01] [MNn] [Y0001]", 1_586_736_000_000),
            ("a day and a time of day", "2020-04-13 06:30", "[Y0001]-[M01]-[D01] [H01]:[m01]", 1_586_759_400_000),
            ("a second", "2020-04-13 06:30:15", "[Y0001]-[M01]-[D01] [H01]:[m01]:[s01]", 1_586_759_415_000),
            ("a fraction of a second", "2020-04-13 06:30:15.250", "[Y0001]-[M01]-[D01] [H01]:[m01]:[s01].[f001]", 1_586_759_415_250),
            (
                // A picture that states no width for the fraction reads however many
                // digits the TEXT wrote, so what they name follows from that count.
                "a fraction written with no width in the picture",
                "2020-04-13 06:30:15.25",
                "[Y0001]-[M01]-[D01] [H01]:[m01]:[s01].[f]",
                1_586_759_415_250,
            ),
            (
                "one digit of fraction written with no width in the picture",
                "2020-04-13 06:30:15.2",
                "[Y0001]-[M01]-[D01] [H01]:[m01]:[s01].[f]",
                1_586_759_415_200,
            ),
            ("an afternoon on the twelve-hour clock", "2020-04-13 06:30 pm", "[Y0001]-[M01]-[D01] [h01]:[m01] [P]", 1_586_802_600_000),
            ("midnight on the twelve-hour clock", "2020-04-13 12:00 am", "[Y0001]-[M01]-[D01] [h01]:[m01] [P]", 1_586_736_000_000),
            ("an offset east of UTC", "2020-04-13T06:30+02:00", "[Y0001]-[M01]-[D01]T[H01]:[m01][Z]", 1_586_752_200_000),
            ("the day of the week the date itself names", "Mon 13 April 2020", "[FNn] [D01] [MNn] [Y0001]", 1_586_736_000_000),
        ];
        for (case, text, picture, expected) in rows {
            let read = epoch_millis(text, picture);
            assert_eq!(
                read,
                Some(expected),
                "case {case:?}: expected {expected} from {text:?} by {picture:?}, got {read:?}"
            );
        }
    }

    /// RULE: a timestamp that is not written as its picture describes names no instant, so
    /// nothing is answered for it rather than an instant assembled out of part of it.
    #[test]
    fn a_timestamp_the_picture_does_not_describe_names_nothing() {
        // (case, the timestamp, the picture)
        let rows: [(&str, &str, &str); 13] = [
            ("text where the picture writes its own", "13-04-2020", "[D01]/[M01]/[Y0001]"),
            ("fewer digits than the picture writes", "3/04/2020", "[D01]/[M01]/[Y0001]"),
            ("text left over after the picture", "13/04/2020 extra", "[D01]/[M01]/[Y0001]"),
            ("a month name the calendar does not carry", "13 Smarch 2020", "[D01] [MNn] [Y0001]"),
            ("a day the month does not carry", "31/02/2020", "[D01]/[M01]/[Y0001]"),
            ("a picture naming no year", "04/13", "[M01]/[D01]"),
            (
                // The text is a caller's, so a name whose length falls INSIDE a character
                // of it is read as no name rather than ending the evaluation.
                "a name whose length falls inside a character of the text",
                "13 A\u{00E9}r 2020",
                "[D01] [MNn] [Y0001]",
            ),
            (
                "a half-day whose length falls inside a character of the text",
                "2020-04-13 06:30 a\u{00E9}",
                "[Y0001]-[M01]-[D01] [h01]:[m01] [P]",
            ),
            (
                // A picture naming a width no part of an instant is written with names no
                // figure of one, and the figure the text then wrote is outside the range
                // that part holds.
                "an hour written with a width the clock does not reach",
                "4294967295pm",
                "[h,10][P]",
            ),
            ("an hour outside the day", "2020-04-13 42:30", "[Y0001]-[M01]-[D01] [H01]:[m01]"),
            (
                "an hour outside the half-day",
                "2020-04-13 13:30 pm",
                "[Y0001]-[M01]-[D01] [h01]:[m01] [P]",
            ),
            ("a minute outside the hour", "2020-04-13 06:99", "[Y0001]-[M01]-[D01] [H01]:[m01]"),
            ("a month outside the year", "13/13/2020", "[D01]/[M01]/[Y0001]"),
        ];
        for (case, text, picture) in rows {
            let read = epoch_millis(text, picture);
            assert!(
                read.is_none(),
                "case {case:?}: expected {text:?} by {picture:?} to name no instant, got {read:?}"
            );
        }
    }
}
