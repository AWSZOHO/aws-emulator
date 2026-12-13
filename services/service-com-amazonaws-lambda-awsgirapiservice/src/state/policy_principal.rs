// SPDX-License-Identifier: CC0-1.0

//! WHICH identities a function's resource-based policy may be granted TO, and how a value
//! that names none of them is refused.
//!
//! `AddPermission$Principal` is documented as "The Amazon Web Services service, Amazon Web
//! Services account, IAM user, or IAM role that invokes the function", where "For Amazon
//! Web Services services, the principal is a domain-style identifier that the service
//! defines, such as s3.amazonaws.com or sns.amazonaws.com"
//! (`smithy_query(query="doc",shape="AddPermissionRequest",member="Principal")`), and the
//! policy language adds the wildcard that names every principal. So there are exactly four
//! FORMS a grant can name, and a value outside all of them denotes nobody at all:
//!
//! * `*`, every principal;
//! * an account, written as its twelve-digit id ([`is_account_id`]);
//! * an IAM identity, written as its ARN ([`is_iam_identity_arn`], over
//!   `service_common::arn::is_iam_principal_arn`, which is where the identity ARN grammar is
//!   stated once for every service that resolves a policy principal);
//! * a service, written as the domain-style identifier that service defines
//!   ([`is_service_principal`]).
//!
//! The identity has to be one IAM holds — the account's own root, a user or a role. An
//! identity ARN also covers the TEMPORARY identities STS mints for a credential it vended (an
//! assumed-role session, a federated user), and those are not what a grant may name: the
//! documented forms are the account, the user and the role, and a session is none of them —
//! it is one credential's lifetime of a role, so a grant to it would name an identity that
//! stops existing when that credential does. A grant on the ROLE is how a role's sessions are
//! admitted, which is also how the invocation gate reads a session (the role's ARN travels
//! with the request beside the session's, `super::invoke_authorization`), so the refusal below
//! takes nothing away from what a policy can express.
//!
//! The member's own `@pattern` (`^[^\s]+$`) admits far more than that — it only forbids
//! whitespace — so the form is read HERE, where the grant is made, and a value in none of
//! the four is refused ([`principal_refusal`]) rather than stored as a grant that no caller
//! can ever match. The abbreviation that makes this worth checking is a service's SHORT
//! name: it is a well-formed string, it looks like the service it names, and it is not the
//! identifier that service defines, so a grant to it is a grant to nobody.
//!
//! A refused value is refused for one of TWO reasons, and the two are worded differently
//! because they fail at different depths. Everything the forms above do not already
//! recognise — the wildcard, an account id, an identity ARN — is left to be read as a
//! principal NAME, and a name is written with one fixed set of characters
//! ([`PRINCIPAL_NAME_EXPRESSION`]):
//!
//! * a value carrying a character that set does not hold is not a name at all, so it is
//!   refused as invalid INPUT, in the wording AWS answers an input-validation failure with
//!   ([`invalid_input_message`]): the submitted value quoted back and the expression it had
//!   to satisfy. Every ARN that is not an identity ARN lands here, because an ARN carries
//!   `:` and the set does not — an assumed-role session or a federated user STS minted for
//!   one vended credential, an ARN of something that is not an identity at all;
//! * a value made only of those characters IS a well-formed name and still names nobody
//!   when no service defines it, which is the service short name above, and that is the
//!   fixed [`INVALID_PRINCIPAL_MESSAGE`] sentence: nothing about the bytes is wrong, so
//!   there is nothing of the request to quote.
//!
//! The same forms decide how a stored statement's `Principal` element is RENDERED
//! ([`super::principal_json`]), which calls the predicates here rather than restating them,
//! so what is admitted and what is written cannot disagree.

/// The refusal a `Principal` that is a well-formed principal name, yet names no identity,
/// gets.
///
/// Fixed text, naming nothing of the request: what is wrong is that the value denotes no
/// identity at all, which is the same sentence whatever was submitted, so the caller is
/// told to check the principal it sent rather than being read its own bytes back.
pub const INVALID_PRINCIPAL_MESSAGE: &str =
    "The provided principal was invalid. Please check the principal and try again.";

/// The expression a principal NAME satisfies: the characters an identity or service name is
/// written with, which is the set AWS quotes in the refusal a value outside it gets.
pub const PRINCIPAL_NAME_EXPRESSION: &str = r"[\w+=,.@-]*";

/// Whether every character of `value` is one [`PRINCIPAL_NAME_EXPRESSION`] admits: a word
/// character (an ASCII letter, digit or underscore) or one of `+`, `=`, `,`, `.`, `@`, `-`.
///
/// The expression is unanchored and quantified over zero or more characters, so it holds for
/// a value exactly when EVERY character of it is in the set, the empty value included.
#[must_use]
pub fn satisfies_principal_name_expression(value: &str) -> bool {
    value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b'+' | b'=' | b',' | b'.' | b'@' | b'-')
    })
}

