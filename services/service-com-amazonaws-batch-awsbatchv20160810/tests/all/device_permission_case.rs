// SPDX-License-Identifier: CC0-1.0

//! The case a device's cgroup permissions may be spelled in, end to end over the wire.
//!
//! The rule under test: **a `Device$permissions` entry is read without regard to CASE — the
//! member's own doc words the set in lower case ("read, write, and mknod") — so a
//! registration whose devices spell their permissions in any case is accepted, and the
//! revision keeps the spelling the request sent; only a permission that is no declared value
//! in ANY case is refused, in that member's own sentence naming the device that carried
//! it.**
//!
//! The rows vary what the rule generalises over: the case of each permission (lower, upper,
//! mixed), how many permissions a device carries and in which order, how many devices the
//! container exposes, and where the container arrives in the request — the definition's own
//! `containerProperties` and a multi-node range's `container`, which is the same shape.
//!
//! How a refusal of such a permission is WORDED is `enum_value_refusal_wording`'s subject;
//! what this file adds is which values are refused at all.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::shared_types;

use crate::job_lifecycle::{error_code, error_message, Batch};

/// The one error shape a client of this service branches on.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The device every case exposes.
const HOST_PATH: &str = "/dev/fuse";

/// A `containerProperties` object exposing `devices`.
fn container(devices: Value) -> Value {
    json!({
        "image": "busybox",
        "command": ["true"],
        "resourceRequirements": [
            {"type": "VCPU", "value": "1"},
            {"type": "MEMORY", "value": "512"},
        ],
        "linuxParameters": {"devices": devices},
    })
}

/// One device exposing `permissions` at `host_path`.
fn device(host_path: &str, permissions: Value) -> Value {
    json!({
        "hostPath": host_path,
        "containerPath": host_path,
        "permissions": permissions,
    })
}

/// The devices one registered revision reports, read back through `DescribeJobDefinitions`.
async fn described_devices(batch: &Batch, name: &str, container_path: &str) -> Vec<Value> {
    let body = batch
        .ok(
            "/v1/describejobdefinitions",
            json!({"jobDefinitionName": name}),
        )
        .await;
    let definition = body["jobDefinitions"][0].clone();
    let devices = match container_path {
        "containerProperties" => {
            definition["containerProperties"]["linuxParameters"]["devices"].clone()
        }
        _ => definition["nodeProperties"]["nodeRangeProperties"][0]["container"]
            ["linuxParameters"]["devices"]
            .clone(),
    };
    devices.as_array().cloned().unwrap_or_default()
}

/// RULE: every spelling of a declared permission registers, and the revision reports the
/// permissions exactly as the request spelled them.
#[tokio::test]
async fn a_device_permission_is_read_in_any_case_and_kept_as_sent() {
    let batch = Batch::new();

    // (what the row varies, the permissions each device carries)
    let rows: Vec<(&str, Vec<Value>)> = vec![
        (
            "every declared permission in lower case",
            vec![json!(["read", "write", "mknod"])],
        ),
        (
            "the declared spelling, which is unchanged",
            vec![json!(["READ", "WRITE", "MKNOD"])],
        ),
        (
            "mixed cases in one list, out of the declared order",
            vec![json!(["MkNod", "read", "WRITE"])],
        ),
        (
            "one lower-case permission",
            vec![json!(["write"])],
        ),
        (
            "two devices spelling the same permission differently",
            vec![json!(["read"]), json!(["READ"])],
        ),
    ];

    for (index, (case, permissions)) in rows.iter().enumerate() {
        let name = format!("jd-permission-case-{index}");
        let devices: Vec<Value> = permissions
            .iter()
            .enumerate()
            .map(|(position, carried)| {
                device(&format!("{HOST_PATH}{position}"), carried.clone())
            })
            .collect();
        let registered = batch
            .ok(
                "/v1/registerjobdefinition",
                json!({
                    "jobDefinitionName": &name,
                    "type": "container",
                    "containerProperties": container(json!(devices)),
                }),
            )
            .await;
        assert_eq!(
            registered["revision"],
            json!(1),
            "case {case}: expected the first revision of the definition, got {registered}"
        );
        assert_eq!(
            registered["jobDefinitionName"],
            json!(&name),
            "case {case}: expected the definition named back, got {registered}"
        );

        let described = described_devices(&batch, &name, "containerProperties").await;
        let stored: Vec<Value> = described
            .iter()
            .map(|device| device["permissions"].clone())
            .collect();
        assert_eq!(
            &stored, permissions,
            "case {case}: expected the permissions kept as sent, got {described:?}"
        );
    }
}

/// RULE (the same reading wherever a container arrives): a node range's container is the same
/// shape as the definition's own, so its devices are read in any case too.
#[tokio::test]
async fn a_node_ranges_device_permission_is_read_the_same_way() {
    let batch = Batch::new();
    let permissions = json!(["read", "MKNOD"]);

    let registered = batch
        .ok(
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": "jd-node-permission-case",
                "type": "multinode",
                "nodeProperties": {
                    "numNodes": 2,
                    "mainNode": 0,
                    "nodeRangeProperties": [{
                        "targetNodes": "0:1",
                        "container": container(json!([device(HOST_PATH, permissions.clone())])),
                    }],
                },
            }),
        )
        .await;
    assert_eq!(
        registered["revision"],
        json!(1),
        "case a node range's devices: expected the first revision, got {registered}"
    );

    let described = described_devices(&batch, "jd-node-permission-case", "nodeProperties").await;
    assert_eq!(
        described.first().map(|device| device["permissions"].clone()),
        Some(permissions),
        "case a node range's devices: expected the permissions kept as sent, got {described:?}"
    );
}

/// RULE (the other side): a permission that is no declared value in ANY case is refused 400
/// `ClientException`, naming the value and the device that carried it, and nothing is
/// registered.
#[tokio::test]
async fn a_permission_no_declared_value_matches_is_still_refused() {
    let batch = Batch::new();

    // The set the model declares, through the generated value constant, so this table checks
    // membership rather than restating it.
    assert_eq!(
        shared_types::DEVICE_CGROUP_PERMISSION_VALUES,
        &["MKNOD", "READ", "WRITE"],
        "case the declared set: expected the model's own DeviceCgroupPermission values"
    );

    for (index, rejected) in ["EXECUTE", "execute", "read_only", "RE AD"]
        .into_iter()
        .enumerate()
    {
        let case = format!("the permission {rejected:?}");
        let name = format!("jd-permission-refused-{index}");
        let (status, refused) = batch
            .call(
                "/v1/registerjobdefinition",
                json!({
                    "jobDefinitionName": &name,
                    "type": "container",
                    "containerProperties": container(json!([device(
                        HOST_PATH,
                        json!(["read", rejected]),
                    )])),
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        let message = error_message(&refused);
        assert!(
            message.contains(&format!("Invalid permission: {rejected} for device {HOST_PATH}")),
            "case {case}: expected the permission and its device named, got {message:?}"
        );

        let (status, described) = batch
            .call(
                "/v1/describejobdefinitions",
                json!({"jobDefinitionName": &name}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the describe to answer, got {status} {described}"
        );
        assert_eq!(
            described["jobDefinitions"],
            json!([]),
            "case {case}: a refused registration must leave no revision behind, got {described}"
        );
    }
}
