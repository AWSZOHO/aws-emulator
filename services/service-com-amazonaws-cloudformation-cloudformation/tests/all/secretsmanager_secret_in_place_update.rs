// SPDX-License-Identifier: CC0-1.0

//! What `UpdateStack` does to an `AWS::SecretsManager::Secret` the stack already has, end to
//! end over the wire each service speaks.
//!
//! RULE under test: **a changed declaration of a resource that exists is applied to THAT
//! resource through the calls the owning service publishes for one that exists, so the stack
//! records `UPDATE_COMPLETE` under the same `PhysicalResourceId` and nothing is replaced.** For
//! a secret those calls are `UpdateSecret` — which carries the description, the encryption key
//! and the value — and that service's own `TagResource`/`UntagResource`, which are the only way
//! the tag set of a secret that exists can be written at all: `CreateSecret`'s own `Tags` list
//! applies to the secret that call creates, and `UpdateSecret` carries no tag whatsoever. So a
//! template that edits only the tags is a no-interruption update: the secret keeps its ARN, its
//! name, its current version and its value, and `DescribeSecret` reports the new set — the
//! three `aws:cloudformation:*` records CloudFormation keeps about the resource among it.
//!
//! Why it matters: the normal way a stack owns a secret is to edit it. A deployment that could
//! not apply the change would fail the resource and roll the stack back, so `cfn deploy` /
//! `cdk deploy` of a new tag or a new description would have no path at all — and the only
//! workaround, replacing the secret, moves the ARN every consumer resolved.
//!
//! The rows differ along what the rule generalises over: WHICH updatable part of the
//! declaration moved and HOW the tag set moves with it — a declared tag's value restated, a tag
//! added beside one left alone, a declared tag removed, the description restated together with
//! a tag, and the secret's VALUE restated together with a tag, which is the one row that stakes
//! a new version. Every row's expected tag set is computed from what it declares plus the stack
//! id `DescribeStacks` reports, never read back out of the answer being checked.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, resource_event_statuses, router, settled_stack,
    xml_text,
};
use crate::stack_owned_secret_teardown::secretsmanager;
use crate::stack_tag_propagation::expected_tags;

/// The logical id every row declares its one secret under, so the resource the stack updates is
/// unambiguous.
const DECLARED: &str = "Secret";

/// The statuses a stack settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The per-resource status the updated secret must record.
const RESOURCE_UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// What the update does to the VERSION the secret's value is held under: only a changed value
/// stakes a new one, because `UpdateSecret` "creates a new version" only for a call that
/// carries `SecretString` or `SecretBinary`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    /// No value changed, so the version the create staked is still the current one.
    Kept,
    /// The declaration states another value, so the update stakes a new version.
    Staked,
}

/// One row: the stack it deploys, the declaration it then states, and what Secrets Manager must
/// report afterwards.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The stack the row deploys, which also names the secret so no two rows collide.
    stack: &'static str,
    /// The `Description` the two declarations state.
    created_description: &'static str,
    updated_description: &'static str,
    /// The `SecretString` the two declarations state.
    created_value: &'static str,
    updated_value: &'static str,
    /// The `Tags` the two declarations ask for.
    created_tags: &'static [(&'static str, &'static str)],
    updated_tags: &'static [(&'static str, &'static str)],
    /// Whether the update stakes a new version of the secret.
    version: Version,
}

const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a Tags-only edit, which changes nothing else about the secret.
        case: "a declared tag's value restated",
        stack: "sm-in-place-tag-restated",
        created_description: "the credential the probe reads",
        updated_description: "the credential the probe reads",
        created_value: "a-plain-text-value",
        updated_value: "a-plain-text-value",
        created_tags: &[("env", "staging")],
        updated_tags: &[("env", "production")],
        version: Version::Kept,
    },
    Row {
        // A tag ADDED beside one the update leaves alone: the key that did not move is not
        // re-written away, and the new one is put.
        case: "a tag added beside one the update leaves alone",
        stack: "sm-in-place-tag-added",
        created_description: "the credential the probe reads",
        updated_description: "the credential the probe reads",
        created_value: "a-plain-text-value",
        updated_value: "a-plain-text-value",
        created_tags: &[("env", "staging")],
        updated_tags: &[("env", "staging"), ("owner", "platform")],
        version: Version::Kept,
    },
    Row {
        // A declared tag REMOVED: a key CloudFormation gave the secret and no longer states is
        // taken off, which is the other direction of the same reconciliation.
        case: "a declared tag removed",
        stack: "sm-in-place-tag-removed",
        created_description: "the credential the probe reads",
        updated_description: "the credential the probe reads",
        created_value: "a-plain-text-value",
        updated_value: "a-plain-text-value",
        created_tags: &[("env", "staging"), ("owner", "platform")],
        updated_tags: &[("env", "staging")],
        version: Version::Kept,
    },
    Row {
        // Another updatable property beside the tags: the description, which `UpdateSecret`
        // carries on the secret that exists.
        case: "the description restated together with a tag",
        stack: "sm-in-place-description",
        created_description: "the credential the probe reads",
        updated_description: "the credential the probe reads, revised",
        created_value: "a-plain-text-value",
        updated_value: "a-plain-text-value",
        created_tags: &[("env", "staging")],
        updated_tags: &[("env", "production")],
        version: Version::Kept,
    },
    Row {
        // The boundary of the version half: a changed VALUE is applied to the same secret too,
        // and that call is the one that stakes a new version — the secret still keeps its ARN.
        case: "the secret's value restated together with a tag",
        stack: "sm-in-place-value",
        created_description: "the credential the probe reads",
        updated_description: "the credential the probe reads",
        created_value: "a-plain-text-value",
        updated_value: "the-rotated-plain-text-value",
        created_tags: &[("env", "staging")],
        updated_tags: &[("env", "production")],
        version: Version::Staked,
    },
];

