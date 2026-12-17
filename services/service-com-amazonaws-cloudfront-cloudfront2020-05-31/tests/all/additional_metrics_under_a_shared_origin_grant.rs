// SPDX-License-Identifier: CC0-1.0

//! The monitoring-subscription gate on the additional `AWS/CloudFront` series, read off TWIN
//! distributions that share ONE private Amazon S3 origin — and one grant that names them
//! together.
//!
//! RULE: **a distribution whose edge serves viewer traffic publishes its DEFAULT
//! per-distribution `AWS/CloudFront` series — dimensioned by its own `DistributionId` beside
//! `Region=Global` — for every answer it served, and publishes the ADDITIONAL series
//! (`CacheHitRate`, `OriginLatency` and the per-status-code rates) for that same traffic if and
//! only if that distribution's own monitoring subscription carries
//! `RealtimeMetricsSubscriptionConfig$RealtimeMetricsSubscriptionStatus` `Enabled` — whatever
//! the origin the traffic was served from, and whatever that origin's grant says about which
//! distributions may read it.**
//!
//! Every sibling suite over these series gives each distribution an origin whose grant is
//! written for distributions in general: the policies in
//! `edge_additional_metrics_over_an_s3_origin` and `additional_metrics_over_a_read_only_s3_origin`
//! carry no `Condition` at all. A client that fronts ONE private bucket with TWO distributions —
//! which is exactly what comparing a subscribed distribution against an unsubscribed control over
//! the same content means — writes the grant AWS's own console offers and SCOPES it, by
//! `aws:SourceArn`, to the distributions that may read the bucket. One statement then has to name
//! SEVERAL distributions, and a condition clause's values are alternatives ("if the condition key
//! value is a list, the condition matches if any of the values match"), so the grant admits the
//! origin request of each twin and of no other distribution. If it admitted only one of them, the
//! control's edge would answer nothing an origin produced and the differential a client is after
//! would compare a served distribution against a refused one instead of against a withheld series.
//!
//! The rows span that: the FORM the one shared grant names the twins by — each twin's ARN listed
//! in one `StringEquals` clause, or one `ArnLike` pattern covering every distribution of the
//! account — crossed with the OPT-IN, a distribution carrying an `Enabled` subscription beside an
//! identical twin carrying none. Each form has a bucket of its own, since a bucket carries one
//! policy, and the twins of one bucket front it under the same cache policy and are driven with
//! the SAME requests, so the only thing that can differ between what two twins report is the
//! opt-in.
//!
//! Every grant here carries `s3:GetObject` and nothing on the bucket itself, the grant AWS's
//! console writes, so a read of a key the bucket does not hold is refused by the origin rather
//! than answered with a not-found ("if you have the `s3:ListBucket` permission on the bucket,
//! Amazon S3 returns an HTTP status code 404 Not Found error. If you don't have the
//! `s3:ListBucket` permission, Amazon S3 returns an HTTP status code 403 Access Denied error",
//! `GetObject`'s own documentation) — which is the status the gated `403ErrorRate` series is a
//! share of.
//!
//! No row states a hit, a sample count or a rate of its own: every expectation is derived from
//! the statuses the edge answered that row's viewer requests with.

use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::edge_metrics;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

// The readers, the viewer harness, the subscription call and the object-store mount the sibling
// suites already own: one definition of a `GetMetricStatistics` read, of the `ListMetrics` filter,
// of what the edge answered one viewer request with, and of the emulator all three services are
// mounted on — so the suites over these series cannot drift apart.
use crate::additional_metrics_gating::{basic_statistics, datapoints, listed};
use crate::additional_metrics_opt_in_boundary::subscribe;
use crate::distribution_lifecycle::{awaited_deployment, call, ACCOUNT_ID, API_VERSION};
use crate::edge_additional_metric_reconciliation::{Outcome, CACHE_ERROR, CACHE_HIT, CACHE_MISS};
use crate::edge_additional_metrics_over_an_s3_origin::{
    given_origin_access_control, mounted, ABSENT_KEY, PRESENT_KEY,
};
use crate::edge_request_metrics::{held, now_secs};

/// The Region the origin buckets are created in, and so the Region an S3 origin's `DomainName`
/// addresses them at.
const REGION: &str = "us-east-1";

