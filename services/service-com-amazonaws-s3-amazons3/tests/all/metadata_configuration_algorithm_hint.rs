// SPDX-License-Identifier: CC0-1.0

//! WHAT decides the answer to an S3 METADATA configuration write that declares an integrity
//! value: the checksum it carried, not the algorithm its `x-amz-sdk-checksum-algorithm` hint
//! named.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (status, error code, message, and the configuration a later read reports)
//! rather than any handler's internals.
//!
//! The rule under test: the hint "indicates the algorithm used to create the checksum for the
//! object when you use the SDK" and "if you provide an individual checksum, Amazon S3 ignores
//! any provided ChecksumAlgorithm parameter" (`PutObjectRequest$ChecksumAlgorithm`) — so on the
//! S3 Metadata V2 configuration writes, whose front end does not read that hint at all, a value
//! outside the published `ChecksumAlgorithm` set names only the `x-amz-checksum-*` header a
//! client computed and the request is judged by the digest it actually sent: a digest that
//! describes the payload is SERVED and applied, and one that does not is refused `BadDigest`
//! with "The <ALGORITHM> you specified did not match the calculated checksum.", the algorithm
//! being the one whose header carried the value — leaving nothing of the write behind, so the
//! read that follows a refused create still answers `MetadataConfigurationNotFound`.
//!
//! WHICH operations read the hint is a property of the operation, so this suite spans both
//! sides of it: the V2 configuration writes, which do not, and the neighbouring operations that
//! do — among them the superseded V1 metadata-table create at its own subresource — where a
//! value outside the published set is still refused `InvalidRequest`
//! ([`super::request_checksum_algorithm_hint`] pins that refusal over its own table).
//!
//! The rows differ along what the rule generalises over: the OPERATION (and so the method, the
//! subresource and the document the checksum covers), the ALGORITHM the checksum value is
//! computed under (five of the ten the model publishes), and the FORM of the value outside the
//! enum — a digest family S3 has no implementation of, a published name spelled in another
//! case, a near-miss of a published name, and a list where one value belongs.

use std::time::{Duration, Instant};

use service_com_amazonaws_s3_amazons3::state::{checksum_header_name, full_object_checksum};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::bucket_metadata_configuration::{inside, ANNOTATION_ROLE};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The header a request names the algorithm of its request-payload checksum in: the
/// `@httpHeader` every `ChecksumAlgorithm` member that is an `httpChecksum` request-algorithm
/// member binds.
const HINT_HEADER: &str = "x-amz-sdk-checksum-algorithm";

/// The code S3 answers a digest that does not describe the bytes received with, at HTTP 400
/// (Amazon S3 *Error responses*, list of error codes).
const BAD_DIGEST: &str = "BadDigest";

/// The code S3 answers a request it cannot carry out as given with, at HTTP 400 (the same
/// list) — what a value outside the published set earns on an operation that reads the hint.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The sentence that code carries for such a value: fixed text naming the header whose value
/// could not be read, spelled out here rather than read from the service's own constants so
/// this suite pins the wire sentence.
const INVALID_HINT_MESSAGE: &str = "Value for x-amz-sdk-checksum-algorithm header is invalid.";

/// The code and sentence `GetBucketMetadataConfiguration` answers a bucket carrying no metadata
/// configuration with, and the status it is rendered at.
const NOT_FOUND_CODE: &str = "MetadataConfigurationNotFound";
/// See [`NOT_FOUND_CODE`].
const NOT_FOUND_MESSAGE: &str = "The metadata configuration was not found";
/// See [`NOT_FOUND_CODE`] — a resource that is not there, not a malformed request.
const NOT_FOUND_STATUS: u16 = 404;

/// The sentence S3 answers a declared checksum that is not the digest of the payload with:
/// fixed text whose one variable part is the algorithm of the `x-amz-checksum-<algorithm>`
/// header the request actually sent, as the `ChecksumAlgorithm` enum spells it.
fn bad_digest_message(algorithm: &str) -> String {
    format!("The {algorithm} you specified did not match the calculated checksum.")
}

