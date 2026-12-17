// SPDX-License-Identifier: CC0-1.0

//! `targetDeployment` on a network migration definition, end to end over HTTP.
//!
//! The rule this suite pins: an optional member the service keeps no value of its own for is
//! serialized only where a request set it, so a `CreateNetworkMigrationDefinition` that omits
//! `targetDeployment` answers a 201 body with no `targetDeployment` member at all, and so does
//! every later projection of that definition, until an update names one. The member carries no
//! `@default` and the model documents no resolution for its absence
//! (`smithy_query(query="doc",shape="CreateNetworkMigrationDefinitionRequest",member="targetDeployment")`),
//! so there is nothing for the service to substitute.
//!
//! The rows span what the rule generalises over: whether the request names the member, which
//! of the modelled values it names, and what else the request carries beside it — the absence
//! is asserted on the create's own body, on a read, on a partial update that mentions nothing
//! of it, and after an update that sets the member on a definition that carried none.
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
/// none, a read answers the same record, and a partial update that mentions neither keeps it
/// that way.
#[tokio::test]
async fn a_target_deployment_is_reported_only_where_a_request_set_it() {
    for (case, want, extra) in creation_cases() {
        // One emulator per row: the create is `@idempotent` with no token, so two rows whose
        // members agreed would share one record.
        let mgn = Mgn::new();
        let case = &format!("{case} ({want:?})");

        let (status, created) = mgn
            .call(CREATE, &create_request("deployment-target-plan", &extra))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
             {created:?}"
        );
        assert_deployment(case, "the create", &created, want);

        let id = definition_id(&created);
        let (status, fetched) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with \
             {fetched:?}"
        );
        assert_deployment(case, "the read", &fetched, want);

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
        assert_deployment(case, "the partial update", &updated, want);

        let (status, after) = mgn
            .call(GET, &json!({"networkMigrationDefinitionID": id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read after the update expected 200, got {status} with {after:?}"
        );
        assert_deployment(case, "the read after the update", &after, want);
    }
}

/// The other side of the rule: a definition that carries no deployment target gets one from
/// an update that names it — to either modelled value — and reports it from then on.
#[tokio::test]
async fn an_update_sets_a_deployment_target_a_definition_carried_none_of() {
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
