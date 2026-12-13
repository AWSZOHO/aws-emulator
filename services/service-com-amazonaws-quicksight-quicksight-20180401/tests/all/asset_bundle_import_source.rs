// SPDX-License-Identifier: CC0-1.0

//! The two negative classes of `StartAssetBundleImportJob`'s import source.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a QuickSight SDK client would see: the
//! status, the error class and the message the handler rendered.
//!
//! The rule under test: where a pair of input members is one of which exactly one must be
//! set, the service refuses the request that sets NEITHER of them and the request that
//! sets BOTH as two distinct classes under one error code, each with its own text — the
//! members stated as `null in the request` with `one or the other must be set`, or as
//! `present in the request` with `only one should be set` — and neither request leaves a
//! record behind. A request that sets exactly one member is not of either class, whatever
//! the value it carries turns out to be: what the named file holds is the started job's
//! own outcome.
//!
//! The source's two members are `Body` (a blob) and `S3Uri` (a URI whose pattern admits
//! both the `s3://` and the `https://` spelling), so the rows vary what the rule
//! generalises over — which members the source states, the size of the body (none, small,
//! larger), the spelling of the URI, the account and the job id — rather than re-running
//! one recorded call. Presence is the whole of the rule: an EMPTY body is a body the
//! request stated.
//! Source: smithy_query(query="shape", shape="AssetBundleImportSource") — `Body`
//! (`@length` 0..20971520) and `S3Uri` (pattern `^(https|s3)://([^/]+)/?(.*)$`) are the
//! structure's only members, and both are optional.

use serde_json::{json, Value};

use super::data_source_data_set_lifecycle::Harness;

/// The account most rows use: the one the emulator presents.
const ACCOUNT: &str = "000000000000";

/// A second, unrelated 12-digit account id, so a row shows the refusal states nothing of
/// the account that was addressed.
const OTHER_ACCOUNT: &str = "210987654321";

/// The error class the operation models for a parameter whose value is not valid.
/// Source: smithy_query(query="operation", operation="StartAssetBundleImportJob") —
/// `InvalidParameterValueException`, HTTP 400.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The member `InvalidParameterValueException` carries its text in.
/// Source: smithy_query(query="shape", shape="InvalidParameterValueException").
const MESSAGE_MEMBER: &str = "Message";

/// The whole text a source stating neither of its two members is refused with.
const NEITHER_MESSAGE: &str = "Both AssetBundleInputSource.S3Uri and \
                               AssetBundleInputSource.Body are null in the request - one \
                               or the other must be set";

/// The whole text a source stating both of its two members is refused with.
const BOTH_MESSAGE: &str = "Both AssetBundleInputSource.S3Uri and \
                            AssetBundleInputSource.Body are present in the request - only \
                            one should be set";

/// A base64 body a request may carry: the encoding the protocol conveys a blob in.
const SMALL_BODY: &str = "bm90LWEtemlw";

/// A body of 192 bytes, so a row varies the SIZE of the member the request stated.
fn larger_body() -> String {
    "QUFB".repeat(64)
}

/// `StartAssetBundleImportJob`: `POST
/// /accounts/{AwsAccountId}/asset-bundle-import-jobs/import`, with the job id and the
/// source in the body.
/// Source: smithy_query(query="operation", operation="StartAssetBundleImportJob").
async fn start_import(
    harness: &Harness,
    account: &str,
    job_id: &str,
    source: Value,
) -> (u16, Value) {
    harness
        .call(
            "POST",
            &format!("/accounts/{account}/asset-bundle-import-jobs/import"),
            Some(json!({
                "AssetBundleImportJobId": job_id,
                "AssetBundleImportSource": source,
                "FailureAction": "ROLLBACK",
            })),
        )
        .await
}

/// `DescribeAssetBundleImportJob`: `GET
/// /accounts/{AwsAccountId}/asset-bundle-import-jobs/{AssetBundleImportJobId}`.
/// Source: smithy_query(query="operation", operation="DescribeAssetBundleImportJob").
async fn describe_import(harness: &Harness, account: &str, job_id: &str) -> (u16, Value) {
    harness
        .call(
            "GET",
            &format!("/accounts/{account}/asset-bundle-import-jobs/{job_id}"),
            None,
        )
        .await
}

/// One row of the refusal table: the source a start states, and which negative class it
/// belongs to.
struct RefusedRow {
    case: &'static str,
    account: &'static str,
    job_id: &'static str,
    source: Value,
    /// The whole sentence the class is refused with.
    expected: &'static str,
}

