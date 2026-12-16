// SPDX-License-Identifier: CC0-1.0

//! The clauses of the IAM JSON policy GRAMMAR that hold of a document whatever its
//! statements go on to say — the reading IAM's policy parser performs before it accepts a
//! document as a policy at all.
//!
//! [`super::policy_statement_grammar`] reads which elements a statement must and must not
//! CARRY for the kind of policy it belongs to. This reads what the language fixes for every
//! statement of every document:
//!
//! * the names a document carries its elements under are names the language DEFINES, at the
//!   top level (`::service_common::iam_policy::POLICY_ELEMENTS`) and inside a statement
//!   (`::service_common::iam_policy::STATEMENT_ELEMENTS`) — "the following elements are
//!   allowed" ("IAM JSON policy elements reference", IAM User Guide), so a member under any
//!   other name describes nothing a policy engine could enforce;
//! * no statement carries an element TOGETHER WITH ITS COMPLEMENT
//!   ([`COMPLEMENTED_ELEMENTS`]): the negated spelling is "the inverse" of the element it
//!   negates — `NotAction` "explicitly matches everything except the specified list of
//!   actions" — so a statement carrying both states the set and its complement at once and
//!   names no set of actions, resources or principals at all;
//! * every `Sid` is written in the characters the language permits
//!   ([`permitted_sid_characters`]) and is unique within the document — "in IAM, the `Sid`
//!   value must be unique within a JSON policy" and "the `Sid` element supports ASCII
//!   uppercase letters (A-Z), lowercase letters (a-z), and numbers (0-9)" ("IAM JSON policy
//!   elements: Sid", IAM User Guide);
//! * every `Condition` block is a map of condition OPERATORS, each over a map of condition
//!   keys to the values compared against — the condition block is written as
//!   `"Condition" : { "<condition-operator>" : { "<condition-key>" : "<condition-value>" }}`
//!   ("IAM JSON policy elements: Condition", IAM User Guide) — so a block that is no such map
//!   states a comparison nothing can perform.
//!
//! A document breaking one of them is refused with the sentence that clause is worded by
//! ([`super::PolicyDocumentDefect::message`], through [`PolicyGrammarClause::defect`]): an
//! error in the policy's SYNTAX for the clauses that leave the text unreadable as a policy,
//! naming no element and nothing else of the document, and the clause itself for the two a
//! document that parses can break — a statement identifier outside the permitted characters,
//! and one two statements share.
//!
//! This is the ONE definition of those clauses, read by the validator of the documents IAM
//! holds to its full policy parser — a MANAGED policy's document
//! ([`super::identity_policy_document_defect`], shared by `CreatePolicy` and
//! `CreatePolicyVersion`).

#[allow(unused_imports)]
use super::*;

/// The statement elements the language defines in BOTH a plain and a negated spelling, each
/// paired with the complement that negates it.
///
/// The negated spelling states the complement of the set the plain one states, so the two
/// are alternatives: a statement carries one of each pair, never both.
const COMPLEMENTED_ELEMENTS: &[(&str, &str)] = &[
    ("Action", "NotAction"),
    ("Resource", "NotResource"),
    ("Principal", "NotPrincipal"),
];

/// The statement element that NAMES a statement, which the language both fixes a character
/// set for and requires to be unique within an IAM policy.
const SID_ELEMENT: &str = "Sid";

/// The statement element holding the comparisons a statement's grant is held under.
const CONDITION_ELEMENT: &str = "Condition";

