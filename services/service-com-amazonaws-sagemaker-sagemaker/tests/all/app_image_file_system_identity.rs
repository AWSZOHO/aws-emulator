// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the POSIX identity an app image's file system is mounted
//! under: `FileSystemConfig`'s `DefaultUid`/`DefaultGid` pair.
//!
//! RULE: SageMaker admits exactly two pairs — the default `1000`/`100` and the root
//! `0`/`0` — and refuses every other combination with HTTP 400 `ValidationException`,
//! leaving the stored configuration exactly as it was. The pair is a property of the
//! `FileSystemConfig` SHAPE, not of one operation or one app type, so the rule holds for
//! `CreateAppImageConfig` and `UpdateAppImageConfig` alike and inside each of the three app
//! configurations that carry the shape.
//!
//! Both members are modelled as integers in `@range 0..65535` with those defaults
//! (`smithy_query(query="shape",shape="FileSystemConfig")`), so the pairing cannot be
//! expressed in the model: it is documented behaviour (API_FileSystemConfig).
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator};

/// The pair a configuration is created with before every update case: the documented
/// default, which a refused update must leave untouched.
const STORED_UID: i64 = 1000;
/// See [`STORED_UID`].
const STORED_GID: i64 = 100;

/// A `KernelGatewayImageConfig` whose file system mounts under `uid`/`gid`.
fn kernel_gateway(uid: i64, gid: i64) -> Value {
    json!({
        "KernelSpecs": [{ "Name": "python3", "DisplayName": "Python 3" }],
        "FileSystemConfig": {
            "MountPath": "/home/sagemaker-user",
            "DefaultUid": uid,
            "DefaultGid": gid,
        },
    })
}

/// The sentence this service refuses a pair it does not admit with.
fn refusal(uid: i64, gid: i64) -> String {
    format!(
        "DefaultUid and DefaultGid have disallowed values [{uid}, {gid}], allowed values \
         are [1000,100], and [0,0]."
    )
}

/// The pairs under test: the two AWS admits and a spread of the ones it does not — each
/// member swapped, each member alone off the default, the published bound of the modelled
/// `@range`, and the two admitted pairs crossed with each other.
fn pairs() -> Vec<(&'static str, i64, i64, bool)> {
    vec![
        ("the-documented-default", 1000, 100, true),
        ("the-root-pair", 0, 0, true),
        ("both-off-the-default", 2001, 2002, false),
        ("uid-alone-off-the-default", 1001, 100, false),
        ("gid-alone-off-the-default", 1000, 101, false),
        ("the-default-uid-with-the-root-gid", 1000, 0, false),
        ("the-root-uid-with-the-default-gid", 0, 100, false),
        ("the-members-swapped", 100, 1000, false),
        ("at-the-modelled-upper-bound", 65535, 65535, false),
        ("one-past-the-root-pair", 1, 1, false),
    ]
}

/// RULE (see the module docs): `CreateAppImageConfig` stores a configuration whose
/// `DefaultUid`/`DefaultGid` pair is one of the two AWS admits, and refuses every other
/// pair without storing anything at all.
#[tokio::test]
async fn a_create_admits_only_the_two_documented_uid_gid_pairs() {
    for (case, uid, gid, admitted) in pairs() {
        let emulator = Emulator::new();
        let (status, body) = emulator
            .call(
                "CreateAppImageConfig",
                &json!({
                    "AppImageConfigName": case,
                    "KernelGatewayImageConfig": kernel_gateway(uid, gid),
                }),
            )
            .await;

        if admitted {
            assert_eq!(
                status, 200,
                "case {case}: an admitted pair must be stored, got {status} {body}"
            );
            // Round trip: the stored pair is read back through the implemented reader.
            let described = emulator
                .ok(
                    "DescribeAppImageConfig",
                    &json!({ "AppImageConfigName": case }),
                )
                .await;
            assert_eq!(
                described
                    .get("KernelGatewayImageConfig")
                    .and_then(|config| config.get("FileSystemConfig")),
                kernel_gateway(uid, gid).get("FileSystemConfig"),
                "case {case}: the stored file system configuration, got {described:?}"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case}: a disallowed pair must be refused, got {status} {body}"
        );
        assert_eq!(
            message(&body),
            refusal(uid, gid),
            "case {case}: the refusal sentence, got {body:?}"
        );
        // The refused create minted nothing: the name is still unreadable.
        let (read_status, read) = emulator
            .call(
                "DescribeAppImageConfig",
                &json!({ "AppImageConfigName": case }),
            )
            .await;
        assert_eq!(
            read_status, 400,
            "case {case}: a refused create must store nothing, got {read_status} {read}"
        );
    }
}

