// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the REQUEST-CHECKSUM ALGORITHM a write names in
//! `x-amz-sdk-checksum-algorithm`.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (status, error code, message, stored state) rather than any handler's
//! internals.
//!
//! The rule under test, asserted over a SET of inputs rather than one request: on the
//! operations that judge the value of that header — every operation the model marks
//! `httpChecksum {requestAlgorithmMember: ChecksumAlgorithm}` except the S3 Metadata V2
//! configuration writes, whose front end does not read it at all
//! ([`super::metadata_configuration_algorithm_hint`] pins those) — the header carries the
//! modelled `ChecksumAlgorithm` member
//! (`smithy_query(query="operation",operation="DeleteObjects,PutBucketCors,PutObjectTagging")`
//! reports `ChecksumAlgorithm: {httpHeader: "x-amz-sdk-checksum-algorithm"}` on each), and the
//! member is an ENUM whose values are exactly the ten the model publishes
//! (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumAlgorithm")`). A value outside
//! them names no algorithm a digest of the payload could be computed under, so the request is
//! refused `InvalidRequest` at HTTP 400 and NOTHING it asked for is applied — whatever else
//! the request carries, a correct checksum under a published algorithm included. The same
//! request naming a published algorithm is served and applied, and the two refusals a
//! published value still leaves open are the ones about the VALUE beside it: `BadDigest` for a
//! digest that does not describe the payload, and `InvalidRequest` for a request that declared
//! a checksum and sent none ("when you send this header, there must be a corresponding
//! `x-amz-checksum` or `x-amz-trailer` header sent", `PutObjectRequest$ChecksumAlgorithm`).
//!
//! The rows differ along what the rule generalises over: the OPERATION (and so the method, the
//! address and the payload the checksum covers), the VALUE outside the enum (a digest family
//! S3 has no implementation of, a near-miss of a published name, a list where one value
//! belongs, a published name spelled in another case) and the ALGORITHM the checksum value
//! beside it is computed under. The recorded cases — a batch delete, a CORS put, a policy put,
//! a bucket-tag put and an object-tag put, each naming a value outside the enum with a correct
//! `x-amz-checksum-crc32` beside it — are five of these rows.
//!
//! The algorithm bound to `x-amz-checksum-algorithm` instead — the one a copy and a multipart
//! initiation name for the checksum S3 is to COMPUTE and store for the object, a parameter of
//! the operation rather than a statement about the request payload — keeps its own refusal,
//! which [`super::checksum_algorithm_refusal`] pins.

use service_com_amazonaws_s3_amazons3::state::{checksum_header_name, full_object_checksum};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The header the request-checksum algorithm travels in: the `@httpHeader` every
/// `ChecksumAlgorithm` member that is an `httpChecksum` request-algorithm member binds.
const HINT_HEADER: &str = "x-amz-sdk-checksum-algorithm";

/// The code S3 answers a request it cannot carry out as given with, at HTTP 400 (Amazon S3
/// *Error responses*, list of error codes) — what a value outside the published enum earns,
/// and what a request that declares a checksum and sends no value for it earns.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The code S3 answers a digest that does not describe the bytes received with, at HTTP 400
/// (the same list).
const BAD_DIGEST: &str = "BadDigest";

/// The sentence S3 answers a value outside the published `ChecksumAlgorithm` set with, spelled
/// out here rather than read from the service's own constants so this suite pins the wire
/// sentence: fixed text naming the header whose value could not be read, with no variable part
/// — it echoes neither the offending value nor the set that would have been accepted.
const INVALID_HINT_MESSAGE: &str = "Value for x-amz-sdk-checksum-algorithm header is invalid.";

/// The sentence S3 answers a request that named the algorithm of its request checksum and
/// supplied no value under it with: fixed text naming the header that declared the algorithm
/// and the two header families a value may arrive in.
const NO_CHECKSUM_VALUE_MESSAGE: &str =
    "x-amz-sdk-checksum-algorithm specified, but no corresponding x-amz-checksum-* or \
     x-amz-trailer headers were found.";

/// The sentence S3 answers a declared checksum that is not the digest of the payload with:
/// fixed text whose one variable part is the algorithm of the `x-amz-checksum-<algorithm>`
/// header the request actually sent, as the `ChecksumAlgorithm` enum spells it.
fn bad_digest_message(algorithm: &str) -> String {
    format!("The {algorithm} you specified did not match the calculated checksum.")
}

