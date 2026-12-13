// SPDX-License-Identifier: CC0-1.0

//! The standard-logging-v2 JOIN, taken over the address the distribution PUBLISHES: a viewer
//! that dials `Distribution$DomainName` is served from the private Amazon S3 origin its origin
//! access control fronts, and every answer it is served appears as one record in EVERY
//! destination the distribution's deliveries name — joined to that answer by the identifier the
//! edge stamped on it.
//!
//! RULE: **for a distribution whose `Status` is `Deployed`, a viewer request dialled at the
//! address it published is answered by the edge with the origin's status, an `X-Amz-Cf-Id` of
//! its own and an `X-Cache` whose first word is that answer's result type and which ends in
//! ` from cloudfront`; and each such answer delivers ONE access-log record, carrying exactly the
//! delivery's `recordFields`, into every destination a delivery of the distribution's
//! `ACCESS_LOGS` pipeline names — whichever kind each destination is — so the record a consumer
//! of one destination reads for one `x-edge-request-id` is the record every other destination
//! holds for it.**
//!
//! The rows span what the rule generalises over: the ANSWER's result class (an answer the origin
//! produced, one the edge cache held for a repeat of the same read under the managed
//! caching-optimized policy, and the origin's own refusal of a key it does not hold under a
//! grant that carries no listing), and the KIND of destination the record lands in (an Amazon S3
//! bucket, read as the gzipped log file a reader of a bucket of vended logs fetches, and a
//! Firehose delivery stream, read through the stream's own Amazon S3 destination).
//!
//! Nothing here states a request id, a status or a result type of its own: every expectation is
//! read off the answer the published address served, and the record is checked against it.
//!
//! The five services on one engine, the Firehose vocabulary and the readers of a destination
//! bucket are [`crate::edge_standard_logging_v2`]'s; the origin access control is
//! [`crate::edge_realtime_logs_over_an_s3_origin`]'s. What is new here is the whole pipeline
//! reached THROUGH the published address over a PRIVATE origin: the sibling fan-out case
//! dispatches its viewer requests at a distribution's own host against an origin this service
//! serves itself, so it says nothing about a client that takes the value the control plane
//! published, composes `https://<it>/<object>` from it, and fetches an object of a bucket only
//! the distribution may read.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::distribution_lifecycle::{
    awaited_deployment, call, is_published_edge_address, published_edge_distribution, API_VERSION,
};
use crate::edge_realtime_logs_over_an_s3_origin::origin_access_control;
use crate::edge_standard_logging_v2::{
    awaited_delivery_stream, awaited_records, created_bucket, emulator_with_delivery_destinations_on,
    fields_of, firehose_call, iam_action, logs, record_of, send, ACCESS_LOGS, FH,
    FIREHOSE_ROLE_POLICY, FIREHOSE_TRUST_POLICY, REGION, S3, S3_HOST,
};

/// The `host:port` this emulator is SERVED at for this suite — the address a client of it
/// reaches it at, and so the address a distribution's edge is published on.
const SERVED_AT: &str = "127.0.0.1:9297";

/// The service principal an origin access control makes CloudFront's origin request as, and so
/// the principal the origin bucket's policy grants the read to.
const CLOUDFRONT_PRINCIPAL: &str = "cloudfront.amazonaws.com";

/// The AWS-managed cache policy `Managed-CachingOptimized`, whose `DefaultTTL` is a day: a
/// repeat of an identical read under it is answered by the edge cache rather than the origin.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The origin bucket, the key it HOLDS and the bytes it holds there, and a key it does not hold.
const ORIGIN_BUCKET: &str = "logging-v2-join-origin";
const PRESENT_KEY: &str = "present.txt";
const PRESENT_BODY: &str = "the object the published address served";
const ABSENT_KEY: &str = "absent-never-written.txt";

/// The two destination buckets: the one an `S3` delivery destination names, and the one the
/// delivery stream an `FH` destination names delivers to itself.
const VENDED_BUCKET: &str = "logging-v2-join-vended";
const STREAM_BUCKET: &str = "logging-v2-join-stream";

