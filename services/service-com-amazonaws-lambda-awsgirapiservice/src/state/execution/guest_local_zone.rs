// SPDX-License-Identifier: CC0-1.0

//! The LOCAL TIME ZONE of one execution environment: the zone the invocation's `TZ` names, as
//! the readings a POSIX program takes of its own local time report it.
//!
//! `TZ` is one of the variables a managed runtime's sandbox publishes and a function MAY set
//! (`crate::state::environment_rules` reserves it under no name), so a function that configures
//! a zone runs in that zone: `time.tzname` names it, `time.timezone` and `time.altzone` are its
//! offsets, `time.daylight` says whether it has a daylight-saving rule at all, and the wall
//! clock a program reads with `time.localtime` is that zone's. Those five readings are what a
//! POSIX `tzset` publishes, so they are read together, from one zone, and never from the
//! machine this process happens to be on.
//!
//! The zone's own rules — which abbreviation it goes by, how far it is from UTC in each of them
//! and when it moves between them — are the compiled-in IANA database's, the same copy the
//! `zoneinfo` package of this runtime's standard library answers from ([`super::guest_zoneinfo`])
//! and a JavaScript run's `Intl` readings stand on ([`super::node::intl`]). Nothing here writes
//! an offset or an abbreviation out by hand.
//!
//! A `TZ` naming no zone the database holds leaves the environment in UTC, which is what a
//! POSIX environment falls back to for a `TZ` it cannot read, and is also the value the sandbox
//! publishes when the function sets none.

use ::std::collections::BTreeMap;

use ::chrono::{Datelike, NaiveDate, NaiveDateTime, Offset, TimeDelta, Timelike, Utc};
use ::chrono_tz::{OffsetComponents, OffsetName, Tz};
use ::rustpython_vm::{PyObjectRef, PyResult, VirtualMachine};

/// The variable a POSIX environment names its local time zone in, which the Lambda sandbox
/// publishes and a function may set.
pub const TIME_ZONE_VARIABLE: &str = "TZ";

/// What a `TZ` naming no zone the database holds leaves the environment in: Coordinated
/// Universal Time, which is both the POSIX fallback for an unreadable `TZ` and the value the
/// sandbox publishes for a function that sets none.
const FALLBACK_ZONE: Tz = Tz::UTC;

/// How many samples of one year the zone's own rules are read from: one per month.
///
/// A zone's STANDARD and DAYLIGHT readings are the two the rule in force moves between, and a
/// year holds at least one month in each of them whichever hemisphere the zone is in — so the
/// twelve month-starts of the year a run is in name both, and a zone with no daylight rule
/// names only the one.
const SAMPLES_PER_YEAR: u32 = 12;

/// What one zone reading is: the seconds the zone is from UTC, whether that reading is its
/// daylight-saving one, and the abbreviation it goes by in it.
#[derive(Debug, Clone)]
struct Reading {
    /// Seconds EAST of UTC, which is the sign an offset carries.
    offset: i32,
    /// The abbreviation the zone goes by in this reading (`EST`, `EDT`, `UTC`).
    abbreviation: String,
}

/// The two readings a POSIX environment publishes about its local zone: the standard one, and
/// the daylight-saving one a zone with such a rule also has.
#[derive(Debug, Clone)]
struct LocalZone {
    /// The zone itself, which every wall-clock reading is converted through.
    zone: Tz,
    /// Its standard-time reading.
    standard: Reading,
    /// Its daylight-saving reading, and `None` for a zone that has no daylight rule — whose
    /// daylight readings are its standard ones, exactly as a POSIX `tzset` leaves them.
    daylight: Option<Reading>,
}