/// The key the batch-delete and object-tagging rows work on, staged before those rows' calls
/// so each has something to act on.
const STAGED_KEY: &str = "staged/retired.txt";

/// The bytes the staged object holds.
const STAGED_BODY: &[u8] = b"the object a batch delete retires";

/// Bytes that are NOT any row's payload, so a digest of them is a well-formed checksum of the
/// right width that does not describe the body the request carries — the MISMATCH leg, as
/// distinct from a value that could not be a digest at all.
const OTHER_BYTES: &[u8] = b"bytes no request of this suite sends";

/// The CORS configuration the CORS row asks for.
const CORS_CONFIGURATION: &str = "<CORSConfiguration><CORSRule><AllowedMethod>GET\
                                  </AllowedMethod><AllowedOrigin>https://ledger.example\
                                  </AllowedOrigin></CORSRule></CORSConfiguration>";

/// The bucket policy the policy row asks for: a statement naming ONE service principal, so
/// one body serves every row's own bucket and the Block Public Access configuration a bucket
/// is created with — which "reject[s] calls to PUT Bucket policy if the specified bucket
/// policy allows public access" (`PublicAccessBlockConfiguration$BlockPublicPolicy`) — is not
/// what decides these rows.
const BUCKET_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                             \"Principal\":{\"Service\":\"logging.s3.amazonaws.com\"},\
                             \"Action\":\"s3:PutObject\",\"Resource\":\"*\"}]}";

/// The principal [`BUCKET_POLICY`] names, which a read of the stored policy reports.
const POLICY_PRINCIPAL: &str = "logging.s3.amazonaws.com";

/// The tag set the two tagging rows write.
const TAG_SET: &str =
    "<Tagging><TagSet><Tag><Key>owner</Key><Value>ledger</Value></Tag></TagSet></Tagging>";

/// One operation that binds the member, as the model binds it: the method, the address after
/// the bucket, the payload the checksum covers, the algorithm the checksum VALUE is computed
/// under and the value outside the enum the row names instead.
struct Call {
    operation: &'static str,
    method: &'static str,
    /// Everything after `/{bucket}` in the address: a subresource, or the key a write
    /// addresses.
    target: &'static str,
    body: &'static str,
    /// The `ChecksumAlgorithm` the `x-amz-checksum-<algorithm>` value beside the header is
    /// computed under — one the model publishes, which is what a client would have chosen.
    value_algorithm: &'static str,
    /// A value the model's `ChecksumAlgorithm` does NOT publish, written onto the request the
    /// way a signing, proxy or SDK layer of a client's own would.
    unpublished: &'static str,
}

/// The calls: the five operations the recordings exercise plus a whole-object write and a
/// public-access-block put, so what is pinned is the MEMBER rather than one operation, over
/// two methods and several kinds of payload.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "DeleteObjects",
            method: "POST",
            target: "?delete",
            body: "<Delete><Object><Key>staged/retired.txt</Key></Object></Delete>",
            value_algorithm: "CRC32",
            unpublished: "CRC16",
        },
        Call {
            operation: "PutBucketCors",
            method: "PUT",
            target: "?cors",
            body: CORS_CONFIGURATION,
            value_algorithm: "CRC32",
            unpublished: "SHA3",
        },
        Call {
            operation: "PutBucketPolicy",
            method: "PUT",
            target: "?policy",
            body: BUCKET_POLICY,
            value_algorithm: "SHA256",
            unpublished: "CRC128",
        },
        Call {
            operation: "PutBucketTagging",
            method: "PUT",
            target: "?tagging",
            body: TAG_SET,
            value_algorithm: "MD5",
            unpublished: "SHA3-256",
        },
        Call {
            operation: "PutObjectTagging",
            method: "PUT",
            target: "/staged/retired.txt?tagging",
            body: TAG_SET,
            value_algorithm: "CRC64NVME",
            unpublished: "CRC32,CRC32C",
        },
        Call {
            operation: "PutObject",
            method: "PUT",
            target: "/written/payload.txt",
            body: "the body a write carries",
            value_algorithm: "SHA1",
            // A name no published value matches in ANY case: the CASE a client spells one of
            // the published names in is folded onto the model's own spelling, so what leaves a
            // value outside the published set is the NAME it states.
            unpublished: "crc33",
        },
        Call {
            operation: "PutPublicAccessBlock",
            method: "PUT",
            target: "?publicAccessBlock",
            body: "<PublicAccessBlockConfiguration>\
                   <BlockPublicAcls>false</BlockPublicAcls>\
                   <IgnorePublicAcls>false</IgnorePublicAcls>\
                   <BlockPublicPolicy>false</BlockPublicPolicy>\
                   <RestrictPublicBuckets>false</RestrictPublicBuckets>\
                   </PublicAccessBlockConfiguration>",
            value_algorithm: "XXHASH64",
            unpublished: "BLAKE3",
        },
    ]
}

