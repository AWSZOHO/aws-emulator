// SPDX-License-Identifier: CC0-1.0

//! RULE: neither `PutFileSystemPolicy` nor `DescribeFileSystemPolicy` reports the bytes the
//! request submitted. A file system carries the document the policy engine PARSED, with every
//! element settled into the one form a parsed document holds it in, and that one document is
//! reported in two layouts — minified by the write, indented by the read — so one submitted
//! text cannot be byte-identical to both.
//!
//! `tests/all/file_system_policy.rs` pins those two layouts token for token against the
//! responses AWS records. This suite covers what the rule GENERALISES over instead: the
//! SPELLING each element of a submitted document may be written in. Every combination of the
//! principal spellings, the resource spellings and the condition-value spellings the IAM JSON
//! policy language admits is submitted here, with the effect, the `Sid`, the declared
//! `Version`, the `Id`, the action arity and the layout of the submitted text varied across
//! the sweep, and the reported pair is compared against the settled document each case builds
//! from its OWN semantics — never from the service's rendering of it.
//!
//! The invariants every case asserts:
//!
//! * the write reports the settled document with no whitespace between its tokens;
//! * the read reports THAT SAME document — it minifies back to the write's text byte for
//!   byte — in the indented layout;
//! * both renderings are FIXED POINTS: submitting either one back reports the same pair, so a
//!   client that stores what it read sees no drift.
//!
//! The spellings swept are the ones the policy language admits for an element: a bare-string
//! principal and the one-value list that says the same thing, the typed object and its own
//! one-value list, a statement that names no resource of its own, the complement element that
//! names one, a one-value and a many-value list, and a condition value written as the JSON
//! string, boolean, number or one-value list the language gives one string form.

use serde_json::{json, Map, Value};

use crate::harness::{assert_reported_in_both_layouts, Emulator};

/// The principal TYPE a principal written as a bare string stands for: the IAM JSON policy
/// reference keys an account, a user and a role principal under `AWS`, which is the type the
/// untyped shorthand names.
const ACCOUNT_PRINCIPAL_TYPE: &str = "AWS";

/// A principal type of a service, the other key the reference's `Principal` element defines
/// that a document here writes — kept so the sweep covers a typed object the shorthand does
/// NOT stand for.
const SERVICE_PRINCIPAL_TYPE: &str = "Service";

/// The two values the IAM JSON policy reference defines for a document's `Version`: the
/// current policy-language version and the legacy one. A document may also declare none.
const POLICY_VERSIONS: [&str; 2] = ["2012-10-17", "2008-10-17"];

/// The two values the reference defines for a statement's `Effect`.
const POLICY_EFFECTS: [&str; 2] = ["Allow", "Deny"];

/// The IAM actions the swept statements name. Every one is a CLIENT action of this service's
/// ARN namespace, so no statement of this suite — `Allow` or `Deny` — reaches
/// `elasticfilesystem:PutFileSystemPolicy`, and the policy-lockout safety check (covered by
/// `tests/all/file_system_policy.rs`) applies to none of them.
static ACTIONS: [&str; 3] = [
    "elasticfilesystem:ClientMount",
    "elasticfilesystem:ClientWrite",
    "elasticfilesystem:ClientRootAccess",
];

/// The resource value a statement names BESIDE the file system's own, written as the wildcard
/// the policy language admits rather than as an ARN of this suite's own invention.
const ANY_RESOURCE: &str = "*";

