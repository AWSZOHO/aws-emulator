// SPDX-License-Identifier: CC0-1.0

//! The ADDRESSES an `AWS::S3::Bucket` publishes, read off the stack that deployed it.
//!
//! The rule under test: every address a stack publishes for a bucket is an address THIS
//! emulator answers on for THAT bucket. `DomainName`, `DualStackDomainName` and
//! `RegionalDomainName` are each "the … DNS name of the specified bucket" and `WebsiteURL` is
//! "the Amazon S3 website endpoint for the specified bucket" — every one of them a value a
//! client DIALS: it feeds it to an SDK as an endpoint, to a CloudFront origin's `DomainName`,
//! or to a plain HTTP client that composes `https://<it>/<key>`. A client on the machine this
//! emulator runs on resolves none of AWS's endpoint hosts, so a published
//! `<bucket>.s3.<Region>.amazonaws.com` is an address every request against it fails to
//! CONNECT to instead of being served — or refused — by Amazon S3.
//!
//! So each case asserts both halves: the FORM of the published value (the endpoint this
//! emulator is reached at, with the bucket addressed beneath it the way that endpoint serves a
//! bucket), and that a request made AT that value really reaches the bucket the stack created —
//! a write and a read back through it, and the refusal an UNSIGNED read of a private bucket
//! earns there, which is what a client reading the published address directly is answered.
//!
//! What the rows span: the endpoint bases this emulator can be reached at (served on no port at
//! all, a loopback address with a port, a bracketed IPv6 address with a port, a named host with
//! a port), each with three bucket names of different shape — a plain one, one carrying dots,
//! and one spelled like Amazon S3's own endpoint label.
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter, UNSERVED_URL_BASE};

use crate::stack_lifecycle::{
    create_stack, describe_stack, output_value, router, wait_for_the_transition, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The emulator bases a published address is read at: the base an emulator embedded in another
/// process reports for itself ([`UNSERVED_URL_BASE`]), and the authority forms a served one is
/// reached at — two loopback addresses, a bracketed IPv6 address, and a name.
///
/// `anonymous_reads_routed` says whether an UNSIGNED request to that authority is handed to a
/// SERVICE at all, which is a property of the FRONT DOOR rather than of the published address:
/// an unsigned request carries no credential scope, so the door resolves its route from the
/// host, and it reads a key out of the first label of a NAMED host and out of the leading
/// bracket of an IPv6 literal. A client dials an emulator at an ADDRESS, which is the form that
/// resolves no key and leaves the claim to the service the path names.
const SERVED_BASES: &[(&str, &str, bool)] = &[
    ("served on no port at all", UNSERVED_URL_BASE, false),
    ("a loopback address with a port", "https://127.0.0.1:9297", true),
    ("another loopback address with a port", "https://127.0.0.2:38251", true),
    ("a bracketed IPv6 address with a port", "https://[::1]:8443", false),
    ("a named host with a port", "https://aws-emulator.test:9297", false),
];

/// The bucket names the rule is read over: a plain name, one carrying dots (which stay inside
/// one path segment's worth of name rather than becoming host labels), and one spelled like
/// Amazon S3's own endpoint label.
const BUCKETS: &[(&str, &str, &str)] = &[
    ("a plain name", "Plain", "published-plain-bucket"),
    ("a name carrying dots", "Dotted", "published.dotted.bucket"),
    ("a name spelled like the endpoint", "Endpoint", "s3-published-bucket"),
];

/// The object each case writes through the published address and reads back: a key under a
/// prefix, so the path beneath the bucket carries a separator of its own.
const KEY: &str = "assets/index.html";

/// The bytes of that object.
const BODY: &[u8] = b"<!doctype html><title>published</title>";

/// The status Amazon S3 answers a caller its bucket grants nothing to, and the code it words
/// that refusal with — what an UNSIGNED read of a private bucket earns at the published address.
const ANONYMOUS_READ_STATUS: u16 = 403;
const ANONYMOUS_READ_CODE: &str = "AccessDenied";

/// The reserved path Amazon S3 serves a bucket's STATIC-WEBSITE surface at on this emulator's own
/// endpoint — the one that service publishes for it
/// (`service::website_endpoint::website_plane_prefix`), read from that crate rather than spelled
/// again here.
fn website_path(bucket: &str) -> String {
    ::service_com_amazonaws_s3_amazons3::service::website_endpoint::website_plane_prefix(bucket)
}

/// The emulator served at `base`, which is what `ctx.endpoint()` answers and so what an address
/// a handler PUBLISHES is built from.
fn router_served_at(base: &str) -> MultiServiceRouter {
    let mut router = router();
    router.set_url_base(
        EndpointUrl::parse(base).unwrap_or_else(|| panic!("{base:?} is a usable emulator base")),
    );
    router
}

/// The `host[:port]` of `base` — the authority every address published on that base carries.
fn authority_of(base: &str) -> String {
    ::service_common::data_plane_addressing::url_authority(base)
        .trim_end_matches('/')
        .to_string()
}

/// One answer of a request made AT a published address.
struct Answered {
    status: u16,
    body: String,
}

/// Drive one request at the published address `address` (an `authority/<bucket>` value, with
/// `path` appended beneath it), signed for `s3` when `signed` — which is how a client that was
/// handed the address reaches it.
async fn at_published_address(
    router: &MultiServiceRouter,
    method: &str,
    address: &str,
    path: &str,
    body: &[u8],
    signed: bool,
) -> Answered {
    let authority = address.split('/').next().unwrap_or(address).to_string();
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{address}{path}"))
        .header("host", &authority);
    if signed {
        request = request.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        );
    }
    let request = request
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request at the published address");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(&response.into_body()).to_string(),
    }
}

