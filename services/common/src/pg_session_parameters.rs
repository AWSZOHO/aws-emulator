// SPDX-License-Identifier: CC0-1.0

//! The CONFIGURATION PARAMETERS a PostgreSQL session holds, and the sentences a server of
//! that product words them with — one reading, for every surface of this emulator that
//! answers for a PostgreSQL server.
//!
//! A client asks a PostgreSQL server what it is and how it is set in three ways: the startup
//! `ParameterStatus` messages the wire sends it as the session opens, `SHOW <name>`, and
//! `current_setting(<name>)`. Every surface that answers for one of this emulator's
//! PostgreSQL-compatible resources — the wire endpoints a client dials
//! ([`super::sql_wire_planes`]) and the HTTP data planes that run a statement for it — answers
//! from the SAME parameters, so the doors of one resource cannot disagree about the encoding
//! it serves, the calendar style of its dates or the zone its clock is read in.
//!
//! Each parameter below is one this emulator can answer TRUTHFULLY: the one character set its
//! engine serves, the one time zone its instants are kept in, and the settings that follow
//! from those. The version itself is the RESOURCE's, so it is named here and valued by the
//! service that owns the resource.

/// The parameters a session OPENS with, beside the version: the name a client asks for and
/// the value this emulator holds for it.
pub const SESSION_PARAMETERS: &[(&str, &str)] = &[
    ("server_encoding", "UTF8"),
    ("client_encoding", "UTF8"),
    ("DateStyle", "ISO, MDY"),
    ("TimeZone", "UTC"),
    ("integer_datetimes", "on"),
    ("standard_conforming_strings", "on"),
    ("is_superuser", "off"),
];

/// The value this emulator holds for `named`, and `None` for a parameter it holds none for —
/// compared without regard to case, which is how a configuration parameter's name is read.
#[must_use]
pub fn session_parameter(named: &str) -> Option<&'static str> {
    SESSION_PARAMETERS
        .iter()
        .find(|(parameter, _)| named.eq_ignore_ascii_case(parameter))
        .map(|(_, value)| *value)
}

/// The parameter whose value is the version the RESOURCE publishes, which is what a client
/// reads the server's version from without parsing its banner.
pub const SERVER_VERSION_PARAMETER: &str = "server_version";

/// And the one that carries the same version as the NUMBER a client compares: PostgreSQL's
/// "Server Configuration" documents `server_version_num` as the version "as an integer".
pub const SERVER_VERSION_NUMBER_PARAMETER: &str = "server_version_num";

/// How a PostgreSQL server refuses a parameter it does not hold, which is what a client that
/// asked for one is told — and which a reader of the engine's own answer recognises the
/// condition by.
#[must_use]
pub fn unrecognized_parameter(named: &str) -> String {
    format!("{UNRECOGNIZED_PARAMETER_PREFIX}\"{named}\"")
}

/// How that sentence opens.
pub const UNRECOGNIZED_PARAMETER_PREFIX: &str = "unrecognized configuration parameter ";

/// The sentence a PostgreSQL server answers `version()` with, for a resource publishing
/// `server_version`: its banner, which names the product, the version, the platform the
/// server was built for and that it is a 64-bit build.
#[must_use]
pub fn version_banner(server_version: &str) -> String {
    format!("PostgreSQL {server_version} on {SERVER_PLATFORM}, compiled by gcc, 64-bit")
}

/// The platform a server of this emulator reports itself as built for, in the target-triple
/// form a banner names it in. It is the SERVER's platform and not this process's: a resource
/// reports the same build whichever host the emulator happens to run on.
pub const SERVER_PLATFORM: &str = "x86_64-pc-linux-gnu";

/// The version as the integer `server_version_num` reports, and `None` for a version whose
/// own release numbers this cannot read.
///
/// PostgreSQL forms it from the parts of the version: since the 10 release a version is a
/// major release and a minor one, counted as `major * 10000 + minor`, and before it a major
/// release of two parts and a patch level, counted as
/// `major * 10000 + minor * 100 + patch`. A version whose parts are numbers no release has —
/// so large that the count is not one either — is one this cannot read.
#[must_use]
pub fn version_number(server_version: &str) -> Option<i64> {
    let mut parts = server_version.split('.').map(|part| part.parse::<i64>().ok());
    let major = parts.next().flatten()?;
    let minor = parts.next().flatten().unwrap_or_default();
    let counted = major.checked_mul(10_000)?;
    if major >= FIRST_TWO_PART_RELEASE {
        return counted.checked_add(minor);
    }
    let patch = parts.next().flatten().unwrap_or_default();
    counted
        .checked_add(minor.checked_mul(100)?)?
        .checked_add(patch)
}

/// The first PostgreSQL release whose version is a major release and a minor one alone; every
/// release before it numbered its major version in two parts.
const FIRST_TWO_PART_RELEASE: i64 = 10;

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a parameter this emulator holds is answered with its own value, read under a
    /// name compared without regard to case; one it holds no value for is answered by the
    /// sentence a PostgreSQL server refuses it with.
    #[test]
    fn a_session_parameter_is_answered_under_the_name_a_client_asks_for() {
        // (case, the name asked for, the value held for it)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("the encoding the server serves", "server_encoding", Some("UTF8")),
            ("the calendar style of its dates", "DateStyle", Some("ISO, MDY")),
            ("the same name in another case", "datestyle", Some("ISO, MDY")),
            ("the zone its clock is read in", "TimeZone", Some("UTC")),
            ("a parameter it holds no value for", "shared_buffers", None),
        ];
        for (case, named, held) in rows {
            let answered = session_parameter(named);
            assert_eq!(
                answered, *held,
                "case {case:?}: expected {held:?} for {named:?}, got {answered:?}"
            );
        }
        let refused = unrecognized_parameter("shared_buffers");
        assert_eq!(
            refused, "unrecognized configuration parameter \"shared_buffers\"",
            "the refusal names the parameter asked for, got {refused:?}"
        );
    }

    /// RULE: the version a resource publishes is reported as the product's own banner and as
    /// the integer a client compares, formed from that version's own release numbers.
    ///
    /// The rows differ along the form the version takes: a two-part version of a release
    /// since 10, one of an earlier line, and a three-part version of such a line.
    #[test]
    fn the_version_is_reported_as_a_banner_and_as_the_number_a_client_compares() {
        // (case, the version published, the number it is)
        let rows: &[(&str, &str, Option<i64>)] = &[
            ("a current major release and its minor one", "17.9", Some(170_009)),
            ("an earlier line of the same form", "13.21", Some(130_021)),
            ("a release numbered in two parts, with a patch level", "9.6.24", Some(90_624)),
            ("a version whose releases are no numbers at all", "custom", None),
            (
                "a version whose major release no count could hold",
                "9223372036854775807.1",
                None,
            ),
        ];
        for (case, published, expected) in rows {
            let number = version_number(published);
            assert_eq!(
                number, *expected,
                "case {case:?}: expected {expected:?} for {published:?}, got {number:?}"
            );
            let banner = version_banner(published);
            assert_eq!(
                banner,
                format!("PostgreSQL {published} on {SERVER_PLATFORM}, compiled by gcc, 64-bit"),
                "case {case:?}: expected the product's own banner, got {banner:?}"
            );
        }
    }
}
