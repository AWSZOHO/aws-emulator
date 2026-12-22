// SPDX-License-Identifier: CC0-1.0

//! Two things a `CopyObject` request states that S3 reads only in the CONTEXT the copy puts
//! them in: the tag set its `x-amz-tagging` header carries, and the copy of an object onto
//! itself.
//!
//! RULE 1 — a copy states a tag set only in conjunction with the directive that says the
//! destination takes it: "this value must be used in conjunction with the
//! `x-amz-tagging-directive`" (`smithy_query(query="doc",shape="CopyObjectRequest",
//! member="Tagging")`), where the directive defaults to `COPY`, which carries the SOURCE's
//! tag set over (`…member="TaggingDirective"`). So a copy whose directive is not `REPLACE`
//! states nothing about the destination's tag set and its header is not judged at all —
//! whatever that header holds — while a copy that does `REPLACE` is judged against the
//! published object tag-set limits, exactly as `PutObject`'s own header is.
//!
//! RULE 2 — the SOURCE is resolved before the copy is judged as a copy of an object onto
//! itself: a request naming a key the source bucket holds no object under is answered for the
//! object that is not there, `NoSuchKey` (404) naming that key, whatever else the request
//! says. The illegal self-copy ("this copy request is illegal because it is trying to copy an
//! object to itself without changing the object's metadata, storage class, website redirect
//! location or encryption attributes") is about an object the copy would REWRITE, so it is
//! answered only for a source that is there.
//!
//! The rows span what each rule generalises over: for the tag set, what the header holds (a
//! grammar no encoder produces, more tags than an object may hold, and a tag set that is
//! storable) crossed with the directive (absent, `COPY`, `REPLACE`); for the self-copy,
//! whether the source key is held and whether the request changes one of the four attributes
//! the refusal's own sentence enumerates.
//!
//! Every assertion drives a real HTTP request through the router (the harness is the one
//! [`super::bucket_lifecycle`] and [`super::object_and_tagging_roundtrip`] own), so what is
//! pinned is the wire behaviour a client sees.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};
use super::object_tagging::get_object_tagging;

/// The bucket every row of this suite addresses.
const BUCKET: &str = "copy-directive-context-bucket";

/// The object every copy of this suite reads from.
const SOURCE_KEY: &str = "source/original.txt";

/// The bytes that object holds.
const BODY: &[u8] = b"the bytes a copy of this suite reads";

/// A tagging header naming one tag twice: a grammar no encoder of a tag set produces.
const DUPLICATED_TAG_HEADER: &str = "dup=1&dup=2";

