// SPDX-License-Identifier: CC0-1.0

//! The character sets a DB INSTANCE may be created with, per DB engine.
//!
//! `CreateDBInstanceMessage$CharacterSetName` is "the character set (`CharacterSet`) to
//! associate the DB instance with" and
//! `CreateDBInstanceMessage$NcharCharacterSetName` "the name of the NCHAR character set for
//! the Oracle DB instance" — both naming a set out of what the ENGINE publishes, which is the
//! `SupportedCharacterSets` / `SupportedNcharCharacterSets` list of the engine's versions
//! (`crate::ops::describe_db_engine_versions`). A value outside that published list names a
//! character set the engine does not have, so the create is refused and nothing is stored:
//! the one list a caller reads to pick a value is the list the request is held to.
//!
//! The refusal rests on the published list being the engine's WHOLE domain
//! ([`publishes_a_closed_character_set_domain`]). An engine whose catalogue publishes a
//! representative sample of a much larger published domain — the Microsoft SQL Server server
//! collations — is held to nothing here, exactly as [`super::check_master_username`] says of a
//! clause whose published domain this service does not carry whole: refusing against a sample
//! would refuse values AWS accepts. Nor is an engine the members state the setting "doesn't
//! apply" to.

/// Whether the character sets `engine`'s versions publish are its WHOLE published domain, so
/// a value outside them is one the engine does not have.
///
/// The Oracle engines are the ones that are: Amazon RDS publishes the complete database and
/// national character-set list for RDS for Oracle (the Amazon RDS User Guide's Oracle
/// character-set appendix), and the engine-version catalogue carries that list whole
/// (`crate::ops::describe_db_engine_versions`'s Oracle character sets).
///
/// Microsoft SQL Server is the engine that is NOT: its `CharacterSetName` names a server
/// collation out of the hundred-odd collations that product publishes, of which the catalogue
/// carries a representative few, so no value can be refused for being outside them.
///
/// Neither is an RDS Custom engine, whatever database it runs: both members state that the
/// setting "doesn't apply" to an RDS Custom DB instance — the character set of such a database
/// is changed on the database itself — so a value named for one configures nothing here and is
/// refused by nothing.
#[must_use]
pub fn publishes_a_closed_character_set_domain(engine: &str) -> bool {
    engine.to_ascii_lowercase().contains("oracle")
        && !crate::ops::describe_db_engine_versions::is_rds_custom_engine(engine)
}

/// The character sets `engine` publishes for `CharacterSetName`, as the engine-version
/// catalogue reports them in `SupportedCharacterSets`; empty for an engine that publishes
/// none, and for a value that is not an engine of this front door.
#[must_use]
pub fn published_character_sets(engine: &str) -> &'static [(&'static str, &'static str)] {
    crate::ops::describe_db_engine_versions::engine_facts(engine)
        .map_or(&[][..], |facts| facts.character_sets)
}

/// The character sets `engine` publishes for `NcharCharacterSetName`, as the engine-version
/// catalogue reports them in `SupportedNcharCharacterSets`; see
/// [`published_character_sets`].
#[must_use]
pub fn published_nchar_character_sets(engine: &str) -> &'static [(&'static str, &'static str)] {
    crate::ops::describe_db_engine_versions::engine_facts(engine)
        .map_or(&[][..], |facts| facts.nchar_character_sets)
}

/// The character sets a DB instance of `engine` RUNS, given what the create named: the
/// request's own values, each defaulted to the set the engine publishes as its default where
/// the request named none.
///
/// A database runs a character set whether or not the request named one — `CreateDBInstance`
/// publishes the default of each member as the engine's own ("`DefaultCharacterSet`", the
/// FIRST entry of the engine's published list, which is what the engine-version report
/// carries) — so what is stored, and what a later read reports, is the set the database really
/// runs rather than only an echo of the request. An engine that publishes no character set at
/// all, and one the members state the setting "doesn't apply" to, run none this service can
/// name: those report exactly what the request carried, which for a request that carried
/// nothing is nothing ("if present" on `DBInstance$CharacterSetName`).
#[must_use]
pub fn instance_character_sets(
    engine: &str,
    requested: Option<&str>,
    requested_nchar: Option<&str>,
) -> (Option<String>, Option<String>) {
    let published_default = |published: &'static [(&'static str, &'static str)]| {
        (!crate::ops::describe_db_engine_versions::is_rds_custom_engine(engine))
            .then(|| published.first().map(|(name, _)| (*name).to_string()))
            .flatten()
    };
    (
        requested
            .map(str::to_string)
            .or_else(|| published_default(published_character_sets(engine))),
        requested_nchar
            .map(str::to_string)
            .or_else(|| published_default(published_nchar_character_sets(engine))),
    )
}

/// Refuse a `CharacterSetName` the engine the request names does not publish.
///
/// `major_engine_version` is the major version of the release the DB instance would run,
/// which the refusal names beside the engine; `None` for a request whose version this service
/// could not resolve, where the engine alone is named.
///
/// Returns the sentence to refuse the request with; the CALLER answers it with
/// `InvalidParameterValue` — the value of one parameter is outside what that parameter
/// accepts, which is the code recorded for this refusal. Compared without case, the way every
/// other published name this service resolves is.
pub fn check_character_set_name(
    engine: &str,
    major_engine_version: Option<&str>,
    requested: Option<&str>,
) -> Result<(), String> {
    check_against(
        published_character_sets(engine),
        CharacterSetKind::Database,
        engine,
        major_engine_version,
        requested,
    )
}

