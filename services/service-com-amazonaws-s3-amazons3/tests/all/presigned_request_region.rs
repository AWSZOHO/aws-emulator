// SPDX-License-Identifier: CC0-1.0

//! WHICH Region a request was made in, read off its SigV4 credential scope wherever that
//! scope travelled.
//!
//! RULE: a request's credential scope is
//! `<access key id>/<date>/<region>/<service>/aws4_request`, and it travels in the
//! `Authorization` header of a header-signed request and in the `X-Amz-Credential` query
//! parameter of a query-signed (pre-signed) one — "`X-Amz-Credential`: …
//! `<your-access-key-id>/<date>/<AWS Region>/<AWS service>/aws4_request`" (AWS General
//! Reference, *Authenticating requests: using query parameters*) — so the Region that scope
//! names is the Region the request was made in, whichever of the two presentations carried it,
//! and every per-Region resolution the service makes for that request is made in that Region.
//! A request presenting no scope this emulator can read names no Region, and is read as the one
//! the unspecified location constraint means (`state::DEFAULT_BUCKET_REGION`).
//!
//! The first table pins the reading itself over both presentations and over the ways a scope
//! can name no Region at all. The second drives it end to end on the resolution the Region is
//! most visible in: an SSE-KMS write with no key id of its own is encrypted under this
//! account's Amazon Web Services managed key for Amazon S3, which is a key per Region, so what
//! the write reports — and what every later reader of the object reports — is a key of the
//! Region the request was signed for. Those requests go through a router carrying S3 and KMS on
//! ONE engine ([`super::kms_key_references::router_with_kms`]), so the expected ARN is the one
//! KMS itself reports for that Region's endpoint rather than a string this suite builds.

use serde_json::json;
use service_com_amazonaws_s3_amazons3::state::{request_region, DEFAULT_BUCKET_REGION};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, send_bytes_signed, Answer};
use super::kms_key_references::{described_key_arn_in_region, router_with_kms};
use super::object_and_tagging_roundtrip::text;

/// The access key id every request below presents. Not a credential: this harness turns
/// request authentication off, so nothing here is verified.
const KEY_ID: &str = "emulator-test-key";

/// The scope date every request below carries, and the instant its presigned form says it was
/// signed at.
const SCOPE_DATE: &str = "20260101";

/// The bound header an object's KMS key is reported in
/// (`SSEKMSKeyId: {httpHeader: "x-amz-server-side-encryption-aws-kms-key-id"}`).
const KEY_ID_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The `ServerSideEncryption` value whose key belongs to KMS.
const KMS_ALGORITHM: &str = "aws:kms";

/// The predefined Amazon Web Services alias of this account's managed key for Amazon S3, which
/// an SSE-KMS write naming no key of its own is encrypted under. Such an alias "exists in every
/// account and Region", so the key behind it is a key per Region.
const AWS_MANAGED_KEY_ALIAS: &str = "alias/aws/s3";

/// The bytes every write below carries.
const BODY: &[u8] = b"presigned-upload-payload";

/// The `Authorization` header of a request HEADER-signed for `region`.
fn authorization_in(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={KEY_ID}/{SCOPE_DATE}/{region}/s3/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// The query string of a request QUERY-signed (pre-signed) for `region`: the SigV4 query
/// presentation's own fields, whose credential scope carries its `/` separators
/// percent-encoded the way a presigner writes them.
fn presigned_query_in(region: &str) -> String {
    format!(
        "X-Amz-Algorithm=AWS4-HMAC-SHA256\
         &X-Amz-Credential={KEY_ID}%2F{SCOPE_DATE}%2F{region}%2Fs3%2Faws4_request\
         &X-Amz-Date={SCOPE_DATE}T000000Z\
         &X-Amz-Expires=3600\
         &X-Amz-SignedHeaders=host\
         &X-Amz-Signature=not-verified"
    )
}

/// How a row presents its credential scope — the two presentations SigV4 publishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presentation {
    /// Signed with an `Authorization` header, as an SDK call is.
    Header,
    /// Signed into the query string, as a pre-signed URL is: no `Authorization` header at all.
    QueryPresigned,
}

