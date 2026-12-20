// SPDX-License-Identifier: CC0-1.0

//! How long one instance's GUEST reports it has been UP, and the program it reports it with.
//!
//! # Why a guest needs this
//!
//! "Has this machine rebooted?" is a question only the machine can answer, and the standard way
//! to ask it is to run the base image's uptime program inside the guest: a client that updates
//! an instance in place — an attribute change that stops and starts the SAME instance, against
//! one that changes nothing the machine is running on — confirms what happened by reading the
//! guest's boot instant before and after. A guest whose shell has no such program leaves a
//! script's `$(uptime -s)` expanding to NOTHING while the script still exits zero, so the client
//! reads an empty field rather than data and cannot even tell from the exit status that the
//! reading never happened.
//!
//! # What is real here
//!
//! The reading is the BOOT this guest is up on: the instant that boot was materialised
//! ([`super::instance_boots`]), which is the same instant the kernel's own uptime file is
//! published from ([`super::guest_console::GUEST_UPTIME_PATH`]), so the file and this program
//! report one boot rather than two notions of it. How long the machine has been up is therefore a
//! SPAN read against the clock when the program runs — a later program of the same boot reads a
//! larger one, and a reboot starts a new boot and so starts the span again — while the boot
//! INSTANT it is measured from does not move, which is what makes a client's before-and-after
//! comparison mean anything.
//!
//! The program is a program OF THE GUEST, performed by the same bounded, in-process shell session
//! the guest's own boot script runs in ([`super::guest_console`]): it starts no process, reads no
//! path of the host and holds nothing but that instant.
//!
//! The LOAD the machine is carrying is zero on every one of the three windows it is reported
//! over: this machine runs nothing of its own between the programs this emulator performs in it,
//! which is the same fact the published uptime file's idle figure is written from. For the same
//! reason it reports no LOGIN SESSIONS: nothing of this emulator logs a user into a guest, and a
//! delivered script is run by the node's agent rather than by someone at a terminal.
//!
//! An invocation asking for a form this program writes nothing of — an option it does not read,
//! an operand it takes none of — answers as a command that could not be run, rather than a
//! reading nothing stands behind.

use ::std::fmt::Write as _;
use ::std::time::SystemTime;

use ::chrono::{DateTime, Utc};
use ::service_common::posix_shell_session::{
    command_base_name, EnvironmentPrograms, ProgramFiles, ProgramOutcome,
};

/// The program a guest reports how long it has been up with, which is the one the base image of
/// a Linux managed node ships.
pub const UPTIME_PROGRAM: &str = "uptime";

/// The form the BOOT INSTANT is written in: the civil calendar date and time, to the second,
/// which is what the program writes for the option that asks for it alone.
pub const BOOT_INSTANT_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

/// The form the TIME OF DAY the reading was taken at is written in, which the report opens with.
const TIME_OF_DAY_FORMAT: &str = "%H:%M:%S";

/// The options asking for the BOOT INSTANT alone (`-s`, `--since`), and the ones asking for the
/// span in words rather than as a report (`-p`, `--pretty`).
const SINCE_OPTIONS: &[&str] = &["-s", "--since"];
const PRETTY_OPTIONS: &[&str] = &["-p", "--pretty"];

/// The LOAD this machine is carrying over each of the three windows the report writes, and the
/// LOGIN SESSIONS it has: both zero, for the reasons the module documentation states.
const LOAD_AVERAGE: [f64; 3] = [0.0, 0.0, 0.0];
const LOGIN_SESSIONS: u64 = 0;

/// The status a program of this guest exits with when it did what it was asked.
const SUCCESS: i32 = 0;

/// Seconds in each span the report and the worded form are written out of.
const SECONDS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;
const HOURS_PER_DAY: u64 = 24;
const DAYS_PER_WEEK: u64 = 7;

/// The programs a guest of the boot that came up at `booted_at` reports its uptime with, for a
/// session that runs a program of that guest.
#[must_use]
pub fn uptime_programs(booted_at: SystemTime) -> Box<dyn EnvironmentPrograms> {
    Box::new(UptimePrograms { booted_at })
}

/// The uptime program of one machine's guest.
///
/// It holds the instant this boot came up and nothing else — no store guard, no engine and no
/// host handle is reachable from a program.
#[derive(Debug)]
struct UptimePrograms {
    /// The instant the boot this guest is up on was materialised.
    booted_at: SystemTime,
}

