// SPDX-License-Identifier: CC0-1.0

//! The PROBE a client makes for an object's metadata, and what it is REFUSED with.
//!
//! The rule under test: **a `HEAD` answers no body at all, so a metadata read S3 refuses for a
//! value of the request itself says the whole of it in the STATUS — the status of the only
//! error the model binds to that operation, `NotFound`, which S3 sends as 404 ("if the HEAD
//! request generates an error, it returns a generic code, such as 400 Bad Request, 403
//! Forbidden, 404 Not Found …  It's not possible to retrieve the exact exception of these
//! error codes", `HeadObject`'s own documentation; the model's `@httpError` on `NotFound` is
//! `httpErrorDefaulted`, Smithy's 400 default for a client error rather than a status S3
//! states). The answer carries no `<Error>` document, and still describes the media type the
//! error document of the matching GET would have carried, because "the response is identical
//! to the GET response except that there is no response body". The GET of the same address,
//! with the same value, answers that document in full.**
//!
//! The value this is driven by is the one member of a metadata read whose value anything
//! judges against a published set: `x-amz-checksum-mode`
//! (`smithy_query(query="operation",operation="HeadObject")` reports `ChecksumMode` targeting
//! an enum, and `RequestPayer` — the read's other enum-valued header — "confirms that the
//! requester knows that they will be charged for the request" and so refuses nothing).
//!
//! The rows differ along what the rule generalises over: the value sent (a mode of another
//! name, a word that is no mode, a repeated value, a value carrying the mode as a substring,
//! an empty one, and the published mode in two cases), the METHOD the read is made with (the
//! two the rule tells apart), and the address form the request arrives in (path-style and
//! virtual-hosted-style, the two this service resolves a bucket from).
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire answer — its status, its body and its `content-type` — rather than any handler's
//! internals.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_bytes, send_bytes_to_host, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The header whose value decides these refusals, and the sentence S3 publishes for a checksum
/// header whose value it cannot use.
///
/// Source: `smithy_query(query="operation",operation="HeadObject,GetObject")` reports
/// `ChecksumMode: {httpHeader: "x-amz-checksum-mode"}` on both, targeting an enum whose one
/// value is `ENABLED` (`smithy_query(query="shape",shape="ChecksumMode")`).
const MODE_HEADER: &str = "x-amz-checksum-mode";
/// See [`MODE_HEADER`] — the sentence the READ of the same address answers.
const INVALID_MODE_MESSAGE: &str = "Value for x-amz-checksum-mode header is invalid.";
/// The code that sentence travels under: a parameter S3 cannot carry out.
const INVALID_MODE_CODE: &str = "InvalidRequest";

/// The media type S3's error document is written in, which the answer to a metadata read
/// describes even though it carries no document.
const ERROR_DOCUMENT_MEDIA_TYPE: &str = "application/xml";

/// The bytes the object these reads probe is written with.
const BODY: &[u8] = b"metadata-read-probe\n";

/// The key that object is written at.
const KEY: &str = "probed.bin";

/// Values of [`MODE_HEADER`] that name no mode the model publishes, in the forms a client gets
/// wrong: a mode this parameter has no such value for, a word that is no mode at all, the
/// repeated value a client that set the header twice sends, a value carrying the mode as a
/// substring, and an empty one.
const UNPUBLISHED_MODES: [&str; 5] = ["DISABLED", "yes", "ENABLED,ENABLED", "ENABLED!", ""];

/// Spellings of the one mode the model DOES publish, which both reads serve.
const PUBLISHED_MODES: [&str; 2] = ["ENABLED", "enabled"];

/// How a row ADDRESSES the object: the two forms this service resolves a bucket from.
#[derive(Debug, Clone, Copy)]
enum Address {
    /// `/<bucket>/<key>` against the Regional endpoint.
    Path,
    /// `/<key>` against `<bucket>.<endpoint>`.
    Host,
}