/// Which clause of the IAM JSON policy grammar a document breaks.
///
/// IAM answers the one sentence an unreadable policy is refused with
/// ([`super::SYNTAX_ERRORS_IN_POLICY`]) for the clauses that leave the text unreadable, and
/// names the clause itself for the two a document that PARSES can break: a statement
/// identifier outside the permitted characters, and one two statements share
/// ([`Self::defect`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyGrammarClause {
    /// A member name the language does not define, at the document's top level or inside
    /// one of its statements.
    UnknownElement,
    /// A statement carrying an element together with the complement that negates it
    /// ([`COMPLEMENTED_ELEMENTS`]).
    ComplementedElement,
    /// A `Sid` that is not a string at all (a number, a list, an object): the language
    /// writes a statement's identifier as a string, so such an element carries no identifier
    /// the parser can read.
    UnreadableSid,
    /// A `Sid` that IS a string, carrying characters outside the ones the language permits
    /// in one ([`permitted_sid_characters`]).
    SidOutsideCharacterSet,
    /// Two statements of one document carrying the same `Sid`.
    RepeatedSid,
    /// A `Condition` block that is not a map of condition operators over maps of condition
    /// keys to the values they compare against.
    UnreadableCondition,
}

impl PolicyGrammarClause {
    /// How a document breaking this clause is refused: the defect whose sentence
    /// ([`super::PolicyDocumentDefect::message`]) IAM words it with.
    ///
    /// The two `Sid` clauses a document that PARSES can break are the ones the parser reports
    /// as themselves — an identifier outside the permitted characters, and one two statements
    /// share — because what is wrong with such a document is what it says about its
    /// statements rather than that the text could not be read. Every other clause leaves the
    /// text unreadable as a policy, which IAM reports as an error in the policy's syntax and
    /// names nothing of the document in.
    pub fn defect(self) -> PolicyDocumentDefect {
        match self {
            Self::RepeatedSid => PolicyDocumentDefect::RepeatedStatementId,
            Self::SidOutsideCharacterSet => PolicyDocumentDefect::StatementIdCharacters,
            Self::UnknownElement
            | Self::ComplementedElement
            | Self::UnreadableSid
            | Self::UnreadableCondition => PolicyDocumentDefect::Grammar,
        }
    }
}

/// Whether `sid` is written in the characters the policy language permits in a statement's
/// identifier — "the `Sid` element supports ASCII uppercase letters (A-Z), lowercase letters
/// (a-z), and numbers (0-9)" ("IAM JSON policy elements: Sid", IAM User Guide), which is the
/// expression IAM's own refusal of an identifier outside them quotes.
fn permitted_sid_characters(sid: &str) -> bool {
    sid.chars().all(|character| character.is_ascii_alphanumeric())
}

/// The clause a statement's `Sid` breaks, or `None` for an identifier the language reads: a
/// value that is no string carries no identifier at all, and a string outside the permitted
/// characters is one the language does not define.
fn unreadable_sid(value: &::serde_json::Value) -> Option<PolicyGrammarClause> {
    match value.as_str() {
        None => Some(PolicyGrammarClause::UnreadableSid),
        Some(sid) if !permitted_sid_characters(sid) => {
            Some(PolicyGrammarClause::SidOutsideCharacterSet)
        }
        Some(_) => None,
    }
}

/// Whether a `Condition` block is one the language cannot read: the block is a map of
/// condition OPERATORS, each over a map of condition keys to the values compared against, so
/// an element that is not that map — one that is no object, one whose clause names no
/// operator the language defines
/// (`::service_common::iam_policy::names_condition_operator`), and one whose clause holds
/// anything other than a map of compared values — states a comparison nothing can perform.
fn unreadable_condition(condition: &::serde_json::Value) -> bool {
    let Some(clauses) = condition.as_object() else {
        return true;
    };
    clauses.iter().any(|(clause, compared)| {
        !::service_common::iam_policy::names_condition_operator(clause)
            || !compared
                .as_object()
                .is_some_and(|keys| keys.values().all(compared_value))
    })
}

/// Whether `value` is a value a condition clause compares a key against: one value, or a
/// non-empty list of them. The language compares a key against strings, numbers and
/// booleans, so a clause holding an object, a `null` or an empty list compares the key
/// against nothing.
fn compared_value(value: &::serde_json::Value) -> bool {
    match value {
        ::serde_json::Value::Array(entries) => !entries.is_empty() && entries.iter().all(scalar),
        other => scalar(other),
    }
}

