// SPDX-License-Identifier: CC0-1.0

//! The repository policy document in the form this service REPORTS it.
//!
//! `SetRepositoryPolicy` does not store the caller's bytes: the document is parsed by the
//! policy engine and re-serialized, so what that call answers with — and what
//! `GetRepositoryPolicy` and `DeleteRepositoryPolicy` report afterwards — is the engine's
//! own rendering of the policy. Two things make up that rendering, and the tree states both
//! in one place ([`::service_common::iam_policy`]):
//!
//! * the LAYOUT, which is the tree's one rendering of an attached IAM policy;
//! * the CONDITION values, which the policy language defines as strings, so a value a
//!   caller wrote as a JSON number or boolean comes back in its string form.
//!
//! The rendering is a fixed point, so canonicalising once on the write is what makes every
//! later read report it.

/// A repository policy document as this service reports it: the canonical IAM-policy layout
/// with every condition value written as the string the policy language defines it as
/// ([`::service_common::iam_policy::canonical_document_with_condition_values_as_strings`]).
///
/// ECR's policy engine parses the submitted document and re-serializes it, which is where
/// both halves come from: a `Condition` written `{"NumericLessThanEquals":
/// {"aws:MultiFactorAuthAge": 300}}` is reported with the string `"300"`, while the
/// document's member order, its statement list and every string literal's own escapes are
/// reported exactly as they were submitted.
pub fn canonical_policy_document(text: &str) -> String {
    ::service_common::iam_policy::canonical_document_with_condition_values_as_strings(text)
}

/// A parsed repository policy: the statements that matter for DECIDING what the document
/// allows and denies. Everything else about the document is validated and then dropped,
/// because what is stored is the document's own canonical rendering
/// ([`canonical_policy_document`]) rather than anything rebuilt from here.
///
/// A repository policy is a RESOURCE-based policy: it is attached to the repository rather
/// than to the caller, so the service holding it is what evaluates it, on every action against
/// that repository ([`PolicyDocument::denies_action`], read by
/// [`super::authorization::denied_on_repository`]). That is why the parse lives beside the
/// state rather than inside the operation that writes it: the call that SETS a policy and
/// every call the policy is then in force on read one parse.
#[derive(Debug, Clone)]
pub struct PolicyDocument {
    statements: Vec<PolicyStatement>,
}

/// One statement of a parsed policy document.
#[derive(Debug, Clone)]
struct PolicyStatement {
    /// `true` when `Effect` is `Deny`.
    deny: bool,
    /// The `Action` patterns, or the `NotAction` patterns when [`Self::action_negated`].
    actions: Vec<String>,
    /// `true` when the statement carried `NotAction` instead of `Action`, which selects
    /// every action EXCEPT the listed ones.
    action_negated: bool,
    /// The flattened `Principal` (or `NotPrincipal`) values.
    principals: Vec<String>,
    /// `true` when the statement carried `NotPrincipal`, which selects every principal
    /// EXCEPT the listed ones.
    principal_negated: bool,
    /// `true` when the statement carried a `Condition`, so whether it applies depends on
    /// request context this service does not evaluate.
    conditional: bool,
}

impl PolicyDocument {
    /// Whether this document carries an EXPLICIT `Deny` of `action` for the account
    /// `account_id`, with no condition attached.
    ///
    /// An explicit `Deny` in a resource-based policy is FINAL in IAM's evaluation: no
    /// identity-based allow and no request parameter overrides it, which is why this is asked
    /// of every action against the repository the document is attached to and why the answer
    /// is an authorization refusal. An `Allow` is not read here: the caller's own identity
    /// decides whether the action is permitted at all
    /// ([`super::authorization::refusal`]), and what this document can add to that decision
    /// is the denial.
    ///
    /// A CONDITIONAL `Deny` is not counted: whether it applies depends on request context
    /// this service does not evaluate, so a statement carrying one makes no decision here.
    pub fn denies_action(&self, action: &str, account_id: &str) -> bool {
        self.statements.iter().any(|statement| {
            statement.deny
                && !statement.conditional
                && statement.covers_action(action)
                && statement.covers_account(account_id)
        })
    }
}