/// Dispatch `method` at [`KEY`] of `bucket`, addressed as `address` says, carrying `headers`.
async fn read(
    router: &MultiServiceRouter,
    address: Address,
    method: &str,
    bucket: &str,
    headers: &[(&str, &str)],
) -> Answer {
    match address {
        Address::Path => {
            send_bytes(router, method, &format!("/{bucket}/{KEY}"), headers, b"").await
        }
        Address::Host => {
            send_bytes_to_host(
                router,
                method,
                &format!("{bucket}.s3.us-east-1.amazonaws.com"),
                &format!("/{KEY}"),
                headers,
                b"",
            )
            .await
        }
    }
}

#[tokio::test]
async fn a_metadata_read_refused_for_its_own_value_answers_the_status_alone() {
    let router = router();
    let name = "metadata-read-refusal-bucket";
    bucket(&router, name).await;
    let stored = put_object(&router, name, KEY, BODY, &[]).await;
    assert_eq!(
        stored.status, 200,
        "the object these reads probe must be written first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    for value in UNPUBLISHED_MODES {
        for address in [Address::Path, Address::Host] {
            // The METADATA read: the status alone, with no document and the media type the
            // document of the matching GET would have carried.
            let case = format!("{value:?} HEAD {address:?}");
            let refused = read(&router, address, "HEAD", name, &[(MODE_HEADER, value)]).await;
            assert_eq!(
                refused.status, 404,
                "case {case:?}: expected the status S3 answers a refused HEAD with, got {} \
                 with body {:?}",
                refused.status,
                text(&refused)
            );
            assert!(
                refused.body.is_empty(),
                "case {case:?}: a HEAD carries no error document, got {:?}",
                text(&refused)
            );
            assert_eq!(
                refused.header("content-type").as_deref(),
                Some(ERROR_DOCUMENT_MEDIA_TYPE),
                "case {case:?}: the answer describes the document the matching GET would \
                 carry, got {:?}",
                refused.header("content-type")
            );

            // The READ of the same address, with the same value: S3's published document in
            // full — the code, the sentence, and the media type that document is written in.
            let case = format!("{value:?} GET {address:?}");
            let read_refused = read(&router, address, "GET", name, &[(MODE_HEADER, value)]).await;
            assert_eq!(
                read_refused.status, 400,
                "case {case:?}: expected the status S3 answers a refused read with, got {} \
                 with body {:?}",
                read_refused.status,
                text(&read_refused)
            );
            assert_eq!(
                read_refused.error_code(),
                INVALID_MODE_CODE,
                "case {case:?}: expected the code S3 answers a parameter it cannot carry out \
                 with, got {:?}",
                read_refused.error_code()
            );
            assert_eq!(
                read_refused.error_message(),
                INVALID_MODE_MESSAGE,
                "case {case:?}: expected the sentence S3 publishes for such a header, got {:?}",
                read_refused.error_message()
            );
        }
    }

    // And the mode the model DOES publish is served by both reads, so what the rows above
    // refuse is the value rather than the read: the probe reports the object's length and the
    // read answers its bytes.
    for value in PUBLISHED_MODES {
        for address in [Address::Path, Address::Host] {
            let case = format!("{value:?} {address:?}");
            let probed = read(&router, address, "HEAD", name, &[(MODE_HEADER, value)]).await;
            assert_eq!(
                probed.status, 200,
                "case {case:?}: a published mode must be served, got {} with body {:?}",
                probed.status,
                text(&probed)
            );
            assert_eq!(
                probed.header("content-length").as_deref(),
                Some(BODY.len().to_string().as_str()),
                "case {case:?}: the probe reports the stored length, got {:?}",
                probed.header("content-length")
            );
            let served = read(&router, address, "GET", name, &[(MODE_HEADER, value)]).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: a published mode must be served by the read too, got {} with \
                 body {:?}",
                served.status,
                text(&served)
            );
            assert_eq!(
                served.body.as_ref(),
                BODY,
                "case {case:?}: expected the stored bytes, got {:?}",
                text(&served)
            );
        }
    }
}