/// The service principal an origin access control makes CloudFront's origin request as, and so
/// the principal an origin bucket's policy grants the read to.
const CLOUDFRONT_PRINCIPAL: &str = "cloudfront.amazonaws.com";

/// The AWS-managed cache policy `Managed-CachingOptimized`, whose `DefaultTTL` is a day: a repeat
/// of an identical read under it is answered by the edge cache, which is what a hit rate is a rate
/// of.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The bytes every bucket holds at [`PRESENT_KEY`], so a 200 the edge serves can be shown to
/// carry what the ORIGIN holds rather than a page CloudFront produced.
const PRESENT_BODY: &str = "the object twin distributions share";

/// The `RealtimeMetricsSubscriptionStatus` value that BUYS the additional series. Asserted below
/// to be one of the modelled values, so this suite cannot drive a flag the model does not have.
const ENABLED: &str = "Enabled";

/// The percentile a dashboard watches a latency series at, named as `ExtendedStatistics` spells
/// one: a statistic form a withheld series must answer nothing at either.
const PERCENTILE: &str = "p90";

/// The status the ORIGIN refuses a read of [`ABSENT_KEY`] with under every grant of this suite,
/// per `GetObject`'s documented rule quoted in the module docs, and whose own rate is one of the
/// gated series.
const REFUSED_STATUS: u16 = 403;

/// How close a folded percentage has to be to the share it is a percentage of: both sides are
/// computed in floating point out of the same whole counts, so the slack only absorbs the last bit
/// of a division.
const TOLERANCE: f64 = 1e-9;

/// How the ONE policy of a shared origin bucket names the twin distributions that front it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scoping {
    /// Each twin's own distribution ARN, listed together in one `StringEquals` clause.
    EachTwinListed,
    /// One `ArnLike` pattern covering every distribution of the account.
    EveryDistributionOfTheAccount,
}

impl Scoping {
    /// The bucket the twins of this form front: one bucket per form, since a bucket carries one
    /// policy.
    fn bucket(self) -> &'static str {
        match self {
            Scoping::EachTwinListed => "twins-listed-oac-origin",
            Scoping::EveryDistributionOfTheAccount => "account-wide-oac-origin",
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Scoping::EachTwinListed => "each-twin-listed",
            Scoping::EveryDistributionOfTheAccount => "every-distribution-of-the-account",
        }
    }

    /// The `Condition` clause this form scopes the grant by, written over the ARNs `twins` of the
    /// distributions that front the bucket.
    fn condition(self, twins: &[String]) -> String {
        match self {
            Scoping::EachTwinListed => {
                let listed = twins
                    .iter()
                    .map(|arn| format!("\"{arn}\""))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{{\"StringEquals\":{{\"AWS:SourceArn\":[{listed}]}}}}")
            }
            Scoping::EveryDistributionOfTheAccount => format!(
                "{{\"ArnLike\":{{\"AWS:SourceArn\":\
                 \"arn:aws:cloudfront::{ACCOUNT_ID}:distribution/*\"}}}}"
            ),
        }
    }

    /// The whole policy document: `s3:GetObject` on the bucket's objects and nothing on the
    /// bucket itself, granted to the CloudFront service principal and scoped by this form.
    fn policy(self, twins: &[String]) -> String {
        let bucket = self.bucket();
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\
             \"Sid\":\"AllowCloudFrontServicePrincipal\",\"Effect\":\"Allow\",\
             \"Principal\":{{\"Service\":\"{CLOUDFRONT_PRINCIPAL}\"}},\
             \"Action\":[\"s3:GetObject\"],\
             \"Resource\":[\"arn:aws:s3:::{bucket}/*\"],\
             \"Condition\":{}}}]}}",
            self.condition(twins)
        )
    }
}

/// What one twin reads for its monitoring subscription while its traffic is served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptIn {
    /// It carries one whose `RealtimeMetricsSubscriptionStatus` reads [`ENABLED`].
    Subscribed,
    /// It carries no monitoring subscription at all.
    Unsubscribed,
}

impl OptIn {
    fn slug(self) -> &'static str {
        match self {
            OptIn::Subscribed => "subscribed",
            OptIn::Unsubscribed => "unsubscribed",
        }
    }
}

