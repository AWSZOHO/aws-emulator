// SPDX-License-Identifier: CC0-1.0

//! Which FIELDS a browser-form upload may carry: the ones the signed policy names, and no
//! others.
//!
//! RULE: a POST policy's conditions are the allow-list of the form's fields — "each form field
//! that you specify in a form (except `AWSAccessKeyId`, `signature`, `file`, `policy`, and
//! field names that have an `x-ignore-` prefix) must appear in the list of conditions" (Amazon
//! S3 User Guide, *Creating a POST policy*) — so a form carrying a field the conditions name
//! nothing of is covered by nothing the policy's signer allowed, and the upload is refused `403`
//! `AccessDenied` with the sentence naming that field, storing nothing. A form whose every
//! field the conditions do name is served.
//!
//! The exceptions are the fields that carry the SIGNATURE's own presentation — the policy, the
//! algorithm, the credential scope, the signing instant and the signature — and the attached
//! file, none of which a policy can cover, since the policy is what is signed; and the
//! `x-ignore-` class, which a form may add freely.
//!
//! The rows differ along what the rule generalises over: WHICH field the form adds (one that
//! configures the stored object's metadata, its ACL, its storage class, its media type, the
//! answer's own status, and one that configures nothing at all), whether the conditions name it,
//! and the FORM of the condition that names it (the map form and the two list matchers).

use serde_json::json;

use super::object_event_notifications::{Answer, Emulator};
use super::post_object_form_upload::{
    authentication_fields, encoded_policy, form_document, form_media_type, UNEXPIRED,
};

/// The bucket every row of this suite addresses.
const BUCKET: &str = "post-policy-fields";

/// The bytes the attached file carries, and the name the browser states for it.
const FILE_BYTES: &[u8] = b"browser,form,upload\n";
const FILE_NAME: &str = "quarterly.csv";

/// The code and status a form the policy does not allow earns, and the fixed first half of its
/// sentence.
const REFUSED_CODE: &str = "AccessDenied";
/// See [`REFUSED_CODE`].
const REFUSED_STATUS: u16 = 403;
/// See [`REFUSED_CODE`].
const EXTRA_FIELDS_SENTENCE: &str = "Invalid according to Policy: Extra input fields: ";

/// `POST /<bucket>/` — one browser-form upload of `fields` with the policy `conditions` names,
/// carrying the presentation that signs that policy.
async fn post_form(
    emulator: &Emulator,
    fields: &[(&str, &str)],
    conditions: serde_json::Value,
) -> Answer {
    let policy = encoded_policy(UNEXPIRED, conditions);
    let authentication = authentication_fields(&policy);
    let mut submitted: Vec<(&str, &str)> = fields.to_vec();
    submitted.extend(
        authentication
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    let media_type = form_media_type();
    emulator
        .send(
            "s3",
            "POST",
            &format!("/{BUCKET}/"),
            &[("content-type", media_type.as_str())],
            form_document(&submitted, Some((FILE_NAME, FILE_BYTES, Some("text/csv")))),
        )
        .await
}

/// `GET /<bucket>/<key>` — what the upload really stored, which is what makes "nothing was
/// stored" more than a claim.
async fn get_object(emulator: &Emulator, key: &str) -> Answer {
    emulator
        .send("s3", "GET", &format!("/{BUCKET}/{key}"), &[], Vec::new())
        .await
}

/// The text of the first `<name>` element of a document, when it carries one.
fn element(body: &str, name: &str) -> Option<String> {
    body.split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(text, _)| text.to_string())
}

#[tokio::test]
async fn a_form_field_the_policy_does_not_name_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    emulator.create_bucket(BUCKET).await;

    // (case, the field the form adds beside its key, the value it carries)
    let rows: [(&str, &str, &str); 6] = [
        ("a metadata field", "x-amz-meta-owner", "finance"),
        ("a canned ACL", "x-amz-acl", "public-read"),
        ("the storage class", "x-amz-storage-class", "STANDARD_IA"),
        ("the stored media type", "Content-Type", "text/csv"),
        ("the status the answer carries", "success_action_status", "201"),
        ("a field that configures nothing", "comment", "added by the page"),
    ];

    for (index, (case, field, value)) in rows.into_iter().enumerate() {
        let key = format!("uploads/row-{index}.csv");

        // The policy names the KEY and nothing else, so the added field is covered by nothing.
        let refused = post_form(
            &emulator,
            &[("key", key.as_str()), (field, value)],
            json!([["starts-with", "$key", "uploads/"]]),
        )
        .await;
        assert_eq!(
            refused.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {} with body {:?}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            element(&refused.text(), "Code").as_deref(),
            Some(REFUSED_CODE),
            "case {case:?}: expected the {REFUSED_CODE:?} code, got body {:?}",
            refused.text()
        );
        assert_eq!(
            element(&refused.text(), "Message"),
            Some(format!("{EXTRA_FIELDS_SENTENCE}{field}")),
            "case {case:?}: expected the sentence to name {field:?}, got body {:?}",
            refused.text()
        );
        let absent = get_object(&emulator, &key).await;
        assert_eq!(
            absent.status, 404,
            "case {case:?}: a refused upload must store nothing, got {} with body {:?}",
            absent.status,
            absent.text()
        );

        // The SAME form with the field named by the policy is served — which is what makes the
        // refusal above about the coverage and not about the field.
        let allowed = post_form(
            &emulator,
            &[("key", key.as_str()), (field, value)],
            json!([
                ["starts-with", "$key", "uploads/"],
                ["starts-with", format!("${field}"), ""],
            ]),
        )
        .await;
        assert!(
            (200..300).contains(&allowed.status),
            "case {case:?}: a form whose every field the policy names must be served, got {} with \
             body {:?}",
            allowed.status,
            allowed.text()
        );
        let stored = get_object(&emulator, &key).await;
        assert_eq!(
            stored.status, 200,
            "case {case:?}: the served upload must be readable back, got {} with body {:?}",
            stored.status,
            stored.text()
        );
        assert_eq!(
            stored.bytes(),
            FILE_BYTES,
            "case {case:?}: the stored bytes must be the file's, got {:?}",
            stored.text()
        );
    }

    // The two forms of condition that name a field exactly, and the `x-ignore-` class a policy
    // need not name at all: each is served, so the allow-list is read the way the grammar
    // states it rather than by one matcher.
    let exact: [(&str, &str, serde_json::Value); 3] = [
        (
            "the map form naming the field",
            "x-amz-meta-owner",
            json!([{ "key": "uploads/exact.csv" }, { "x-amz-meta-owner": "finance" }]),
        ),
        (
            "an eq condition naming the field",
            "x-amz-meta-owner",
            json!([
                { "key": "uploads/exact.csv" },
                ["eq", "$x-amz-meta-owner", "finance"],
            ]),
        ),
        (
            "a field of the class a policy need not name",
            "x-ignore-note",
            json!([{ "key": "uploads/exact.csv" }]),
        ),
    ];
    for (case, field, conditions) in exact {
        let value = match field {
            "x-ignore-note" => "ignored by the service",
            _ => "finance",
        };
        let served = post_form(
            &emulator,
            &[("key", "uploads/exact.csv"), (field, value)],
            conditions,
        )
        .await;
        assert!(
            (200..300).contains(&served.status),
            "case {case:?}: expected the upload to be served, got {} with body {:?}",
            served.status,
            served.text()
        );
    }
}