/// The head of a request addressed to `region`'s endpoint at `path`, presenting its credential
/// scope the way `presentation` says — what the reading under test is handed.
fn request_head(presentation: Presentation, region: &str, path: &str) -> ::http::request::Parts {
    let host = format!("s3.{region}.amazonaws.com");
    let (target, authorization) = match presentation {
        Presentation::Header => (path.to_string(), Some(authorization_in(region))),
        Presentation::QueryPresigned => {
            let separator = if path.contains('?') { '&' } else { '?' };
            (
                format!("{path}{separator}{}", presigned_query_in(region)),
                None,
            )
        }
    };
    let mut builder = ::http::Request::builder()
        .method("PUT")
        .uri(format!("https://{host}{target}"))
        .header("host", host);
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    builder
        .body(())
        .expect("the test request must build")
        .into_parts()
        .0
}

/// A head carrying `authorization` as its `Authorization` header (`None` for one sending none)
/// and `query` as its query string, for the rows that state a scope no presentation of this
/// suite writes.
fn head_presenting(authorization: Option<&str>, query: &str) -> ::http::request::Parts {
    let mut builder = ::http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.amazonaws.com/a-bucket/a-key?{query}"))
        .header("host", "s3.amazonaws.com");
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    builder
        .body(())
        .expect("the test request must build")
        .into_parts()
        .0
}

#[test]
fn the_region_a_request_was_made_in_is_read_wherever_its_credential_scope_travelled() {
    // The rows differ along what the rule generalises over: WHICH presentation carried the
    // scope, WHICH Region it names (three Regions, so nothing is keyed to one value), and the
    // ways a presented scope names no Region at all — a scope missing its `aws4_request`
    // terminator, one whose Region field is empty, one truncated to its key id, a header
    // carrying only whitespace, and a request presenting nothing.
    // (case, the head, the Region it must be read as)
    let rows: Vec<(&str, ::http::request::Parts, String)> = vec![
        (
            "header-signed for the Region the unspecified constraint means",
            request_head(Presentation::Header, "us-east-1", "/a-bucket/a-key"),
            "us-east-1".to_string(),
        ),
        (
            "header-signed for another Region",
            request_head(Presentation::Header, "eu-west-3", "/a-bucket/a-key"),
            "eu-west-3".to_string(),
        ),
        (
            "header-signed for a third Region",
            request_head(Presentation::Header, "ap-southeast-2", "/a-bucket/a-key"),
            "ap-southeast-2".to_string(),
        ),
        (
            "query-presigned for the default Region",
            request_head(Presentation::QueryPresigned, "us-east-1", "/a-bucket/a-key"),
            "us-east-1".to_string(),
        ),
        (
            "query-presigned for another Region",
            request_head(Presentation::QueryPresigned, "eu-west-3", "/a-bucket/a-key"),
            "eu-west-3".to_string(),
        ),
        (
            "query-presigned for a third Region",
            request_head(
                Presentation::QueryPresigned,
                "ap-southeast-2",
                "/a-bucket/a-key",
            ),
            "ap-southeast-2".to_string(),
        ),
        (
            "query-presigned beside another query parameter",
            request_head(
                Presentation::QueryPresigned,
                "sa-east-1",
                "/a-bucket/a-key?versionId=3",
            ),
            "sa-east-1".to_string(),
        ),
        (
            "a presigned scope missing its aws4_request terminator",
            head_presenting(
                None,
                "X-Amz-Credential=AKID%2F20260101%2Feu-west-3%2Fs3%2Fnot_the_terminator",
            ),
            DEFAULT_BUCKET_REGION.to_string(),
        ),
        (
            "a presigned scope whose Region field is empty",
            head_presenting(None, "X-Amz-Credential=AKID%2F20260101%2F%2Fs3%2Faws4_request"),
            DEFAULT_BUCKET_REGION.to_string(),
        ),
        (
            "a presigned scope truncated to its key id",
            head_presenting(None, "X-Amz-Credential=AKID"),
            DEFAULT_BUCKET_REGION.to_string(),
        ),
        (
            "an Authorization header of whitespace alone, beside a presigned scope",
            head_presenting(
                Some("   "),
                "X-Amz-Credential=AKID%2F20260101%2Fap-south-1%2Fs3%2Faws4_request",
            ),
            "ap-south-1".to_string(),
        ),
        (
            "a request presenting no credential at all",
            head_presenting(None, "versionId=3"),
            DEFAULT_BUCKET_REGION.to_string(),
        ),
    ];

    for (case, parts, expected) in rows {
        let actual = request_region(&parts);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the request to be read as made in {expected:?}, got \
             {actual:?}"
        );
    }
}

