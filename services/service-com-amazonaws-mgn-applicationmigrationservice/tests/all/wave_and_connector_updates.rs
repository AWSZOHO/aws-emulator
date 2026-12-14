// SPDX-License-Identifier: CC0-1.0

//! What a wave or connector MUTATION writes is what every later read of that resource
//! reports, and what a delete removes no later read reports at all.
//!
//! The rules under test:
//!
//! * `UpdateWave` writes the members the request carries into the wave's stored record,
//!   so `ListWaves` and `ArchiveWave` — every reader of the same record — report the
//!   updated name and description; an absent member leaves the stored value alone, and a
//!   request carrying none leaves the record, its `lastModifiedDateTime` included,
//!   exactly as it was.
//! * `UpdateWave` is refused, with nothing written, for a `waveID` the account holds no
//!   record of (`ResourceNotFoundException`), for a rename onto a name another of the
//!   account's waves carries and for an edit to an archived wave (`ConflictException`).
//! * `UpdateConnector` writes the members the request carries into the connector's
//!   stored record, so `ListConnectors` reports them.
//! * `DeleteConnector` removes the record and answers 204 with no body, so
//!   `ListConnectors` no longer reports it and the same id again is the modelled
//!   `ResourceNotFoundException`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives, and reads the
//! service's state back through its own operations.
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};

/// A `waveID` in the modelled `^wave-[0-9a-zA-Z]{17}$` shape that no create mints here,
/// for the rule about an id the account holds no record of.
const UNKNOWN_WAVE_ID: &str = "wave-zzzzzzzzzzzzzzzzz";

/// A `connectorID` in the modelled `^connector-[0-9a-zA-Z]{17}$` shape that no create
/// mints here, for the same rule about a connector.
const UNKNOWN_CONNECTOR_ID: &str = "connector-zzzzzzzzzzzzzzzzz";

fn member(body: &Value, name: &str) -> String {
    body[name].as_str().unwrap_or("<absent>").to_string()
}

/// The class an `UpdateWave` request spans: which members it carries (name only,
/// description only, both, neither) and how far each one goes inside the modelled
/// `WaveName` (1..256) and `WaveDescription` (0..600) constraints, plus a request that
/// names the caller's own account explicitly. The recorded
/// `UpdateWave(name=…, description='second planning wave')` is one row.
///
/// Each row is the update's members; what the wave must then report is computed from
/// them and the create, so a row that carries no member states that nothing moved.
fn wave_update_cases() -> Vec<(&'static str, Value)> {
    vec![
        ("name only", json!({"name": "renamed-wave"})),
        (
            "description only",
            json!({"description": "second planning wave"}),
        ),
        (
            "name and description together",
            json!({"name": "second-wave", "description": "second planning wave"}),
        ),
        (
            "description cleared to the empty string — the modelled minimum length",
            json!({"description": ""}),
        ),
        (
            "single-character name",
            json!({"name": "a", "description": "one"}),
        ),
        (
            "256-character name and 600-character description — the modelled maxima",
            json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
        ),
        (
            "interior spaces and punctuation in the name",
            json!({"name": "SAP ERP  prod (wave 2)"}),
        ),
        (
            "explicit accountID — the caller's own account",
            json!({"name": "explicit-account-rename", "accountID": EMULATOR_ACCOUNT}),
        ),
        ("no member beyond the waveID", json!({})),
    ]
}