impl EnvironmentPrograms for UptimePrograms {
    /// `uptime` writes the report, `uptime -s` the instant this boot came up and `uptime -p` the
    /// span in words.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds. An invocation carrying a form this program writes nothing of answers `None`.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = files;
        if command_base_name(name) != UPTIME_PROGRAM {
            return None;
        }
        Some(ProgramOutcome {
            status: SUCCESS,
            output: vec![written(arguments, self.booted_at, SystemTime::now())?],
        })
    }

    /// The program this guest HAS, answered without performing anything (see
    /// [`::service_common::posix_shell_session::EnvironmentPrograms::provides`]): a program
    /// running inside the guest starts it as a child of its own, and a child is a command SEARCH
    /// before it is a run.
    fn provides(&self, name: &str) -> bool {
        command_base_name(name) == UPTIME_PROGRAM
    }
}

/// The ONE line an invocation carrying `arguments` writes for a boot that came up at `booted_at`,
/// read at `now` — and `None` for an invocation this program writes nothing of.
fn written(arguments: &[String], booted_at: SystemTime, now: SystemTime) -> Option<String> {
    let up = seconds_up(booted_at, now);
    match arguments.len() {
        0 => Some(report(up, now)),
        1 if SINCE_OPTIONS.contains(&arguments[0].as_str()) => Some(boot_instant(booted_at)),
        1 if PRETTY_OPTIONS.contains(&arguments[0].as_str()) => Some(worded(up)),
        _ => None,
    }
}

/// The WHOLE seconds the boot that came up at `booted_at` had been up at `now`.
///
/// A clock that has gone backwards between the two instants leaves the span at zero, which is
/// what a boot that has just happened reports.
fn seconds_up(booted_at: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(booted_at).unwrap_or_default().as_secs()
}

/// The instant this boot came up, written as the civil calendar date and time
/// ([`BOOT_INSTANT_FORMAT`]) — a FACT of the boot, so two readings in one boot write the same
/// line however far apart they are taken.
fn boot_instant(booted_at: SystemTime) -> String {
    DateTime::<Utc>::from(booted_at)
        .format(BOOT_INSTANT_FORMAT)
        .to_string()
}

/// The REPORT a bare invocation writes: the time of day it was taken at, how long the machine has
/// been up, how many login sessions it has and the load it is carrying over the three windows.
///
/// The span is written the way the program writes it: whole days where there are any, then the
/// hours and minutes as a clock reading, or the minutes alone for a machine that has not been up
/// an hour.
fn report(up: u64, now: SystemTime) -> String {
    let minutes_total = up / SECONDS_PER_MINUTE;
    let days = minutes_total / (MINUTES_PER_HOUR * HOURS_PER_DAY);
    let within_day = minutes_total % (MINUTES_PER_HOUR * HOURS_PER_DAY);
    let (hours, minutes) = (within_day / MINUTES_PER_HOUR, within_day % MINUTES_PER_HOUR);
    let mut line = format!(
        " {time_of_day} up ",
        time_of_day = DateTime::<Utc>::from(now).format(TIME_OF_DAY_FORMAT)
    );
    if days > 0 {
        let _ = write!(line, "{days} day{plural}, ", plural = plural(days));
    }
    if hours > 0 {
        let _ = write!(line, "{hours:2}:{minutes:02}, ");
    } else {
        let _ = write!(line, "{minutes} min, ");
    }
    let _ = write!(
        line,
        "{LOGIN_SESSIONS:2} user{plural}, ",
        plural = plural(LOGIN_SESSIONS)
    );
    let _ = write!(
        line,
        " load average: {first:.2}, {second:.2}, {third:.2}",
        first = LOAD_AVERAGE[0],
        second = LOAD_AVERAGE[1],
        third = LOAD_AVERAGE[2]
    );
    line
}

/// The span in WORDS, which is what the pretty option asks for: every span the machine has been
/// up for a whole one of, largest first, and the minutes of a machine that has not been up one.
fn worded(up: u64) -> String {
    let minutes = (up / SECONDS_PER_MINUTE) % MINUTES_PER_HOUR;
    let hours = (up / (SECONDS_PER_MINUTE * MINUTES_PER_HOUR)) % HOURS_PER_DAY;
    let day = SECONDS_PER_MINUTE * MINUTES_PER_HOUR * HOURS_PER_DAY;
    let days = (up / day) % DAYS_PER_WEEK;
    // The weeks of a year, the years of a decade and the decades themselves, each counted
    // within the span above it, the way the program counts them.
    let weeks = (up / (day * DAYS_PER_WEEK)) % 52;
    let years = (up / (day * 365)) % 10;
    let decades = up / (day * 365 * 10);
    let mut line = "up".to_string();
    for (count, span) in [
        (decades, "decade"),
        (years, "year"),
        (weeks, "week"),
        (days, "day"),
        (hours, "hour"),
    ] {
        if count > 0 {
            push_span(&mut line, count, span);
        }
    }
    // A machine that has not been up a minute still reports the minutes it has been up, which is
    // none of them: the words are the whole of what this form writes, so it cannot write nothing.
    if minutes > 0 || up < SECONDS_PER_MINUTE {
        push_span(&mut line, minutes, "minute");
    }
    line
}

