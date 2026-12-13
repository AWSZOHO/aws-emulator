// SPDX-License-Identifier: CC0-1.0

//! What the generic tagging routes answer for a `ResourceARN` that addresses no taggable
//! resource, end to end over HTTP.
//!
//! The RULE pinned here: a tagging call's `ResourceARN` has to ADDRESS a taggable resource —
//! an ARN of the Amazon Chime family's namespace naming a resource type the family tags, with
//! an id under it, and, when that type is the one this service mints, the ARN a Voice
//! Connector this service holds reports as its own. A value that does not is refused with
//! HTTP 400, `BadRequestException`, `Code` `BadRequest` and the sentence `Invalid resource`,
//! and nothing is listed, stored or removed. One refusal, not two: whether the ARN is of
//! another vendor, of a Chime type no member tags, of this service's type with no id, or of
//! this service's type under an id or a Region this store holds no connector for, it
//! addresses no resource this API can tag.
//!
//! The table spans what the rule generalises over: the resource type the ARN names (the type
//! this service tags, the other type it MINTS but does not tag, a sibling member's taggable
//! type, a type no member tags, a type that merely resembles a taggable one), whether the
//! resource it names exists, which id separator it carries and whether it carries an id at
//! all, which account, Region and partition the ARN names, and values that are no ARN at all
//! while still satisfying the modelled `Arn` pattern. Two rows separate TYPE from existence:
//! the Voice Connector group is CREATED first and its own ARN, read back from its create, is
//! still refused, while a connector's own ARN is served until its delete and refused after
//! it.
//!
//! Every row is driven through all three routes, because the three reach one decision, and
//! the harness is the lifecycle suite's (`crate::voice_connector_lifecycle`), so routing,
//! deserialization, the modelled constraints, the handler and the response envelope are all
//! exercised.

use serde_json::{json, Value};
use service_common::sigv4_sent_bytes::query_encoded;
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The error class a malformed tagging request is answered under
/// (`smithy_query(query="operation", operation="ListTagsForResource,TagResource,UntagResource")`
/// lists `BadRequestException`, `@httpError 400`).
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The `Code` of that refusal: the `BadRequest` value of the model's `ErrorCode` enum
/// (`smithy_query(query="shape", shape="ErrorCode")`).
const BAD_REQUEST_CODE: &str = "BadRequest";

/// The whole sentence a tagging call naming an ARN that addresses no taggable resource is
/// refused with. Fixed text with no variable part, as the family's shared tagging rule words
/// it.
const INVALID_RESOURCE: &str = "Invalid resource";

/// The account and Region a connector's ARN carries here, as this emulator mints them.
const ACCOUNT_SCOPE: &str = "us-east-1:000000000000";

/// One row: what the ARN addresses, the ARN itself, and whether the three routes serve it.
struct Case {
    case: String,
    resource_arn: String,
    served: bool,
}