/// Every member an update carries is written into the wave's record, so the update's own
/// answer, `ListWaves` and `ArchiveWave` all report it; a member the request omits keeps
/// the value the create stored.
#[tokio::test]
async fn an_updated_wave_is_served_from_state_by_every_later_read() {
    for (case, update) in wave_update_cases() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let create = json!({
            "name": "first-wave",
            "description": "first planning wave",
            "tags": {"env": "dev"},
        });
        let (status, created) = mgn.call("CreateWave", &create).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateWave expected 201, got {status} with {created:?}"
        );
        let wave_id = member(&created, "waveID");

        // What the wave must report once the update has been applied: the member the
        // request carried, or the created value for one it did not.
        let expected_name = update
            .get("name")
            .cloned()
            .unwrap_or_else(|| created["name"].clone());
        let expected_description = update
            .get("description")
            .cloned()
            .unwrap_or_else(|| created["description"].clone());
        let changed = update.get("name").is_some() || update.get("description").is_some();

        let mut request = update.clone();
        request["waveID"] = json!(wave_id);
        let (status, updated) = mgn.call("UpdateWave", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateWave expected 200, got {status} with {updated:?}"
        );
        assert_eq!(
            updated["name"], expected_name,
            "case {case:?}: the update must answer the stored name, got {:?}",
            updated["name"]
        );
        assert_eq!(
            updated["description"], expected_description,
            "case {case:?}: the update must answer the stored description, got {:?}",
            updated["description"]
        );
        for untouched in ["waveID", "arn", "creationDateTime", "tags"] {
            assert_eq!(
                updated.get(untouched).cloned(),
                created.get(untouched).cloned(),
                "case {case:?}: {untouched} must be what the create stored, got {:?}",
                updated[untouched]
            );
        }
        if changed {
            assert_ne!(
                updated["lastModifiedDateTime"], created["lastModifiedDateTime"],
                "case {case:?}: a wave an update changed records when it was modified, got {:?}",
                updated["lastModifiedDateTime"]
            );
        } else {
            assert_eq!(
                updated["lastModifiedDateTime"], created["lastModifiedDateTime"],
                "case {case:?}: an update that carries no member must not move \
                 lastModifiedDateTime, got {:?}",
                updated["lastModifiedDateTime"]
            );
        }

        // The listing serves the SAME record: the update went into state, not only into
        // its own answer.
        let (status, listed) = mgn.call("ListWaves", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListWaves expected 200, got {status} with {listed:?}"
        );
        assert_eq!(
            listed["items"].as_array().map(Vec::as_slice),
            Some([updated.clone()].as_slice()),
            "case {case:?}: ListWaves must report the updated wave unchanged, got {listed:?}"
        );

        // And so does the single-resource read, so a fix in the list projection alone
        // would not satisfy this.
        let (status, archived) = mgn
            .call("ArchiveWave", &json!({"waveID": wave_id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ArchiveWave expected 200, got {status} with {archived:?}"
        );
        assert_eq!(
            (
                archived["name"].clone(),
                archived["description"].clone()
            ),
            (expected_name.clone(), expected_description.clone()),
            "case {case:?}: the archive response must report the updated name and description, \
             got {archived:?}"
        );
    }
}

