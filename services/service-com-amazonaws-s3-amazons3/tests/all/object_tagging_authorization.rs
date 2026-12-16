// SPDX-License-Identifier: CC0-1.0

//! What authorizes a call on an object's TAG SET.
//!
//! The rule under test: every operation that reaches an object's tag set is authorized, before
//! it reports or writes anything, against the documents in force on the principal that signed —
//! under the IAM action AWS publishes for what THAT operation does, and under the
//! VERSION-SCOPED spelling of it when the request names a version — and a call no readable
//! grant reaches is refused HTTP 403 `AccessDenied` carrying IAM's own sentence, with the
//! object's tag set left exactly as it was. "To use this operation, you must have permission to
//! perform the `s3:PutObjectTagging` action" (`PutObjectTagging`), "…the `s3:GetObjectTagging`
//! action" (`GetObjectTagging`), "…the `s3:DeleteObjectTagging` action"
//! (`DeleteObjectTagging`), and for each of them "to put/retrieve/delete tags of any other
//! version … you also need permission for the `s3:…ObjectVersionTagging` action".
//!
//! Every assertion drives real HTTP requests through the router holding S3 beside IAM and STS
//! over ONE shared engine ([`super::role_session_object_authorization::Emulator`]), so the
//! role, its inline policy and the session are made with those services' own operations and
//! each S3 request is presented with the session's access key id. Nothing reaches into a store
//! to plant a policy or a decision.
//!
//! The table spans what the rule generalises over rather than one recorded call:
//!
//! * the OPERATION — the write of a tag set, the read of one and the removal of one, each
//!   judged under its own published action, so a grant of one of the three does not carry
//!   another;
//! * whether the request NAMES A VERSION, which asks for the version-scoped action instead;
//! * what the role's own document reaches — the action itself, the whole service, an explicit
//!   deny beside the grant, a grant of a neighbouring tagging action, and no document at all.
//!
//! Each row addresses an object of its own, written and tagged by the account before any role
//! exists, so no row's verdict can depend on another's.

use serde_json::{json, Value};

use super::bucket_lifecycle::Answer;
use super::role_session_object_authorization::{
    body_text, denial_message, identity_document, no_grant, object_arn, xml_element, Emulator,
    Session, ACCOUNT_KEY, IDENTITY_DENY,
};

/// The bucket every object of this suite lives in.
const BUCKET: &str = "object-tagging-authorization";

/// The bytes every object of this suite holds: a tag set is about who may reach the tags, not
/// about what the object contains, so one payload serves every row.
const BODY: &[u8] = b"object-tagging-authorized-subject";

/// The code S3 answers an authorization refusal with (Amazon S3 "Error responses":
/// `AccessDenied`, HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";

/// The tag the ACCOUNT puts on every object of this suite before any row runs: the set a
/// refused call has to leave exactly as it was.
const BASELINE_TAG: (&str, &str) = ("origin", "account");

/// The tag a row's own WRITE places instead, which is what a served write leaves behind.
const WRITTEN_TAG: (&str, &str) = ("owner", "session");

/// The published actions a tag-set call is authorized under, each as its own operation's
/// documentation names it.
const PUT_TAGGING: &str = "s3:PutObjectTagging";
/// See [`PUT_TAGGING`].
const PUT_VERSION_TAGGING: &str = "s3:PutObjectVersionTagging";
/// See [`PUT_TAGGING`].
const GET_TAGGING: &str = "s3:GetObjectTagging";
/// See [`PUT_TAGGING`].
const GET_VERSION_TAGGING: &str = "s3:GetObjectVersionTagging";
/// See [`PUT_TAGGING`].
const DELETE_TAGGING: &str = "s3:DeleteObjectTagging";
/// See [`PUT_TAGGING`].
const DELETE_VERSION_TAGGING: &str = "s3:DeleteObjectVersionTagging";

/// Which tag-set operation a row drives — each judged under its own IAM action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// `PutObjectTagging`, which must leave the tag set untouched when it is refused.
    Write,
    /// `GetObjectTagging`, which reports the set and changes nothing either way.
    Read,
    /// `DeleteObjectTagging`, which must leave the tag set untouched when it is refused.
    Remove,
}