/// The bucket one row of one leg works in: its own, so no row's effect is read through another
/// row's state.
fn bucket_for(leg: &str, index: usize) -> String {
    format!("hint-{leg}-{index}")
}

/// `call` sent against `bucket`, naming `hint` in the algorithm header and carrying whatever
/// checksum value `declared` names.
async fn send_call(
    router: &MultiServiceRouter,
    bucket: &str,
    call: &Call,
    hint: &str,
    declared: Option<(String, String)>,
) -> Answer {
    let uri = format!("/{bucket}{}", call.target);
    let mut headers: Vec<(&str, &str)> = vec![(HINT_HEADER, hint)];
    if let Some((name, value)) = declared.as_ref() {
        headers.push((name.as_str(), value.as_str()));
    }
    send(router, call.method, &uri, &headers, call.body).await
}

/// The `x-amz-checksum-<algorithm>` header and value a client computing `call`'s checksum
/// would send: the digest of the payload the request carries, under the algorithm the row
/// names.
fn declared_checksum(call: &Call) -> (String, String) {
    (
        checksum_header_name(call.value_algorithm),
        digest_of(call.value_algorithm, call.body.as_bytes()),
    )
}

/// That same header carrying a digest of OTHER bytes: well-formed, of the width the algorithm
/// produces, and not the digest of this payload.
fn mismatched_checksum(call: &Call) -> (String, String) {
    (
        checksum_header_name(call.value_algorithm),
        digest_of(call.value_algorithm, OTHER_BYTES),
    )
}

/// The Base64 digest of `body` under `algorithm`, as the store computes it.
fn digest_of(algorithm: &str, body: &[u8]) -> String {
    full_object_checksum(algorithm, body)
        .unwrap_or_else(|| panic!("the store must compute a {algorithm} digest"))
}

/// The bucket for one row of one leg, created, with whatever the row's call needs already in
/// it.
async fn prepared_bucket(
    router: &MultiServiceRouter,
    call: &Call,
    leg: &str,
    index: usize,
) -> String {
    let name = bucket_for(leg, index);
    bucket(router, &name).await;
    if matches!(call.operation, "DeleteObjects" | "PutObjectTagging") {
        let staged = super::object_and_tagging_roundtrip::put_object(
            router,
            &name,
            STAGED_KEY,
            STAGED_BODY,
            &[],
        )
        .await;
        assert_eq!(
            staged.status,
            200,
            "case {}: the object the call acts on must be stored first, got {} with body {:?}",
            call.operation,
            staged.status,
            text(&staged)
        );
    }
    name
}

/// Whether the state `call` asks for is there, read back through the operation that reports
/// it — so what is asserted is the service's own answer about its state rather than a status
/// code the write returned.
async fn effect_is_there(router: &MultiServiceRouter, bucket: &str, call: &Call) -> (bool, String) {
    match call.operation {
        // The batch delete's effect is the ABSENCE of the object it retired, so what is read
        // back is the staged key: there while the call was refused, gone once it was served.
        "DeleteObjects" => {
            let read = send(router, "GET", &format!("/{bucket}/{STAGED_KEY}"), &[], "").await;
            let body = text(&read);
            (read.status == 404, body)
        }
        "PutBucketCors" => {
            let read = send(router, "GET", &format!("/{bucket}?cors"), &[], "").await;
            let body = text(&read);
            (
                read.status == 200 && body.contains("<AllowedMethod>GET</AllowedMethod>"),
                body,
            )
        }
        "PutBucketPolicy" => {
            let read = send(router, "GET", &format!("/{bucket}?policy"), &[], "").await;
            let body = text(&read);
            (read.status == 200 && body.contains(POLICY_PRINCIPAL), body)
        }
        "PutBucketTagging" => {
            let read = send(router, "GET", &format!("/{bucket}?tagging"), &[], "").await;
            let body = text(&read);
            (read.status == 200 && body.contains("<Key>owner</Key>"), body)
        }
        "PutObjectTagging" => {
            let read = send(
                router,
                "GET",
                &format!("/{bucket}/{STAGED_KEY}?tagging"),
                &[],
                "",
            )
            .await;
            let body = text(&read);
            (read.status == 200 && body.contains("<Key>owner</Key>"), body)
        }
        "PutObject" => {
            let read = send(router, "GET", &format!("/{bucket}{}", call.target), &[], "").await;
            let body = text(&read);
            (read.status == 200 && body == call.body, body)
        }
        "PutPublicAccessBlock" => {
            let read = send(
                router,
                "GET",
                &format!("/{bucket}?publicAccessBlock"),
                &[],
                "",
            )
            .await;
            let body = text(&read);
            (
                read.status == 200 && body.contains("<BlockPublicAcls>false</BlockPublicAcls>"),
                body,
            )
        }
        other => panic!("no row of this suite drives {other}"),
    }
}