/// The delivery stream, the role it delivers under, and the prefix its own Amazon S3
/// destination writes under.
const STREAM: &str = "logging-v2-join-stream";
const STREAM_ROLE: &str = "logging-v2-join-delivery";
const STREAM_PREFIX: &str = "from-the-stream/";

/// The buffering the destination stream ASKS for, in the `(SizeInMBs, IntervalInSeconds)` its
/// hints carry: `IntervalInSeconds` is "the length of time, in seconds, that Firehose buffers
/// incoming data before delivering it", counted from the instant the buffer opened, so the
/// interval a stream asks for is the whole wait its records get. This case has to WAIT that
/// window out before it can read the stream's own destination, so it asks for the shortest one
/// it can wait out — the window itself is not what this suite is about
/// (`core/router/tests/all/cloudfront_access_log_join_survives_a_minutes_long_firehose_window.rs`
/// is), the record that lands once it has passed is.
const STREAM_BUFFER_SIZE_IN_MIB: i64 = 1;
const STREAM_BUFFER_INTERVAL_SECONDS: i64 = 1;

/// The record layout BOTH deliveries carry, so one request's record is the same document in
/// either destination: the identifier the answer handed the viewer, what was asked for, what it
/// was answered, and how the edge classified that answer.
const RECORD_FIELDS: &[&str] = &[
    "x-edge-request-id",
    "cs-uri-stem",
    "sc-status",
    "x-edge-result-type",
];

/// What every `X-Cache` the edge answers a viewer with ends in.
const FROM_CLOUDFRONT: &str = " from cloudfront";

/// One viewer request this suite dials, and the answer class the row drives: the status the
/// origin (or the edge) answers it with, and the result type that answer is classified as.
struct Probe {
    case: &'static str,
    key: &'static str,
    status: u16,
    result_type: &'static str,
}

/// What one answer the published address served carried: its status, the `X-Cache` saying who
/// produced it, and the `X-Amz-Cf-Id` the edge stamped on it.
struct Served {
    status: u16,
    x_cache: String,
    request_id: String,
}

/// One VIEWER request composed from the published `DomainName`, exactly as a client handed that
/// value composes `https://<DomainName>/<object>`: the authority it dials and the path beneath
/// it, carrying no AWS credential — which is what a viewer is.
async fn viewed(
    router: &smithy_server_runtime::MultiServiceRouter,
    domain: &str,
    key: &str,
) -> Served {
    let composed = format!("https://{domain}/{key}");
    let authority = domain.split('/').next().unwrap_or(domain);
    let target = composed
        .strip_prefix(&format!("https://{authority}"))
        .unwrap_or("/")
        .to_string();
    let request = ::http::Request::builder()
        .method("GET")
        .uri(target)
        .header("host", authority)
        .body(::bytes::Bytes::new())
        .expect("the viewer request is well formed");
    let answer = router.dispatch(request).await;
    let header = |name: &str| {
        answer
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    Served {
        status: answer.status().as_u16(),
        x_cache: header("x-cache"),
        request_id: header("x-amz-cf-id"),
    }
}

/// The host a bucket of this Region is addressed at virtual-hosted style, which is what an S3
/// origin's `DomainName` carries.
fn origin_domain(bucket: &str) -> String {
    format!("{bucket}.s3.{REGION}.amazonaws.com")
}

/// Put `body` at `key` in `bucket`, through Amazon S3's own API, so the object the edge fetches
/// is one a client really put there.
async fn put_object(router: &smithy_server_runtime::MultiServiceRouter, key: &str, body: &str) {
    let (status, answered) = send(
        router,
        "s3",
        S3_HOST,
        "PUT",
        &format!("/{ORIGIN_BUCKET}/{key}"),
        &[],
        body.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case putting {ORIGIN_BUCKET}/{key}: expected HTTP 200, got {status} with {}",
        String::from_utf8_lossy(&answered)
    );
}

/// Store `document` as the policy of `bucket`, through Amazon S3's own API: a bucket policy is
/// what decides whether the edge's signed origin request is served, and which refusal an absent
/// key earns.
async fn put_bucket_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    bucket: &str,
    document: &str,
) {
    let (status, answered) = send(
        router,
        "s3",
        S3_HOST,
        "PUT",
        &format!("/{bucket}?policy"),
        &[],
        document.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(
        status,
        204,
        "case the policy of {bucket}: expected HTTP 204, got {status} with {}",
        String::from_utf8_lossy(&answered)
    );
}

/// The origin bucket's policy: `s3:GetObject` on every object of the bucket to the CloudFront
/// service principal, scoped by `AWS:SourceArn` to the one distribution it was written for —
/// the grant AWS's own console writes. It carries NO `s3:ListBucket`, which is what decides the
/// refusal a read of a key the bucket does not hold earns ("if you have the `s3:ListBucket`
/// permission on the bucket, Amazon S3 returns an HTTP status code 404 Not Found error. If you
/// don't have the `s3:ListBucket` permission, Amazon S3 returns an HTTP status code 403 Access
/// Denied error", `GetObject`'s own documentation).
fn origin_grant(distribution_arn: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\
         \"Sid\":\"AllowCloudFrontServicePrincipal\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{CLOUDFRONT_PRINCIPAL}\"}},\
         \"Action\":\"s3:GetObject\",\"Resource\":\"arn:aws:s3:::{ORIGIN_BUCKET}/*\",\
         \"Condition\":{{\"StringEquals\":{{\"AWS:SourceArn\":\"{distribution_arn}\"}}}}}}]}}"
    )
}

