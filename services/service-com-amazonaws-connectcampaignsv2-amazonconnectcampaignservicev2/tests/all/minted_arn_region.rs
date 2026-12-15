// SPDX-License-Identifier: CC0-1.0

//! The Region an ARN this service mints is rooted in, end to end over the wire.
//!
//! The one rule under test: every ARN this service mints is one its OWN ARN-addressed
//! operations can be given back, so the Region field it carries is the region the request
//! was signed for only while that value is a Region the service's modelled ARN grammar
//! admits, and the service's default Region otherwise — a campaign is never born with an
//! ARN its tag plane can never receive.
//!
//! The rows span what a credential-scope Region can differ along: the separator between
//! its fields, its case, how many fields it has, the width of its trailing ordinal, the
//! characters it is composed of, its length either side of the published label bound, and
//! a scope carrying no Region at all. Each row then drives the whole tag plane
//! (`ListTagsForResource`, `TagResource`, `UntagResource`) at the minted ARN, which is
//! the plane the modelled constraint stands in front of, plus `DescribeCampaign` so the
//! ARN is read back from the store that holds it.

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::DEFAULT_REGION;

use super::common::{
    call, describe_campaign, onboard_instance, router, tag_path, untag_path, Harness,
};

/// The published bounds of the ARN shape every tag operation binds its `arn` label to.
///
/// Source: `Arn`'s `@length` 20..500
/// (`smithy_query(query="shape", shape="Arn")`), which is also what
/// `ListTagsForResource`, `TagResource` and `UntagResource` restate for their own `arn`
/// member.
const ARN_LENGTH: std::ops::RangeInclusive<usize> = 20..=500;

/// The credential-scope regions every case runs over, as `(case, signed scope, the
/// Region the service serves that scope in)`.
///
/// The served Region is spelled out per row rather than computed, so the table states
/// the rule instead of restating the code: a scope that is a Region of the grammar
/// `Arn`'s `@pattern` states for the field (`[a-z]{2}-[a-z]+-\d{1,2}`, under the
/// `[a-z0-9-]{1,20}` label bound `service_common::arn::region_label` reads a Region
/// under) is served as itself, and every other scope is served in the default Region.
///
/// Every row signs SOME scope, because the credential scope's fourth field is also what
/// routes a request to this service at all; the default a request carrying no scope falls
/// back to is this same Region.
fn scopes() -> Vec<(&'static str, String, String)> {
    // The longest and the shortest-over-the-bound Region label that still take the
    // pattern's three-field form: `us-` and `-1` are five of the characters, so the
    // middle field fills the rest. The bound itself is
    // `service_common::arn::MAX_REGION_LENGTH`, stated there once.
    let bound = ::service_common::arn::MAX_REGION_LENGTH;
    let at_bound = format!("us-{}-1", "e".repeat(bound - 5));
    let past_bound = format!("us-{}-1", "e".repeat(bound - 4));
    let far_past_bound = format!("us-{}-1", "e".repeat(400));
    let rows: Vec<(&'static str, String, String)> = vec![
        (
            "a region of the partition",
            "us-east-1".to_string(),
            "us-east-1".to_string(),
        ),
        (
            "another continent",
            "ap-southeast-2".to_string(),
            "ap-southeast-2".to_string(),
        ),
        (
            "the two-digit ordinal the pattern admits",
            "us-east-10".to_string(),
            "us-east-10".to_string(),
        ),
        ("the label bound itself", at_bound.clone(), at_bound),
        (
            "one character past the label bound",
            past_bound,
            DEFAULT_REGION.to_string(),
        ),
        (
            "far past the label bound",
            far_past_bound,
            DEFAULT_REGION.to_string(),
        ),
        (
            "underscores for dashes",
            "us_east_1".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "dots for dashes",
            "us.east.1".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "upper case",
            "US-EAST-1".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "a single word naming no geography",
            "local".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            // A `/` in the scope would make it unparseable as a credential scope at all
            // and the request would not route here; a `:` is the authority-breaking
            // character that still reaches a handler.
            "a port separator inside the label",
            "us-east-1:9297".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "an ordinal of three digits",
            "us-east-123".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "only two fields",
            "us-east".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "four fields",
            "us-gov-east-1".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "an ordinal that is a word",
            "us-east-one".to_string(),
            DEFAULT_REGION.to_string(),
        ),
    ];
    rows
}

/// The Region field of `arn` — its fourth colon-separated field, read through the shared
/// ARN parse rather than by counting colons here.
fn arn_region(arn: &str, case: &str) -> String {
    ::service_common::arn::parse(arn)
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} is not a well-formed resource ARN"))
        .region
        .to_string()
}