/// The two twins every shared grant names, which is the whole of what the rows of one form differ
/// in.
const TWINS: [OptIn; 2] = [OptIn::Subscribed, OptIn::Unsubscribed];

/// One twin, as the client that created it knows it.
#[derive(Debug)]
struct Twin {
    opt_in: OptIn,
    case: String,
    id: String,
    arn: String,
    domain: String,
}

/// One viewer request every twin is driven with: the method and the key, the status the ORIGIN
/// (or CloudFront) answers it with, and WHO answers it — which is a statement about the topology
/// the suite built, not about the series.
struct Viewer {
    method: &'static str,
    key: &'static str,
    status: u16,
    /// Whether an ORIGIN produced this answer, which is what an origin latency is measured for.
    from_origin: bool,
    /// Whether this is one of the CACHEABLE requests the hit rate is a rate of, and if so whether
    /// the edge CACHE answered it — `None` for a request that is no cacheable request at all,
    /// which an answer of an error class is.
    cacheable: Option<bool>,
}

/// The burst every twin is driven with: a read the origin bucket answers, three repeats of it
/// (which the edge cache holds, so the hit rate has hits), and two reads of a key the bucket does
/// not hold, which the origin refuses because the grant carries no `s3:ListBucket`.
fn burst() -> [Viewer; 6] {
    let repeat = || Viewer {
        method: "GET",
        key: PRESENT_KEY,
        status: 200,
        from_origin: false,
        cacheable: Some(true),
    };
    let refused = || Viewer {
        method: "GET",
        key: ABSENT_KEY,
        status: REFUSED_STATUS,
        from_origin: true,
        cacheable: None,
    };
    [
        Viewer {
            method: "GET",
            key: PRESENT_KEY,
            status: 200,
            from_origin: true,
            cacheable: Some(false),
        },
        repeat(),
        repeat(),
        repeat(),
        refused(),
        refused(),
    ]
}

/// Create one shared origin bucket and put [`PRESENT_BODY`] at [`PRESENT_KEY`] in it — through
/// Amazon S3's OWN API over the in-process callback, so the object the edge fetches is one a
/// client really put there. The POLICY is stored later, once the twins that front it exist and
/// their ARNs are known.
async fn given_origin_bucket(setup: &MultiServiceRouter, scoping: Scoping) {
    let bucket = scoping.bucket();
    let callback = EmbeddedEmulator::from_router(setup.clone());
    let s3 = service_common::s3_client::s3_client(&callback, REGION);
    s3.create_bucket()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
    s3.put_object()
        .bucket(bucket)
        .key(PRESENT_KEY)
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            PRESENT_BODY.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("putting {bucket}/{PRESENT_KEY} must succeed, got {error:?}"));
}

/// Store the ONE policy of a shared origin bucket, scoped as `scoping` names the twins `twins`.
async fn given_shared_grant(setup: &MultiServiceRouter, scoping: Scoping, twins: &[String]) {
    let bucket = scoping.bucket();
    let document = scoping.policy(twins);
    if scoping == Scoping::EachTwinListed {
        // The form that names each twin really names each of them, so what the twins are driven
        // against is one grant listing both rather than one that happens to cover them.
        for arn in twins {
            assert!(
                document.contains(arn.as_str()),
                "case {:?}: the one grant of {bucket} must name every twin that fronts it, got \
                 {document}",
                scoping.slug()
            );
        }
    }
    let callback = EmbeddedEmulator::from_router(setup.clone());
    let s3 = service_common::s3_client::s3_client(&callback, REGION);
    s3.put_bucket_policy()
        .bucket(bucket)
        .policy(document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the policy of {bucket} must be stored, got {error:?}"));
}

/// The `DistributionConfig` a twin serves through: its form's bucket as an S3 origin under the
/// origin access control `control` and the caching policy a repeat is answered from the cache
/// under, with a default behaviour allowing only the reading methods.
fn config(caller_reference: &str, bucket: &str, control: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>shared-origin-bucket</Id>\
         <DomainName>{bucket}.s3.{REGION}.amazonaws.com</DomainName>\
         <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
         <OriginAccessControlId>{control}</OriginAccessControlId>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>shared-origin-bucket</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <AllowedMethods><Quantity>3</Quantity>\
         <Items><Method>GET</Method><Method>HEAD</Method><Method>OPTIONS</Method></Items>\
         <CachedMethods><Quantity>2</Quantity>\
         <Items><Method>GET</Method><Method>HEAD</Method></Items></CachedMethods>\
         </AllowedMethods>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>additional metrics under a shared origin grant</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    )
}