/// The destination bucket's policy: the write a vended-log delivery makes into it, granted to
/// the log-delivery service principal — the document AWS publishes for a delivery to an Amazon
/// S3 bucket.
fn log_delivery_grant(bucket: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\
         \"Sid\":\"AWSLogDeliveryWrite\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"delivery.logs.amazonaws.com\"}},\
         \"Action\":\"s3:PutObject\",\"Resource\":\"arn:aws:s3:::{bucket}/*\"}}]}}"
    )
}

/// The `DistributionConfig` under test: the private S3 origin fronted by the origin access
/// control `control`, under the managed caching-optimized policy a repeat read is answered from
/// the cache under, with viewers admitted over HTTP or HTTPS.
fn config_xml(reference: &str, control: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>origin-bucket</Id><DomainName>{}</DomainName>\
         <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
         <OriginAccessControlId>{control}</OriginAccessControlId>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>origin-bucket</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>",
        origin_domain(ORIGIN_BUCKET)
    )
}

/// Create the distribution and answer its `(Id, ARN, DomainName)`.
async fn distribution(
    router: &smithy_server_runtime::MultiServiceRouter,
    reference: &str,
    control: &str,
) -> (String, String, String) {
    let created = call(
        router,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(&config_xml(reference, control)),
        None,
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {reference}: expected HTTP 201 from CreateDistribution, got {} with {}",
        created.status, created.raw
    );
    let read = |member: &str| {
        created
            .root()
            .find_text(member)
            .unwrap_or_else(|| {
                panic!(
                    "case {reference}: the created distribution reports no {member}: {}",
                    created.raw
                )
            })
            .to_string()
    };
    (read("Id"), read("ARN"), read("DomainName"))
}

