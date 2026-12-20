// SPDX-License-Identifier: CC0-1.0

//! `Fn::GetAZs` lists EVERY Availability Zone its Region offers the account — the count
//! included — end to end over the awsQuery wire.
//!
//! The rule under test: **the array a deployment resolves for `Fn::GetAZs` is the Availability
//! Zones Amazon EC2 reports as available in that Region for this account — the same names, the
//! same count, each inside the Region and listed once — so an index the last of those zones
//! stands at resolves rather than selecting nothing.**
//!
//! Why it matters: a template sizes and places what it declares from this list (a subnet per
//! zone, an `Fn::Select` over it, an Auto Scaling group's zones, an `Fn::Length` of it). A list
//! SHORTER than the Region offers spreads a deployment over a subset of the estate the template
//! meant to fill, and a client that compares the resolved list with `DescribeAvailabilityZones`
//! gets two different answers out of one emulator.
//!
//! Nothing here writes a zone name or a zone COUNT down: every expectation is read from Amazon
//! EC2 — the service that owns the zones — over its own wire, through the two reads that are the
//! authority for this list: `DescribeAvailabilityZones` filtered to the Region and to the
//! available state, and the account's own default subnets (`DescribeSubnets` under
//! "default-for-az — Indicates whether this is the default subnet for the Availability Zone").
//!
//! The rows span what the rule generalises over — how many zones a Region offers and how they
//! are named: a Region offering more than the common three, one offering more again, one whose
//! zone letters are not contiguous, and one offering the common three. The deployment's own
//! Region is named through both forms of the argument that names it.
//!
//! The suite that holds the whole catalogue of a Region's zones, foreign Regions included, is
//! `get_azs_region_zone_catalog`; the one that moves the account's default-subnet set under a
//! deployment is `getazs_tracks_the_default_subnet_set`. This one is about the list being WHOLE.
//!
//! The wire harness is the crate's own; Amazon EC2 is mounted beside CloudFormation on this
//! target's router.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, member, router, settled_stack, xml_text, xml_texts};
use crate::stack_lifecycle::output_value;

/// The Regions these rows deploy in: differing zone counts and differing zone letters, so a
/// row cannot pass by answering "three zones named a, b and c".
const REGIONS: &[&str] = &["us-west-2", "us-east-1", "ap-northeast-1", "eu-west-1"];

/// The output keys the template below publishes.
const ZONES: &str = "Zones";
const REGION_ZONES: &str = "RegionZones";
const ZONE_COUNT: &str = "ZoneCount";
const LAST_ZONE: &str = "LastZone";

/// An outputs-only template that reads the zone list four ways: joined, joined again through
/// the Region pseudo parameter, counted, and selected at `last_index`.
///
/// `Fn::Length` is an `AWS::LanguageExtensions` function, so the template declares that
/// transform and every create acknowledges it.
fn template(last_index: usize) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Transform": "AWS::LanguageExtensions",
        "Outputs": {
            ZONES: { "Value": { "Fn::Join": [",", { "Fn::GetAZs": "" }] } },
            REGION_ZONES: {
                "Value": { "Fn::Join": [",", { "Fn::GetAZs": { "Ref": "AWS::Region" } }] },
            },
            ZONE_COUNT: { "Value": { "Fn::Length": { "Fn::GetAZs": "" } } },
            LAST_ZONE: { "Value": { "Fn::Select": [last_index, { "Fn::GetAZs": "" }] } },
        },
    })
    .to_string()
}