/// An update the store refuses writes NOTHING: an id the account holds no record of, a
/// rename onto a name another wave carries, and an edit to an archived wave are each
/// refused with the wave left exactly as it was — while a "rename" onto the wave's own
/// name is no conflict at all.
#[tokio::test]
async fn a_refused_wave_update_leaves_the_record_as_it_was() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let (_, first) = mgn
        .call(
            "CreateWave",
            &json!({"name": "first-wave", "description": "first planning wave"}),
        )
        .await;
    let (_, second) = mgn
        .call("CreateWave", &json!({"name": "second-wave"}))
        .await;
    let first_id = member(&first, "waveID");
    let second_id = member(&second, "waveID");

    // An id in the modelled shape that names no wave of this account.
    let (status, missing) = mgn
        .call(
            "UpdateWave",
            &json!({"waveID": UNKNOWN_WAVE_ID, "name": "ghost-wave"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&missing)),
        (404, "ResourceNotFoundException"),
        "an unknown waveID must be 404 ResourceNotFoundException, got {status} with {missing:?}"
    );
    assert_eq!(
        missing["message"].as_str(),
        Some(format!("Wave with Id: '{UNKNOWN_WAVE_ID}' was not found").as_str()),
        "the refusal names the kind and the requested id, got {:?}",
        missing["message"]
    );

    // A rename onto the name the OTHER wave carries conflicts with that wave.
    let (status, taken) = mgn
        .call(
            "UpdateWave",
            &json!({"waveID": first_id, "name": "second-wave"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&taken)),
        (409, "ConflictException"),
        "a rename onto a taken name must be 409 ConflictException, got {status} with {taken:?}"
    );
    assert_eq!(
        taken["resourceId"].as_str(),
        Some(second_id.as_str()),
        "the refusal names the wave already holding the name, got {taken:?}"
    );
    let (_, listed) = mgn
        .call("ListWaves", &json!({"filters": {"waveIDs": [first_id]}}))
        .await;
    assert_eq!(
        listed["items"][0]["name"], first["name"],
        "a refused rename must leave the stored name alone, got {listed:?}"
    );

    // Its OWN name is not another wave's, so this is a servable update.
    let (status, same_name) = mgn
        .call(
            "UpdateWave",
            &json!({"waveID": first_id, "name": "first-wave"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "a wave keeping its own name expected 200, got {status} with {same_name:?}"
    );

    // An archived wave is not modifiable.
    let (status, _) = mgn.call("ArchiveWave", &json!({"waveID": first_id})).await;
    assert_eq!(status, 200, "ArchiveWave expected 200, got {status}");
    let (status, frozen) = mgn
        .call(
            "UpdateWave",
            &json!({"waveID": first_id, "description": "after archival"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&frozen)),
        (409, "ConflictException"),
        "an edit to an archived wave must be 409 ConflictException, got {status} with {frozen:?}"
    );
    let (_, after) = mgn
        .call("ListWaves", &json!({"filters": {"waveIDs": [first_id]}}))
        .await;
    assert_eq!(
        after["items"][0]["description"], first["description"],
        "a refused edit must leave the stored description alone, got {after:?}"
    );
}

/// The class an `UpdateConnector` request spans: which members it carries (name only,
/// command config only, both, neither) and the shapes a `ConnectorName`
/// (`^[A-Za-z0-9_-]+$`, 1..256) and a `ConnectorSsmCommandConfig` take. The recorded
/// `UpdateConnector(name=…)` is one row.
fn connector_update_cases() -> Vec<(&'static str, Value)> {
    vec![
        ("name only", json!({"name": "renamed-connector"})),
        (
            "single-character name",
            json!({"name": "a"}),
        ),
        (
            "256-character name — the modelled maximum",
            json!({"name": "n".repeat(256)}),
        ),
        (
            "command config only, both outputs on with destinations",
            json!({"ssmCommandConfig": {
                "s3OutputEnabled": true,
                "outputS3BucketName": "migration-logs",
                "cloudWatchOutputEnabled": true,
                "cloudWatchLogGroupName": "/mgn/connector",
            }}),
        ),
        (
            "name and a command config with neither output",
            json!({
                "name": "connector_2",
                "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false},
            }),
        ),
        ("no member beyond the connectorID", json!({})),
    ]
}

/// Every member an update carries is written into the connector's record, so the
/// update's own answer and `ListConnectors` report it; a member the request omits keeps
/// the value the create stored.
#[tokio::test]
async fn an_updated_connector_is_served_from_state_by_every_later_read() {
    for (case, update) in connector_update_cases() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let create = json!({
            "name": "first-connector",
            "ssmInstanceID": "i-0123456789abcdefg",
            "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": true},
            "tags": {"env": "dev"},
        });
        let (status, created) = mgn.call("CreateConnector", &create).await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateConnector expected 201, got {status} with {created:?}"
        );
        let connector_id = member(&created, "connectorID");

        let expected_name = update
            .get("name")
            .cloned()
            .unwrap_or_else(|| created["name"].clone());
        let expected_config = update
            .get("ssmCommandConfig")
            .cloned()
            .unwrap_or_else(|| created["ssmCommandConfig"].clone());

        let mut request = update.clone();
        request["connectorID"] = json!(connector_id);
        let (status, updated) = mgn.call("UpdateConnector", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateConnector expected 200, got {status} with {updated:?}"
        );
        assert_eq!(
            updated["name"], expected_name,
            "case {case:?}: the update must answer the stored name, got {:?}",
            updated["name"]
        );
        assert_eq!(
            updated["ssmCommandConfig"], expected_config,
            "case {case:?}: the update must answer the stored command config, got {:?}",
            updated["ssmCommandConfig"]
        );
        for untouched in ["connectorID", "arn", "ssmInstanceID", "tags"] {
            assert_eq!(
                updated.get(untouched).cloned(),
                created.get(untouched).cloned(),
                "case {case:?}: {untouched} must be what the create stored, got {:?}",
                updated[untouched]
            );
        }

        let (status, listed) = mgn.call("ListConnectors", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListConnectors expected 200, got {status} with {listed:?}"
        );
        assert_eq!(
            listed["items"].as_array().map(Vec::as_slice),
            Some([updated.clone()].as_slice()),
            "case {case:?}: ListConnectors must report the updated connector unchanged, got \
             {listed:?}"
        );
    }

    // An id in the modelled shape that names no connector of this account.
    let mgn = Mgn::new();
    mgn.initialize().await;
    let (status, missing) = mgn
        .call(
            "UpdateConnector",
            &json!({"connectorID": UNKNOWN_CONNECTOR_ID, "name": "ghost"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&missing)),
        (404, "ResourceNotFoundException"),
        "an unknown connectorID must be 404 ResourceNotFoundException, got {status} with \
         {missing:?}"
    );
    assert_eq!(
        missing["message"].as_str(),
        Some(format!("Connector with Id: '{UNKNOWN_CONNECTOR_ID}' was not found").as_str()),
        "the refusal names the kind and the requested id, got {:?}",
        missing["message"]
    );
}