/// Bytes no row of this suite sends, so a digest of them is a well-formed checksum of the right
/// width that does not describe the document the request carries.
const OTHER_BYTES: &[u8] = b"bytes no configuration write of this suite sends";

/// The `MetadataConfiguration` the update rows start from: a journal table whose record
/// expiration is off, which is the whole of what a configuration must state
/// (`MetadataConfiguration$JournalTableConfiguration` is its only required member), with no
/// inventory and no annotation table named.
const STARTING_CONFIGURATION: &str = "<MetadataConfiguration><JournalTableConfiguration>\
                                      <RecordExpiration><Expiration>DISABLED</Expiration>\
                                      </RecordExpiration></JournalTableConfiguration>\
                                      </MetadataConfiguration>";

/// The V2 create, as `CreateBucketMetadataConfiguration` takes it.
const CREATE: &str = "CreateBucketMetadataConfiguration";

/// How long a row looks for a table to come into service before giving up: far longer than the
/// span the service records for one, so a loaded machine still reaches the condition.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a row pauses between two looks at the configuration while waiting for that
/// condition.
///
/// A blocking pause rather than `tokio::time::sleep(..).await`, for the reason the other suites
/// of this crate give: the workspace's tokio carries only the `macros`/`rt` features, so its
/// timer driver is not built. Nothing else is in flight here, so blocking this thread holds
/// nothing up.
const BETWEEN_READS: Duration = Duration::from_millis(50);

/// One configuration write, as the model binds it: the method, the subresource after the
/// bucket, the document the checksum covers, the published algorithm the checksum VALUE is
/// computed under, and the value outside the enum the row names in the hint instead.
struct Call {
    operation: &'static str,
    method: &'static str,
    subresource: &'static str,
    body: &'static str,
    /// The `ChecksumAlgorithm` the `x-amz-checksum-<algorithm>` value is computed under — one
    /// the model publishes, which is what a client would have chosen.
    value_algorithm: &'static str,
    /// A value the model's `ChecksumAlgorithm` does NOT publish, written onto the request the
    /// way a signing, proxy or SDK layer of a client's own would.
    unpublished: &'static str,
}

/// The four S3 Metadata V2 configuration writes: the create of a bucket's configuration and the
/// three updates of that configuration's tables, so what is pinned is the SURFACE rather than
/// one operation, over both methods it is bound at.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: CREATE,
            method: "POST",
            subresource: "metadataConfiguration",
            body: STARTING_CONFIGURATION,
            value_algorithm: "CRC32",
            // The recorded case's own value: a digest family S3 publishes no algorithm of.
            unpublished: "SHA3",
        },
        Call {
            operation: "UpdateBucketMetadataJournalTableConfiguration",
            method: "PUT",
            subresource: "metadataJournalTable",
            body: "<JournalTableConfiguration><RecordExpiration>\
                   <Expiration>ENABLED</Expiration><Days>7</Days>\
                   </RecordExpiration></JournalTableConfiguration>",
            value_algorithm: "SHA256",
            // A near-miss of a published name: the CASE a client spells such a value in is
            // folded onto the model's own, so what leaves a value outside the enum is the NAME.
            unpublished: "crc33",
        },
        Call {
            operation: "UpdateBucketMetadataInventoryTableConfiguration",
            method: "PUT",
            subresource: "metadataInventoryTable",
            body: "<InventoryTableConfiguration>\
                   <ConfigurationState>ENABLED</ConfigurationState>\
                   </InventoryTableConfiguration>",
            value_algorithm: "MD5",
            // A near-miss of a published name.
            unpublished: "CRC16",
        },
        Call {
            operation: "UpdateBucketMetadataAnnotationTableConfiguration",
            method: "PUT",
            subresource: "metadataAnnotationTable",
            body: concat!(
                "<AnnotationTableConfiguration>",
                "<ConfigurationState>ENABLED</ConfigurationState>",
                "<Role>arn:aws:iam::000000000000:role/s3-metadata-annotations</Role>",
                "</AnnotationTableConfiguration>"
            ),
            value_algorithm: "CRC64NVME",
            // A list where one value belongs.
            unpublished: "CRC32,CRC32C",
        },
    ]
}