/// One write of the end-to-end table: the case, how it presents its credential scope, and the
/// Region it is signed for (which is also the Region its bucket is created in).
type WriteRow = (&'static str, Presentation, &'static str);

/// Dispatch one request to `region`'s endpoint, presenting its credential scope the way
/// `presentation` says — the pre-signed form carrying no `Authorization` header at all, which
/// is what a client following an address a service handed it sends.
async fn write_in(
    router: &MultiServiceRouter,
    presentation: Presentation,
    region: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let host = format!("s3.{region}.amazonaws.com");
    match presentation {
        Presentation::Header => {
            send_bytes_signed(
                router,
                &authorization_in(region),
                "PUT",
                &host,
                path,
                headers,
                BODY,
            )
            .await
        }
        Presentation::QueryPresigned => {
            let separator = if path.contains('?') { '&' } else { '?' };
            let target = format!("{path}{separator}{}", presigned_query_in(region));
            let mut builder = ::http::Request::builder()
                .method("PUT")
                .uri(format!("https://{host}{target}"))
                .header("host", &host);
            for (name, value) in headers {
                builder = builder.header(*name, *value);
            }
            let request = builder
                .body(bytes::Bytes::copy_from_slice(BODY))
                .expect("the test request must build");
            let response = router.dispatch(request).await;
            let (parts, body) = response.into_parts();
            Answer {
                status: parts.status.as_u16(),
                headers: parts.headers,
                body,
            }
        }
    }
}

/// `HEAD /<bucket>/<key>` at `region`'s endpoint, header-signed: the reader that reports what
/// the write RECORDED, so a reported key cannot be an echo of the write's own request.
async fn head_object_in(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
    key: &str,
) -> Answer {
    send_bytes_signed(
        router,
        &authorization_in(region),
        "HEAD",
        &format!("s3.{region}.amazonaws.com"),
        &format!("/{bucket}/{key}"),
        &[],
        b"",
    )
    .await
}