impl LocalZone {
    /// Read `zone`'s two readings out of the compiled-in database, sampling the year `year`.
    fn read(zone: Tz, year: i32) -> Self {
        let mut standard: Option<Reading> = None;
        let mut daylight: Option<Reading> = None;
        for month in 1..=SAMPLES_PER_YEAR {
            let Some(when) = NaiveDate::from_ymd_opt(year, month, 1).map(|date| {
                date.and_hms_opt(0, 0, 0)
                    .unwrap_or_else(|| date.and_time(::chrono::NaiveTime::MIN))
            }) else {
                continue;
            };
            let offset = <Tz as ::chrono::TimeZone>::offset_from_utc_datetime(&zone, &when);
            let reading = Reading {
                offset: offset.fix().local_minus_utc(),
                abbreviation: offset.abbreviation().unwrap_or_default().to_string(),
            };
            let saving = !offset.dst_offset().is_zero();
            let slot = if saving {
                &mut daylight
            } else {
                &mut standard
            };
            if slot.is_none() {
                *slot = Some(reading);
            }
        }
        // A year sampled at every month-start that named no standard reading is a zone whose
        // rule is daylight saving the whole year through: its own reading is then the only one
        // there is, and it stands as the standard one a POSIX environment reports.
        let standard = standard
            .or_else(|| daylight.clone())
            .unwrap_or_else(|| Reading {
                offset: 0,
                abbreviation: FALLBACK_ZONE.name().to_string(),
            });
        Self {
            zone,
            standard,
            daylight,
        }
    }

    /// The pair `time.tzname` is: the standard abbreviation and the daylight-saving one, which
    /// is the standard one again for a zone with no daylight rule.
    fn names(&self) -> (String, String) {
        let standard = self.standard.abbreviation.clone();
        let daylight = self
            .daylight
            .as_ref()
            .map_or_else(|| standard.clone(), |reading| reading.abbreviation.clone());
        (standard, daylight)
    }

    /// `time.timezone`: seconds WEST of UTC in standard time, which is the sign that reading
    /// carries.
    fn timezone(&self) -> i32 {
        -self.standard.offset
    }

    /// `time.altzone`: the same for daylight-saving time, which is standard time for a zone
    /// with no daylight rule.
    fn altzone(&self) -> i32 {
        -self
            .daylight
            .as_ref()
            .map_or(self.standard.offset, |reading| reading.offset)
    }

    /// `time.daylight`: whether the zone has a daylight-saving rule at all.
    fn daylight(&self) -> i32 {
        i32::from(self.daylight.is_some())
    }
}

/// The zone `variables` names, read out of the compiled-in database.
///
/// POSIX allows a `TZ` to open with a colon followed by an implementation-defined name, which is
/// the form the sandbox publishes its own default in, so the colon is not part of the name. A
/// value naming no zone the database holds leaves the environment in [`FALLBACK_ZONE`].
fn named_zone(variables: &BTreeMap<String, String>) -> Tz {
    let named = variables
        .get(TIME_ZONE_VARIABLE)
        .map(String::as_str)
        .unwrap_or_default();
    let named = named.strip_prefix(':').unwrap_or(named);
    named.parse::<Tz>().unwrap_or(FALLBACK_ZONE)
}

/// Install the local zone `variables` names onto the `time` module of `vm`, which is where a
/// POSIX program reads its own local time off.
///
/// Called by the host for every invocation an environment serves, beside the invocation's own
/// environment variables ([`super::python`]'s `EnvironmentSinks::install`): a function's `TZ` is
/// part of the environment it is configured with, so the zone a run is in is re-read whenever
/// those variables are.
pub fn install(vm: &VirtualMachine, variables: &BTreeMap<String, String>) -> PyResult<()> {
    let local = LocalZone::read(named_zone(variables), Utc::now().year());
    let module = vm.import("time", 0)?;
    let (standard, daylight) = local.names();
    let names = vm.ctx.new_tuple(vec![
        vm.ctx.new_str(standard).into(),
        vm.ctx.new_str(daylight).into(),
    ]);
    module.set_attr("tzname", names, vm)?;
    for (name, value) in [
        ("timezone", local.timezone()),
        ("altzone", local.altzone()),
        ("daylight", local.daylight()),
    ] {
        module.set_attr(name, vm.ctx.new_int(value), vm)?;
    }
    // The WALL CLOCK of that same zone: a reading of local time is the instant converted
    // through the zone above, so what a program reads with `time.localtime` and what it reads
    // off `time.tzname` cannot disagree.
    let structure = module.get_attr("struct_time", vm)?;
    let reading = local.clone();
    let clock = vm.new_function(
        "localtime",
        move |args: ::rustpython_vm::function::FuncArgs, vm: &VirtualMachine| {
            // `time.localtime` takes the instant as ONE optional argument, and `None` names no
            // instant either — both of which read the local time the call is made at.
            let (seconds,): (::rustpython_vm::function::OptionalArg<PyObjectRef>,) =
                args.bind(vm)?;
            let seconds = match seconds.into_option() {
                Some(named) if !vm.is_none(&named) => {
                    // The instant is read as a NUMBER, whichever numeric type the caller
                    // named it with, exactly as the call it replaces reads one.
                    let named: ::rustpython_vm::function::ArgIntoFloat =
                        ::rustpython_vm::TryFromObject::try_from_object(vm, named)?;
                    Some(f64::from(named))
                }
                _ => None,
            };
            local_time(vm, &reading, &structure, seconds)
        },
    );
    module.set_attr("localtime", clock, vm)?;
    Ok(())
}