/// The IAM role the annotation row's document names, asserted to be the one the metadata suites
/// share so the row's payload and that constant cannot drift apart.
fn annotation_role_is_shared(call: &Call) -> bool {
    call.operation != "UpdateBucketMetadataAnnotationTableConfiguration"
        || call.body.contains(ANNOTATION_ROLE)
}

/// The operations on the other side of the rule, which DO read the hint: two bucket
/// subresource writes and the superseded V1 metadata-table create at its own subresource of the
/// same bucket.
fn hint_judging_calls() -> Vec<Call> {
    vec![
        Call {
            operation: "CreateBucketMetadataTableConfiguration",
            method: "POST",
            subresource: "metadataTable",
            body: "<MetadataTableConfiguration><S3TablesDestination>\
                   <TableBucketArn>arn:aws:s3tables:us-east-1:000000000000:bucket/destination\
                   </TableBucketArn><TableName>ledger_metadata</TableName>\
                   </S3TablesDestination></MetadataTableConfiguration>",
            value_algorithm: "CRC32",
            unpublished: "SHA3",
        },
        Call {
            operation: "PutBucketTagging",
            method: "PUT",
            subresource: "tagging",
            body: "<Tagging><TagSet><Tag><Key>owner</Key><Value>ledger</Value></Tag></TagSet>\
                   </Tagging>",
            value_algorithm: "MD5",
            unpublished: "sha384",
        },
        Call {
            operation: "PutBucketCors",
            method: "PUT",
            subresource: "cors",
            body: "<CORSConfiguration><CORSRule><AllowedMethod>GET</AllowedMethod>\
                   <AllowedOrigin>https://ledger.example</AllowedOrigin></CORSRule>\
                   </CORSConfiguration>",
            value_algorithm: "SHA256",
            unpublished: "CRC16",
        },
    ]
}

/// The Base64 digest of `body` under `algorithm`, as the store computes it.
fn digest_of(algorithm: &str, body: &[u8]) -> String {
    full_object_checksum(algorithm, body)
        .unwrap_or_else(|| panic!("the store must compute a {algorithm} digest"))
}

/// The `x-amz-checksum-<algorithm>` header and value a client computing `call`'s checksum would
/// send: the digest of the document the request carries, under the algorithm the row names.
fn matching_checksum(call: &Call) -> (String, String) {
    (
        checksum_header_name(call.value_algorithm),
        digest_of(call.value_algorithm, call.body.as_bytes()),
    )
}

/// That same header carrying a digest of OTHER bytes: well-formed, of the width the algorithm
/// produces, and not the digest of this document.
fn mismatched_checksum(call: &Call) -> (String, String) {
    (
        checksum_header_name(call.value_algorithm),
        digest_of(call.value_algorithm, OTHER_BYTES),
    )
}

/// `call` sent against `bucket`, naming `hint` in the algorithm header and carrying the checksum
/// `declared` names.
async fn send_call(
    router: &MultiServiceRouter,
    bucket: &str,
    call: &Call,
    hint: &str,
    declared: &(String, String),
) -> Answer {
    let uri = format!("/{bucket}?{}", call.subresource);
    let headers: Vec<(&str, &str)> = vec![
        (HINT_HEADER, hint),
        (declared.0.as_str(), declared.1.as_str()),
    ];
    send(router, call.method, &uri, &headers, call.body).await
}

/// `GET /<bucket>?metadataConfiguration` — what the bucket carries, as the answer.
async fn read_configuration(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/{bucket}?metadataConfiguration"),
        &[],
        "",
    )
    .await
}

/// The bucket one row of one leg works in, with whatever the row's call acts on already in it:
/// its own, so no row's effect is read through another row's state.
async fn prepared_bucket(
    router: &MultiServiceRouter,
    call: &Call,
    leg: &str,
    index: usize,
) -> String {
    let name = format!("hint-{leg}-{index}");
    bucket(router, &name).await;
    if call.operation != CREATE && call.subresource.starts_with("metadata") {
        // An update acts on a table of an EXISTING configuration, so the row settles one first
        // — without naming any algorithm, which is a condition of its own.
        let settled = send(
            router,
            "POST",
            &format!("/{name}?metadataConfiguration"),
            &[],
            STARTING_CONFIGURATION,
        )
        .await;
        assert_eq!(
            settled.status,
            200,
            "case {}: the configuration the update acts on must be settled first, got {} with \
             body {:?}",
            call.operation,
            settled.status,
            text(&settled)
        );
    }
    name
}