#[tokio::test]
async fn an_sse_kms_write_resolves_its_key_in_the_region_its_scope_names() {
    let router = router_with_kms();

    // The rows differ along the presentation that carried the scope and along the Region it
    // names: the two presentations of one Region must resolve the same key, and two Regions
    // must resolve different ones.
    let rows: [WriteRow; 5] = [
        (
            "header-signed in the Region the unspecified constraint means",
            Presentation::Header,
            "us-east-1",
        ),
        (
            "query-presigned in that same Region",
            Presentation::QueryPresigned,
            "us-east-1",
        ),
        (
            "query-presigned in another Region",
            Presentation::QueryPresigned,
            "eu-west-3",
        ),
        (
            "header-signed in that same other Region",
            Presentation::Header,
            "eu-west-3",
        ),
        (
            "query-presigned in a third Region",
            Presentation::QueryPresigned,
            "ap-southeast-2",
        ),
    ];

    let mut reported_per_region: Vec<(&str, String)> = Vec::new();
    for (index, (case, presentation, region)) in rows.iter().enumerate() {
        let bucket = format!("presigned-region-bucket-{index}");
        let constraint = (*region != DEFAULT_BUCKET_REGION).then_some(*region);
        let created = create_bucket(&router, &bucket, constraint, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must be created in {region} first, got {} with body {:?}",
            created.status,
            text(&created)
        );

        let key = "uploads/report.bin";
        let written = write_in(
            &router,
            *presentation,
            region,
            &format!("/{bucket}/{key}"),
            &[("x-amz-server-side-encryption", KMS_ALGORITHM)],
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );

        // The key this Region's endpoint holds behind the predefined alias, as KMS itself
        // reports it: the write is what materialised it, so this is asked afterwards.
        let expected = described_key_arn_in_region(&router, region, AWS_MANAGED_KEY_ALIAS).await;
        // A KMS key ARN is `arn:<partition>:kms:<region>:<account>:key/<key id>`, so the
        // Region it names is its fourth field: the key the Region holds is a key OF that
        // Region.
        let fields: Vec<&str> = expected.split(':').collect();
        assert_eq!(
            fields.get(2..5),
            Some(["kms", *region, engine::emulator_account_id()].as_slice()),
            "case {case:?}: the managed key of {region} must be a KMS key ARN of that Region and \
             this account, got {expected:?}"
        );
        assert_eq!(
            written.header(KEY_ID_HEADER).as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the write to report {expected:?}, got {:?}",
            written.header(KEY_ID_HEADER)
        );

        // And what the object RECORDED, read back through an implemented reader.
        let read = head_object_in(&router, region, &bucket, key).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the object must be read back, got {} with body {:?}",
            read.status,
            text(&read)
        );
        assert_eq!(
            read.header(KEY_ID_HEADER).as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected HeadObject to report {expected:?}, got {:?}",
            read.header(KEY_ID_HEADER)
        );
        reported_per_region.push((region, expected));
    }

    // One key per Region, and the same key for both presentations of one Region: a reading that
    // took every request as the default Region's would report one key for all five rows.
    for (region, key_arn) in &reported_per_region {
        for (other_region, other_arn) in &reported_per_region {
            let must_match = region == other_region;
            assert_eq!(
                key_arn == other_arn,
                must_match,
                "the managed key of {region} and of {other_region} must {} the same key, got \
                 {key_arn:?} and {other_arn:?}",
                if must_match { "be" } else { "not be" }
            );
        }
    }
}

#[tokio::test]
async fn a_presigned_write_is_served_in_its_own_region_whatever_the_default_is() {
    // The narrow case the rule's absence showed: a bucket of another Region, written through a
    // pre-signed address signed for that Region, reports a key of that Region — not of the
    // Region a request presenting no scope would be read as.
    let router = router_with_kms();
    let region = "eu-west-3";
    let bucket = "presigned-eu-west-3-bucket";
    let created = create_bucket(&router, bucket, Some(region), None).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created in {region} first, got {} with body {:?}",
        created.status,
        text(&created)
    );

    let written = write_in(
        &router,
        Presentation::QueryPresigned,
        region,
        &format!("/{bucket}/imports/users.csv"),
        &[("x-amz-server-side-encryption", KMS_ALGORITHM)],
    )
    .await;
    assert_eq!(
        written.status, 200,
        "the pre-signed write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let reported = written.header(KEY_ID_HEADER).unwrap_or_default();
    assert!(
        reported.starts_with(&format!("arn:aws:kms:{region}:")),
        "expected the pre-signed write to report a key of {region}, got {reported:?}"
    );
    // And it is the key KMS holds there, not merely an ARN of the right shape.
    let (status, payload) = super::kms_key_references::kms_in_region(
        &router,
        region,
        "DescribeKey",
        &json!({"KeyId": reported}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the {region} endpoint must hold the key the write reported, got {status} with {payload}"
    );
}