/// The name the row's secret is created under, which the update does not change — a changed
/// `Name` is create-only and would replace the secret instead.
fn secret_name(row: &Row) -> String {
    format!("{}-secret", row.stack)
}

/// One of the row's two declarations, as the template body a deployment states.
fn template(row: &Row, description: &str, value: &str, tags: &[(&str, &str)]) -> String {
    json!({
        "Resources": {
            DECLARED: {
                "Type": "AWS::SecretsManager::Secret",
                "Properties": {
                    "Name": secret_name(row),
                    "Description": description,
                    "SecretString": value,
                    "Tags": tags
                        .iter()
                        .map(|(key, tag_value)| json!({"Key": key, "Value": tag_value}))
                        .collect::<Vec<Value>>(),
                },
            }
        }
    })
    .to_string()
}

/// `UpdateStack` with a new template body.
async fn update_stack(router: &MultiServiceRouter, stack: &str, body: &str) -> (u16, String) {
    call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await
}

/// The `StackId` this service reports for the stack, which the provenance records carry.
async fn stack_id(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (code, body) = describe_stack(router, stack).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a StackId, got {body}"))
}

/// What AWS Secrets Manager itself reports for `secret_id` — the whole `DescribeSecret` answer
/// and its `Tags` as the map a client reads them as.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    secret_id: &str,
) -> (Value, BTreeMap<String, String>) {
    let (code, answered) =
        secretsmanager(router, "DescribeSecret", &json!({"SecretId": secret_id})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeSecret({secret_id}) must answer 200, got {code} {answered}"
    );
    let held = answered
        .get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let key = tag.get("Key").and_then(Value::as_str)?;
                    Some((
                        key.to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    (answered, held)
}

/// The value AWS Secrets Manager serves for `secret_id` right now, with the id of the version
/// it is held under: what a consumer holding the ARN the stack published reads.
async fn current_value(
    router: &MultiServiceRouter,
    case: &str,
    secret_id: &str,
) -> (String, String) {
    let (code, answered) =
        secretsmanager(router, "GetSecretValue", &json!({"SecretId": secret_id})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetSecretValue({secret_id}) must answer 200, got {code} {answered}"
    );
    let text = |member: &str| {
        answered
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no {member} in {answered}"))
            .to_string()
    };
    (text("SecretString"), text("VersionId"))
}

/// The physical id the stack reports for the declared secret.
async fn physical_id(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    crate::harness::physical_resource_id(router, case, stack, DECLARED).await
}

#[tokio::test]
async fn an_updated_secret_declaration_is_applied_to_the_secret_the_stack_has() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own deployment, not what
        // another row left behind.
        let router = router();
        let name = secret_name(row);

        let (code, body) = create_stack(
            &router,
            row.stack,
            &template(
                row,
                row.created_description,
                row.created_value,
                row.created_tags,
            ),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the declared secret to be created, got {settled}"
        );
        let created_id = physical_id(&router, case, row.stack).await;
        let (_, first_version) = current_value(&router, case, &created_id).await;

        let (code, body) = update_stack(
            &router,
            row.stack,
            &template(
                row,
                row.updated_description,
                row.updated_value,
                row.updated_tags,
            ),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(UPDATE_COMPLETE),
            "case {case:?}: expected the changed declaration to be applied in place, got \
             {settled} after {:?}",
            resource_event_statuses(&router, case, row.stack, DECLARED).await
        );
        let statuses = resource_event_statuses(&router, case, row.stack, DECLARED).await;
        assert!(
            statuses.iter().any(|status| status == RESOURCE_UPDATE_COMPLETE),
            "case {case:?}: expected the resource to record {RESOURCE_UPDATE_COMPLETE}, got \
             {statuses:?}"
        );

        // The resource was not replaced: the handle the stack publishes — and every reference
        // resolved against it — is the one it had.
        let updated_id = physical_id(&router, case, row.stack).await;
        assert_eq!(
            updated_id, created_id,
            "case {case:?}: expected the update to keep the physical id {created_id:?}, got \
             {updated_id:?}"
        );

        // ...and what that service HOLDS is the secret it held, carrying the tag set the
        // declaration now asks for.
        let (answered, held) = described(&router, case, &created_id).await;
        assert_eq!(
            answered.get("ARN").and_then(Value::as_str),
            Some(created_id.as_str()),
            "case {case:?}: expected the secret to keep its ARN, got {answered}"
        );
        assert_eq!(
            answered.get("Name").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: expected the secret to keep its name {name:?}, got {answered}"
        );
        let stack_id = stack_id(&router, case, row.stack).await;
        let expected = expected_tags(&[], row.updated_tags, row.stack, &stack_id, DECLARED);
        assert_eq!(
            held, expected,
            "case {case:?}: expected DescribeSecret to report the declared tag set and \
             CloudFormation's own three records"
        );

        // ...and the value a consumer reads: the one the declaration states, under the version
        // only a changed value stakes anew.
        let (value, version) = current_value(&router, case, &created_id).await;
        assert_eq!(
            value, row.updated_value,
            "case {case:?}: expected the declared value, got {value:?}"
        );
        match row.version {
            Version::Kept => assert_eq!(
                version, first_version,
                "case {case:?}: expected the secret to keep version {first_version:?}, got \
                 {version:?}"
            ),
            Version::Staked => assert_ne!(
                version, first_version,
                "case {case:?}: expected a changed value to stake a new version, got \
                 {version:?}"
            ),
        }
    }
}
