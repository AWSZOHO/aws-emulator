// SPDX-License-Identifier: CC0-1.0

//! `targetDeployment` on a network migration definition, end to end over HTTP.
//!
//! The rule this suite pins: a definition is migrated into either one account or several, so
//! the service maintains a deployment target for EVERY definition — a create that names none
//! leaves the definition maintained as a single-account one
//! (`crate::state::DEFAULT_TARGET_DEPLOYMENT`) — while the CREATE's own response states the
//! member exactly as the request stated it, so a create that named no deployment target
//! answers a 201 body with no `targetDeployment` member at all. Every later projection of the
//! definition — the read, the update's own answer, the read after it — reports the target the
//! definition is maintained under. The member carries no `@default`
//! (`smithy_query(query="shape",shape="TargetDeployment")`: `MULTI_ACCOUNT` |
//! `SINGLE_ACCOUNT`), so both halves are recorded behaviour of the service rather than of the
//! model.
//!
//! The rows span what the rule generalises over: whether the request names the member, which
//! of the modelled values it names, and what else the request carries beside it — asserted on
//! the create's own body, on a read, on a partial update that mentions nothing of it, and
//! after an update that moves a definition to the other deployment target.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the service's state back
//! only through the service's own operations. The harness (`Mgn`, the account constant) is the
//! one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};

/// The modelled `http.uri` of the operations under test, without the leading slash the
/// harness adds
/// (`smithy_query(query="operation",operation="CreateNetworkMigrationDefinition")`).
const CREATE: &str = "network-migration/CreateNetworkMigrationDefinition";
const GET: &str = "network-migration/GetNetworkMigrationDefinition";
const UPDATE: &str = "network-migration/UpdateNetworkMigrationDefinition";

/// The values the model declares for the member
/// (`smithy_query(query="shape",shape="TargetDeployment")`: `MULTI_ACCOUNT` |
/// `SINGLE_ACCOUNT`).
const TARGET_DEPLOYMENT_VALUES: [&str; 2] = ["MULTI_ACCOUNT", "SINGLE_ACCOUNT"];

/// The target a definition no request named one for is maintained under. Written out here
/// rather than imported, so a wrong constant in the implementation cannot make a row pass.
const MAINTAINED_BY_DEFAULT: &str = "SINGLE_ACCOUNT";

/// A create request carrying the required members only, plus `extra` merged over it.
fn create_request(name: &str, extra: &Value) -> Value {
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {"s3Bucket": "migration-artifacts", "s3BucketOwner": EMULATOR_ACCOUNT},
        "targetNetwork": {"topology": "ISOLATED_VPC"},
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        request[member] = value.clone();
    }
    request
}

/// Whether `record` carries a `targetDeployment` member at all, and what it holds — the
/// absence a serialized record reports by leaving the member out, not by a null.
fn reported_deployment(record: &Value) -> Option<String> {
    record
        .as_object()
        .and_then(|members| members.get("targetDeployment"))
        .map(|value| value.to_string())
}

fn definition_id(record: &Value) -> String {
    record["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("no networkMigrationDefinitionID in {record:?}"))
        .to_string()
}

/// Assert that `record` reports the deployment target `want` names, or no member at all
/// where it names none.
fn assert_deployment(case: &str, where_from: &str, record: &Value, want: Option<&str>) {
    let expected = want.map(|named| json!(named).to_string());
    assert_eq!(
        reported_deployment(record),
        expected,
        "case {case:?}: {where_from} must report targetDeployment as {expected:?}, got {:?} in \
         {record:?}",
        reported_deployment(record)
    );
}

/// The class a create spans: the member absent (alone and beside other optional settings),
/// and each modelled value named.
fn creation_cases() -> Vec<(&'static str, Option<&'static str>, Value)> {
    let mut cases: Vec<(&'static str, Option<&'static str>, Value)> = vec![
        ("the request names nothing but the required members", None, json!({})),
        (
            "the request names other optional settings but no deployment target",
            None,
            json!({
                "description": "no deployment target chosen",
                "vpcProvisioningStrategy": "USE_EXISTING",
                "cidrMappings": [{"originalCidr": "10.0.0.0/16", "updatedCidr": "10.8.0.0/16"}],
                "tags": {"env": "dev"},
            }),
        ),
    ];
    for named in TARGET_DEPLOYMENT_VALUES {
        cases.push((
            "the request names a modelled deployment target",
            Some(named),
            json!({"targetDeployment": named}),
        ));
    }
    cases
}

/// The create reports the deployment target the request named and NOTHING where it named
/// none, while every projection of the stored definition — a read, a partial update that
/// mentions neither, and the read after it — reports the target the definition is maintained
/// under.
#[tokio::test]
async fn a_definition_is_maintained_under_a_deployment_target_the_create_only_echoes() {
    for (case, requested, extra) in creation_cases() {
        // One emulator per row: the create is `@idempotent` with no token, so two rows whose
        // members agreed would share one record.
        let mgn = Mgn::new();
        let case = &format!("{case} ({requested:?})");
        // What the definition is maintained under: the target the request named, or the
        // service's own for a request that named none.
        let maintained = requested.unwrap_or(MAINTAINED_BY_DEFAULT);

        let (status, created) = mgn
            .call(CREATE, &create_request("deployment-target-plan", &extra))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
             {created:?}"
        );
        assert_deployment(case, "the create", &created, requested);

        let id = definition_id(&created);
        let (status, fetched) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with \
             {fetched:?}"
        );
        assert_deployment(case, "the read", &fetched, Some(maintained));

        let (status, updated) = mgn
            .call(
                UPDATE,
                &json!({
                    "networkMigrationDefinitionID": id,
                    "description": "an update that names nothing of the deployment target",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateNetworkMigrationDefinition expected 200, got {status} with \
             {updated:?}"
        );
        assert_deployment(case, "the partial update", &updated, Some(maintained));

        let (status, after) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read after the update expected 200, got {status} with {after:?}"
        );
        assert_deployment(case, "the read after the update", &after, Some(maintained));
    }
}

/// The other side of the rule: an update that names a deployment target moves the definition
/// onto it — to either modelled value — and every projection reports it from then on.
#[tokio::test]
async fn an_update_moves_a_definition_onto_the_deployment_target_it_names() {
    for named in TARGET_DEPLOYMENT_VALUES {
        let mgn = Mgn::new();
        let case = &format!("an update naming {named}");

        let (status, created) = mgn
            .call(CREATE, &create_request("unset-deployment-plan", &json!({})))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: the base create expected 201, got {status} with {created:?}"
        );
        assert_deployment(case, "the base create", &created, None);
        let id = definition_id(&created);

        let (status, before) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read before the update expected 200, got {status} with {before:?}"
        );
        assert_deployment(
            case,
            "the read before the update",
            &before,
            Some(MAINTAINED_BY_DEFAULT),
        );

        let (status, updated) = mgn
            .call(
                UPDATE,
                &json!({
                    "networkMigrationDefinitionID": id,
                    "targetDeployment": named,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateNetworkMigrationDefinition expected 200, got {status} with \
             {updated:?}"
        );
        assert_deployment(case, "the update", &updated, Some(named));

        let (status, after) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with \
             {after:?}"
        );
        assert_deployment(case, "the read after the update", &after, Some(named));
    }
}