/// One reading of the local wall clock: `seconds` since the epoch in `local`'s zone, as the
/// `struct_time` a POSIX program unpacks.
///
/// A call naming no instant reads the one it is made at, which is what `time.localtime()` with
/// no argument answers.
fn local_time(
    vm: &VirtualMachine,
    local: &LocalZone,
    structure: &PyObjectRef,
    seconds: Option<f64>,
) -> PyResult<PyObjectRef> {
    let instant = match seconds {
        Some(seconds) => epoch_instant(seconds)
            .ok_or_else(|| vm.new_overflow_error("timestamp out of range for the local zone"))?,
        None => Utc::now().naive_utc(),
    };
    let offset = <Tz as ::chrono::TimeZone>::offset_from_utc_datetime(&local.zone, &instant);
    let east = offset.fix().local_minus_utc();
    let shift = TimeDelta::try_seconds(i64::from(east)).unwrap_or_default();
    let wall = instant
        .checked_add_signed(shift)
        .ok_or_else(|| vm.new_overflow_error("timestamp out of range for the local zone"))?;
    // Whether the reading is this zone's daylight-saving one, which is the last field of the
    // sequence a `struct_time` is.
    let saving = i32::from(!offset.dst_offset().is_zero());
    let fields: Vec<PyObjectRef> = [
        wall.year(),
        i32::try_from(wall.month()).unwrap_or_default(),
        i32::try_from(wall.day()).unwrap_or_default(),
        i32::try_from(wall.hour()).unwrap_or_default(),
        i32::try_from(wall.minute()).unwrap_or_default(),
        i32::try_from(wall.second()).unwrap_or_default(),
        // A `struct_time` counts Monday as zero, which is one less than the ISO weekday.
        i32::try_from(wall.weekday().number_from_monday()).unwrap_or(1) - 1,
        i32::try_from(wall.ordinal()).unwrap_or_default(),
        saving,
    ]
    .into_iter()
    .map(|field| vm.ctx.new_int(field).into())
    .collect();
    let sequence = vm.ctx.new_tuple(fields);
    // The two readings a `struct_time` carries BESIDE its sequence: the zone this reading is in
    // and how far from UTC it is. They travel in the mapping the type's own constructor takes
    // them in, which is how a reading of local time carries what zone it was taken in; a type
    // that takes no such mapping is handed the sequence alone, and the reading is then the nine
    // fields it does carry.
    let named = vm.ctx.new_dict();
    named.set_item("tm_zone", vm.ctx.new_str(abbreviation(local, east)).into(), vm)?;
    named.set_item("tm_gmtoff", vm.ctx.new_int(east).into(), vm)?;
    match structure.call((sequence.clone(), named), vm) {
        Ok(reading) => Ok(reading),
        Err(_) => structure.call((sequence,), vm),
    }
}

/// The abbreviation the zone goes by at a reading `east` seconds from UTC: the reading's own
/// one, which is the daylight-saving abbreviation where that is the offset in force.
fn abbreviation(local: &LocalZone, east: i32) -> String {
    if let Some(saving) = &local.daylight {
        if saving.offset == east {
            return saving.abbreviation.clone();
        }
    }
    local.standard.abbreviation.clone()
}