/// Whether the configuration the bucket carries shows what `call` asked for, with the document
/// that was read, so an assertion can name what it saw.
async fn effect_is_there(router: &MultiServiceRouter, bucket: &str, call: &Call) -> (bool, String) {
    let read = read_configuration(router, bucket).await;
    let body = text(&read);
    let shown = match call.operation {
        // The create's effect is the configuration itself: a bucket carrying none answers the
        // not-there code instead.
        CREATE => read.status == 200 && body.contains("JournalTableConfigurationResult"),
        "UpdateBucketMetadataJournalTableConfiguration" => {
            container_shows(&body, "JournalTableConfigurationResult", "<Days>7</Days>")
        }
        "UpdateBucketMetadataInventoryTableConfiguration" => container_shows(
            &body,
            "InventoryTableConfigurationResult",
            "<ConfigurationState>ENABLED</ConfigurationState>",
        ),
        "UpdateBucketMetadataAnnotationTableConfiguration" => container_shows(
            &body,
            "AnnotationTableConfigurationResult",
            "<ConfigurationState>ENABLED</ConfigurationState>",
        ),
        other => panic!("no row of this leg drives {other}"),
    };
    (shown, body)
}

/// Whether the `container` of the configuration document `body` carries `fragment` — the read
/// scoped to one table's container, because the three tables carry identically named members.
fn container_shows(body: &str, container: &str, fragment: &str) -> bool {
    inside(body, container).is_some_and(|reported| reported.contains(fragment))
}

/// Look at the configuration again until its journal table reports `ACTIVE`, or until
/// [`ACTIVE_DEADLINE`] has passed: a table comes into service a span after the call that asked
/// for it, and an update of a configuration's tables is served only once its journal table is in
/// service.
async fn journal_table_in_service(router: &MultiServiceRouter, bucket: &str, case: &str) {
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let reported = text(&read_configuration(router, bucket).await);
        let active = container_shows(
            &reported,
            "JournalTableConfigurationResult",
            "<TableStatus>ACTIVE</TableStatus>",
        );
        if active {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the journal table must come into service for an update of the \
             configuration to be served, and it still reports {reported:?}"
        );
        std::thread::sleep(BETWEEN_READS);
    }
}

/// RULE: on these writes the hint's value decides nothing — the checksum the request CARRIED
/// does. A digest that is not the digest of the document is refused `BadDigest`, named for the
/// algorithm whose header carried it, whether the hint beside it names a value the model
/// publishes or one it does not, and nothing the write asked for is applied.
#[tokio::test]
async fn a_checksum_that_does_not_describe_the_document_is_refused_bad_digest() {
    let router = router();
    let mut index = 0;
    for call in calls() {
        assert!(
            annotation_role_is_shared(&call),
            "case {}: the row must name the IAM role the metadata suites share",
            call.operation
        );
        for hint in [call.unpublished, call.value_algorithm] {
            let case = format!("{} naming {hint:?}", call.operation);
            let bucket = prepared_bucket(&router, &call, "mismatch", index).await;
            index += 1;
            let answered =
                send_call(&router, &bucket, &call, hint, &mismatched_checksum(&call)).await;
            let body = text(&answered);
            assert_eq!(
                answered.status, 400,
                "case {case}: expected HTTP 400, got {} with body {body:?}",
                answered.status
            );
            assert_eq!(
                answered.error_code(),
                BAD_DIGEST,
                "case {case}: expected the code {BAD_DIGEST}, got {:?} in body {body:?}",
                answered.error_code()
            );
            assert_eq!(
                answered.error_message(),
                bad_digest_message(call.value_algorithm),
                "case {case}: expected the sentence naming {}, got {:?}",
                call.value_algorithm,
                answered.error_message()
            );
            let (there, read) = effect_is_there(&router, &bucket, &call).await;
            assert!(
                !there,
                "case {case}: a refused write must change nothing, got {read:?} from the read"
            );
        }
    }
}