/// The refusal `answered` has to be, with nothing of `call` applied afterwards.
async fn refused_with(
    router: &MultiServiceRouter,
    bucket: &str,
    call: &Call,
    case: &str,
    answered: &Answer,
    code: &str,
    message: &str,
) {
    let body = text(answered);
    assert_eq!(
        answered.status, 400,
        "case {case}: expected HTTP 400, got {} with body {body:?}",
        answered.status
    );
    assert_eq!(
        answered.error_code(),
        code,
        "case {case}: expected the code {code}, got {:?} in body {body:?}",
        answered.error_code()
    );
    assert_eq!(
        answered.error_message(),
        message,
        "case {case}: expected the sentence {message:?}, got {:?}",
        answered.error_message()
    );
    let (there, read) = effect_is_there(router, bucket, call).await;
    assert!(
        !there,
        "case {case}: a refused call must change nothing, got {read:?} from the read"
    );
}

/// RULE: a value outside the published `ChecksumAlgorithm` set is refused `InvalidRequest`
/// with the sentence naming the header, and nothing the request asked for is applied — even
/// though the checksum beside it IS the digest of the payload, which is exactly what the
/// recordings send.
#[tokio::test]
async fn an_unpublished_algorithm_is_refused_with_a_correct_checksum_beside_it() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} naming {:?}", call.operation, call.unpublished);
        let bucket = prepared_bucket(&router, &call, "unpublished", index).await;
        let answered = send_call(
            &router,
            &bucket,
            &call,
            call.unpublished,
            Some(declared_checksum(&call)),
        )
        .await;
        refused_with(
            &router,
            &bucket,
            &call,
            &case,
            &answered,
            INVALID_REQUEST,
            INVALID_HINT_MESSAGE,
        )
        .await;
    }
}

/// RULE (the same refusal, whatever else the request carries): the value is judged before
/// anything is asked about the payload, so a request naming an unpublished value earns that
/// refusal whether the checksum beside it describes the payload, does not describe it, or is
/// missing altogether.
#[tokio::test]
async fn an_unpublished_algorithm_is_refused_before_the_checksum_is_read() {
    let router = router();
    let mut index = 0;
    for call in calls() {
        for (leg, declared) in [
            ("mismatching", Some(mismatched_checksum(&call))),
            ("absent", None),
        ] {
            let case = format!(
                "{} naming {:?} with a {leg} checksum",
                call.operation, call.unpublished
            );
            let bucket = prepared_bucket(&router, &call, "unjudged", index).await;
            index += 1;
            let answered = send_call(&router, &bucket, &call, call.unpublished, declared).await;
            refused_with(
                &router,
                &bucket,
                &call,
                &case,
                &answered,
                INVALID_REQUEST,
                INVALID_HINT_MESSAGE,
            )
            .await;
        }
    }
}

/// RULE (the other side of it): the identical request naming a PUBLISHED algorithm is served
/// and does what it asked for.
#[tokio::test]
async fn a_published_algorithm_is_served_and_applied() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} naming {:?}", call.operation, call.value_algorithm);
        let bucket = prepared_bucket(&router, &call, "served", index).await;
        let answered = send_call(
            &router,
            &bucket,
            &call,
            call.value_algorithm,
            Some(declared_checksum(&call)),
        )
        .await;
        // Each call has its own modelled success status, so what is asserted is that the
        // request was SERVED rather than refused.
        assert!(
            (200..300).contains(&answered.status),
            "case {case}: expected the call to be served, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        let (there, body) = effect_is_there(&router, &bucket, &call).await;
        assert!(
            there,
            "case {case}: a served call must do what it asked for, got {body:?} from the read"
        );
    }
}