/// Add one span of [`worded`] to `line`, after the comma that separates it from the span before
/// it.
fn push_span(line: &mut String, count: u64, span: &str) {
    if line.len() > "up".len() {
        line.push(',');
    }
    let _ = write!(line, " {count} {span}{plural}", plural = plural(count));
}

/// The plural ending `count` of something takes.
fn plural(count: u64) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

#[cfg(test)]
mod tests {
    use ::std::time::Duration;

    use super::*;

    /// A tree that holds nothing: the uptime program reaches no file, so what it answers cannot
    /// depend on one.
    struct NoFiles;

    impl ProgramFiles for NoFiles {
        fn read(&self, _path: &str) -> Option<String> {
            None
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }

    /// An instant the civil calendar writes as a round date-time, so what the lines below carry
    /// can be read without reading the clock.
    fn booted() -> SystemTime {
        // 2024-05-06 07:08:09 UTC.
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_714_979_289)
    }

    /// RULE: the guest offers the uptime program under the name a script invokes it by, by name
    /// and by path, and offers nothing else.
    #[test]
    fn the_guest_offers_the_uptime_program_and_nothing_else() {
        let programs = uptime_programs(booted());
        let mut files = NoFiles;
        // (case, the name a script invoked, the words it carried, whether the guest performs it)
        let rows: [(&str, &str, &[&str], bool); 6] = [
            ("the program, by name", UPTIME_PROGRAM, &[], true),
            ("the program, by path", "/usr/bin/uptime", &["-s"], true),
            ("the long form of that option", UPTIME_PROGRAM, &["--since"], true),
            ("a form it writes nothing of", UPTIME_PROGRAM, &["-Q"], false),
            ("an operand it takes none of", UPTIME_PROGRAM, &["now"], false),
            ("another program entirely", "date", &["+%s"], false),
        ];
        for (case, name, words, performed) in rows {
            let arguments: Vec<String> = words.iter().map(|word| (*word).to_string()).collect();
            let answered = programs.run(name, &arguments, &mut files);
            assert_eq!(
                answered.is_some(),
                performed,
                "case {case:?}: expected performed == {performed}, got {answered:?}"
            );
            if let Some(outcome) = answered {
                assert_eq!(
                    outcome.status, SUCCESS,
                    "case {case:?}: a reading the guest took is a program that succeeded, got \
                     {outcome:?}"
                );
                assert_eq!(
                    outcome.output.len(),
                    1,
                    "case {case:?}: the program writes one line, got {outcome:?}"
                );
            }
        }
        assert!(
            programs.provides(UPTIME_PROGRAM) && programs.provides("/usr/bin/uptime"),
            "case \"a child looking the program up\": the guest has it under both the name and \
             the path a script starts it by"
        );
    }

    /// RULE: the option asking for the boot instant writes exactly that instant, in the fixed
    /// date-time form, however long the machine has been up since.
    #[test]
    fn the_boot_instant_is_the_instant_the_boot_came_up() {
        let booted_at = booted();
        // (case, how long the machine has been up when the program runs)
        let rows: [(&str, Duration); 5] = [
            ("the instant it came up", Duration::ZERO),
            ("half a minute later", Duration::from_secs(30)),
            ("an hour later", Duration::from_secs(3_600)),
            ("two days later", Duration::from_secs(2 * 86_400)),
            ("three weeks later", Duration::from_secs(21 * 86_400)),
        ];
        for (case, since) in rows {
            let now = booted_at + since;
            let line = written(&["-s".to_string()], booted_at, now)
                .unwrap_or_else(|| panic!("case {case:?}: the program must write the instant"));
            assert_eq!(
                line, "2024-05-06 07:08:09",
                "case {case:?}: the boot instant does not move while the boot is up, got {line:?}"
            );
            assert_eq!(
                ::chrono::NaiveDateTime::parse_from_str(&line, BOOT_INSTANT_FORMAT)
                    .map(|parsed| parsed.format(BOOT_INSTANT_FORMAT).to_string())
                    .ok(),
                Some(line.clone()),
                "case {case:?}: a client parses the instant with the fixed form, got {line:?}"
            );
            // The long spelling of the same option asks for the same reading.
            let long = written(&["--since".to_string()], booted_at, now);
            assert_eq!(
                long.as_deref(),
                Some(line.as_str()),
                "case {case:?}: both spellings ask for the one instant, got {long:?}"
            );
        }
    }