/// Create a Voice Connector and answer the ARN its create reports.
async fn voice_connector(router: &MultiServiceRouter, name: &str) -> String {
    let created = call(
        router,
        "POST",
        "/voice-connectors",
        Some(json!({ "Name": name, "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {name:?}: expected CreateVoiceConnector to answer 201, got {} {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created.json(name)["VoiceConnector"]["VoiceConnectorArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: the created connector has no ARN"))
        .to_string()
}

/// Create a Voice Connector GROUP and answer the ARN its create reports — a resource of the
/// second type this service mints, and one whose create declares no `Tags` member at all
/// (`smithy_query(query="shape", shape="CreateVoiceConnectorGroupRequest")`), so no tagging
/// call can address it.
async fn voice_connector_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = call(
        router,
        "POST",
        "/voice-connector-groups",
        Some(json!({ "Name": name })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {name:?}: expected CreateVoiceConnectorGroup to answer 201, got {} {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created.json(name)["VoiceConnectorGroup"]["VoiceConnectorGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: the created group has no ARN"))
        .to_string()
}

/// The three tagging routes for `resource_arn`, as `(operation, method, path, body)`.
///
/// The listing carries the ARN in the `arn` query parameter, percent-encoded with the
/// workspace's own query encoder rather than a copy of it; the two writes carry it in the
/// request body.
fn tagging_routes(resource_arn: &str) -> [(&'static str, &'static str, String, Option<Value>); 3] {
    [
        (
            "ListTagsForResource",
            "GET",
            format!("/tags?arn={}", query_encoded(resource_arn)),
            None,
        ),
        (
            "TagResource",
            "POST",
            "/tags?operation=tag-resource".to_string(),
            Some(json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        ),
        (
            "UntagResource",
            "POST",
            "/tags?operation=untag-resource".to_string(),
            Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
        ),
    ]
}

/// Assert that `reply` is the malformed-request refusal, naming the case and the answer.
fn assert_refused(label: &str, operation: &str, reply: &Reply) {
    let case = format!("{label} ({operation})");
    let body = reply.json(&case);
    assert_eq!(
        (
            reply.status,
            reply.error_type.as_deref(),
            body["Code"].as_str(),
            body["Message"].as_str(),
        ),
        (
            400,
            Some(BAD_REQUEST_CLASS),
            Some(BAD_REQUEST_CODE),
            Some(INVALID_RESOURCE),
        ),
        "case {case:?}: expected the malformed-request refusal, got {} {:?} {body}",
        reply.status,
        reply.error_type
    );
    // Every client-error body of this service names the request it answers.
    assert!(
        body["RequestId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected a RequestId member, got {body}"
    );
}

/// Assert that `reply` is the answer the route gives when it is served.
fn assert_served(label: &str, operation: &str, reply: &Reply) {
    let case = format!("{label} ({operation})");
    let served = if operation == "ListTagsForResource" {
        200
    } else {
        204
    };
    assert_eq!(
        reply.status,
        served,
        "case {case:?}: expected the call served with {served}, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
}

#[tokio::test]
async fn a_tagging_call_whose_arn_addresses_no_taggable_resource_is_refused_as_malformed() {
    let router = emulator();
    let connector = voice_connector(&router, "tagged-connector").await;
    let group = voice_connector_group(&router, "untagged-group").await;
    // The id of a connector that exists, so a row can carry a live id under a resource type,
    // a Region, an account or a partition that addresses no connector of this service.
    let connector_id = connector
        .rsplit('/')
        .next()
        .expect("a Voice Connector ARN ends in its id")
        .to_string();

    let mut rows: Vec<Case> = vec![
        Case {
            case: "the ARN of a Voice Connector this store holds".to_string(),
            resource_arn: connector.clone(),
            served: true,
        },
        Case {
            case: "the ARN of a Voice Connector GROUP that EXISTS, a type this service mints \
                   but does not tag"
                .to_string(),
            resource_arn: group,
            served: false,
        },
        Case {
            case: "a Voice Connector group ARN naming no stored group".to_string(),
            resource_arn: format!("arn:aws:chime:{ACCOUNT_SCOPE}:vcg/{connector_id}"),
            served: false,
        },
        Case {
            case: "a Voice Connector ARN this store holds no connector for".to_string(),
            resource_arn: format!("{connector}x"),
            served: false,
        },
        Case {
            case: "a Voice Connector ARN carrying an id in the modelled uuid form that \
                   nothing minted"
                .to_string(),
            resource_arn: format!(
                "arn:aws:chime:{ACCOUNT_SCOPE}:vc/00000000-0000-4000-8000-000000000000"
            ),
            served: false,
        },
        Case {
            case: "a live connector's id under the colon id separator".to_string(),
            resource_arn: format!("arn:aws:chime:{ACCOUNT_SCOPE}:vc:{connector_id}"),
            served: false,
        },
        Case {
            case: "the taggable resource type with no id segment at all".to_string(),
            resource_arn: format!("arn:aws:chime:{ACCOUNT_SCOPE}:vc"),
            served: false,
        },
        Case {
            case: "the taggable resource type with an empty id after the separator".to_string(),
            resource_arn: format!("arn:aws:chime:{ACCOUNT_SCOPE}:vc/"),
            served: false,
        },
    ];

    // A live connector's id under another Region, account or partition: an ARN is minted from
    // the connector's own Region, this account and its id, so none of these names a connector
    // this service holds. The Regions are values `VoiceConnectorAwsRegion` admits
    // (`smithy_query(query="shape", shape="VoiceConnectorAwsRegion")`), so the ARN is one a
    // connector of this service could carry — only not this one.
    for (case, arn) in [
        (
            "a live connector's id in another Region",
            format!("arn:aws:chime:eu-west-1:000000000000:vc/{connector_id}"),
        ),
        (
            "a live connector's id under another account",
            format!("arn:aws:chime:us-east-1:111122223333:vc/{connector_id}"),
        ),
        (
            "a live connector's id in another partition",
            format!("arn:aws-us-gov:chime:{ACCOUNT_SCOPE}:vc/{connector_id}"),
        ),
    ] {
        rows.push(Case {
            case: case.to_string(),
            resource_arn: arn,
            served: false,
        });
    }

    // A sibling family member's taggable resource types: the tags of any Chime resource live
    // in the family's one ARN-keyed directory, and the member serving a tagging call cannot
    // read a sibling's store, so an ARN of a type the family tags whose owner publishes
    // nothing about it is taken at its word here.
    for sibling in [
        "app-instance/ai1",
        "app-instance/ai1/channel/c1",
        "meeting/m1",
        "media-pipeline/mp1",
    ] {
        rows.push(Case {
            case: format!("a sibling member's taggable resource ({sibling})"),
            resource_arn: format!("arn:aws:chime:{ACCOUNT_SCOPE}:{sibling}"),
            served: true,
        });
    }

    // Values the modelled `Arn` pattern admits (`^arn[\/\:\-\_\.a-zA-Z0-9]+$`,
    // `smithy_query(query="shape", shape="Arn")`) that address no taggable resource of this
    // family: a Chime resource type no member tags, a type that merely resembles the taggable
    // one, another vendor's resource, and values carrying no resource at all.
    for (case, arn) in [
        (
            "a mis-spelled Voice Connector type",
            format!("arn:aws:chime:{ACCOUNT_SCOPE}:voice-connector/{connector_id}"),
        ),
        (
            "a resource type that only starts like the taggable one",
            format!("arn:aws:chime:{ACCOUNT_SCOPE}:vcx/{connector_id}"),
        ),
        (
            "a resource type that only ends like the taggable one",
            format!("arn:aws:chime:{ACCOUNT_SCOPE}:xvc/{connector_id}"),
        ),
        (
            "a Chime resource type nothing in the family tags",
            format!("arn:aws:chime:{ACCOUNT_SCOPE}:phone-number/15551230000"),
        ),
        (
            "another vendor's resource ARN",
            "arn:aws:sqs:us-east-1:000000000000:queue/q1".to_string(),
        ),
        (
            "another vendor's ARN of a resource type this family also names",
            "arn:aws:chatbot:us-east-1:000000000000:vc/c1".to_string(),
        ),
        (
            "a family ARN with no resource field",
            format!("arn:aws:chime:{ACCOUNT_SCOPE}"),
        ),
        (
            "a family ARN whose resource field is empty",
            format!("arn:aws:chime:{ACCOUNT_SCOPE}:"),
        ),
        (
            "a value that satisfies the modelled pattern but is no ARN",
            "arn-not-an-arn".to_string(),
        ),
    ] {
        rows.push(Case {
            case: case.to_string(),
            resource_arn: arn,
            served: false,
        });
    }

    for Case {
        case,
        resource_arn,
        served,
    } in rows
    {
        let label = format!("{case} [{resource_arn}]");
        for (operation, method, path, body) in tagging_routes(&resource_arn) {
            let reply = call(&router, method, &path, body).await;
            if served {
                assert_served(&label, operation, &reply);
            } else {
                assert_refused(&label, operation, &reply);
            }
        }
    }

    // The refused calls wrote nothing a later caller sees: the connector the served rows
    // tagged and untagged again reports the tags those rows left it with, and no more.
    let listed = call(
        &router,
        "GET",
        &format!("/tags?arn={}", query_encoded(&connector)),
        None,
    )
    .await;
    let body = listed.json("the connector after the refusals");
    assert_eq!(
        (listed.status, body["Tags"].as_array().map(Vec::len)),
        (200, Some(0)),
        "case the connector after the refusals: expected the tags the served rows left, got \
         {} {body}",
        listed.status
    );
}

#[tokio::test]
async fn a_connectors_own_arn_is_served_until_its_delete_and_refused_after_it() {
    let router = emulator();
    let connector = voice_connector(&router, "deleted-connector").await;
    let connector_id = connector
        .rsplit('/')
        .next()
        .expect("a Voice Connector ARN ends in its id")
        .to_string();

    // While the connector exists its own ARN is served by all three routes.
    for (operation, method, path, body) in tagging_routes(&connector) {
        let reply = call(&router, method, &path, body).await;
        assert_served("a live connector", operation, &reply);
    }

    let deleted = call(
        &router,
        "DELETE",
        &format!("/voice-connectors/{connector_id}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "expected DeleteVoiceConnector to answer 204, got {} {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );

    // The same ARN now addresses no connector, so every route refuses it exactly as it
    // refuses an ARN nothing ever minted.
    for (operation, method, path, body) in tagging_routes(&connector) {
        let reply = call(&router, method, &path, body).await;
        assert_refused("a deleted connector", operation, &reply);
    }
}