/// `seconds` since the epoch as an instant in UTC, or `None` for a value no instant answers.
fn epoch_instant(seconds: f64) -> Option<NaiveDateTime> {
    let whole = seconds.trunc();
    if !whole.is_finite() {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the value is truncated to whole seconds and range-checked by the conversion \
                  below, which answers None for one no instant stands for"
    )]
    let whole = whole as i64;
    ::chrono::DateTime::from_timestamp(whole, 0).map(|instant| instant.naive_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The variables an environment naming `value` as its zone carries.
    fn named(value: &str) -> BTreeMap<String, String> {
        BTreeMap::from([(TIME_ZONE_VARIABLE.to_string(), value.to_string())])
    }

    /// RULE: the zone an environment is in is the one its `TZ` names, with a leading colon not
    /// part of the name and a value naming no zone of the database leaving it in UTC.
    ///
    /// The rows span what the rule generalises over: a bare key, a key behind the colon POSIX
    /// allows, the sandbox's own default, a key of the single-word form, a value no zone
    /// answers, and no variable at all. None of them is the key the report cited.
    #[test]
    fn the_zone_is_the_one_the_variable_names() {
        // (case, the variables the environment carries, the zone they name)
        let rows: &[(&str, BTreeMap<String, String>, Tz)] = &[
            ("a bare IANA key", named("Europe/Berlin"), Tz::Europe__Berlin),
            (
                "a key behind the colon POSIX allows",
                named(":Asia/Tokyo"),
                Tz::Asia__Tokyo,
            ),
            ("the sandbox's own default", named(":UTC"), Tz::UTC),
            (
                "a key of the single-word form",
                named("Japan"),
                Tz::Japan,
            ),
            ("a value no zone answers", named("Mars/Olympus"), Tz::UTC),
            ("the empty value", named(""), Tz::UTC),
            ("no variable at all", BTreeMap::new(), Tz::UTC),
        ];
        for (case, variables, expected) in rows {
            let named = named_zone(variables);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// One row of the readings table: the case, the zone, the abbreviations it goes by, the
    /// seconds west of UTC in standard and in daylight time, and whether it has a daylight rule.
    type ReadingRow<'row> = (&'row str, Tz, (&'row str, &'row str), (i32, i32), i32);

    /// RULE: the four readings a POSIX environment publishes about its zone — the two
    /// abbreviations, the two offsets west of UTC and whether it has a daylight rule — are the
    /// compiled-in database's answers for that zone.
    ///
    /// The rows span the forms a zone takes: one with a daylight rule north of the equator, one
    /// south of it (whose daylight months are the other half of the year), one with no rule at
    /// all, one at a half-hour offset and one east of UTC. The expected values are the IANA
    /// database's published rules for each.
    #[test]
    fn the_readings_are_the_database_s_rules_for_the_zone() {
        // (case, the zone, the abbreviations, seconds west in standard and daylight time,
        //  whether it has a daylight rule)
        let rows: &[ReadingRow<'_>] = &[
            (
                "a northern zone with a daylight rule",
                Tz::America__New_York,
                ("EST", "EDT"),
                (5 * 3600, 4 * 3600),
                1,
            ),
            (
                "a southern zone with a daylight rule",
                Tz::Australia__Sydney,
                ("AEST", "AEDT"),
                (-10 * 3600, -11 * 3600),
                1,
            ),
            (
                "a zone with no daylight rule",
                Tz::Asia__Tokyo,
                ("JST", "JST"),
                (-9 * 3600, -9 * 3600),
                0,
            ),
            (
                "a zone at a half-hour offset",
                Tz::Asia__Kolkata,
                ("IST", "IST"),
                (-(5 * 3600 + 1800), -(5 * 3600 + 1800)),
                0,
            ),
            (
                "Coordinated Universal Time itself",
                Tz::UTC,
                ("UTC", "UTC"),
                (0, 0),
                0,
            ),
        ];
        // One year every row's rule is in force in, so the reading does not move with the clock.
        let year = 2024;
        for (case, zone, names, offsets, daylight) in rows {
            let local = LocalZone::read(*zone, year);
            let (standard, saving) = local.names();
            assert_eq!(
                (standard.as_str(), saving.as_str()),
                *names,
                "case {case:?}: expected the abbreviations {names:?}, got {:?}",
                local.names()
            );
            let read = (local.timezone(), local.altzone());
            assert_eq!(
                read, *offsets,
                "case {case:?}: expected the offsets {offsets:?}, got {read:?}"
            );
            let has_rule = local.daylight();
            assert_eq!(
                has_rule, *daylight,
                "case {case:?}: expected daylight {daylight}, got {has_rule}"
            );
        }
    }
}