    /// RULE: a bare invocation writes the report — the time of day, the span the machine has been
    /// up, its login sessions and its load — with the span written as whole days, a clock reading
    /// of hours and minutes, or the minutes alone.
    #[test]
    fn the_report_states_the_span_the_machine_has_been_up() {
        let booted_at = booted();
        // (case, how long the machine has been up, the line the program writes)
        let rows: [(&str, Duration, &str); 6] = [
            (
                "a boot that has just happened",
                Duration::ZERO,
                " 07:08:09 up 0 min,  0 users,  load average: 0.00, 0.00, 0.00",
            ),
            (
                "under a minute",
                Duration::from_secs(59),
                " 07:09:08 up 0 min,  0 users,  load average: 0.00, 0.00, 0.00",
            ),
            (
                "five minutes",
                Duration::from_secs(5 * 60),
                " 07:13:09 up 5 min,  0 users,  load average: 0.00, 0.00, 0.00",
            ),
            (
                "an hour and a minute",
                Duration::from_secs(3_660),
                " 08:09:09 up  1:01,  0 users,  load average: 0.00, 0.00, 0.00",
            ),
            (
                "one day",
                Duration::from_secs(86_400 + 23 * 60),
                " 07:31:09 up 1 day, 23 min,  0 users,  load average: 0.00, 0.00, 0.00",
            ),
            (
                "two days and over ten hours",
                Duration::from_secs(2 * 86_400 + 10 * 3_600 + 21 * 60),
                " 17:29:09 up 2 days, 10:21,  0 users,  load average: 0.00, 0.00, 0.00",
            ),
        ];
        for (case, since, expected) in rows {
            let line = written(&[], booted_at, booted_at + since)
                .unwrap_or_else(|| panic!("case {case:?}: the program must write the report"));
            assert_eq!(
                line, expected,
                "case {case:?}: expected {expected:?}, got {line:?}"
            );
        }
    }

    /// RULE: the pretty option writes the span in words — every span the machine has been up for
    /// a whole one of, largest first.
    #[test]
    fn the_worded_span_names_every_whole_span_it_has_been_up() {
        let booted_at = booted();
        // (case, how long the machine has been up, the words the program writes)
        let rows: [(&str, Duration, &str); 7] = [
            ("a boot that has just happened", Duration::ZERO, "up 0 minutes"),
            ("under a minute", Duration::from_secs(59), "up 0 minutes"),
            ("one minute", Duration::from_secs(60), "up 1 minute"),
            ("an hour and five minutes", Duration::from_secs(3_900), "up 1 hour, 5 minutes"),
            ("a whole hour", Duration::from_secs(3_600), "up 1 hour"),
            (
                "two days and an hour",
                Duration::from_secs(2 * 86_400 + 3_600),
                "up 2 days, 1 hour",
            ),
            (
                "a week and a day",
                Duration::from_secs(8 * 86_400),
                "up 1 week, 1 day",
            ),
        ];
        for (case, since, expected) in rows {
            let line = written(&["-p".to_string()], booted_at, booted_at + since)
                .unwrap_or_else(|| panic!("case {case:?}: the program must write the words"));
            assert_eq!(
                line, expected,
                "case {case:?}: expected {expected:?}, got {line:?}"
            );
            let long = written(&["--pretty".to_string()], booted_at, booted_at + since);
            assert_eq!(
                long.as_deref(),
                Some(line.as_str()),
                "case {case:?}: both spellings ask for the one form, got {long:?}"
            );
        }
    }

    /// RULE: the span is measured from the boot's own instant, so a clock that has not reached it
    /// reads as a machine that has just come up rather than as a negative span.
    #[test]
    fn a_clock_behind_the_boot_reads_as_a_boot_that_has_just_happened() {
        let booted_at = booted();
        let case = "a clock behind the boot";
        let line = written(&[], booted_at, booted_at - Duration::from_secs(90))
            .unwrap_or_else(|| panic!("case {case:?}: the program must write the report"));
        assert!(
            line.contains("up 0 min,"),
            "case {case:?}: expected a span of no minutes, got {line:?}"
        );
    }
}
