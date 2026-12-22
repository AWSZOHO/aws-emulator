// SPDX-License-Identifier: CC0-1.0

//! What a multi-object delete answers for the CONDITIONAL members one `Object` identifier may
//! carry, and for the version such an identifier may pin beside them.
//!
//! Two rules, each asserted over a table whose rows differ along what the rule generalises
//! over. Amazon S3 declares no error shape on `DeleteObjects`
//! (`smithy_query(query="operation",operation="DeleteObjects")` reports `errors: []`), so each
//! status and code below is recorded behaviour, read against what the model documents member
//! by member.
//!
//! 1. **The schema a bucket's endpoint publishes decides which identifier ELEMENTS a document
//!    may name.** `ObjectIdentifier$LastModifiedTime` and `$Size` each state "this
//!    functionality is only supported for directory buckets"
//!    (`smithy_query(query="shape",shape="ObjectIdentifier")`), so a `Delete` document naming
//!    one of them is not a document the schema a GENERAL PURPOSE bucket's endpoint publishes
//!    declares: the WHOLE request is refused there — 400 `MalformedXML` under that code's own
//!    fixed sentence — and nothing the batch named is taken away, where a directory bucket
//!    declares all three and judges them as conditions. The refusal is about the element the
//!    document names, so it does not depend on what the value would have compared to: a row
//!    carrying the object's OWN time or size, a condition that would have HELD, is refused
//!    exactly like one that would not.
//!
//! 2. **A condition PINNED to one version asks for functionality S3 has not implemented.** An
//!    identifier that names a `VersionId` — "version ID for the specific version of the object
//!    to delete" — and states a condition beside it is that key's own `NotImplemented` entry,
//!    carrying the sentence S3 publishes for a field of a request DOCUMENT, with nothing of
//!    that key taken away; the identifiers beside it are carried out in the same call, because
//!    "for each key, Amazon S3 performs a delete operation and returns the result of that
//!    delete, success or failure, in the response" (`DeleteObjects`).
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle and object suites in this crate own), so what is pinned is the wire
//! behaviour — status, the entry's key, version id, code and message — and what the bucket
//! still holds afterwards.