/// Create one twin and answer what a client knows it by: its id, its ARN — which is what the
/// shared grant names it by — and the `DomainName` its viewers dial.
async fn created(
    setup: &MultiServiceRouter,
    scoping: Scoping,
    opt_in: OptIn,
    control: &str,
) -> Twin {
    let case = format!("{}-{}", scoping.slug(), opt_in.slug());
    let created = call(
        setup,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(&config(
            &format!("shared-origin-grant-metrics-{case}"),
            scoping.bucket(),
            control,
        )),
        None,
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateDistribution, got {}: {}",
        created.status, created.raw
    );
    let read = |member: &str| {
        created
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case:?}: the created distribution reports no {member}"))
            .to_string()
    };
    Twin {
        opt_in,
        id: read("Id"),
        arn: read("ARN"),
        domain: read("DomainName"),
        case,
    }
}

/// Assert that `metric` holds NOTHING for the distribution `id`: no datapoint at the basic
/// statistics, none at the percentile a dashboard reads a latency at, and no series listed at all.
async fn assert_withheld(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    metric: &str,
    at: f64,
) {
    let basic = datapoints(router, case, id, metric, at, basic_statistics()).await;
    assert!(
        basic.is_empty(),
        "case {case:?} ({metric}): a twin carrying no subscription publishes this series in no \
         minute, got {basic:?}"
    );
    let percentile = datapoints(
        router,
        case,
        id,
        metric,
        at,
        Value::String(PERCENTILE.to_string()),
    )
    .await;
    assert!(
        percentile.is_empty(),
        "case {case:?} ({metric}): a withheld series answers no {PERCENTILE} either, got \
         {percentile:?}"
    );
    let series = listed(router, case, id, metric).await;
    assert!(
        series.is_empty(),
        "case {case:?} ({metric}): a series nothing published is listed nowhere, got {series:?}"
    );
}

/// What the edge served one viewer request: the outcome the sibling suites record, beside the
/// body, which is how the ORIGIN's bytes are told from a page CloudFront produced.
struct Served {
    outcome: Outcome,
    body: Vec<u8>,
}