/// A deleted connector is gone from state: the delete answers 204 with no body,
/// `ListConnectors` reports only the connectors that remain, the same id again is the
/// modelled not-found, and the name and SSM instance the removed record held are free
/// for a new connector.
#[tokio::test]
async fn a_deleted_connector_is_gone_from_every_later_read() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // Two connectors, so the delete is shown to remove ONE record rather than clearing
    // the account's connectors.
    let connectors = [
        ("doomed-connector", "i-0123456789abcdefg"),
        ("surviving_connector", "mi-00000000000000000"),
    ];
    let mut ids = Vec::new();
    for (name, instance) in connectors {
        let (status, created) = mgn
            .call(
                "CreateConnector",
                &json!({"name": name, "ssmInstanceID": instance}),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {name:?}: CreateConnector expected 201, got {status} with {created:?}"
        );
        ids.push(member(&created, "connectorID"));
    }
    let (doomed, surviving) = (ids[0].clone(), ids[1].clone());

    let request = json!({"connectorID": doomed});
    let (status, _, raw) = mgn
        .call_http_raw("POST", "/DeleteConnector", Some(&request))
        .await;
    assert_eq!(
        status,
        204,
        "DeleteConnector expected 204, got {status} with {:?}",
        String::from_utf8_lossy(&raw)
    );
    assert!(
        raw.is_empty(),
        "a 204 carries no body, got {:?}",
        String::from_utf8_lossy(&raw)
    );

    let (_, listed) = mgn.call("ListConnectors", &json!({})).await;
    let remaining: Vec<String> = listed["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|connector| member(connector, "connectorID"))
        .collect();
    assert_eq!(
        remaining,
        vec![surviving.clone()],
        "ListConnectors must report only the connector that was not deleted, got {listed:?}"
    );
    // The filter the deleted id selects reports nothing, so no read path serves it.
    let (_, filtered) = mgn
        .call(
            "ListConnectors",
            &json!({"filters": {"connectorIDs": [doomed]}}),
        )
        .await;
    assert_eq!(
        filtered["items"].as_array().map(Vec::len),
        Some(0),
        "a filter naming the deleted connector must select none, got {filtered:?}"
    );

    // The same id again names no connector of the account.
    let (status, again) = mgn.call("DeleteConnector", &request).await;
    assert_eq!(
        (status, error_code(&again)),
        (404, "ResourceNotFoundException"),
        "deleting it again must be 404 ResourceNotFoundException, got {status} with {again:?}"
    );
    assert_eq!(
        again["message"].as_str(),
        Some(format!("Connector with Id: '{doomed}' was not found").as_str()),
        "the refusal names the kind and the requested id, got {:?}",
        again["message"]
    );

    // The name and the SSM instance the removed record held identify no connector any
    // more, so a create may take them.
    let (status, reborn) = mgn
        .call(
            "CreateConnector",
            &json!({"name": connectors[0].0, "ssmInstanceID": connectors[0].1}),
        )
        .await;
    assert_eq!(
        status, 201,
        "a create reusing the deleted connector's name and instance expected 201, got {status} \
         with {reborn:?}"
    );
    assert_ne!(
        member(&reborn, "connectorID"),
        doomed,
        "the new connector must carry a freshly minted id, got {reborn:?}"
    );
}