impl PolicyStatement {
    /// Whether this statement's action set contains `action`.
    fn covers_action(&self, action: &str) -> bool {
        let listed = self
            .actions
            .iter()
            .any(|pattern| action_pattern_matches(pattern, action));
        listed != self.action_negated
    }

    /// Whether this statement's principal set contains the account `account_id`: either
    /// every principal (`*`), the bare account id, or an ARN whose account segment is it.
    fn covers_account(&self, account_id: &str) -> bool {
        let listed = self.principals.iter().any(|principal| {
            principal == "*"
                || principal == account_id
                || arn_account(principal) == Some(account_id)
        });
        listed != self.principal_negated
    }
}

/// The account-id segment of an ARN, or `None` when `principal` is not an ARN.
///
/// An ARN is `arn:<partition>:<service>:<region>:<account-id>:<resource>`, so the account
/// is the fifth colon-separated segment — compared as a whole segment, because the same
/// digits may appear in a resource path that belongs to another account.
fn arn_account(principal: &str) -> Option<&str> {
    let mut segments = principal.split(':');
    if segments.next()? != "arn" {
        return None;
    }
    // Skip the partition, service and region segments; the next one is the account.
    segments.nth(3)
}

/// Whether an IAM action pattern matches `action`.
///
/// An action pattern is an action name that may carry the IAM wildcards `*` (any run of
/// characters) and `?` (any one character), and action names are matched
/// case-insensitively. The matcher is written here because the pattern language is IAM's
/// own, not a published glob dialect a crate implements.
fn action_pattern_matches(pattern: &str, action: &str) -> bool {
    let pattern: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let action: Vec<char> = action.to_ascii_lowercase().chars().collect();

    // The classic two-cursor wildcard walk: `star` remembers where the last `*` was, so a
    // mismatch after it resumes by letting that `*` swallow one more character.
    let (mut p, mut a) = (0usize, 0usize);
    let mut resume: Option<(usize, usize)> = None;
    while a < action.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == action[a]) {
            p += 1;
            a += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            resume = Some((p, a));
            p += 1;
        } else if let Some((star, matched)) = resume {
            p = star + 1;
            a = matched + 1;
            resume = Some((star, matched + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// The policy document `text` describes, or `None` when it is not one.
///
/// The rules are the IAM policy language's own, as AWS documents the JSON policy grammar
/// for a resource-based policy:
///
/// * the document is JSON, and a JSON object;
/// * `Version`, when present, is one of the two published policy language versions;
/// * `Id`, when present, is a string;
/// * `Statement` is required, and is one statement object or a non-empty array of them;
/// * a statement's `Effect` is required and is exactly `Allow` or `Deny`;
/// * a statement names its actions with `Action` or `NotAction`, and its principals with
///   `Principal` or `NotPrincipal` — a resource-based policy needs both — each a string or
///   a non-empty array of strings (a principal may also be the documented map keyed by
///   `AWS`/`Service`/`Federated`/`CanonicalUser`);
/// * `Condition`, when present, is an object;
/// * a statement names NO `Resource` or `NotResource`: a repository policy is attached to the
///   repository, so the resource is the repository it is attached to, and a document that names
///   one is not a repository policy at all;
/// * no other element is recognized, in the document or in a statement.
pub fn parse_policy(text: &str) -> Option<PolicyDocument> {
    let document: serde_json::Value = serde_json::from_str(text).ok()?;
    let document = document.as_object()?;

    for key in document.keys() {
        if !matches!(key.as_str(), "Version" | "Id" | "Statement") {
            return None;
        }
    }
    if let Some(version) = document.get("Version") {
        // The two published versions of the policy language.
        if !matches!(version.as_str()?, "2008-10-17" | "2012-10-17") {
            return None;
        }
    }
    if let Some(id) = document.get("Id") {
        id.as_str()?;
    }

    // Borrowed, not cloned: the grammar check only reads the document, which is stored in
    // its own canonical rendering by the caller.
    let statements: Vec<&serde_json::Value> = match document.get("Statement")? {
        serde_json::Value::Array(statements) if !statements.is_empty() => {
            statements.iter().collect()
        }
        statement @ serde_json::Value::Object(_) => vec![statement],
        _ => return None,
    };

    statements
        .into_iter()
        .map(parse_statement)
        .collect::<Option<Vec<_>>>()
        .map(|statements| PolicyDocument { statements })
}

/// One statement of a policy document, or `None` when it is not a statement.
fn parse_statement(statement: &serde_json::Value) -> Option<PolicyStatement> {
    let statement = statement.as_object()?;
    for key in statement.keys() {
        if !matches!(
            key.as_str(),
            "Sid"
                | "Effect"
                | "Principal"
                | "NotPrincipal"
                | "Action"
                | "NotAction"
                | "Resource"
                | "NotResource"
                | "Condition"
        ) {
            return None;
        }
    }
    if let Some(sid) = statement.get("Sid") {
        sid.as_str()?;
    }

    let deny = match statement.get("Effect")?.as_str()? {
        "Allow" => false,
        "Deny" => true,
        // `Effect` is a closed set of exactly two values.
        _ => return None,
    };

    let (actions, action_negated) = match (statement.get("Action"), statement.get("NotAction")) {
        (Some(actions), None) => (string_or_list(actions)?, false),
        (None, Some(actions)) => (string_or_list(actions)?, true),
        // Exactly one of the two names the actions a statement applies to.
        _ => return None,
    };

    let (principals, principal_negated) =
        match (statement.get("Principal"), statement.get("NotPrincipal")) {
            (Some(principals), None) => (parse_principal(principals)?, false),
            (None, Some(principals)) => (parse_principal(principals)?, true),
            // A resource-based policy states who it applies to.
            _ => return None,
        };

    let conditional = match statement.get("Condition") {
        Some(condition) => {
            condition.as_object()?;
            true
        }
        None => false,
    };

    // `Resource` / `NotResource` name no resource a REPOSITORY policy could apply to: the policy
    // is attached to one repository, which is the resource it governs, so a document carrying
    // either is not a repository policy and is refused rather than read with that element
    // ignored.
    if statement.contains_key("Resource") || statement.contains_key("NotResource") {
        return None;
    }
    Some(PolicyStatement {
        deny,
        actions,
        action_negated,
        principals,
        principal_negated,
        conditional,
    })
}

/// A policy element that is a string or a non-empty array of strings, flattened.
fn string_or_list(value: &serde_json::Value) -> Option<Vec<String>> {
    match value {
        serde_json::Value::String(one) => Some(vec![one.clone()]),
        serde_json::Value::Array(many) if !many.is_empty() => many
            .iter()
            .map(|entry| entry.as_str().map(str::to_string))
            .collect(),
        _ => None,
    }
}

/// The principals a `Principal` / `NotPrincipal` element names, flattened.
///
/// The element is either the string `*` (every principal) or a map keyed by principal
/// type (`AWS`, `Service`, `Federated`, `CanonicalUser`), each value a string or an array
/// of strings.
///
/// A bare string is admitted ONLY for `*`, deliberately: the IAM JSON policy grammar
/// gives the wildcard as the one principal that needs no type, and names every other
/// principal under the type that says how to read it (an account or role ARN under `AWS`,
/// a service principal under `Service`, and so on). A bare ARN would have to be assigned a
/// type by guesswork, so it is refused instead.
fn parse_principal(value: &serde_json::Value) -> Option<Vec<String>> {
    match value {
        serde_json::Value::String(one) if one == "*" => Some(vec![one.clone()]),
        serde_json::Value::Object(types) if !types.is_empty() => {
            let mut principals = Vec::new();
            for (kind, value) in types {
                if !matches!(
                    kind.as_str(),
                    "AWS" | "Service" | "Federated" | "CanonicalUser"
                ) {
                    return None;
                }
                principals.extend(string_or_list(value)?);
            }
            Some(principals)
        }
        _ => None,
    }
}