impl Call {
    /// The HTTP method this call is bound to
    /// (`smithy_query(query="operation")` for each of the three: `PUT`, `GET` and `DELETE` of
    /// `/{Bucket}/{Key+}?tagging`).
    fn method(self) -> &'static str {
        match self {
            Self::Write => "PUT",
            Self::Read => "GET",
            Self::Remove => "DELETE",
        }
    }

    /// The action this call is authorized under at the reference the row makes: the
    /// version-scoped spelling when the request names a version, and the plain one otherwise.
    fn action(self, names_a_version: bool) -> &'static str {
        match (self, names_a_version) {
            (Self::Write, false) => PUT_TAGGING,
            (Self::Write, true) => PUT_VERSION_TAGGING,
            (Self::Read, false) => GET_TAGGING,
            (Self::Read, true) => GET_VERSION_TAGGING,
            (Self::Remove, false) => DELETE_TAGGING,
            (Self::Remove, true) => DELETE_VERSION_TAGGING,
        }
    }

    /// The status a SERVED call of this kind answers with (`200` for the write and the read,
    /// `204` for the removal, as the model's own `@http` bindings carry them).
    fn served_status(self) -> u16 {
        match self {
            Self::Remove => 204,
            _ => 200,
        }
    }

    /// The body this call carries: the write sends the whole `Tagging` container, and neither
    /// of the others sends anything.
    fn body(self) -> Vec<u8> {
        match self {
            Self::Write => tagging_document(&[WRITTEN_TAG]).into_bytes(),
            _ => Vec::new(),
        }
    }
}

/// A `Tagging` container carrying `tags`, which is the payload a tag-set write sends.
fn tagging_document(tags: &[(&str, &str)]) -> String {
    let entries: String = tags
        .iter()
        .map(|(key, value)| format!("<Tag><Key>{key}</Key><Value>{value}</Value></Tag>"))
        .collect();
    format!(
        "<Tagging xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><TagSet>{entries}</TagSet>\
         </Tagging>"
    )
}

/// The tag set an answer to a tag-set read reports, as the `(key, value)` pairs its document
/// carries — empty for an object carrying none.
fn reported_tags(answer: &Answer) -> Vec<(String, String)> {
    let document = body_text(answer);
    document
        .split("<Tag>")
        .skip(1)
        .filter_map(|entry| {
            Some((
                xml_element(entry, "Key")?,
                xml_element(entry, "Value").unwrap_or_default(),
            ))
        })
        .collect()
}

/// `tags` as the pairs [`reported_tags`] answers, so a row's expectation and the service's own
/// answer are compared in one shape.
fn pairs(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// One identity-based statement over `actions`, covering every object of this suite's bucket.
fn statement(effect: &str, actions: Value) -> Value {
    json!({
        "Effect": effect,
        "Action": actions,
        "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
    })
}

/// One row: the call a session makes, the document in force on the role it is a session of,
/// and the verdict the policies in force must give it.
struct Row {
    case: &'static str,
    /// The role this row's session is of, which is also the object key it addresses.
    name: &'static str,
    /// Which of the three tag-set operations the row drives.
    call: Call,
    /// Whether the request names the version the fixture was written as.
    names_a_version: bool,
    /// The statements of the role's one inline policy, and `None` for a role carrying no
    /// document at all.
    statements: Option<fn() -> Vec<Value>>,
    /// The reason clause the refusal must close on, and `None` where the call must be served.
    /// `None` + the clause are the whole verdict: the tag set afterwards follows from it.
    refusal: Option<Refusal>,
}

/// Which clause a refused row's sentence closes on — the two IAM publishes for the
/// identity-based half of the decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// Nothing readable granted the action.
    NoGrant,
    /// A statement of a readable document denied it outright.
    ExplicitDeny,
}