/// One `ec2Query` call to Amazon EC2 over the same router, signed for `region` — that service
/// is Regional, so the credential scope is what says which Region is being asked about.
async fn ec2(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    filters: &[(&str, &str)],
) -> (u16, String) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2016-11-15");
    for (key, value) in filters {
        form.append_pair(key, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/ec2/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(form.finish()))
        .expect("a well-formed EC2 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// The zones Amazon EC2 reports as AVAILABLE in `region`, in the order it reports them, read
/// through the two filters that operation publishes for the question ("region-name — The name
/// of the Region for the Availability Zone" and "state — The state of the Availability Zone").
async fn available_zones(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let (status, body) = ec2(
        router,
        region,
        "DescribeAvailabilityZones",
        &[
            ("Filter.1.Name", "region-name"),
            ("Filter.1.Value.1", region),
            ("Filter.2.Name", "state"),
            ("Filter.2.Value.1", "available"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region}: DescribeAvailabilityZones must answer 200, got {status} with {body}"
    );
    let zones = xml_texts(&body, "zoneName");
    assert!(
        !zones.is_empty(),
        "case {region}: expected Amazon EC2 to report the Region's zones, got {body}"
    );
    zones
}

/// The zones of `region` the ACCOUNT holds a default subnet in, in alphabetical order and once
/// each, read through the filter that operation publishes for the question ("default-for-az —
/// Indicates whether this is the default subnet for the Availability Zone").
async fn default_subnet_zones(router: &MultiServiceRouter, region: &str) -> Vec<String> {
    let (status, body) = ec2(
        router,
        region,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region}: DescribeSubnets must answer 200, got {status} with {body}"
    );
    let mut zones = xml_texts(&body, "availabilityZone");
    zones.sort();
    zones.dedup();
    zones
}

/// `zones` sorted and deduplicated: what the ORDER-free comparisons below compare.
fn as_a_set(zones: &[String]) -> Vec<String> {
    let mut set = zones.to_vec();
    set.sort();
    set.dedup();
    set
}

/// RULE: a deployment's `Fn::GetAZs` lists every zone Amazon EC2 offers the account in that
/// Region — the same names, listed once each, and as many of them.
#[tokio::test]
async fn get_azs_lists_every_zone_the_region_offers_the_account() {
    let router = router();

    // What Amazon EC2 itself says about each Region, read BEFORE anything is deployed: the
    // expectations are its answers, not a list this suite keeps.
    let mut expected: Vec<(&str, Vec<String>)> = Vec::new();
    for region in REGIONS {
        expected.push((*region, available_zones(&router, region).await));
    }

    // Every stack is created first and read afterwards: a stack's terminal status is due at an
    // instant, so the rows settle alongside each other rather than one after another.
    for (index, (region, zones)) in expected.iter().enumerate() {
        let stack = format!("getazs-available-{index}");
        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &template(zones.len() - 1)),
                member("Capabilities.member.1", "CAPABILITY_AUTO_EXPAND"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {region}: CreateStack must answer 200, got {code} with {body}"
        );
    }

    for (index, (region, zones)) in expected.iter().enumerate() {
        let case = format!("the {} zones {region} offers", zones.len());
        let stack = format!("getazs-available-{index}");
        let described = settled_stack(&case, &router, region, &stack).await;
        let status = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            status, "CREATE_COMPLETE",
            "case {case}: expected the stack to deploy — a selection at the last zone the \
             Region offers must resolve — got {status:?} with {described}"
        );

        let published = |key: &str| -> String {
            output_value(&described, key).unwrap_or_else(|| {
                panic!("case {case}: expected the output {key} to carry its value, got {described}")
            })
        };
        let listed: Vec<String> = published(ZONES).split(',').map(ToString::to_string).collect();

        // The names, in the order Amazon EC2 reports them...
        assert_eq!(
            &listed, zones,
            "case {case}: expected Fn::GetAZs to list the zones Amazon EC2 reports available, \
             {zones:?}, got {listed:?}"
        );
        // ...each of them once...
        assert_eq!(
            as_a_set(&listed).len(),
            listed.len(),
            "case {case}: expected every zone to be listed once, got {listed:?}"
        );
        // ...each inside the Region the stack deploys in...
        for zone in &listed {
            let letters = zone.strip_prefix(*region).unwrap_or_default();
            assert!(
                !letters.is_empty() && letters.chars().all(|c| c.is_ascii_alphabetic()),
                "case {case}: expected every listed zone to be a zone of {region}, got {zone:?}"
            );
        }
        // ...as many of them as the Region offers, which is what a template sizing itself from
        // the list reads...
        let counted = published(ZONE_COUNT);
        assert_eq!(
            counted,
            zones.len().to_string(),
            "case {case}: expected Fn::Length of the list to be {}, got {counted:?}",
            zones.len()
        );
        // ...with the LAST of them at the last index, so the list is not a shorter prefix of
        // what the Region offers...
        let last = published(LAST_ZONE);
        assert_eq!(
            Some(last.as_str()),
            zones.last().map(String::as_str),
            "case {case}: expected the last index to select {:?}, got {last:?}",
            zones.last()
        );
        // ...and the empty argument and the Region pseudo parameter name the same Region.
        let through_the_pseudo_parameter = published(REGION_ZONES);
        assert_eq!(
            through_the_pseudo_parameter,
            published(ZONES),
            "case {case}: expected Fn::GetAZs \"\" and Fn::GetAZs of the stack's own Region to \
             resolve alike, got {through_the_pseudo_parameter:?}"
        );

        // And the other read this list answers to — the zones the ACCOUNT holds a default
        // subnet in, which is where a client places a zone-bound resource — is the same set, so
        // the two answers one emulator gives for "which zones may I use" agree.
        let held = default_subnet_zones(&router, region).await;
        assert_eq!(
            held,
            as_a_set(zones),
            "case {case}: expected the zones the account holds a default subnet in to be the \
             zones the Region offers, {:?}, got {held:?}",
            as_a_set(zones)
        );
    }
}