/// One VIEWER request: no AWS credential, addressed at the name the distribution published,
/// exactly as a browser reaches a distribution.
async fn viewed_with_body(
    router: &MultiServiceRouter,
    method: &str,
    domain: &str,
    path: &str,
) -> Served {
    let request = ::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", domain)
        .body(::bytes::Bytes::new())
        .expect("the viewer request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let x_cache = response
        .headers()
        .get("x-cache")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Served {
        outcome: Outcome { status, x_cache },
        body: response.into_body().to_vec(),
    }
}

#[tokio::test]
async fn the_gate_holds_for_twins_one_shared_origin_grant_names_together() {
    // The flag this suite calls the buying one is a value of the modelled enumerated type.
    assert!(
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES.contains(&ENABLED),
        "expected {ENABLED:?} to be one of the modelled values, which are {:?}",
        REALTIME_METRICS_SUBSCRIPTION_STATUS_VALUES
    );

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let setup = mounted(&engine, false);
    let viewers = mounted(&engine, true);

    let forms = [Scoping::EachTwinListed, Scoping::EveryDistributionOfTheAccount];
    let control = given_origin_access_control(&setup, "shared-origin-grant-metrics").await;

    // Each form's twins are created BEFORE its bucket's policy, because the grant names them: a
    // client writing it has the distributions' ARNs in hand.
    let mut shared: Vec<(Scoping, Vec<Twin>)> = Vec::new();
    for scoping in forms {
        given_origin_bucket(&setup, scoping).await;
        let mut twins = Vec::new();
        for opt_in in TWINS {
            twins.push(created(&setup, scoping, opt_in, &control).await);
        }
        let arns: Vec<String> = twins.iter().map(|twin| twin.arn.clone()).collect();
        given_shared_grant(&setup, scoping, &arns).await;
        shared.push((scoping, twins));
    }

    for (scoping, twins) in &shared {
        for twin in twins {
            let case = twin.case.as_str();
            awaited_deployment(&setup, case, &twin.id).await;
            if twin.opt_in == OptIn::Subscribed {
                subscribe(&setup, case, &twin.id, ENABLED).await;
            }

            // Drive the burst, asserting each answer is the one its request describes: the status,
            // the bytes a 200 carries, and the `X-Cache` that says who produced it.
            let at = now_secs();
            let driven = burst();
            let mut statuses: Vec<u16> = Vec::new();
            for request in &driven {
                let answer = viewed_with_body(
                    &viewers,
                    request.method,
                    &twin.domain,
                    &format!("/{}", request.key),
                )
                .await;
                let outcome = answer.outcome;
                assert_eq!(
                    outcome.status, request.status,
                    "case {case:?}: expected the edge to answer {} /{} with {} under the grant \
                     {:?} names it by, got {outcome:?}",
                    request.method,
                    request.key,
                    request.status,
                    scoping.slug()
                );
                assert!(
                    [CACHE_HIT, CACHE_MISS, CACHE_ERROR].contains(&outcome.x_cache.as_str()),
                    "case {case:?}: every answer reports who produced it, got {outcome:?}"
                );
                if request.cacheable == Some(true) {
                    assert!(
                        outcome.served_by_cache(),
                        "case {case:?}: the repeat of a read under this cache policy is answered \
                         by the edge CACHE, got {outcome:?}"
                    );
                } else if request.from_origin && request.status < 400 {
                    assert!(
                        outcome.served_by_origin(),
                        "case {case:?}: the first read of the shared object is answered by the \
                         ORIGIN the grant admits, got {outcome:?}"
                    );
                }
                if outcome.status == 200 {
                    // The bytes the edge served are the ones the shared bucket holds: the grant
                    // really admitted this twin's origin request rather than leaving CloudFront to
                    // produce a page of its own.
                    assert_eq!(
                        answer.body,
                        PRESENT_BODY.as_bytes(),
                        "case {case:?}: a 200 the edge serves carries the bytes the shared ORIGIN \
                         holds, got {:?}",
                        String::from_utf8_lossy(&answer.body)
                    );
                }
                statuses.push(outcome.status);
            }

            // What that traffic says the series must hold, in the terms each series is defined in.
            let answers = statuses.len() as f64;
            let cacheable = driven
                .iter()
                .filter(|request| request.cacheable.is_some())
                .count() as f64;
            let hits = driven
                .iter()
                .filter(|request| request.cacheable == Some(true))
                .count() as f64;
            let origin_answered = driven
                .iter()
                .filter(|request| request.from_origin)
                .count() as f64;
            let client_errors = statuses
                .iter()
                .filter(|status| (400..500).contains(*status))
                .count() as f64;
            let refused = statuses
                .iter()
                .filter(|status| **status == REFUSED_STATUS)
                .count() as f64;

            // The burst really exercised the classes the gated series measure: the shared bucket
            // answered a read, the edge cache answered its repeats, and the absent key was refused
            // by the origin.
            assert!(
                hits > 0.0 && origin_answered > 0.0 && refused > 0.0,
                "case {case:?}: this burst must span a cache hit, an origin answer and a refusal, \
                 got {statuses:?}"
            );

            // The DEFAULT series are published whatever the opt-in reads, and agree with what this
            // twin served.
            let counted = held(&setup, case, &twin.id, edge_metrics::REQUESTS_METRIC, at).await;
            assert_eq!(
                counted.sum, answers,
                "case {case:?}: every answer the edge served is counted once ({answers}), got \
                 {counted:?}"
            );
            let four_xx = held(
                &setup,
                case,
                &twin.id,
                edge_metrics::FOUR_XX_ERROR_RATE_METRIC,
                at,
            )
            .await;
            let expected_four_xx = 100.0 * client_errors / answers;
            assert!(
                (four_xx.average() - expected_four_xx).abs() < TOLERANCE,
                "case {case:?}: the default 4xx rate is the share of this burst answered 4xx \
                 ({expected_four_xx}), got {four_xx:?}"
            );
            for metric in edge_metrics::DISTRIBUTION_METRICS {
                let series = listed(&setup, case, &twin.id, metric).await;
                assert_eq!(
                    series.len(),
                    1,
                    "case {case:?} ({metric}): a default series is listed under this distribution \
                     and the Region it is reported for whatever the opt-in says, got {series:?}"
                );
            }

            // The ADDITIONAL series: nothing at all for the twin carrying no subscription, though
            // the grant names it exactly as it names its subscribed sibling.
            if twin.opt_in == OptIn::Unsubscribed {
                for metric in edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS {
                    assert_withheld(&setup, case, &twin.id, metric, at).await;
                }
                continue;
            }

            // `CacheHitRate`: the share of this twin's CACHEABLE answers the edge cache produced.
            let hit_rate = held(
                &setup,
                case,
                &twin.id,
                edge_metrics::CACHE_HIT_RATE_METRIC,
                at,
            )
            .await;
            assert_eq!(
                hit_rate.samples, cacheable,
                "case {case:?}: the hit rate is observed by the {cacheable} cacheable answers of \
                 these {answers}, got {hit_rate:?}"
            );
            let expected_hit_rate = 100.0 * hits / cacheable;
            assert!(
                (hit_rate.average() - expected_hit_rate).abs() < TOLERANCE,
                "case {case:?}: the edge cache produced {hits} of the {cacheable} cacheable \
                 answers, so the rate is {expected_hit_rate}, got {hit_rate:?}"
            );

            // `OriginLatency`: one measured span per answer the shared ORIGIN produced, in
            // milliseconds, and a percentile over them.
            let latency = held(
                &setup,
                case,
                &twin.id,
                edge_metrics::ORIGIN_LATENCY_METRIC,
                at,
            )
            .await;
            assert_eq!(
                latency.samples, origin_answered,
                "case {case:?}: the shared bucket produced {origin_answered} of these {answers} \
                 answers, so that many spans are published, got {latency:?}"
            );
            assert_eq!(
                latency.units,
                vec![edge_metrics::MILLISECONDS_UNIT.to_string()],
                "case {case:?}: an origin latency is a span of time, got {latency:?}"
            );
            let percentile = datapoints(
                &setup,
                case,
                &twin.id,
                edge_metrics::ORIGIN_LATENCY_METRIC,
                at,
                Value::String(PERCENTILE.to_string()),
            )
            .await;
            assert!(
                !percentile.is_empty(),
                "case {case:?}: the spans the origin answers produced have a {PERCENTILE}, got \
                 {percentile:?}"
            );
            for point in &percentile {
                let measured = point["ExtendedStatistics"][PERCENTILE].as_f64();
                assert!(
                    measured.is_some_and(|span| span >= 0.0 && span.is_finite()),
                    "case {case:?}: expected a measured {PERCENTILE} span, got {point:?}"
                );
            }

            // One series per status code CloudFront reports a rate of its own for, each the share
            // of this twin's answers that carried that status — the refusal the `s3:GetObject`-only
            // grant leaves an absent key among them.
            for (code, metric) in edge_metrics::STATUS_ERROR_RATE_METRICS {
                let answered_with = statuses.iter().filter(|status| **status == code).count() as f64;
                let expected = 100.0 * answered_with / answers;
                let rate = held(&setup, case, &twin.id, metric, at).await;
                assert_eq!(
                    rate.samples, answers,
                    "case {case:?} ({metric}): every answer observes a per-status rate, got \
                     {rate:?}"
                );
                assert!(
                    (rate.average() - expected).abs() < TOLERANCE,
                    "case {case:?} ({metric}): {answered_with} of the {answers} answers carried \
                     {code}, so the rate is {expected}, got {rate:?}"
                );
            }

            // What a client can LIST agrees with what it can read, series by series.
            for metric in edge_metrics::ADDITIONAL_DISTRIBUTION_METRICS {
                let published = datapoints(
                    &setup,
                    case,
                    &twin.id,
                    metric,
                    at,
                    basic_statistics(),
                )
                .await;
                assert!(
                    !published.is_empty(),
                    "case {case:?} ({metric}): an enabled opt-in publishes this series for the \
                     traffic it served, got {published:?}"
                );
                let series = listed(&setup, case, &twin.id, metric).await;
                assert_eq!(
                    series.len(),
                    1,
                    "case {case:?} ({metric}): a published series is listed once, got {series:?}"
                );
            }
        }
    }
}