/// Refuse an `NcharCharacterSetName` the engine the request names does not publish; the
/// national-character-set half of [`check_character_set_name`], refused in the same sentence
/// with the member's own wording.
pub fn check_nchar_character_set_name(
    engine: &str,
    major_engine_version: Option<&str>,
    requested: Option<&str>,
) -> Result<(), String> {
    check_against(
        published_nchar_character_sets(engine),
        CharacterSetKind::National,
        engine,
        major_engine_version,
        requested,
    )
}

/// Which of the two character sets of a database a refusal is about, which is the only part
/// of the sentence that differs between them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CharacterSetKind {
    /// The database character set, what `CharacterSetName` names.
    Database,
    /// The national character set, what `NcharCharacterSetName` names.
    National,
}

impl CharacterSetKind {
    /// How the refusal names this character set.
    const fn named(self) -> &'static str {
        match self {
            Self::Database => "character set",
            Self::National => "NCHAR character set",
        }
    }
}

/// The check both members share: a value is admitted when the engine publishes no closed
/// domain for it, when the request named none, and when the published list carries it.
fn check_against(
    published: &[(&str, &str)],
    kind: CharacterSetKind,
    engine: &str,
    major_engine_version: Option<&str>,
    requested: Option<&str>,
) -> Result<(), String> {
    let Some(requested) = requested else {
        return Ok(());
    };
    if !publishes_a_closed_character_set_domain(engine) || published.is_empty() {
        return Ok(());
    }
    if published
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(requested))
    {
        return Ok(());
    }
    Err(unsupported_character_set_message(
        kind,
        requested,
        engine,
        major_engine_version,
    ))
}

/// How Amazon RDS refuses a create that names a character set the engine does not have.
///
/// Recorded behavior: the fixed text is `You tried to modify the `, ` to `, `, which isn't
/// supported when creating an instance using version `, ` of ` and the closing `.`, around
/// three variable parts — the value the request carried, the major version of the release the
/// instance would run, and the engine it would run.
///
/// A request whose version this service could not resolve names the engine alone, as
/// [`super::unsupported_log_types_message`] does for the same reason.
#[must_use]
pub fn unsupported_character_set_message(
    kind: CharacterSetKind,
    requested: &str,
    engine: &str,
    major_engine_version: Option<&str>,
) -> String {
    let named = kind.named();
    match major_engine_version {
        Some(version) => format!(
            "You tried to modify the {named} to {requested}, which isn't supported when \
             creating an instance using version {version} of {engine}."
        ),
        None => format!(
            "You tried to modify the {named} to {requested}, which isn't supported when \
             creating an instance using {engine}."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: a case, an engine, the major version the instance would
    /// run, the database character set the request names, the national one it names, and
    /// whether the pair is refused.
    type Case = (&'static str, &'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>, bool);

    /// A value the engine's published list carries is accepted and one outside it is refused,
    /// naming the value, the major version and the engine — over a table spanning both
    /// members, several Oracle editions and both kinds of engine domain.
    #[test]
    fn a_character_set_is_held_to_the_list_its_engine_publishes() {
        let cases: &[Case] = &[
            (
                "a published Oracle database character set",
                "oracle-se2",
                Some("19"),
                Some("JA16EUCTILDE"),
                None,
                false,
            ),
            (
                "an Oracle database character set nothing publishes",
                "oracle-se2",
                Some("19"),
                Some("WE8DEC"),
                None,
                true,
            ),
            (
                "a published Oracle national character set",
                "oracle-ee-cdb",
                Some("21"),
                None,
                Some("UTF8"),
                false,
            ),
            (
                "a database character set named as the national one",
                "oracle-ee-cdb",
                Some("21"),
                None,
                Some("AL32UTF8"),
                true,
            ),
            (
                "a SQL Server collation outside the sampled list",
                "sqlserver-se",
                Some("15.00"),
                Some("Japanese_CI_AS"),
                None,
                false,
            ),
            (
                "an engine that publishes no character set at all",
                "postgres",
                Some("18"),
                Some("UTF8"),
                None,
                false,
            ),
            (
                "no character set asked for",
                "oracle-se2",
                Some("19"),
                None,
                None,
                false,
            ),
        ];
        for (case, engine, major, character_set, nchar, refused) in cases {
            let answer = check_character_set_name(engine, *major, *character_set)
                .and_then(|()| check_nchar_character_set_name(engine, *major, *nchar));
            assert_eq!(
                answer.is_err(),
                *refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
            if let Err(message) = answer {
                let value = character_set.or(*nchar).unwrap_or_default();
                assert!(
                    message.starts_with("You tried to modify the ")
                        && message.contains(value)
                        && message.contains(major.unwrap_or_default())
                        && message.contains(engine),
                    "case {case:?}: expected the refusal to name {value:?}, the version and the \
                     engine, got {message:?}"
                );
            }
        }
    }

    /// The national-character-set refusal names the NCHAR set rather than the database one,
    /// which is the only part of the sentence that differs between the two members.
    #[test]
    fn the_national_character_set_refusal_names_the_nchar_set() {
        let message = check_nchar_character_set_name("oracle-se2", Some("19"), Some("AL32UTF8"))
            .expect_err("a national character set outside the published pair must be refused");
        assert!(
            message.contains("the NCHAR character set to AL32UTF8"),
            "case \"nchar wording\": expected the NCHAR wording, got {message:?}"
        );
    }
}