/// RULE (the half a refusal on the hint hides): the same request whose checksum DOES describe
/// the document is served and applied, the hint naming a value outside the published set and
/// all.
#[tokio::test]
async fn a_matching_checksum_beside_an_unpublished_hint_is_served_and_applied() {
    let router = router();
    let rows = calls();
    // Every row's bucket (and, for an update, the configuration it acts on) is prepared first,
    // so the spans their tables take to come into service run alongside one another.
    let mut buckets = Vec::new();
    for (index, call) in rows.iter().enumerate() {
        buckets.push(prepared_bucket(&router, call, "served", index).await);
    }
    for (call, bucket) in rows.iter().zip(&buckets) {
        let case = format!("{} naming {:?}", call.operation, call.unpublished);
        if call.operation != CREATE {
            journal_table_in_service(&router, bucket, &case).await;
        }
        let answered = send_call(
            &router,
            bucket,
            call,
            call.unpublished,
            &matching_checksum(call),
        )
        .await;
        assert!(
            (200..300).contains(&answered.status),
            "case {case}: expected the write to be served, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        let (there, read) = effect_is_there(&router, bucket, call).await;
        assert!(
            there,
            "case {case}: a served write must do what it asked for, got {read:?} from the read"
        );
    }
}

/// RULE (what a refused create leaves behind): nothing — the read that follows it answers the
/// metadata configuration's own not-there code, exactly as it does for a bucket no create was
/// ever addressed to.
#[tokio::test]
async fn a_refused_create_leaves_no_configuration_behind() {
    let router = router();
    let create = calls()
        .into_iter()
        .find(|call| call.operation == CREATE)
        .expect("the create is one of the rows");
    for (index, hint) in [create.unpublished, create.value_algorithm]
        .into_iter()
        .enumerate()
    {
        let case = format!("a create naming {hint:?}");
        let bucket = prepared_bucket(&router, &create, "nothing-left", index).await;
        let answered = send_call(
            &router,
            &bucket,
            &create,
            hint,
            &mismatched_checksum(&create),
        )
        .await;
        assert_eq!(
            answered.error_code(),
            BAD_DIGEST,
            "case {case}: the create must be refused for its digest, got {:?} with body {:?}",
            answered.error_code(),
            text(&answered)
        );
        let read = read_configuration(&router, &bucket).await;
        assert_eq!(
            (read.status, read.error_code(), read.error_message()),
            (
                NOT_FOUND_STATUS,
                NOT_FOUND_CODE.to_string(),
                NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case}: the read must report no configuration, got {:?} with body {:?}",
            (read.status, read.error_code(), read.error_message()),
            text(&read)
        );
    }
}

/// RULE (the other side of WHICH operations read the hint): an operation that judges the hint's
/// value still refuses one outside the published set, with its own code and sentence, even
/// though the checksum beside it describes the document — including the superseded V1
/// metadata-table create, a neighbouring subresource of the very same bucket.
#[tokio::test]
async fn the_operations_that_judge_the_hint_still_refuse_an_unpublished_value() {
    let router = router();
    for (index, call) in hint_judging_calls().into_iter().enumerate() {
        let case = format!("{} naming {:?}", call.operation, call.unpublished);
        let name = format!("hint-judged-{index}");
        bucket(&router, &name).await;
        let answered = send_call(
            &router,
            &name,
            &call,
            call.unpublished,
            &matching_checksum(&call),
        )
        .await;
        let body = text(&answered);
        assert_eq!(
            answered.status, 400,
            "case {case}: expected HTTP 400, got {} with body {body:?}",
            answered.status
        );
        assert_eq!(
            answered.error_code(),
            INVALID_REQUEST,
            "case {case}: expected the code {INVALID_REQUEST}, got {:?} in body {body:?}",
            answered.error_code()
        );
        assert_eq!(
            answered.error_message(),
            INVALID_HINT_MESSAGE,
            "case {case}: expected the sentence {INVALID_HINT_MESSAGE:?}, got {:?}",
            answered.error_message()
        );
    }
}