use service_com_amazonaws_s3_amazons3::state::{
    MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE, MALFORMED_XML_STATUS, NOT_IMPLEMENTED_CODE,
    NOT_IMPLEMENTED_FORM_FIELD_MESSAGE, NULL_VERSION_ID,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{elements_of, router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_versioning::set_versioning;

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The versioning state that makes every write mint a version id of its own
/// (`PutBucketVersioning`: "Enabled—Enables versioning for the objects in the bucket").
const VERSIONING_ENABLED: &str = "Enabled";

/// The header a write reports the version it minted in.
const VERSION_ID_HEADER: &str = "x-amz-version-id";

/// An entity tag of the shape S3 reports that no object of these fixtures carries.
const FOREIGN_ETAG: &str = "\"deadbeefdeadbeefdeadbeefdeadbeef\"";

/// The payload of `key`, distinct per key so no two objects share an entity tag.
fn payload_of(key: &str) -> Vec<u8> {
    format!("payload for {key}").into_bytes()
}

/// `POST /<bucket>?delete` — `DeleteObjects`, with the `Delete` container as the payload.
async fn delete_objects(router: &MultiServiceRouter, name: &str, entries: &str) -> Answer {
    let body = format!("<Delete xmlns=\"{XMLNS}\">{entries}</Delete>");
    send(router, "POST", &format!("/{name}?delete"), &[], &body).await
}

/// The `(key, version id, code, message)` tuples a batch delete reported as per-entry
/// failures, in the order the document carries them.
fn entry_errors(answer: &Answer) -> Vec<(String, String, String, String)> {
    elements_of(&text(answer), "Error")
        .iter()
        .map(|entry| {
            let one = |element: &str| {
                elements_of(entry, element)
                    .first()
                    .cloned()
                    .unwrap_or_default()
            };
            (one("Key"), one("VersionId"), one("Code"), one("Message"))
        })
        .collect()
}

/// The keys a batch delete confirmed.
fn deleted_keys(answer: &Answer) -> Vec<String> {
    elements_of(&text(answer), "Deleted")
        .iter()
        .filter_map(|entry| elements_of(entry, "Key").first().cloned())
        .collect()
}

/// The three keys every row of the schema table writes.
const SCHEMA_KEYS: [&str; 3] = ["schema/first.txt", "schema/second.bin", "schema/third.csv"];

#[tokio::test]
async fn a_general_purpose_batch_naming_a_directory_only_member_is_refused_whole() {
    let router = router();

    // (case, the elements the offending identifier carries beside its key, where it sits among
    // the three identifiers) — the rows differ along WHICH of the two members the document
    // names, the form the instant is written in (the HTTP-date the member declares and the ISO
    // 8601 spelling an SDK that ignores that trait writes), whether the value would have HELD
    // for the object it addresses, whether another member travels beside it, and the position
    // of the identifier in the batch. None of that may change the answer: what is refused is
    // the document naming the element at all.
    //
    // `{time}` and `{size}` are substituted with the guarded object's OWN modification time and
    // length, read back from the store, so a row can state a condition that would have held.
    let rows: [(&str, &str, usize); 7] = [
        (
            "the object's own modification time, in the form the member declares",
            "<LastModifiedTime>{time}</LastModifiedTime>",
            0,
        ),
        (
            "a modification time that is no object's",
            "<LastModifiedTime>Thu, 01 Jan 2015 00:00:00 GMT</LastModifiedTime>",
            1,
        ),
        (
            "a modification time in the ISO 8601 spelling",
            "<LastModifiedTime>2015-01-01T00:00:00Z</LastModifiedTime>",
            2,
        ),
        ("the object's own length", "<Size>{size}</Size>", 3),
        ("a size that is no object's", "<Size>0</Size>", 1),
        (
            "a size beside the object's own entity tag",
            "<ETag>{etag}</ETag><Size>{size}</Size>",
            0,
        ),
        (
            "a modification time beside a pinned version",
            "<VersionId>{version}</VersionId><LastModifiedTime>{time}</LastModifiedTime>",
            2,
        ),
    ];

    for (index, (case, elements, position)) in rows.iter().enumerate() {
        // A bucket of its own per row, so what one row left behind cannot answer for the next.
        let name = format!("batch-schema-member-{index}");
        bucket(&router, &name).await;
        let mut etags: Vec<String> = Vec::new();
        for key in SCHEMA_KEYS {
            let stored = put_object(&router, &name, key, &payload_of(key), &[]).await;
            assert_eq!(
                stored.status,
                200,
                "case {case:?}: the fixture write of {key:?} must succeed, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
            etags.push(
                stored
                    .header("etag")
                    .expect("a stored object reports its entity tag"),
            );
        }
        let guarded = SCHEMA_KEYS[0];
        let read = get_object(&router, &name, guarded, "", &[]).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the guarded fixture must read back, got {} with body {:?}",
            read.status,
            text(&read)
        );
        let held_time = read
            .header("last-modified")
            .expect("a read reports the object's modification time");

        let offending = elements
            .replace("{time}", &held_time)
            .replace("{size}", &payload_of(guarded).len().to_string())
            .replace("{etag}", &etags[0])
            .replace("{version}", NULL_VERSION_ID);
        let mut identifiers: Vec<String> = SCHEMA_KEYS
            .iter()
            .skip(1)
            .map(|key| format!("<Object><Key>{key}</Key></Object>"))
            .collect();
        identifiers.insert(
            (*position).min(identifiers.len()),
            format!("<Object><Key>{guarded}</Key>{offending}</Object>"),
        );
        let refused = delete_objects(&router, &name, &identifiers.concat()).await;

        assert_eq!(
            refused.status,
            MALFORMED_XML_STATUS,
            "case {case:?}: expected HTTP {MALFORMED_XML_STATUS} for a document naming a member \
             a general purpose bucket's schema does not declare, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            MALFORMED_XML_CODE,
            "case {case:?}: expected the code {MALFORMED_XML_CODE}, got {:?} in body {:?}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected the published sentence {MALFORMED_XML_MESSAGE:?}, got {:?}",
            refused.error_message()
        );
        // The refusal is the DOCUMENT's, so not one of the keys it named — the guarded one or
        // the two whose identifiers name nothing but a key — is taken away.
        for key in SCHEMA_KEYS {
            let after = get_object(&router, &name, key, "", &[]).await;
            assert_eq!(
                after.status,
                200,
                "case {case:?}: a refused document must leave {key:?} exactly as it was, got {} \
                 with body {:?}",
                after.status,
                text(&after)
            );
            assert_eq!(
                after.body.as_ref(),
                payload_of(key).as_slice(),
                "case {case:?}: {key:?} must still hold the bytes it was written with"
            );
        }
    }

    // The control: the member a general purpose bucket's schema DOES declare — "an entity tag
    // (ETag) … makes the request method conditional on `ETags`" (`ObjectIdentifier$ETag`,
    // which states no directory-bucket restriction) — is judged there rather than refused, so
    // every row above was refused for the element it named and not for stating a condition.
    let name = "batch-schema-member-served";
    bucket(&router, name).await;
    let key = SCHEMA_KEYS[0];
    let stored = put_object(&router, name, key, &payload_of(key), &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the control fixture write must succeed, got {} with body {:?}",
        stored.status,
        text(&stored)
    );
    let etag = stored
        .header("etag")
        .expect("a stored object reports its entity tag");
    let served = delete_objects(
        &router,
        name,
        &format!("<Object><Key>{key}</Key><ETag>{etag}</ETag></Object>"),
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "a document stating an entity tag must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
    assert_eq!(
        deleted_keys(&served),
        vec![key.to_string()],
        "the entity tag held, so the key must be confirmed deleted, got {:?}",
        text(&served)
    );
    let after = get_object(&router, name, key, "", &[]).await;
    assert_eq!(
        after.status, 404,
        "the served batch must have taken {key:?} away, got {}",
        after.status
    );
}

/// The key every row of the version-pinned table guards with a condition beside a version id.
const GUARDED: &str = "pinned/guarded.bin";
/// The key every row deletes by naming a version and nothing else, beside the guarded one.
const PINNED_SIBLING: &str = "pinned/sibling.bin";
/// The key every row deletes under a condition that carries no version id at all.
const CONDITIONAL_SIBLING: &str = "pinned/conditional.bin";
/// A key the bucket holds no version of at all, for the rows that name one.
const ABSENT: &str = "pinned/absent.bin";

/// WHICH version a row's guarded identifier pins.
#[derive(Clone, Copy, Debug)]
enum Pinned {
    /// The version the latest write minted, the current one.
    Current,
    /// The version an earlier write minted, which the current one supersedes.
    Older,
    /// The `null` version id, the one a bucket that mints none stores its object under.
    Null,
    /// A well-formed version id the bucket holds no version of.
    Unknown,
}

/// WHAT the guarded identifier states about that version beside pinning it.
#[derive(Clone, Copy, Debug)]
enum Stated {
    /// The entity tag of the version it pins, a condition that would hold.
    OwnEtag,
    /// An entity tag of the right shape that is no object's.
    ForeignEtag,
}

/// A version id of the shape this service mints that no write of these fixtures produced.
const UNKNOWN_VERSION_ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[tokio::test]
async fn a_version_pinned_condition_is_that_keys_own_unimplemented_entry() {
    let router = router();

    // (case, the key the guarded identifier names, which version it pins, what it states about
    // it) — the rows differ along whether the pinned version is the current one, an older one,
    // the `null` id or one the bucket holds no version of, whether the condition stated would
    // have held, and whether the key exists at all: the pairing is what is unimplemented, so
    // none of that may change the answer.
    let rows: [(&str, &str, Pinned, Stated); 6] = [
        (
            "the current version's own entity tag",
            GUARDED,
            Pinned::Current,
            Stated::OwnEtag,
        ),
        (
            "an entity tag that is nobody's, on the current version",
            GUARDED,
            Pinned::Current,
            Stated::ForeignEtag,
        ),
        (
            "an older version's own entity tag",
            GUARDED,
            Pinned::Older,
            Stated::OwnEtag,
        ),
        (
            "an entity tag beside the null version id",
            GUARDED,
            Pinned::Null,
            Stated::ForeignEtag,
        ),
        (
            "an entity tag beside a version the bucket does not hold",
            GUARDED,
            Pinned::Unknown,
            Stated::OwnEtag,
        ),
        (
            "an entity tag beside a version of a key that is not there",
            ABSENT,
            Pinned::Unknown,
            Stated::ForeignEtag,
        ),
    ];

    for (index, (case, guarded_key, pinned, stated)) in rows.iter().enumerate() {
        // A bucket of its own per row, so what one row deleted cannot change the next.
        let name = format!("batch-pinned-condition-{index}");
        bucket(&router, &name).await;
        set_versioning(&router, &name, VERSIONING_ENABLED).await;

        // Two versions of the guarded key, so a row can pin either the current one or the one
        // it supersedes; one version each of the two siblings.
        let older_payload = payload_of("older");
        let older = put_object(&router, &name, GUARDED, &older_payload, &[]).await;
        assert_eq!(
            older.status,
            200,
            "case {case:?}: the first version of {GUARDED:?} must be stored, got {} with body \
             {:?}",
            older.status,
            text(&older)
        );
        let older_version = older
            .header(VERSION_ID_HEADER)
            .expect("a write to a versioning-enabled bucket reports the version it minted");
        let older_etag = older
            .header("etag")
            .expect("a stored version reports its entity tag");
        let current = put_object(&router, &name, GUARDED, &payload_of(GUARDED), &[]).await;
        assert_eq!(
            current.status,
            200,
            "case {case:?}: the current version of {GUARDED:?} must be stored, got {} with body \
             {:?}",
            current.status,
            text(&current)
        );
        let current_version = current
            .header(VERSION_ID_HEADER)
            .expect("a write to a versioning-enabled bucket reports the version it minted");
        let current_etag = current
            .header("etag")
            .expect("a stored version reports its entity tag");

        let mut sibling_versions: Vec<String> = Vec::new();
        for key in [PINNED_SIBLING, CONDITIONAL_SIBLING] {
            let stored = put_object(&router, &name, key, &payload_of(key), &[]).await;
            assert_eq!(
                stored.status,
                200,
                "case {case:?}: the fixture write of {key:?} must succeed, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
            sibling_versions.push(
                stored
                    .header(VERSION_ID_HEADER)
                    .expect("a write to a versioning-enabled bucket reports the version it minted"),
            );
        }
        let conditional_etag = get_object(&router, &name, CONDITIONAL_SIBLING, "", &[])
            .await
            .header("etag")
            .expect("a read reports the object's entity tag");

        let version = match pinned {
            Pinned::Current => current_version.clone(),
            Pinned::Older => older_version.clone(),
            Pinned::Null => NULL_VERSION_ID.to_string(),
            Pinned::Unknown => UNKNOWN_VERSION_ID.to_string(),
        };
        let etag = match (stated, pinned) {
            (Stated::ForeignEtag, _) => FOREIGN_ETAG.to_string(),
            (Stated::OwnEtag, Pinned::Older) => older_etag.clone(),
            (Stated::OwnEtag, _) => current_etag.clone(),
        };

        // The batch: the guarded identifier, one that pins a version and states nothing else,
        // and one that states a condition and pins no version — so the call shows both halves
        // of the pairing being carried out on their own.
        let entries = format!(
            "<Object><Key>{guarded_key}</Key><VersionId>{version}</VersionId>\
             <ETag>{etag}</ETag></Object>\
             <Object><Key>{PINNED_SIBLING}</Key><VersionId>{}</VersionId></Object>\
             <Object><Key>{CONDITIONAL_SIBLING}</Key><ETag>{conditional_etag}</ETag></Object>",
            sibling_versions[0]
        );
        let answer = delete_objects(&router, &name, &entries).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the batch itself is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );

        // The guarded identifier alone is the entry, under the code and the sentence S3
        // publishes for a field of a request document that implies functionality it has not
        // implemented, echoing the key and the version the request named.
        let expected: Vec<(String, String, String, String)> = vec![(
            (*guarded_key).to_string(),
            version.clone(),
            NOT_IMPLEMENTED_CODE.to_string(),
            NOT_IMPLEMENTED_FORM_FIELD_MESSAGE.to_string(),
        )];
        assert_eq!(
            entry_errors(&answer),
            expected,
            "case {case:?}: expected the entries {expected:?}, got {:?} in body {:?}",
            entry_errors(&answer),
            text(&answer)
        );

        // The two identifiers beside it were carried out in the same call...
        let confirmed = deleted_keys(&answer);
        for key in [PINNED_SIBLING, CONDITIONAL_SIBLING] {
            assert!(
                confirmed.contains(&key.to_string()),
                "case {case:?}: {key:?} must be confirmed deleted, got {confirmed:?} in body {:?}",
                text(&answer)
            );
        }
        assert!(
            !confirmed.contains(&(*guarded_key).to_string()),
            "case {case:?}: {guarded_key:?} must not be reported deleted, got {confirmed:?}"
        );

        // ...and nothing of the refused identifier's key was taken away: both versions of the
        // guarded key still read back by their own ids, with the bytes they were written with.
        for (version_id, payload) in [
            (&current_version, payload_of(GUARDED)),
            (&older_version, older_payload.clone()),
        ] {
            let after = get_object(
                &router,
                &name,
                GUARDED,
                &format!("?versionId={version_id}"),
                &[],
            )
            .await;
            assert_eq!(
                after.status,
                200,
                "case {case:?}: the version {version_id:?} of {GUARDED:?} must survive, got {} \
                 with body {:?}",
                after.status,
                text(&after)
            );
            assert_eq!(
                after.body.as_ref(),
                payload.as_slice(),
                "case {case:?}: the version {version_id:?} of {GUARDED:?} must hold the bytes it \
                 was written with"
            );
        }
        // The version the sibling identifier named IS gone, so the batch really ran.
        let sibling = get_object(
            &router,
            &name,
            PINNED_SIBLING,
            &format!("?versionId={}", sibling_versions[0]),
            &[],
        )
        .await;
        assert_eq!(
            sibling.status,
            404,
            "case {case:?}: the version {:?} of {PINNED_SIBLING:?} must be gone, got {} with body \
             {:?}",
            sibling_versions[0],
            sibling.status,
            text(&sibling)
        );
    }
}