/// RULE (see the module docs): `UpdateAppImageConfig` applies a pair AWS admits and refuses
/// every other one, leaving the stored `KernelGatewayImageConfig` exactly as it was.
#[tokio::test]
async fn an_update_admits_only_the_two_documented_uid_gid_pairs() {
    for (case, uid, gid, admitted) in pairs() {
        let emulator = Emulator::new();
        emulator
            .ok(
                "CreateAppImageConfig",
                &json!({
                    "AppImageConfigName": case,
                    "KernelGatewayImageConfig": kernel_gateway(STORED_UID, STORED_GID),
                }),
            )
            .await;

        let (status, body) = emulator
            .call(
                "UpdateAppImageConfig",
                &json!({
                    "AppImageConfigName": case,
                    "KernelGatewayImageConfig": kernel_gateway(uid, gid),
                }),
            )
            .await;

        let expected_pair = if admitted {
            assert_eq!(
                status, 200,
                "case {case}: an admitted pair must be applied, got {status} {body}"
            );
            (uid, gid)
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case}: a disallowed pair must be refused, got {status} {body}"
            );
            assert_eq!(
                message(&body),
                refusal(uid, gid),
                "case {case}: the refusal sentence, got {body:?}"
            );
            (STORED_UID, STORED_GID)
        };

        let described = emulator
            .ok(
                "DescribeAppImageConfig",
                &json!({ "AppImageConfigName": case }),
            )
            .await;
        assert_eq!(
            described
                .get("KernelGatewayImageConfig")
                .and_then(|config| config.get("FileSystemConfig")),
            kernel_gateway(expected_pair.0, expected_pair.1).get("FileSystemConfig"),
            "case {case}: the stored file system configuration, got {described:?}"
        );
    }
}

/// One of the app configurations `CreateAppImageConfig` takes: the member it travels in,
/// and a body of it whose file system mounts under a given `DefaultUid`/`DefaultGid`.
type AppConfiguration = (&'static str, fn(i64, i64) -> Value);

/// RULE (see the module docs): the pair belongs to the `FileSystemConfig` SHAPE, so the
/// same refusal answers a disallowed pair inside any of the three app configurations that
/// carry it.
#[tokio::test]
async fn every_app_configuration_carrying_a_file_system_reads_the_same_rule() {
    // Rows differ along the app configuration the file system is nested in — the three
    // members `CreateAppImageConfig` takes — and the admitted pair each one's accepted
    // case uses.
    let configurations: [AppConfiguration; 3] = [
        ("KernelGatewayImageConfig", kernel_gateway),
        ("JupyterLabAppImageConfig", |uid, gid| {
            json!({
                "FileSystemConfig": { "DefaultUid": uid, "DefaultGid": gid },
                "ContainerConfig": { "ContainerArguments": ["--port", "8888"] },
            })
        }),
        ("CodeEditorAppImageConfig", |uid, gid| {
            json!({ "FileSystemConfig": { "DefaultUid": uid, "DefaultGid": gid } })
        }),
    ];

    for (member, configuration) in configurations {
        let emulator = Emulator::new();
        let case = format!("{member}-disallowed");
        let mut create = serde_json::Map::new();
        create.insert("AppImageConfigName".to_string(), json!(case));
        create.insert(member.to_string(), configuration(2001, 2002));
        let (status, body) = emulator
            .call("CreateAppImageConfig", &Value::Object(create))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case}: a disallowed pair must be refused, got {status} {body}"
        );
        assert_eq!(
            message(&body),
            refusal(2001, 2002),
            "case {case}: the refusal sentence, got {body:?}"
        );

        // The admitted root pair in the same member is stored.
        let accepted = format!("{member}-admitted");
        let mut create = serde_json::Map::new();
        create.insert("AppImageConfigName".to_string(), json!(accepted));
        create.insert(member.to_string(), configuration(0, 0));
        emulator
            .ok("CreateAppImageConfig", &Value::Object(create))
            .await;
        let described = emulator
            .ok(
                "DescribeAppImageConfig",
                &json!({ "AppImageConfigName": accepted }),
            )
            .await;
        assert_eq!(
            described
                .get(member)
                .and_then(|config| config.get("FileSystemConfig"))
                .and_then(|config| config.get("DefaultUid")),
            Some(&json!(0)),
            "case {accepted}: the root pair must be stored, got {described:?}"
        );
    }
}