/// The refusal a request member whose value does not satisfy `expression` gets, in the
/// wording AWS answers an input-validation failure with: the submitted value quoted back and
/// the expression it had to satisfy.
///
/// The quotes around the value carry no space on either side — the sentence is built by
/// joining the value into fixed text — and the expression is followed by one space and the
/// closing sentence.
#[must_use]
pub fn invalid_input_message(value: &str, expression: &str) -> String {
    format!(
        "The provided input'{value}'was invalid. Member must satisfy expression: {expression} \
         Please check your input and try again."
    )
}

/// The refusal `principal` gets, or `None` when a grant may name it.
///
/// One decision, so a value that is admitted is never also given a message and a value that
/// is refused always has one: [`is_grantable_principal`] says WHETHER the grant stands, and
/// the two readings in this module's header say which of the two refusals it gets.
#[must_use]
pub fn principal_refusal(principal: &str) -> Option<String> {
    if is_grantable_principal(principal) {
        return None;
    }
    if satisfies_principal_name_expression(principal) {
        return Some(INVALID_PRINCIPAL_MESSAGE.to_string());
    }
    Some(invalid_input_message(principal, PRINCIPAL_NAME_EXPRESSION))
}

/// The principal that names EVERY principal, as the policy language writes it.
pub const EVERY_PRINCIPAL: &str = "*";

/// The digits an AWS account id carries: every account id is exactly twelve of them.
const ACCOUNT_ID_DIGITS: usize = 12;