/// RULE (the refusal a published algorithm leaves open): the checksum the request carried is
/// recomputed over the payload received, and a value that does not describe it is refused
/// `BadDigest`, named for the algorithm of the checksum header that was sent.
#[tokio::test]
async fn a_checksum_that_does_not_describe_the_payload_is_refused_bad_digest() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} naming {:?}", call.operation, call.value_algorithm);
        let bucket = prepared_bucket(&router, &call, "mismatch", index).await;
        let answered = send_call(
            &router,
            &bucket,
            &call,
            call.value_algorithm,
            Some(mismatched_checksum(&call)),
        )
        .await;
        refused_with(
            &router,
            &bucket,
            &call,
            &case,
            &answered,
            BAD_DIGEST,
            &bad_digest_message(call.value_algorithm),
        )
        .await;
    }
}

/// RULE (the other refusal a published algorithm leaves open): "when you send this header,
/// there must be a corresponding `x-amz-checksum` or `x-amz-trailer` header sent" — so a
/// request naming a published algorithm and carrying no value at all is refused for the
/// MISSING value.
#[tokio::test]
async fn a_published_algorithm_with_no_checksum_value_is_refused_for_the_missing_value() {
    let router = router();
    for (index, call) in calls().into_iter().enumerate() {
        let case = format!("{} naming {:?}", call.operation, call.value_algorithm);
        let bucket = prepared_bucket(&router, &call, "novalue", index).await;
        let answered = send_call(&router, &bucket, &call, call.value_algorithm, None).await;
        refused_with(
            &router,
            &bucket,
            &call,
            &case,
            &answered,
            INVALID_REQUEST,
            NO_CHECKSUM_VALUE_MESSAGE,
        )
        .await;
    }
}

/// Every `ChecksumAlgorithm` the model publishes
/// (`smithy_query(query="shape",shape="com.amazonaws.s3#ChecksumAlgorithm")` reports exactly
/// these ten), written out here rather than imported so a change to the set fails this suite.
const PUBLISHED_ALGORITHMS: [&str; 10] = [
    "CRC32",
    "CRC32C",
    "CRC64NVME",
    "MD5",
    "SHA1",
    "SHA256",
    "SHA512",
    "XXHASH128",
    "XXHASH3",
    "XXHASH64",
];

/// RULE (the whole enum, and one value past it): every value the model publishes is served
/// when the digest beside it describes the payload, and a value just outside the set is
/// refused — the boundary the rule draws, driven over the published set entry by entry on one
/// operation.
#[tokio::test]
async fn the_published_set_is_the_boundary_of_what_is_served() {
    let router = router();
    let name = "hint-published-values";
    bucket(&router, name).await;
    for algorithm in PUBLISHED_ALGORITHMS {
        let body = format!(
            "<Tagging><TagSet><Tag><Key>owner</Key><Value>{algorithm}</Value></Tag></TagSet>\
             </Tagging>"
        );
        let digest = digest_of(algorithm, body.as_bytes());
        let header = checksum_header_name(algorithm);
        let answered = send(
            &router,
            "PUT",
            &format!("/{name}?tagging"),
            &[(HINT_HEADER, algorithm), (header.as_str(), digest.as_str())],
            &body,
        )
        .await;
        assert!(
            (200..300).contains(&answered.status),
            "case {algorithm}: expected the tag write to be served, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        let read = send(&router, "GET", &format!("/{name}?tagging"), &[], "").await;
        assert!(
            text(&read).contains(&format!("<Value>{algorithm}</Value>")),
            "case {algorithm}: the served write must be the stored tag set, got {:?}",
            text(&read)
        );

        // And the same write naming a value one character past that published name: outside
        // the set, so refused, and the tag set the published value stored is left as it was.
        let past = format!("{algorithm}X");
        let answered = send(
            &router,
            "PUT",
            &format!("/{name}?tagging"),
            &[
                (HINT_HEADER, past.as_str()),
                (header.as_str(), digest.as_str()),
            ],
            &body,
        )
        .await;
        assert_eq!(
            answered.status, 400,
            "case {past}: expected HTTP 400, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        assert_eq!(
            answered.error_code(),
            INVALID_REQUEST,
            "case {past}: expected the code {INVALID_REQUEST}, got {:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            INVALID_HINT_MESSAGE,
            "case {past}: expected the sentence {INVALID_HINT_MESSAGE:?}, got {:?}",
            answered.error_message()
        );
    }
}