/// The principal spellings the policy language admits for one statement's principal element,
/// as the request writes them.
#[derive(Clone, Copy, Debug)]
enum Principal {
    /// `"Principal": "<value>"` — the bare string, which stands for the account principal
    /// type.
    Bare(&'static str),
    /// `"Principal": ["<value>"]` — the one-value list that says the same thing.
    BareList(&'static str),
    /// `"Principal": {"<type>": "<value>"}`.
    Typed(&'static str, &'static str),
    /// `"Principal": {"<type>": ["<value>"]}`.
    TypedList(&'static str, &'static str),
    /// `"Principal": {"<type>": ["<a>", "<b>"]}` — a list of more than one value, which stays
    /// a list.
    TypedMany(&'static str, [&'static str; 2]),
}

impl Principal {
    /// The value the REQUEST writes under its principal element.
    fn submitted(self) -> Value {
        match self {
            Self::Bare(named) => json!(named),
            Self::BareList(named) => json!([named]),
            Self::Typed(kind, named) => json!({ kind: named }),
            Self::TypedList(kind, named) => json!({ kind: [named] }),
            Self::TypedMany(kind, named) => json!({ kind: named }),
        }
    }

    /// The value the SETTLED document holds: the typed object the bare string stands for, each
    /// type's one-value list written as that value alone, a longer list kept as a list.
    fn settled(self) -> Value {
        match self {
            Self::Bare(named) | Self::BareList(named) => {
                json!({ ACCOUNT_PRINCIPAL_TYPE: named })
            }
            Self::Typed(kind, named) | Self::TypedList(kind, named) => json!({ kind: named }),
            Self::TypedMany(kind, named) => json!({ kind: named }),
        }
    }
}

/// How a statement names the resources its grant applies to.
#[derive(Clone, Copy, Debug)]
enum Resource {
    /// Neither `Resource` nor `NotResource`: the statement names no resource of its own, so
    /// the settled document carries the file system the policy is ATTACHED to as its
    /// `Resource`.
    Absent,
    /// `"Resource": "<the file system's own ARN>"`.
    Own,
    /// `"Resource": ["<the file system's own ARN>"]`, the one-value list.
    OwnList,
    /// `"Resource": ["<the file system's own ARN>", "*"]`, a list of more than one value.
    OwnAndAny,
    /// `"NotResource": ["*"]` — the complement names resources of the statement's own, so
    /// nothing is written in.
    NotAny,
}

/// How a condition key's values are written, each of which the policy language reads as the
/// same string.
#[derive(Clone, Copy, Debug)]
enum ConditionValue {
    /// The string itself.
    Text(&'static str),
    /// The JSON boolean naming it.
    Flag(bool),
    /// The JSON number naming it.
    Number(u64),
    /// A one-value list of the string, which is written as that value alone.
    TextList(&'static str),
    /// Two strings, which stay a list.
    TwoTexts([&'static str; 2]),
}

impl ConditionValue {
    /// The value the REQUEST writes for the condition key.
    fn submitted(self) -> Value {
        match self {
            Self::Text(text) => json!(text),
            Self::Flag(flag) => json!(flag),
            Self::Number(number) => json!(number),
            Self::TextList(text) => json!([text]),
            Self::TwoTexts(texts) => json!(texts),
        }
    }

    /// The value the SETTLED document holds: a condition's values are strings, and a one-value
    /// list of them is written as that value alone.
    fn settled(self) -> Value {
        match self {
            Self::Text(text) | Self::TextList(text) => json!(text),
            Self::Flag(flag) => json!(flag.to_string()),
            Self::Number(number) => json!(number.to_string()),
            Self::TwoTexts(texts) => json!(texts),
        }
    }
}

/// One statement's condition block: the operator that reads the key, the key, and the value.
#[derive(Clone, Copy, Debug)]
struct Condition {
    operator: &'static str,
    key: &'static str,
    value: ConditionValue,
}

impl Condition {
    fn submitted(self) -> Value {
        json!({ self.operator: { self.key: self.value.submitted() } })
    }

    fn settled(self) -> Value {
        json!({ self.operator: { self.key: self.value.settled() } })
    }
}

/// One statement of a swept document, stated as its SEMANTICS plus the spelling the request
/// writes each element in.
#[derive(Clone, Debug)]
struct Statement {
    /// The optional statement id.
    sid: Option<String>,
    /// `Allow` or `Deny`.
    effect: &'static str,
    /// Which element names the principals: `Principal` or its complement `NotPrincipal`.
    principal_element: &'static str,
    principal: Principal,
    /// The actions the statement names, one or more.
    actions: &'static [&'static str],
    /// Whether a single action is written as the one-value list rather than as the bare
    /// string.
    action_as_list: bool,
    resource: Resource,
    condition: Option<Condition>,
}

/// One swept document.
#[derive(Clone, Debug)]
struct Policy {
    /// The policy-language version the document declares, if any.
    version: Option<&'static str>,
    /// The document's optional `Id`.
    id: Option<String>,
    statements: Vec<Statement>,
    /// Whether a lone statement is written as the statement OBJECT the language reads as a
    /// list of one, rather than as that list.
    statement_as_object: bool,
    /// Whether the request submits the document indented by the caller rather than compact.
    submitted_indented: bool,
}

/// A value list written as the policy language holds it: one value alone, more than one as a
/// list.
fn one_or_many(values: &[&str]) -> Value {
    match values {
        [only] => json!(only),
        many => json!(many),
    }
}

/// `text` as a JSON string literal, escapes and all.
fn quoted(text: &str) -> String {
    Value::String(text.to_string()).to_string()
}

/// One member of a minified JSON object: its name, a colon, and the value written compact.
fn member(name: &str, value: &Value) -> String {
    format!("{}:{value}", quoted(name))
}

/// The statement as the REQUEST writes it. `serde_json::Map` is this workspace's
/// alphabetically ordered map, so a submitted document carries its members in that order
/// rather than in the one the policy reference states the elements in — which is the point:
/// no case submits them in the order the settled document writes them.
fn submitted_statement(statement: &Statement, own_arn: &str) -> Value {
    let mut members = Map::new();
    if let Some(condition) = statement.condition {
        members.insert("Condition".to_string(), condition.submitted());
    }
    match statement.resource {
        Resource::Absent => {}
        Resource::Own => {
            members.insert("Resource".to_string(), json!(own_arn));
        }
        Resource::OwnList => {
            members.insert("Resource".to_string(), json!([own_arn]));
        }
        Resource::OwnAndAny => {
            members.insert("Resource".to_string(), json!([own_arn, ANY_RESOURCE]));
        }
        Resource::NotAny => {
            members.insert("NotResource".to_string(), json!([ANY_RESOURCE]));
        }
    }
    let actions = if statement.action_as_list {
        json!(statement.actions)
    } else {
        one_or_many(statement.actions)
    };
    members.insert("Action".to_string(), actions);
    members.insert(
        statement.principal_element.to_string(),
        statement.principal.submitted(),
    );
    members.insert("Effect".to_string(), json!(statement.effect));
    if let Some(sid) = &statement.sid {
        members.insert("Sid".to_string(), json!(sid));
    }
    Value::Object(members)
}

/// The text the request submits: the drawn spellings, written compact or indented by the
/// caller.
fn submitted_text(policy: &Policy, own_arn: &str) -> String {
    let statements: Vec<Value> = policy
        .statements
        .iter()
        .map(|statement| submitted_statement(statement, own_arn))
        .collect();
    let mut document = Map::new();
    document.insert(
        "Statement".to_string(),
        match (policy.statement_as_object, statements.as_slice()) {
            (true, [only]) => only.clone(),
            _ => Value::Array(statements),
        },
    );
    if let Some(id) = &policy.id {
        document.insert("Id".to_string(), json!(id));
    }
    if let Some(version) = policy.version {
        document.insert("Version".to_string(), json!(version));
    }
    let document = Value::Object(document);
    if policy.submitted_indented {
        ::serde_json::to_string_pretty(&document).expect("a submitted document renders")
    } else {
        document.to_string()
    }
}

/// The settled statement, written minified: the elements the policy reference defines inside a
/// statement, in the reference's own order (`Sid`, `Effect`, the principal and its complement,
/// the action, the resource and its complement, the condition), each in the form a parsed
/// document holds it in.
fn settled_statement(statement: &Statement, own_arn: &str) -> String {
    let mut members = Vec::new();
    if let Some(sid) = &statement.sid {
        members.push(member("Sid", &json!(sid)));
    }
    members.push(member("Effect", &json!(statement.effect)));
    members.push(member(
        statement.principal_element,
        &statement.principal.settled(),
    ));
    members.push(member("Action", &one_or_many(statement.actions)));
    match statement.resource {
        // The statement names no resource of its own, so the resource the policy is attached
        // to is written in — where the reference orders the element, after the actions and
        // before the condition.
        Resource::Absent | Resource::Own | Resource::OwnList => {
            members.push(member("Resource", &json!(own_arn)));
        }
        Resource::OwnAndAny => {
            members.push(member("Resource", &json!([own_arn, ANY_RESOURCE])));
        }
        Resource::NotAny => {
            members.push(member("NotResource", &json!(ANY_RESOURCE)));
        }
    }
    if let Some(condition) = statement.condition {
        members.push(member("Condition", &condition.settled()));
    }
    format!("{{{}}}", members.join(","))
}

/// The whole settled document, written minified: the document's own elements in the policy
/// reference's order (`Version`, `Id`, `Statement`), its statements always a LIST.
fn settled_text(policy: &Policy, own_arn: &str) -> String {
    let mut members = Vec::new();
    if let Some(version) = policy.version {
        members.push(member("Version", &json!(version)));
    }
    if let Some(id) = &policy.id {
        members.push(member("Id", &json!(id)));
    }
    let statements: Vec<String> = policy
        .statements
        .iter()
        .map(|statement| settled_statement(statement, own_arn))
        .collect();
    members.push(format!("\"Statement\":[{}]", statements.join(",")));
    format!("{{{}}}", members.join(","))
}

/// Attach `submitted` to `file_system_id` and read it back: the pair of documents the two
/// operations report, the write's first.
async fn reported(
    efs: &Emulator,
    file_system_id: &str,
    case: &str,
    submitted: &str,
) -> (String, String) {
    let put = efs
        .put_file_system_policy(file_system_id, json!({ "Policy": submitted }))
        .await;
    assert_eq!(
        put.status, 200,
        "case {case:?}: PutFileSystemPolicy expected 200, got {} {:?}",
        put.status, put.body
    );
    let described = efs.describe_file_system_policy(file_system_id).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeFileSystemPolicy expected 200, got {} {:?}",
        described.status, described.body
    );
    (put.string("Policy"), described.string("Policy"))
}

/// Every invariant of the rule, for one case: the write reports `expected` minified, the read
/// reports the same document indented, and both renderings are fixed points.
async fn assert_reports_the_settled_document(
    efs: &Emulator,
    file_system_id: &str,
    case: &str,
    submitted: &str,
    expected: &str,
) {
    let (written, read) = reported(efs, file_system_id, case, submitted).await;
    assert_eq!(
        written, expected,
        "case {case:?}: expected the write to report the settled document {expected:?}, got \
         {written:?}"
    );
    assert!(
        !written.contains('\n') && !written.contains(": ") && !written.contains(", "),
        "case {case:?}: expected no whitespace between the write's tokens, got {written:?}"
    );
    let read_minified = ::service_common::json_document::minified(&read);
    assert_eq!(
        read_minified, expected,
        "case {case:?}: expected the read to report that same document, got {read:?}"
    );
    // The pairing itself is the harness's one statement of it, shared with the suite that
    // pins the two layouts against the recorded responses.
    assert_reported_in_both_layouts(case, &written, &read);
    assert!(
        read.contains("\n  \"Statement\" : ["),
        "case {case:?}: expected the read to report it in the indented layout, got {read:?}"
    );
    // Both renderings are FIXED POINTS: submitting either back reports the same pair.
    for (layout, again) in [("the read's", read.clone()), ("the write's", written.clone())] {
        let (written_again, read_again) = reported(efs, file_system_id, case, &again).await;
        assert_eq!(
            written_again, written,
            "case {case:?}: submitting {layout} rendering back reports {written_again:?}, not \
             {written:?}"
        );
        assert_eq!(
            read_again, read,
            "case {case:?}: submitting {layout} rendering back is read as {read_again:?}, not \
             {read:?}"
        );
    }
}

/// The principal spellings swept, one per row.
fn principal_spellings() -> Vec<(&'static str, Principal)> {
    vec![
        ("a bare-string wildcard principal", Principal::Bare("*")),
        (
            "a one-value list of the wildcard",
            Principal::BareList("*"),
        ),
        (
            "the typed object the shorthand stands for",
            Principal::Typed(ACCOUNT_PRINCIPAL_TYPE, "*"),
        ),
        (
            "a typed one-value list",
            Principal::TypedList(ACCOUNT_PRINCIPAL_TYPE, "arn:aws:iam::210987654321:root"),
        ),
        (
            "a service principal, a type the shorthand does not name",
            Principal::Typed(SERVICE_PRINCIPAL_TYPE, "ec2.amazonaws.com"),
        ),
        (
            "a typed list of more than one value, which stays a list",
            Principal::TypedMany(
                ACCOUNT_PRINCIPAL_TYPE,
                [
                    "arn:aws:iam::210987654321:root",
                    "arn:aws:iam::123456789012:root",
                ],
            ),
        ),
    ]
}

/// The resource spellings swept, one per row.
fn resource_spellings() -> [(&'static str, Resource); 5] {
    [
        ("no resource of the statement's own", Resource::Absent),
        ("the file system's own ARN", Resource::Own),
        ("a one-value list of that ARN", Resource::OwnList),
        ("that ARN beside the wildcard", Resource::OwnAndAny),
        ("the complement element naming its own", Resource::NotAny),
    ]
}

/// The condition spellings swept, including the statement that holds no condition at all.
fn condition_spellings() -> [(&'static str, Option<Condition>); 6] {
    [
        ("no condition", None),
        (
            "a string condition value",
            Some(Condition {
                operator: "StringEquals",
                key: "aws:PrincipalTag/team",
                value: ConditionValue::Text("red"),
            }),
        ),
        (
            "a condition value written as the JSON boolean naming it",
            Some(Condition {
                operator: "Bool",
                key: "aws:SecureTransport",
                value: ConditionValue::Flag(true),
            }),
        ),
        (
            "a condition value written as the JSON number naming it",
            Some(Condition {
                operator: "NumericLessThan",
                key: "aws:MultiFactorAuthAge",
                value: ConditionValue::Number(3600),
            }),
        ),
        (
            "a one-value list of a condition value",
            Some(Condition {
                operator: "StringEquals",
                key: "aws:PrincipalTag/team",
                value: ConditionValue::TextList("red"),
            }),
        ),
        (
            "two condition values, which stay a list",
            Some(Condition {
                operator: "StringLike",
                key: "aws:PrincipalArn",
                value: ConditionValue::TwoTexts([
                    "arn:aws:iam::210987654321:role/one",
                    "arn:aws:iam::210987654321:role/two",
                ]),
            }),
        ),
    ]
}

#[tokio::test]
async fn every_submitted_spelling_is_reported_as_the_one_settled_document() {
    let efs = Emulator::new();
    let file_system_id = efs.available_file_system("settled-spellings").await;
    // The resource a statement naming none of its own is scoped to is THIS file system, read
    // off the description rather than written out here.
    let described = efs
        .describe_file_systems(&format!("FileSystemId={file_system_id}"))
        .await;
    let own_arn = described.get("FileSystems")[0]["FileSystemArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the file system reports its ARN: {:?}", described.body))
        .to_string();

    let sweep = principal_spellings().into_iter().flat_map(|principal| {
        resource_spellings().into_iter().flat_map(move |resource| {
            condition_spellings()
                .into_iter()
                .map(move |condition| (principal, resource, condition))
        })
    });

    for (index, (principal, resource, condition)) in sweep.enumerate() {
        let (principal_case, principal) = principal;
        let (resource_case, resource) = resource;
        let (condition_case, condition) = condition;
        // The dimensions the rule does not turn on are varied ACROSS the sweep rather than
        // multiplied into it: the effect, the statement id, the declared version, the
        // document id, the number of actions, the spelling of a single action, and the layout
        // the request is written in.
        let statement = Statement {
            sid: (index % 3 != 0).then(|| format!("Statement{index}")),
            effect: POLICY_EFFECTS[index % POLICY_EFFECTS.len()],
            principal_element: if index % 4 == 3 {
                "NotPrincipal"
            } else {
                "Principal"
            },
            principal,
            actions: &ACTIONS[..=(index % ACTIONS.len())],
            action_as_list: index % 5 == 1,
            resource,
            condition,
        };
        let policy = Policy {
            version: match index % 3 {
                0 => None,
                1 => Some(POLICY_VERSIONS[0]),
                _ => Some(POLICY_VERSIONS[1]),
            },
            id: (index % 7 == 2).then(|| format!("document-{index}")),
            statements: vec![statement],
            statement_as_object: index % 11 == 4,
            submitted_indented: index % 2 == 1,
        };
        let case = format!("{principal_case}, {resource_case}, {condition_case} (case {index})");
        assert_reports_the_settled_document(
            &efs,
            &file_system_id,
            &case,
            &submitted_text(&policy, &own_arn),
            &settled_text(&policy, &own_arn),
        )
        .await;
    }
}

#[tokio::test]
async fn the_statement_list_is_reported_as_the_list_whatever_the_document_wrote() {
    let efs = Emulator::new();
    let file_system_id = efs.available_file_system("settled-statement-lists").await;
    let described = efs
        .describe_file_systems(&format!("FileSystemId={file_system_id}"))
        .await;
    let own_arn = described.get("FileSystems")[0]["FileSystemArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the file system reports its ARN: {:?}", described.body))
        .to_string();

    // One statement of the list cases, varying in the element spellings the sweep above
    // covers one at a time.
    fn statement(index: usize) -> Statement {
        Statement {
            sid: (index > 0).then(|| format!("Statement{index}")),
            effect: POLICY_EFFECTS[index % POLICY_EFFECTS.len()],
            principal_element: "Principal",
            principal: Principal::Bare("*"),
            actions: &ACTIONS[..=(index % ACTIONS.len())],
            action_as_list: false,
            // Every other statement names no resource of its own, so a list case covers both
            // the statement the attached resource is written into and the one that names it.
            resource: if index.is_multiple_of(2) {
                Resource::Absent
            } else {
                Resource::OwnList
            },
            condition: None,
        }
    }

    // (case, how many statements the document holds, whether a lone statement is written as
    // the object the language reads as a list of one, whether the request indents it)
    let rows: [(&str, usize, bool, bool); 6] = [
        ("one statement written as the list of one", 1, false, false),
        (
            "one statement written as the statement object itself",
            1,
            true,
            false,
        ),
        (
            "one statement written as that object, indented by the caller",
            1,
            true,
            true,
        ),
        ("two statements", 2, false, false),
        ("two statements, indented by the caller", 2, false, true),
        ("three statements", 3, false, false),
    ];

    for (case, how_many, statement_as_object, submitted_indented) in rows {
        let policy = Policy {
            version: Some(POLICY_VERSIONS[0]),
            id: None,
            statements: (0..how_many).map(statement).collect(),
            statement_as_object,
            submitted_indented,
        };
        assert_reports_the_settled_document(
            &efs,
            &file_system_id,
            case,
            &submitted_text(&policy, &own_arn),
            &settled_text(&policy, &own_arn),
        )
        .await;
    }
}