/// Whether `value` is one of the values the policy language compares a condition key
/// against.
fn scalar(value: &::serde_json::Value) -> bool {
    matches!(
        value,
        ::serde_json::Value::String(_)
            | ::serde_json::Value::Number(_)
            | ::serde_json::Value::Bool(_)
    )
}

/// The first clause of the IAM JSON policy grammar `document` breaks, or `None` when it
/// breaks none of them.
///
/// A text that is no JSON object declares none of this to read and is reported as `None`:
/// that such a text is no policy at all is the top-level grammar's answer
/// ([`super::policy_document_defect`]), not this one's, and so is a `Statement` element
/// carrying something that is no statement.
pub fn policy_grammar_clause(document: &str) -> Option<PolicyGrammarClause> {
    let parsed = ::serde_json::from_str::<::serde_json::Value>(document).ok()?;
    let elements = parsed.as_object()?;
    if elements
        .keys()
        .any(|name| !::service_common::iam_policy::POLICY_ELEMENTS.contains(&name.as_str()))
    {
        return Some(PolicyGrammarClause::UnknownElement);
    }
    // `Statement` carries "a statement … or an array of individual statements", so a
    // document written either way is held to the same per-statement clauses: the ONE walk of
    // the element's two forms this tree holds
    // (`::service_common::iam_policy::statements`).
    let statements = ::service_common::iam_policy::statements(&parsed);
    let mut named: Vec<&str> = Vec::new();
    for statement in statements {
        let Some(members) = statement.as_object() else {
            continue;
        };
        if members
            .keys()
            .any(|name| !::service_common::iam_policy::STATEMENT_ELEMENTS.contains(&name.as_str()))
        {
            return Some(PolicyGrammarClause::UnknownElement);
        }
        if COMPLEMENTED_ELEMENTS
            .iter()
            .any(|(element, complement)| {
                members.contains_key(*element) && members.contains_key(*complement)
            })
        {
            return Some(PolicyGrammarClause::ComplementedElement);
        }
        // A `Sid` the statement CARRIES names it, and the language requires that identifier
        // to be unique whatever it spells — an empty one included, which two statements can
        // no more share than any other. A statement carrying no `Sid` names itself not at
        // all, so it joins no comparison.
        if let Some(sid) = members.get(SID_ELEMENT) {
            if let Some(clause) = unreadable_sid(sid) {
                return Some(clause);
            }
            let text = sid.as_str().unwrap_or_default();
            if named.contains(&text) {
                return Some(PolicyGrammarClause::RepeatedSid);
            }
            named.push(text);
        }
        if members
            .get(CONDITION_ELEMENT)
            .is_some_and(unreadable_condition)
        {
            return Some(PolicyGrammarClause::UnreadableCondition);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a document the IAM policy parser reads carries only element names the language
    /// defines, carries no element beside its own complement in one statement, names each of
    /// its statements with a `Sid` of the permitted characters that no other statement of
    /// the document carries, and holds every grant under a condition block of operators over
    /// maps of condition keys.
    #[test]
    fn the_policy_grammar_is_read_over_every_statement() {
        // Rows differ along what the rule generalises over: which clause is broken, which
        // element or spelling breaks it, the form `Statement` takes (a list, the single
        // object the grammar admits), the position of the offending statement, and the form
        // the offending value takes.
        let rows: [(&str, &str, Option<PolicyGrammarClause>); 28] = [
            (
                "a complete statement",
                r#"{"Version":"2012-10-17","Statement":[{"Sid":"Read1","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
                None,
            ),
            (
                "every element the language defines, in one statement",
                r#"{"Version":"2012-10-17","Id":"doc","Statement":[{"Sid":"a1","Effect":"Allow","NotAction":"iam:*","NotResource":"*","Condition":{"Bool":{"aws:SecureTransport":"true"}}}]}"#,
                None,
            ),
            (
                "a statement naming no Sid",
                r#"{"Statement":{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}}"#,
                None,
            ),
            (
                "two statements with distinct Sids",
                r#"{"Statement":[{"Sid":"one","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"two","Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
                None,
            ),
            (
                "two statements, neither naming a Sid",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
                None,
            ),
            // A text this reading leaves to the top-level grammar.
            ("a text that is no JSON object", "not a policy", None),
            ("a JSON array", "[]", None),
            (
                "a statement that is not an object",
                r#"{"Statement":[17]}"#,
                None,
            ),
            (
                "an unknown top-level element",
                r#"{"Version":"2012-10-17","Statements":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::UnknownElement),
            ),
            (
                "a top-level element differing only in case",
                r#"{"version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::UnknownElement),
            ),
            (
                "an unknown statement element",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Principals":"*"}]}"#,
                Some(PolicyGrammarClause::UnknownElement),
            ),
            (
                "an unknown element in the second statement",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Effect":"Deny","Action":"s3:Put*","Resource":"*","Expires":"2030-01-01"}]}"#,
                Some(PolicyGrammarClause::UnknownElement),
            ),
            (
                "an action beside its complement",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","NotAction":"s3:PutObject","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::ComplementedElement),
            ),
            (
                "a resource beside its complement",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","NotResource":"arn:aws:s3:::a/*"}]}"#,
                Some(PolicyGrammarClause::ComplementedElement),
            ),
            (
                "a principal beside its complement",
                r#"{"Statement":[{"Effect":"Allow","Principal":"*","NotPrincipal":"*","Action":"sts:AssumeRole"}]}"#,
                Some(PolicyGrammarClause::ComplementedElement),
            ),
            (
                "an action beside a complement naming nothing",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","NotAction":[],"Resource":"*"}]}"#,
                Some(PolicyGrammarClause::ComplementedElement),
            ),
            (
                "the complemented pair in the single statement object",
                r#"{"Statement":{"Effect":"Allow","NotAction":"iam:*","Action":"s3:*","Resource":"*"}}"#,
                Some(PolicyGrammarClause::ComplementedElement),
            ),
            (
                "a Sid carrying a hyphen",
                r#"{"Statement":[{"Sid":"read-objects","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::SidOutsideCharacterSet),
            ),
            (
                "a Sid carrying a space",
                r#"{"Statement":[{"Sid":"read objects","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::SidOutsideCharacterSet),
            ),
            (
                "a Sid carrying a non-ASCII letter",
                "{\"Statement\":[{\"Sid\":\"caf\u{e9}\",\"Effect\":\"Allow\",\"Action\":\"s3:GetObject\",\"Resource\":\"*\"}]}",
                Some(PolicyGrammarClause::SidOutsideCharacterSet),
            ),
            (
                "a Sid that is a number",
                r#"{"Statement":[{"Sid":1,"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::UnreadableSid),
            ),
            (
                "the same Sid twice",
                r#"{"Statement":[{"Sid":"same","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"same","Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::RepeatedSid),
            ),
            (
                "the same Sid in the second and third statements",
                r#"{"Statement":[{"Sid":"a","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"b","Effect":"Allow","Action":"s3:Put*","Resource":"*"},{"Sid":"b","Effect":"Deny","Action":"s3:Delete*","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::RepeatedSid),
            ),
            // An identifier two statements share is one they share whatever it spells, the
            // empty string included; a statement carrying no `Sid` names itself not at all,
            // which is the accepted row above.
            (
                "an empty Sid on both statements",
                r#"{"Statement":[{"Sid":"","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"","Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
                Some(PolicyGrammarClause::RepeatedSid),
            ),
            (
                "a condition block that is not a map",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":"aws:SecureTransport"}]}"#,
                Some(PolicyGrammarClause::UnreadableCondition),
            ),
            (
                "a condition clause naming no operator",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"StringEqual":{"aws:username":"alice"}}}]}"#,
                Some(PolicyGrammarClause::UnreadableCondition),
            ),
            (
                "a condition clause holding no map of keys",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"StringEquals":"aws:username"}}]}"#,
                Some(PolicyGrammarClause::UnreadableCondition),
            ),
            (
                "a condition key compared against nothing",
                r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"StringEquals":{"aws:username":[]}}}]}"#,
                Some(PolicyGrammarClause::UnreadableCondition),
            ),
        ];

        for (case, document, expected) in rows {
            let clause = policy_grammar_clause(document);
            assert_eq!(
                clause, expected,
                "case {case:?}: expected {expected:?}, got {clause:?} for {document}"
            );
        }
    }

    /// RULE: a clause that leaves the text unreadable as a policy is refused as an error in
    /// the policy's syntax, while the two clauses a document that parses can break — a
    /// statement identifier outside the permitted characters, and one two statements share —
    /// are refused as themselves.
    #[test]
    fn each_clause_is_refused_with_the_sentence_iam_words_it_by() {
        let rows: [(&str, PolicyGrammarClause, &str); 6] = [
            (
                "an unknown element",
                PolicyGrammarClause::UnknownElement,
                SYNTAX_ERRORS_IN_POLICY,
            ),
            (
                "an element beside its complement",
                PolicyGrammarClause::ComplementedElement,
                SYNTAX_ERRORS_IN_POLICY,
            ),
            (
                "a Sid that is no string",
                PolicyGrammarClause::UnreadableSid,
                SYNTAX_ERRORS_IN_POLICY,
            ),
            (
                "a condition block that is no map of operators",
                PolicyGrammarClause::UnreadableCondition,
                SYNTAX_ERRORS_IN_POLICY,
            ),
            (
                "a Sid outside the permitted characters",
                PolicyGrammarClause::SidOutsideCharacterSet,
                STATEMENT_ID_CHARACTERS,
            ),
            (
                "a repeated statement id",
                PolicyGrammarClause::RepeatedSid,
                REPEATED_STATEMENT_ID,
            ),
        ];

        for (case, clause, expected) in rows {
            let message = clause.defect().message();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: the condition operators the language defines are read in every spelling it
    /// admits them in — a set qualifier ahead of the operator, the existence suffix after
    /// it, and any casing — so a document naming one is accepted and one naming no operator
    /// at all is refused.
    #[test]
    fn a_condition_clause_names_an_operator_in_any_spelling_the_language_admits() {
        // The catalogue the rows are drawn from is
        // `::service_common::iam_policy::CONDITION_OPERATORS`, with the qualifier and suffix
        // spellings it defines beside it; `ArnLike` and `NumericLessThanEquals` are entries
        // no recorded document cites.
        let rows: [(&str, &str, bool); 8] = [
            ("the string comparison", "StringEquals", true),
            ("an ARN comparison", "ArnLike", true),
            ("a numeric comparison", "NumericLessThanEquals", true),
            ("the existence comparison", "Null", true),
            ("a set qualifier ahead of the operator", "ForAllValues:StringEquals", true),
            ("the existence suffix after it", "StringEqualsIfExists", true),
            ("the one combination the language leaves undefined", "NullIfExists", false),
            ("no operator at all", "Equals", false),
        ];

        for (case, clause, expected) in rows {
            let document = format!(
                r#"{{"Statement":[{{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{{"{clause}":{{"aws:username":"alice"}}}}}}]}}"#
            );
            let readable = policy_grammar_clause(&document).is_none();
            assert_eq!(
                readable, expected,
                "case {case:?}: expected readable={expected}, got {readable} for {document}"
            );
        }
    }
}