/// The template one case deploys: every bucket of [`BUCKETS`], with each of its four published
/// addresses read back as an output.
fn template() -> String {
    let mut template = String::from("Resources:\n");
    for (_case, logical_id, bucket) in BUCKETS {
        template.push_str(&format!(
            "  {logical_id}:\n    Type: AWS::S3::Bucket\n    Properties:\n      \
             BucketName: {bucket}\n"
        ));
    }
    template.push_str("Outputs:\n");
    for (_case, logical_id, _bucket) in BUCKETS {
        for attribute in ["DomainName", "DualStackDomainName", "RegionalDomainName", "WebsiteURL"] {
            template.push_str(&format!(
                "  {logical_id}{attribute}:\n    Value: !GetAtt {logical_id}.{attribute}\n"
            ));
        }
    }
    template
}

#[tokio::test]
async fn a_buckets_published_addresses_are_ones_this_emulator_serves_it_at() {
    for (base_case, base, anonymous_reads_routed) in SERVED_BASES {
        let router = router_served_at(base);
        let authority = authority_of(base);
        let stack_name = "published-bucket-addresses";

        let (status_code, created) = create_stack(&router, stack_name, &template(), &[]).await;
        assert_eq!(
            status_code, 200,
            "case {base_case:?}: CreateStack must answer 200, got {status_code} {created}"
        );
        wait_for_the_transition().await;

        let (status_code, described) = describe_stack(&router, stack_name).await;
        assert_eq!(
            status_code, 200,
            "case {base_case:?}: DescribeStacks must answer 200, got {status_code} {described}"
        );
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {base_case:?}: the stack must reach CREATE_COMPLETE, got {described}"
        );

        for (bucket_case, logical_id, bucket) in BUCKETS {
            let case = format!("{base_case} / {bucket_case}");
            // The three DNS-name attributes each publish the address this emulator serves the
            // bucket's REST surface at: its own endpoint, with the bucket as the first path
            // segment beneath it.
            let expected = format!("{authority}/{bucket}");
            for attribute in ["DomainName", "DualStackDomainName", "RegionalDomainName"] {
                let published = output_value(&described, &format!("{logical_id}{attribute}"));
                assert_eq!(
                    published.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: output {attribute} must publish the address this emulator \
                     serves the bucket at, expected {expected:?}, got {published:?}"
                );
            }
            // And the website attribute publishes the address of the OTHER surface, the one
            // Amazon S3 serves a bucket's static website at on this emulator's own endpoint.
            let expected_site = format!("https://{authority}{}", website_path(bucket));
            let published_site = output_value(&described, &format!("{logical_id}WebsiteURL"));
            assert_eq!(
                published_site.as_deref(),
                Some(expected_site.as_str()),
                "case {case:?}: output WebsiteURL must publish the address this emulator serves \
                 the bucket's website surface at, expected {expected_site:?}, got \
                 {published_site:?}"
            );

            // The whole of the rule: a client handed the published address reaches the bucket
            // the stack created there — it writes an object through it and reads it back.
            let written =
                at_published_address(&router, "PUT", &expected, &format!("/{KEY}"), BODY, true)
                    .await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: a write at the published address {expected:?} must answer 200, \
                 got {} {}",
                written.status, written.body
            );
            let read =
                at_published_address(&router, "GET", &expected, &format!("/{KEY}"), b"", true)
                    .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: a read at the published address {expected:?} must answer 200, \
                 got {} {}",
                read.status, read.body
            );
            assert_eq!(
                read.body.as_bytes(),
                BODY,
                "case {case:?}: the object written through {expected:?} must read back, got {:?}",
                read.body
            );

            // And an UNSIGNED read of that private bucket is REFUSED there rather than failing
            // to connect: the address answers, and what it answers is Amazon S3's own refusal.
            // Asked on the bases whose authority the front door resolves no route key out of,
            // for the reason [`SERVED_BASES`] gives.
            if !anonymous_reads_routed {
                continue;
            }
            let anonymous =
                at_published_address(&router, "GET", &expected, &format!("/{KEY}"), b"", false)
                    .await;
            assert_eq!(
                anonymous.status, ANONYMOUS_READ_STATUS,
                "case {case:?}: an unsigned read at {expected:?} must answer \
                 {ANONYMOUS_READ_STATUS}, got {} {}",
                anonymous.status, anonymous.body
            );
            assert!(
                anonymous.body.contains(ANONYMOUS_READ_CODE),
                "case {case:?}: an unsigned read at {expected:?} must be refused \
                 {ANONYMOUS_READ_CODE}, got {}",
                anonymous.body
            );
        }
    }
}