/// A tagging header naming ELEVEN tags, one past the published maximum an object may hold.
fn eleven_tags() -> String {
    (0..11)
        .map(|index| format!("k{index}=v{index}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// A tagging header naming TEN tags, the published maximum itself.
fn ten_tags() -> String {
    (0..10)
        .map(|index| format!("k{index}=v{index}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// Copy [`SOURCE_KEY`] onto `destination` carrying `headers`.
async fn copy(
    router: &MultiServiceRouter,
    destination: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let source = format!("{BUCKET}/{SOURCE_KEY}");
    let mut all: Vec<(&str, &str)> = vec![("x-amz-copy-source", &source)];
    all.extend_from_slice(headers);
    send_bytes(
        router,
        "PUT",
        &format!("/{BUCKET}/{destination}?x-id=CopyObject"),
        &all,
        b"",
    )
    .await
}

/// RULE 1: the `x-amz-tagging` header a copy carries is judged only where the directive says
/// the destination's tag set is the one the request states.
#[tokio::test]
async fn a_copys_tag_set_header_is_read_only_where_the_directive_states_it() {
    let router = router();
    bucket(&router, BUCKET).await;
    let stored = put_object(
        &router,
        BUCKET,
        SOURCE_KEY,
        BODY,
        &[("x-amz-tagging", "team=data")],
    )
    .await;
    assert_eq!(
        stored.status,
        200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // (case, the header the copy carries, the directive beside it, the status it earns)
    let rows: Vec<(&str, String, Option<&str>, u16)> = vec![
        (
            "a duplicated tag name with no directive at all",
            DUPLICATED_TAG_HEADER.to_string(),
            None,
            200,
        ),
        (
            "a duplicated tag name under the COPY directive",
            DUPLICATED_TAG_HEADER.to_string(),
            Some("COPY"),
            200,
        ),
        (
            "a duplicated tag name under the REPLACE directive",
            DUPLICATED_TAG_HEADER.to_string(),
            Some("REPLACE"),
            400,
        ),
        (
            "one tag past the published maximum with no directive at all",
            eleven_tags(),
            None,
            200,
        ),
        (
            "one tag past the published maximum under the COPY directive",
            eleven_tags(),
            Some("COPY"),
            200,
        ),
        (
            "one tag past the published maximum under the REPLACE directive",
            eleven_tags(),
            Some("REPLACE"),
            400,
        ),
        (
            "the published maximum itself under the REPLACE directive",
            ten_tags(),
            Some("REPLACE"),
            200,
        ),
        (
            "a storable tag set under the COPY directive",
            "team=platform".to_string(),
            Some("COPY"),
            200,
        ),
    ];

    for (index, (case, header, directive, status)) in rows.into_iter().enumerate() {
        let destination = format!("copied/tagging-{index}.txt");
        let mut headers: Vec<(&str, &str)> = vec![("x-amz-tagging", &header)];
        if let Some(directive) = directive {
            headers.push(("x-amz-tagging-directive", directive));
        }
        let answered = copy(&router, &destination, &headers).await;
        assert_eq!(
            answered.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        if status != 200 {
            continue;
        }
        // And what the served copy HOLDS follows the directive too: the source's tag set
        // where the copy did not replace it, the stated one where it did.
        let tags = get_object_tagging(&router, BUCKET, &destination, "").await;
        let carried = text(&tags);
        let expected_key = match directive {
            Some("REPLACE") => "k0",
            _ => "team",
        };
        assert!(
            carried.contains(expected_key),
            "case {case:?}: expected the destination's tag set to carry {expected_key:?}, got \
             {carried:?}"
        );
    }
}

/// One row of the self-copy table: the case, the key the copy addresses as both source and
/// destination, the headers it carries beside the source, and the status and `<Code>` it
/// earns (an empty code for a row that is served).
type SelfCopyRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    u16,
    &'static str,
);

/// RULE 2: a copy whose source names no object is answered for the object that is not there,
/// and the illegal self-copy is answered only for a source the bucket holds.
#[tokio::test]
async fn a_copy_of_an_absent_source_is_told_about_the_source_before_anything_else() {
    let router = router();
    bucket(&router, BUCKET).await;
    let stored = put_object(&router, BUCKET, SOURCE_KEY, BODY, &[]).await;
    assert_eq!(
        stored.status,
        200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // (case, the key copied onto itself, the headers beside the source, the status and code)
    let absent = "source/never-stored.txt";
    let rows: [SelfCopyRow; 4] = [
        (
            "a self-copy of a key nothing is stored under",
            absent,
            &[],
            404,
            "NoSuchKey",
        ),
        (
            "a self-copy of a key nothing is stored under, replacing its metadata",
            absent,
            &[("x-amz-metadata-directive", "REPLACE")],
            404,
            "NoSuchKey",
        ),
        (
            "a self-copy of the stored key that changes nothing about it",
            SOURCE_KEY,
            &[],
            400,
            "InvalidRequest",
        ),
        (
            "a self-copy of the stored key that replaces its metadata",
            SOURCE_KEY,
            &[("x-amz-metadata-directive", "REPLACE")],
            200,
            "",
        ),
    ];

    for (case, key, headers, status, code) in rows {
        let source = format!("{BUCKET}/{key}");
        let mut all: Vec<(&str, &str)> = vec![("x-amz-copy-source", &source)];
        all.extend_from_slice(headers);
        let answered = send_bytes(
            &router,
            "PUT",
            &format!("/{BUCKET}/{key}?x-id=CopyObject"),
            &all,
            b"",
        )
        .await;
        assert_eq!(
            answered.status,
            status,
            "case {case:?}: expected HTTP {status}, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        if code.is_empty() {
            continue;
        }
        assert_eq!(
            answered.error_code(),
            code,
            "case {case:?}: expected the code {code:?}, got {:?} in body {:?}",
            answered.error_code(),
            text(&answered)
        );
    }
}