#[tokio::test]
async fn a_source_naming_neither_or_both_members_is_refused_with_the_text_of_its_own_class() {
    let harness = Harness::new();

    let rows = vec![
        RefusedRow {
            case: "a source stating no member at all",
            account: ACCOUNT,
            job_id: "import-source-neither",
            source: json!({}),
            expected: NEITHER_MESSAGE,
        },
        RefusedRow {
            case: "a source stating no member, in another account",
            account: OTHER_ACCOUNT,
            job_id: "import-source-neither-other-account",
            source: json!({}),
            expected: NEITHER_MESSAGE,
        },
        RefusedRow {
            case: "a source stating a small body and an s3:// uri",
            account: ACCOUNT,
            job_id: "import-source-both-small",
            source: json!({ "Body": SMALL_BODY, "S3Uri": "s3://a-bundle-bucket/bundle.qs" }),
            expected: BOTH_MESSAGE,
        },
        RefusedRow {
            case: "a source stating a larger body and an https:// uri",
            account: ACCOUNT,
            job_id: "import-source-both-larger",
            source: json!({
                "Body": larger_body(),
                "S3Uri": "https://a-bundle-bucket.s3.us-west-2.amazonaws.com/bundle.qs",
            }),
            expected: BOTH_MESSAGE,
        },
        RefusedRow {
            // An empty body is still a body the request STATED, so this is the
            // over-specified class and not the empty one.
            case: "a source stating an empty body and an s3:// uri",
            account: OTHER_ACCOUNT,
            job_id: "import-source-both-empty-body",
            source: json!({ "Body": "", "S3Uri": "s3://a-bundle-bucket/empty.qs" }),
            expected: BOTH_MESSAGE,
        },
    ];

    let mut seen: Vec<&str> = Vec::new();
    for row in rows {
        let RefusedRow {
            case,
            account,
            job_id,
            source,
            expected,
        } = row;
        let (status, body) = start_import(&harness, account, job_id, source).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!(INVALID_PARAMETER_VALUE),
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
        );
        assert_eq!(
            body[MESSAGE_MEMBER],
            json!(expected),
            "case {case:?}: expected {MESSAGE_MEMBER} {expected:?}, got {body}"
        );

        // A refused start recorded no job, so the id it named is still free.
        let (status, read) = describe_import(&harness, account, job_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused start records no job, so the read of {job_id:?} must \
             answer 404, got {status} with {read}"
        );
        seen.push(expected);
    }

    // The two classes are told apart by the message alone — same status, same code — so
    // the answers the table collected must be two texts and not one.
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen.len(),
        2,
        "the two negative classes must answer two distinct texts, got {seen:?}"
    );
}

/// One row of the accepted table: a source stating exactly one of the two members.
struct AcceptedRow {
    case: &'static str,
    job_id: &'static str,
    source: Value,
}

#[tokio::test]
async fn a_source_naming_exactly_one_member_starts_a_job_whatever_that_member_holds() {
    let harness = Harness::new();

    let rows = vec![
        AcceptedRow {
            case: "a source stating a small body alone",
            job_id: "import-source-body-only",
            source: json!({ "Body": SMALL_BODY }),
        },
        AcceptedRow {
            case: "a source stating a larger body alone",
            job_id: "import-source-larger-body-only",
            source: json!({ "Body": larger_body() }),
        },
        AcceptedRow {
            case: "a source stating an s3:// uri alone",
            job_id: "import-source-s3-uri-only",
            source: json!({ "S3Uri": "s3://a-bundle-bucket/bundle.qs" }),
        },
        AcceptedRow {
            case: "a source stating an https:// uri alone",
            job_id: "import-source-https-uri-only",
            source: json!({
                "S3Uri": "https://a-bundle-bucket.s3.us-west-2.amazonaws.com/bundle.qs",
            }),
        },
    ];

    for row in rows {
        let AcceptedRow {
            case,
            job_id,
            source,
        } = row;
        let (status, body) = start_import(&harness, ACCOUNT, job_id, source).await;
        assert_eq!(
            status, 202,
            "case {case:?}: a source naming one file starts a job, got {status} with {body}"
        );
        assert_eq!(
            body["AssetBundleImportJobId"],
            json!(job_id),
            "case {case:?}: the start reports the job id it was given, got {body}"
        );

        // The job the start recorded is what the read answers from.
        let (status, read) = describe_import(&harness, ACCOUNT, job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the started job to be readable, got {status} with {read}"
        );
        assert_eq!(
            read["AssetBundleImportJobId"],
            json!(job_id),
            "case {case:?}: the read answers about the job that was started, got {read}"
        );
        assert_eq!(
            read["Arn"], body["Arn"],
            "case {case:?}: the read reports the ARN the start minted, got {read}"
        );
    }
}