/// The rows: the three operations, both references, and what a role's own document reaches.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a write granted the write action",
            name: "tagging-write-granted",
            call: Call::Write,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!(PUT_TAGGING))]),
            refusal: None,
        },
        Row {
            case: "a write granted the whole service",
            name: "tagging-write-service",
            call: Call::Write,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!("s3:*"))]),
            refusal: None,
        },
        Row {
            case: "a write with no document at all",
            name: "tagging-write-undocumented",
            call: Call::Write,
            names_a_version: false,
            statements: None,
            refusal: Some(Refusal::NoGrant),
        },
        Row {
            case: "a write granted the read action instead",
            name: "tagging-write-misgranted",
            call: Call::Write,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!(GET_TAGGING))]),
            refusal: Some(Refusal::NoGrant),
        },
        Row {
            case: "a write granted the action and denied it outright",
            name: "tagging-write-denied",
            call: Call::Write,
            names_a_version: false,
            statements: Some(|| {
                vec![
                    statement("Allow", json!(PUT_TAGGING)),
                    statement("Deny", json!(PUT_TAGGING)),
                ]
            }),
            refusal: Some(Refusal::ExplicitDeny),
        },
        Row {
            case: "a write naming a version, granted only the plain action",
            name: "tagging-version-write-plain",
            call: Call::Write,
            names_a_version: true,
            statements: Some(|| vec![statement("Allow", json!(PUT_TAGGING))]),
            refusal: Some(Refusal::NoGrant),
        },
        Row {
            case: "a write naming a version, granted the version-scoped action",
            name: "tagging-version-write-granted",
            call: Call::Write,
            names_a_version: true,
            statements: Some(|| vec![statement("Allow", json!(PUT_VERSION_TAGGING))]),
            refusal: None,
        },
        Row {
            case: "a read granted the read action",
            name: "tagging-read-granted",
            call: Call::Read,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!(GET_TAGGING))]),
            refusal: None,
        },
        Row {
            case: "a read granted the write action instead",
            name: "tagging-read-misgranted",
            call: Call::Read,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!(PUT_TAGGING))]),
            refusal: Some(Refusal::NoGrant),
        },
        Row {
            case: "a read naming a version, granted only the plain action",
            name: "tagging-version-read-plain",
            call: Call::Read,
            names_a_version: true,
            statements: Some(|| vec![statement("Allow", json!(GET_TAGGING))]),
            refusal: Some(Refusal::NoGrant),
        },
        Row {
            case: "a read naming a version, granted the version-scoped action",
            name: "tagging-version-read-granted",
            call: Call::Read,
            names_a_version: true,
            statements: Some(|| vec![statement("Allow", json!(GET_VERSION_TAGGING))]),
            refusal: None,
        },
        Row {
            case: "a removal granted the removal action",
            name: "tagging-remove-granted",
            call: Call::Remove,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!(DELETE_TAGGING))]),
            refusal: None,
        },
        Row {
            case: "a removal granted the write action instead",
            name: "tagging-remove-misgranted",
            call: Call::Remove,
            names_a_version: false,
            statements: Some(|| vec![statement("Allow", json!(PUT_TAGGING))]),
            refusal: Some(Refusal::NoGrant),
        },
        Row {
            case: "a removal naming a version, granted the version-scoped action",
            name: "tagging-version-remove-granted",
            call: Call::Remove,
            names_a_version: true,
            statements: Some(|| vec![statement("Allow", json!(DELETE_VERSION_TAGGING))]),
            refusal: None,
        },
    ]
}

impl Row {
    /// The tag set the object must carry once this row's call has been answered: what the write
    /// placed for a served write, nothing for a served removal, and the account's own baseline
    /// for a served read and for every refusal — a refused call changes nothing.
    fn tags_afterwards(&self) -> Vec<(String, String)> {
        match (self.refusal, self.call) {
            (Some(_), _) | (None, Call::Read) => pairs(&[BASELINE_TAG]),
            (None, Call::Write) => pairs(&[WRITTEN_TAG]),
            (None, Call::Remove) => Vec::new(),
        }
    }
}

/// The object key a row addresses: its own, so no row's write or removal is visible to
/// another.
fn key_of(row: &Row) -> String {
    format!("tagged/{}.bin", row.name)
}

/// The `?tagging` address of `key`, naming `version` when the row makes a version-scoped
/// reference.
fn tagging_uri(key: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => format!("/{BUCKET}/{key}?tagging&versionId={version}"),
        None => format!("/{BUCKET}/{key}?tagging"),
    }
}