/// `CreateCampaign` signed for `scope`, carrying one starting tag, asserting it succeeded
/// and handing back the minted `(id, arn)`.
async fn create_tagged_campaign(
    router: &Harness,
    scope: &str,
    instance: &str,
    name: &str,
    case: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        scope,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": name,
            "connectInstanceId": instance,
            // `outboundMode` and `defaultOutboundConfig` are both required by the model.
            "channelSubtypeConfig": {
                "telephony": {
                    "outboundMode": {"agentless": {}},
                    "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
                }
            },
            "tags": {"owner": "x"},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCampaign expected 200, got {status} {body}"
    );
    (
        body["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no minted id: {body}"))
            .to_string(),
        body["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no minted arn: {body}"))
            .to_string(),
    )
}

/// The tags `ListTagsForResource` reports for `arn`, asserting the read succeeded — the
/// read that cannot even reach its handler when the ARN presented to it is outside the
/// `Arn` shape the model binds its label to.
async fn listed_tags(router: &Harness, scope: &str, arn: &str, case: &str) -> Value {
    let (status, body) = call(router, scope, "GET", &tag_path(arn), &Value::Null).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource on {arn:?} expected 200, got {status} {body}"
    );
    body["tags"].clone()
}

/// A campaign is minted with an ARN rooted in a Region the service's own ARN-addressed
/// operations admit, and that whole tag plane serves it.
#[tokio::test]
async fn a_minted_campaign_arn_is_one_its_own_tag_operations_serve() {
    let router = router();
    let instance = "arn-region-instance";

    for (index, (case, scope, served)) in scopes().into_iter().enumerate() {
        // The instance is onboarded in the Region the scope is SERVED in, which is the
        // region the create resolves it in; the step is idempotent, so the rows sharing a
        // served Region pay the onboarding wait once.
        onboard_instance(&router, &served, instance).await;

        // A campaign name identifies a campaign within its Connect instance, so each row
        // mints a campaign of its own.
        let name = format!("arn region {index}");
        let (id, arn) = create_tagged_campaign(&router, &scope, instance, &name, case).await;

        assert_eq!(
            arn_region(&arn, case),
            served,
            "case {case:?}: expected the campaign ARN to be rooted in {served:?}, got {arn:?}"
        );
        assert!(
            ARN_LENGTH.contains(&arn.len()),
            "case {case:?}: expected an ARN within the modelled length {ARN_LENGTH:?}, got \
             {} characters: {arn:?}",
            arn.len()
        );

        // The record holds the ARN the create reported, so the round trip reads back the
        // same text rather than one the response made up.
        let campaign = describe_campaign(&router, &scope, &id, case).await;
        assert_eq!(
            campaign["arn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected DescribeCampaign to project {arn:?}, got {campaign}"
        );

        // The tag plane: the ARN is listed, added to and removed from, through the same
        // scope that minted it.
        assert_eq!(
            listed_tags(&router, &scope, &arn, case).await,
            json!({"owner": "x"}),
            "case {case:?}: expected the create's own tag map to be listed"
        );

        let (status, body) = call(
            &router,
            &scope,
            "POST",
            &tag_path(&arn),
            &json!({"tags": {"team": "y"}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: TagResource on {arn:?} expected 200, got {status} {body}"
        );
        assert_eq!(
            listed_tags(&router, &scope, &arn, case).await,
            json!({"owner": "x", "team": "y"}),
            "case {case:?}: expected the added tag beside the created one"
        );

        let (status, body) = call(
            &router,
            &scope,
            "DELETE",
            &untag_path(&arn, &["team".to_string()]),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UntagResource on {arn:?} expected 200, got {status} {body}"
        );
        assert_eq!(
            listed_tags(&router, &scope, &arn, case).await,
            json!({"owner": "x"}),
            "case {case:?}: expected only the key the removal did not name"
        );
    }
}

/// A request whose credential scope names no Region of the grammar is SERVED in the
/// default Region: its records live there, so the campaign its create minted is reachable
/// through the endpoint the ARN it carries names, by id and by ARN alike.
#[tokio::test]
async fn a_scope_naming_no_region_is_served_in_the_default_region() {
    let router = router();
    let instance = "served-region-instance";
    onboard_instance(&router, DEFAULT_REGION, instance).await;

    // The rows differ along the way the scope misses the grammar, since the rule is
    // about the scope naming no Region at all and not about any one spelling.
    for (index, (case, scope)) in [
        ("underscores for dashes", "us_east_1"),
        ("upper case", "US-EAST-1"),
        ("a single word naming no geography", "local"),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("served region {index}");
        let (id, arn) = create_tagged_campaign(&router, scope, instance, &name, case).await;

        let campaign = describe_campaign(&router, DEFAULT_REGION, &id, case).await;
        assert_eq!(
            campaign["arn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected {DEFAULT_REGION} to describe the campaign {scope:?} created, \
             got {campaign}"
        );
        assert_eq!(
            listed_tags(&router, DEFAULT_REGION, &arn, case).await,
            json!({"owner": "x"}),
            "case {case:?}: expected {DEFAULT_REGION} to serve the tag plane of its own ARN"
        );
    }
}