/// A viewer handed the published `DomainName` is served its distribution's private origin at
/// that address, and each answer it is served lands as one record — the delivery's own fields,
/// and nothing else — in BOTH the destination bucket and the destination delivery stream, each
/// record joined to its answer by the `X-Amz-Cf-Id` the viewer read.
#[tokio::test]
async fn a_viewer_of_the_published_address_is_joined_by_its_request_id_in_every_destination() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_with_delivery_destinations_on(&engine);
    // This emulator is SERVED at an endpoint, which is the address a client of it reaches it
    // at — and so the address this distribution's edge is published on.
    ::emulator_server::EmulatorService::serving_at(&router, &format!("https://{SERVED_AT}"));
    let account = ::engine::emulator_account_id();
    let reference = "logging-v2-join-at-the-edge";

    // The private origin: the bucket and the one object a row asks for. The grant is written
    // once the distribution exists, because it names that distribution.
    created_bucket(&router, ORIGIN_BUCKET).await;
    put_object(&router, PRESENT_KEY, PRESENT_BODY).await;

    // The two destinations: the bucket a delivery writes objects into, and the bucket the
    // delivery stream delivers its own records to, with the role that delivery is made under.
    created_bucket(&router, VENDED_BUCKET).await;
    put_bucket_policy(&router, VENDED_BUCKET, &log_delivery_grant(VENDED_BUCKET)).await;
    created_bucket(&router, STREAM_BUCKET).await;
    iam_action(
        &router,
        "CreateRole",
        &[
            ("RoleName", STREAM_ROLE),
            ("AssumeRolePolicyDocument", FIREHOSE_TRUST_POLICY),
        ],
    )
    .await;
    iam_action(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", STREAM_ROLE),
            ("PolicyName", "deliver-objects"),
            ("PolicyDocument", FIREHOSE_ROLE_POLICY),
        ],
    )
    .await;
    firehose_call(
        &router,
        "CreateDeliveryStream",
        json!({
            "DeliveryStreamName": STREAM,
            "DeliveryStreamType": "DirectPut",
            "ExtendedS3DestinationConfiguration": {
                "RoleARN": format!("arn:aws:iam::{account}:role/{STREAM_ROLE}"),
                "BucketARN": format!("arn:aws:s3:::{STREAM_BUCKET}"),
                "Prefix": STREAM_PREFIX,
                "BufferingHints": {
                    "SizeInMBs": STREAM_BUFFER_SIZE_IN_MIB,
                    "IntervalInSeconds": STREAM_BUFFER_INTERVAL_SECONDS,
                },
            },
        }),
    )
    .await;

    let control = origin_access_control(&router, reference, reference).await;
    let (id, arn, domain) = distribution(&router, reference, &control).await;
    put_bucket_policy(&router, ORIGIN_BUCKET, &origin_grant(&arn)).await;

    // The pipeline: ONE delivery source for the distribution, and one delivery per kind of
    // destination, both carrying the same record layout.
    logs(
        &router,
        "PutDeliverySource",
        json!({
            "name": reference,
            "resourceArn": arn,
            "logType": ACCESS_LOGS,
        }),
    )
    .await;
    let destinations: [(&str, &str, String); 2] = [
        (
            "the destination bucket",
            S3,
            format!("arn:aws:s3:::{VENDED_BUCKET}"),
        ),
        (
            "the destination delivery stream",
            FH,
            format!("arn:aws:firehose:{REGION}:{account}:deliverystream/{STREAM}"),
        ),
    ];
    for (index, (case, destination_type, resource_arn)) in destinations.iter().enumerate() {
        let destination = logs(
            &router,
            "PutDeliveryDestination",
            json!({
                "name": format!("{reference}-{index}"),
                "outputFormat": "json",
                "deliveryDestinationConfiguration": {"destinationResourceArn": resource_arn},
            }),
        )
        .await;
        assert_eq!(
            destination["deliveryDestination"]["deliveryDestinationType"].as_str(),
            Some(*destination_type),
            "case {case}: expected the destination to report {destination_type}, got {destination}"
        );
        let created = logs(
            &router,
            "CreateDelivery",
            json!({
                "deliverySourceName": reference,
                "deliveryDestinationArn": destination["deliveryDestination"]["arn"],
                "recordFields": RECORD_FIELDS,
            }),
        )
        .await;
        assert_eq!(
            created["delivery"]["deliveryDestinationType"].as_str(),
            Some(*destination_type),
            "case {case}: expected the delivery to report {destination_type}, got {created}"
        );
    }

    awaited_deployment(&router, reference, &id).await;
    awaited_delivery_stream(&router, STREAM).await;

    // The published value is the address a client of this emulator reaches this distribution's
    // edge at: the endpoint this emulator is served at, with the distribution named beneath it.
    assert!(
        is_published_edge_address(&domain),
        "expected the published DomainName to be an address a client of this emulator can \
         reach, got {domain:?}"
    );
    assert_eq!(
        published_edge_distribution(&domain),
        Some(id.as_str()),
        "expected the published DomainName to name this distribution beneath the endpoint this \
         emulator is served at, got {domain:?}"
    );
    assert!(
        domain.starts_with(&format!("{SERVED_AT}/")),
        "expected the published DomainName to be served at {SERVED_AT}, got {domain:?}"
    );

    let probes: [Probe; 3] = [
        Probe {
            case: "the first read of a key the origin holds",
            key: PRESENT_KEY,
            status: 200,
            result_type: "Miss",
        },
        Probe {
            case: "a repeat of that read under the managed caching-optimized policy",
            key: PRESENT_KEY,
            status: 200,
            result_type: "Hit",
        },
        Probe {
            case: "a read of a key the origin does not hold, granted no listing",
            key: ABSENT_KEY,
            status: 403,
            result_type: "Error",
        },
    ];

    let mut served: Vec<(&Probe, String)> = Vec::new();
    for probe in &probes {
        let answer = viewed(&router, &domain, probe.key).await;
        assert_eq!(
            answer.status, probe.status,
            "case {}: expected the published address to answer HTTP {}, got {} with {:?}",
            probe.case, probe.status, answer.status, answer.x_cache
        );
        assert!(
            answer.x_cache.ends_with(FROM_CLOUDFRONT),
            "case {}: expected an X-Cache ending in {FROM_CLOUDFRONT:?}, got {:?}",
            probe.case,
            answer.x_cache
        );
        assert_eq!(
            answer.x_cache.split_whitespace().next().unwrap_or_default(),
            probe.result_type,
            "case {}: expected the result type {:?} in the X-Cache, got {:?}",
            probe.case,
            probe.result_type,
            answer.x_cache
        );
        assert!(
            !answer.request_id.is_empty(),
            "case {}: expected the edge to stamp an X-Amz-Cf-Id on the answer, got none",
            probe.case
        );
        assert!(
            served
                .iter()
                .all(|(_probe, earlier)| *earlier != answer.request_id),
            "case {}: expected a request id of its own, got {:?} again",
            probe.case,
            answer.request_id
        );
        served.push((probe, answer.request_id));
    }

    // Both destinations, read the way a consumer of each reads it: one record per answer
    // served, under the delivery's own field layout.
    let layout = format!("AWSLogs/{account}/cloudfront/");
    let in_the_bucket = awaited_records(
        &router,
        "the destination bucket",
        VENDED_BUCKET,
        &layout,
        probes.len(),
    )
    .await;
    let on_the_stream = awaited_records(
        &router,
        "the destination delivery stream",
        STREAM_BUCKET,
        STREAM_PREFIX,
        probes.len(),
    )
    .await;
    for (case, records) in [
        ("the destination bucket", &in_the_bucket),
        ("the destination delivery stream", &on_the_stream),
    ] {
        assert_eq!(
            records.len(),
            probes.len(),
            "case {case}: expected one record per answer served, got {records:?}"
        );
    }

    for (probe, request_id) in &served {
        let case = probe.case;
        let wanted: Vec<String> = RECORD_FIELDS
            .iter()
            .map(|field| (*field).to_string())
            .collect();
        let mut copies: Vec<&Value> = Vec::new();
        for (destination, records) in [
            ("the destination bucket", &in_the_bucket),
            ("the destination delivery stream", &on_the_stream),
        ] {
            let record = record_of(&format!("{case} / {destination}"), records, request_id);
            assert_eq!(
                fields_of(case, record),
                wanted,
                "case {case} / {destination}: expected the delivery's own fields in its own \
                 order, got {record}"
            );
            for (field, expected) in [
                ("cs-uri-stem", format!("/{}", probe.key)),
                ("sc-status", probe.status.to_string()),
                ("x-edge-result-type", probe.result_type.to_string()),
            ] {
                let got = record[field].as_str().unwrap_or_default();
                assert_eq!(
                    got, expected,
                    "case {case} / {destination}: expected {field} {expected:?}, got {got:?} \
                     from {record}"
                );
            }
            copies.push(record);
        }
        assert_eq!(
            copies[0], copies[1],
            "case {case}: expected the record of {request_id:?} to be the same document in both \
             destinations, got {:?} and {:?}",
            copies[0], copies[1]
        );
    }
}