/// Whether `value` is an AWS account id — the form an account is named by, which the policy
/// language writes as that account's root ARN.
#[must_use]
pub fn is_account_id(value: &str) -> bool {
    value.len() == ACCOUNT_ID_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `value` is the domain-style identifier of an AWS service.
///
/// The form is the identifier's SHAPE rather than any one suffix: a DNS name of at least
/// two labels, each a non-empty run of the characters a DNS label carries. That admits
/// every service principal whatever domain it sits under — the `amazonaws.com` ones, a
/// partition's own (`s3.amazonaws.com.cn`), a regionalised one
/// (`logs.<region>.amazonaws.com`) and the ones AWS defines elsewhere
/// (`alexa-appkit.amazon.com`) — while a bare token with no domain at all, which is what a
/// caller writes when it abbreviates a service to its short name, is not a domain-style
/// identifier and names no service.
#[must_use]
pub fn is_service_principal(value: &str) -> bool {
    value.contains('.')
        && value.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

/// Whether `value` is the ARN of an identity IAM itself holds: the account's root, a user or
/// a role.
///
/// The identity ARN grammar is the tree's shared one
/// (`service_common::arn::is_iam_principal_arn`), which admits the temporary identities STS
/// mints as well; those are excluded here by the VENDOR field, because that is what divides
/// the two — IAM mints the long-lived identities a policy may name and STS the per-credential
/// sessions it may not.
#[must_use]
pub fn is_iam_identity_arn(value: &str) -> bool {
    ::service_common::arn::is_iam_principal_arn(value)
        && ::service_common::arn::vendor(value) == Some(IAM_VENDOR)
}

/// The ARN vendor field of every identity IAM holds.
const IAM_VENDOR: &str = "iam";

/// Whether `principal` names an identity a resource-based policy can be granted to: one of
/// the four forms this module's header lists.
#[must_use]
pub fn is_grantable_principal(principal: &str) -> bool {
    principal == EVERY_PRINCIPAL
        || is_account_id(principal)
        || is_iam_identity_arn(principal)
        || is_service_principal(principal)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a grant names an identity in one of the four documented forms, and a value in
    /// none of them names nobody.
    ///
    /// The rows span what the rule generalises over: each of the four forms, the domains a
    /// service identifier sits under, the identity kinds an ARN names, and the near-misses
    /// a caller writes — a service's short name, an id that is not twelve digits, an ARN of
    /// something that is not an identity.
    #[test]
    fn only_the_documented_principal_forms_name_an_identity() {
        let rows: &[(&str, bool)] = &[
            // Every principal.
            ("*", true),
            // An account, by id.
            ("123456789012", true),
            ("000000000000", true),
            ("12345678901", false),
            ("1234567890123", false),
            ("12345678901a", false),
            // An IAM identity, by ARN.
            ("arn:aws:iam::123456789012:root", true),
            ("arn:aws:iam::123456789012:user/someone", true),
            ("arn:aws:iam::123456789012:role/service-role/invoker", true),
            ("arn:aws-cn:iam::123456789012:role/invoker", true),
            ("arn:aws:s3:::uploads", false),
            ("arn:aws:iam::123456789012:policy/invoker", false),
            // And the TEMPORARY identities STS mints for one vended credential, which name
            // no identity a grant may be made to.
            ("arn:aws:sts::123456789012:assumed-role/invoker/session", false),
            ("arn:aws:sts::123456789012:assumed-role/invoker/session-1", false),
            ("arn:aws-cn:sts::123456789012:assumed-role/invoker/session", false),
            ("arn:aws:sts::123456789012:federated-user/someone", false),
            // A service, by the domain-style identifier it defines.
            ("s3.amazonaws.com", true),
            ("sns.amazonaws.com", true),
            ("s3.amazonaws.com.cn", true),
            ("logs.us-west-2.amazonaws.com", true),
            ("alexa-appkit.amazon.com", true),
            // And the abbreviations that name nobody.
            ("apigateway", false),
            ("s3", false),
            ("s3.", false),
            (".amazonaws.com", false),
            ("s3..amazonaws.com", false),
            ("s3_bucket.amazonaws.com", false),
            ("", false),
        ];

        for (principal, grantable) in rows {
            let decided = is_grantable_principal(principal);
            assert_eq!(
                decided, *grantable,
                "case {principal:?}: expected grantable {grantable}, got {decided}"
            );
        }
    }

    /// RULE: a refused value that is not even a well-formed principal name — it carries a
    /// character outside the expression a name is written with — is refused as invalid
    /// input, quoting the value and that expression; a value made only of those characters
    /// that still names nobody gets the fixed sentence.
    ///
    /// The rows span what the rule generalises over: each character the expression admits
    /// (word characters and `+`, `=`, `,`, `.`, `@`, `-`), characters it does not (`:`, `/`,
    /// `#`, `*` inside a longer value), and the forms a caller writes — ARNs of every
    /// non-identity kind and partition, and near-miss names.
    #[test]
    fn a_value_outside_the_name_expression_is_refused_as_invalid_input() {
        // Every character the expression admits, one row, so a value made only of them is a
        // well-formed name whatever else is wrong with it.
        for admitted in [
            "name_1", "name+1", "name=1", "name,1", "name.1", "name@1", "name-1", "NAME", "0",
        ] {
            assert!(
                satisfies_principal_name_expression(admitted),
                "case {admitted:?}: expected the name expression to admit it"
            );
        }
        for outside in ["a:b", "a/b", "a#b", "a*b", "a%b", "a(b", "a[b"] {
            assert!(
                !satisfies_principal_name_expression(outside),
                "case {outside:?}: expected the name expression to reject it"
            );
        }

        let invalid_input = |value: &str| {
            format!(
                "The provided input'{value}'was invalid. Member must satisfy expression: \
                 [\\w+=,.@-]* Please check your input and try again."
            )
        };
        let rows: &[(&str, Option<String>)] = &[
            // Admitted: no refusal at all.
            ("*", None),
            ("123456789012", None),
            ("arn:aws:iam::123456789012:role/service-role/invoker", None),
            ("s3.amazonaws.com", None),
            // Refused, and not a principal name: the value is quoted back.
            (
                "arn:aws:sts::123456789012:assumed-role/invoker/session",
                Some(invalid_input(
                    "arn:aws:sts::123456789012:assumed-role/invoker/session",
                )),
            ),
            (
                "arn:aws-us-gov:sts::123456789012:assumed-role/invoker/probe.session",
                Some(invalid_input(
                    "arn:aws-us-gov:sts::123456789012:assumed-role/invoker/probe.session",
                )),
            ),
            (
                "arn:aws:sts::123456789012:federated-user/someone",
                Some(invalid_input("arn:aws:sts::123456789012:federated-user/someone")),
            ),
            (
                "arn:aws:iam::123456789012:policy/invoker",
                Some(invalid_input("arn:aws:iam::123456789012:policy/invoker")),
            ),
            (
                "arn:aws:s3:::uploads",
                Some(invalid_input("arn:aws:s3:::uploads")),
            ),
            ("invoker/session", Some(invalid_input("invoker/session"))),
            // Refused, and a well-formed name that names nobody: the fixed sentence.
            ("s3", Some(INVALID_PRINCIPAL_MESSAGE.to_string())),
            ("apigateway", Some(INVALID_PRINCIPAL_MESSAGE.to_string())),
            ("s3.", Some(INVALID_PRINCIPAL_MESSAGE.to_string())),
            ("12345678901", Some(INVALID_PRINCIPAL_MESSAGE.to_string())),
            (
                "s3_bucket.amazonaws.com",
                Some(INVALID_PRINCIPAL_MESSAGE.to_string()),
            ),
        ];

        for (principal, refusal) in rows {
            let answered = principal_refusal(principal);
            assert_eq!(
                answered.as_deref(),
                refusal.as_deref(),
                "case {principal:?}: expected the refusal {refusal:?}, got {answered:?}"
            );
        }
    }
}