/// Write the object `key` as the account and put the baseline tag set on it, answering the
/// version id the write minted.
async fn given_tagged_object(emulator: &Emulator, case: &str, key: &str) -> String {
    let written = emulator
        .s3(ACCOUNT_KEY, "PUT", &format!("/{BUCKET}/{key}"), BODY)
        .await;
    assert_eq!(
        written.status,
        200,
        "case {case:?}: the fixture {key:?} must be stored first, got {} with {}",
        written.status,
        body_text(&written)
    );
    let version = written
        .header("x-amz-version-id")
        .unwrap_or_else(|| panic!("case {case:?}: a versioned write must mint a version id"));
    let tagged = emulator
        .s3(
            ACCOUNT_KEY,
            "PUT",
            &tagging_uri(key, None),
            tagging_document(&[BASELINE_TAG]).as_bytes(),
        )
        .await;
    assert_eq!(
        tagged.status,
        200,
        "case {case:?}: the baseline tag set must be stored, got {} with {}",
        tagged.status,
        body_text(&tagged)
    );
    version
}

/// The tag set the object `key` carries, read back as the ACCOUNT — the credential no
/// identity-based document bounds, so the read reports what is really held rather than
/// another decision.
async fn held_tags(emulator: &Emulator, case: &str, key: &str) -> Vec<(String, String)> {
    let read = emulator
        .s3(ACCOUNT_KEY, "GET", &tagging_uri(key, None), b"")
        .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: the account's own read of {key:?} must be served, got {} with {}",
        read.status,
        body_text(&read)
    );
    reported_tags(&read)
}

/// Every operation that reaches an object's tag set is authorized under the action AWS
/// publishes for it — the version-scoped one for a version-scoped reference — and a call no
/// readable document grants is refused 403 `AccessDenied` with the object's tags untouched.
#[tokio::test]
async fn a_tag_set_call_is_authorized_under_its_own_published_action() {
    let emulator = Emulator::new();
    emulator.create_bucket(BUCKET).await;
    // Versioning, so a row that names a version has one to name.
    emulator.enable_versioning(BUCKET).await;

    let rows = rows();
    let mut fixtures: Vec<(String, String, Session)> = Vec::with_capacity(rows.len());
    for row in &rows {
        let key = key_of(row);
        let version = given_tagged_object(&emulator, row.case, &key).await;
        let document = row
            .statements
            .map(|statements| identity_document(statements()));
        let session = emulator
            .assumed_role(row.name, "tagging", document.as_deref())
            .await;
        fixtures.push((key, version, session));
    }

    for (row, (key, version, session)) in rows.iter().zip(&fixtures) {
        let case = row.case;
        let names = row.names_a_version.then_some(version.as_str());
        let answer = emulator
            .s3(
                &session.access_key_id,
                row.call.method(),
                &tagging_uri(key, names),
                &row.call.body(),
            )
            .await;
        match row.refusal {
            None => assert_eq!(
                answer.status,
                row.call.served_status(),
                "case {case:?}: expected {:?} to be served {}, got {} with {}",
                row.call,
                row.call.served_status(),
                answer.status,
                body_text(&answer)
            ),
            Some(refusal) => {
                let action = row.call.action(row.names_a_version);
                let reason = match refusal {
                    Refusal::NoGrant => no_grant(action),
                    Refusal::ExplicitDeny => IDENTITY_DENY.to_string(),
                };
                assert_eq!(
                    answer.status,
                    403,
                    "case {case:?}: expected {:?} to be refused 403, got {} with {}",
                    row.call,
                    answer.status,
                    body_text(&answer)
                );
                assert_eq!(
                    answer.error_code(),
                    ACCESS_DENIED,
                    "case {case:?}: expected {ACCESS_DENIED}, got {}",
                    body_text(&answer)
                );
                assert_eq!(
                    answer.error_message(),
                    denial_message(
                        &session.session_arn,
                        action,
                        &object_arn(BUCKET, key),
                        &reason,
                    ),
                    "case {case:?}: expected the published sentence, got {}",
                    body_text(&answer)
                );
            }
        }
        // A served read reports what the account put there, and every refusal leaves the tag
        // set exactly as it was: either way the object's own record is what decides this.
        let held = held_tags(&emulator, case, key).await;
        assert_eq!(
            held,
            row.tags_afterwards(),
            "case {case:?}: expected the object to carry {:?} afterwards, got {held:?}",
            row.tags_afterwards()
        );
    }
}
