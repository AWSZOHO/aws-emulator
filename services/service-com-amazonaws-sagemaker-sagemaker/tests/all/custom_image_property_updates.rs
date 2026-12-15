// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateImage` and `UpdateImageVersion`, read back through
//! `DescribeImage` and `DescribeImageVersion`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! `Emulator` harness `inference_deployment_lifecycle` owns, so what these tests exercise
//! is what a real SDK client gets.
//!
//! The rule under test is the one every update of this service follows: a member the
//! request CARRIES replaces the stored one and a member it omits leaves the stored value
//! exactly as it was. The two image updates add their own documented clauses — "only the
//! Description and DisplayName properties can be deleted" (`UpdateImage$DeleteProperties`),
//! and an alias that names at most one version of an image, so an alias another version
//! holds cannot be added to a second one. The rows differ along what the rules generalise
//! over: which members the update carries, every member of each modelled enum, which
//! property is deleted, how the version is selected, and which aliases are added or
//! deleted.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// A role ARN inside `RoleArn`'s modelled pattern, for the creates below.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/SageMakerExecution";

/// A second role, so an update that re-points `RoleArn` states a different value.
const OTHER_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/SageMakerOther";

/// An ECR registry path of the documented form
/// `<account>.dkr.ecr.<region>.amazonaws.com/<repository>[:tag]`.
fn base_image(repo: &str) -> String {
    format!("123456789012.dkr.ecr.us-east-1.amazonaws.com/{repo}:1")
}

/// Create the image `name` holding both of the properties an update can change or delete.
async fn create_image(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok(
            "CreateImage",
            &json!({
                "ImageName": name,
                "RoleArn": ROLE_ARN,
                "Description": "the description the create stored",
                "DisplayName": "The Created Image",
            }),
        )
        .await
}

/// Create a version of `image_name`, with `extra`'s members merged into the request.
async fn create_version(emulator: &Emulator, image_name: &str, token: &str, extra: &Value) -> Value {
    let mut body = json!({
        "ImageName": image_name,
        "ClientToken": token,
        "BaseImage": base_image("kernels"),
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member] = value.clone();
    }
    emulator.ok("CreateImageVersion", &body).await
}

/// One row of the `UpdateImage` table: the change the update states and the three
/// properties `DescribeImage` must then report.
struct ImageRow {
    case: &'static str,
    change: Value,
    description: Option<String>,
    display_name: Option<String>,
    role_arn: &'static str,
}

/// RULE: `UpdateImage` assigns the properties the request carries, deletes the ones
/// `DeleteProperties` names, and leaves every property it mentions in neither exactly as it
/// was.
#[tokio::test]
async fn update_image_assigns_what_it_carries_and_deletes_what_it_names() {
    // Rows differ along the axes the rule generalises over: which properties the update
    // sets, which it deletes, the sizes the members admit (`ImageDescription` is
    // `len 1..512`, `ImageDisplayName` `len 1..128`), and the update that states nothing.
    let longest_description = "d".repeat(512);
    let longest_display_name = "n".repeat(128);
    let rows: Vec<ImageRow> = vec![
        ImageRow {
            case: "description-only",
            change: json!({ "Description": "revised description" }),
            description: Some("revised description".to_string()),
            display_name: Some("The Created Image".to_string()),
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "display-name-only",
            change: json!({ "DisplayName": "Revised kernel image" }),
            description: Some("the description the create stored".to_string()),
            display_name: Some("Revised kernel image".to_string()),
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "role-only",
            change: json!({ "RoleArn": OTHER_ROLE_ARN }),
            description: Some("the description the create stored".to_string()),
            display_name: Some("The Created Image".to_string()),
            role_arn: OTHER_ROLE_ARN,
        },
        ImageRow {
            case: "longest-values",
            change: json!({
                "Description": longest_description.clone(),
                "DisplayName": longest_display_name.clone(),
            }),
            description: Some(longest_description.clone()),
            display_name: Some(longest_display_name.clone()),
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "delete-description",
            change: json!({ "DeleteProperties": ["Description"] }),
            description: None,
            display_name: Some("The Created Image".to_string()),
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "delete-display-name",
            change: json!({ "DeleteProperties": ["DisplayName"] }),
            description: Some("the description the create stored".to_string()),
            display_name: None,
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "delete-both",
            change: json!({ "DeleteProperties": ["Description", "DisplayName"] }),
            description: None,
            display_name: None,
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "set-one-delete-the-other",
            change: json!({
                "Description": "kept",
                "DeleteProperties": ["DisplayName"],
            }),
            description: Some("kept".to_string()),
            display_name: None,
            role_arn: ROLE_ARN,
        },
        ImageRow {
            case: "no-member",
            change: json!({}),
            description: Some("the description the create stored".to_string()),
            display_name: Some("The Created Image".to_string()),
            role_arn: ROLE_ARN,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let name = format!("image{index}");
        let created = create_image(&emulator, &name).await;

        let mut request = row.change.clone();
        request["ImageName"] = Value::String(name.clone());
        let updated = emulator.ok("UpdateImage", &request).await;
        assert_eq!(
            str_field(&updated, "ImageArn"),
            str_field(&created, "ImageArn"),
            "case {case}: UpdateImage must answer the stored image's ARN, got {updated:?}"
        );

        let described = emulator
            .ok("DescribeImage", &json!({ "ImageName": name }))
            .await;
        assert_eq!(
            described.get("Description").and_then(Value::as_str),
            row.description.as_deref(),
            "case {case}: Description after the update, got {described:?}"
        );
        assert_eq!(
            described.get("DisplayName").and_then(Value::as_str),
            row.display_name.as_deref(),
            "case {case}: DisplayName after the update, got {described:?}"
        );
        assert_eq!(
            str_field(&described, "RoleArn"),
            row.role_arn,
            "case {case}: RoleArn after the update, got {described:?}"
        );
    }
}

/// RULE: a property an `UpdateImage` both SETS and names in `DeleteProperties` states two
/// things about one value, so the request is refused with HTTP 400 `ValidationException`
/// and the stored image is untouched; and an update of an image nothing is stored under is
/// refused with the modelled `ResourceNotFound`.
#[tokio::test]
async fn update_image_refuses_a_contradiction_and_an_unknown_image() {
    let emulator = Emulator::new();
    create_image(&emulator, "guarded").await;
    let before = emulator
        .ok("DescribeImage", &json!({ "ImageName": "guarded" }))
        .await;

    // Rows: each property set and deleted in the same call, alone and together.
    let rows: Vec<(&str, Value)> = vec![
        (
            "description",
            json!({ "Description": "x", "DeleteProperties": ["Description"] }),
        ),
        (
            "display-name",
            json!({ "DisplayName": "X", "DeleteProperties": ["DisplayName"] }),
        ),
        (
            "both",
            json!({
                "Description": "x",
                "DisplayName": "X",
                "DeleteProperties": ["Description", "DisplayName"],
            }),
        ),
    ];
    for (case, change) in rows {
        let mut request = change;
        request["ImageName"] = Value::String("guarded".to_string());
        let (status, refused) = emulator.call("UpdateImage", &request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        let after = emulator
            .ok("DescribeImage", &json!({ "ImageName": "guarded" }))
            .await;
        assert_eq!(
            after.get("Description"),
            before.get("Description"),
            "case {case}: a refused update must change nothing, got {after:?}"
        );
        assert_eq!(
            after.get("DisplayName"),
            before.get("DisplayName"),
            "case {case}: a refused update must change nothing, got {after:?}"
        );
    }

    let (status, refused) = emulator
        .call(
            "UpdateImage",
            &json!({ "ImageName": "absent", "Description": "nothing to update" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case absent: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFound",
        "case absent: error code, got {refused:?}"
    );
    assert!(
        message(&refused).contains("absent"),
        "case absent: the refusal must name the image it could not find, got {refused:?}"
    );
}

/// RULE: `UpdateImageVersion` assigns the metadata members the request carries to the
/// selected version and leaves every member it does not carry exactly as it was, so
/// `DescribeImageVersion` reports the create-time metadata beside whatever the update
/// changed.
#[tokio::test]
async fn update_image_version_assigns_the_metadata_it_carries() {
    // Rows differ along what the rule generalises over: each metadata member on its own,
    // every member of the small modelled enums, and the whole set at once. The values come
    // from the modelled shapes — `VendorGuidance` (ARCHIVED | NOT_PROVIDED | STABLE |
    // TO_BE_ARCHIVED), `JobType` (INFERENCE | NOTEBOOK_KERNEL | TRAINING), `Processor`
    // (CPU | GPU) — and `MLFramework` / `ProgrammingLang` match
    // `^[a-zA-Z]+ ?\d+\.\d+(\.\d+)?$`.
    let rows: Vec<(&str, Value)> = vec![
        ("guidance-stable", json!({ "VendorGuidance": "STABLE" })),
        (
            "guidance-to-be-archived",
            json!({ "VendorGuidance": "TO_BE_ARCHIVED" }),
        ),
        ("guidance-archived", json!({ "VendorGuidance": "ARCHIVED" })),
        (
            "guidance-not-provided",
            json!({ "VendorGuidance": "NOT_PROVIDED" }),
        ),
        ("job-type-training", json!({ "JobType": "TRAINING" })),
        ("job-type-inference", json!({ "JobType": "INFERENCE" })),
        (
            "job-type-notebook-kernel",
            json!({ "JobType": "NOTEBOOK_KERNEL" }),
        ),
        ("ml-framework", json!({ "MLFramework": "PyTorch 2.1" })),
        ("programming-lang", json!({ "ProgrammingLang": "Python 3.11" })),
        ("processor-cpu", json!({ "Processor": "CPU" })),
        ("processor-gpu", json!({ "Processor": "GPU" })),
        ("horovod-true", json!({ "Horovod": true })),
        ("horovod-false", json!({ "Horovod": false })),
        (
            "release-notes",
            json!({ "ReleaseNotes": "the maintainer's note for this version" }),
        ),
        (
            "every-member",
            json!({
                "VendorGuidance": "TO_BE_ARCHIVED",
                "JobType": "INFERENCE",
                "MLFramework": "TensorFlow 2.15",
                "ProgrammingLang": "Python 3.10",
                "Processor": "GPU",
                "Horovod": true,
                "ReleaseNotes": "everything replaced",
            }),
        ),
        ("no-member", json!({})),
    ];

    // What every row's version is created with, so a member no update carries is asserted
    // to still hold the create's value.
    let created_metadata = json!({
        "VendorGuidance": "STABLE",
        "JobType": "TRAINING",
        "MLFramework": "PyTorch 2.0",
        "ProgrammingLang": "Python 3.9",
        "Processor": "CPU",
        "Horovod": false,
        "ReleaseNotes": "the note the create stored",
    });

    for (index, (case, change)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let image = format!("metaimage{index}");
        create_image(&emulator, &image).await;
        let created = create_version(&emulator, &image, "token-1", &created_metadata).await;

        let mut request = change.clone();
        request["ImageName"] = Value::String(image.clone());
        let updated = emulator.ok("UpdateImageVersion", &request).await;
        assert_eq!(
            str_field(&updated, "ImageVersionArn"),
            str_field(&created, "ImageVersionArn"),
            "case {case}: UpdateImageVersion must answer the stored version's ARN, \
             got {updated:?}"
        );

        let described = emulator
            .ok("DescribeImageVersion", &json!({ "ImageName": image }))
            .await;
        for member in [
            "VendorGuidance",
            "JobType",
            "MLFramework",
            "ProgrammingLang",
            "Processor",
            "Horovod",
            "ReleaseNotes",
        ] {
            let expected = change.get(member).or_else(|| created_metadata.get(member));
            assert_eq!(
                described.get(member),
                expected,
                "case {case}: {member} after the update, got {described:?}"
            );
        }
        // The version the update applied to is still the same version of the same image:
        // an update mints none.
        assert_eq!(
            described.get("Version"),
            Some(&json!(1)),
            "case {case}: the update must not mint a version, got {described:?}"
        );
    }
}

/// RULE: `UpdateImageVersion` applies to the version the request SELECTS — by `Version`, by
/// `Alias`, or, when it names neither, the latest one — and to no other version of the
/// image.
#[tokio::test]
async fn update_image_version_applies_to_the_version_it_selects() {
    // Rows: each way of selecting one of three stored versions.
    let rows: [(&str, Value, i64); 4] = [
        ("by-version-1", json!({ "Version": 1 }), 1),
        ("by-version-2", json!({ "Version": 2 }), 2),
        ("by-alias", json!({ "Alias": "candidate" }), 2),
        ("latest-by-default", json!({}), 3),
    ];

    for (case, selector, selected) in rows {
        let emulator = Emulator::new();
        create_image(&emulator, "selected").await;
        for version in 1..=3 {
            let aliases = if version == 2 {
                json!(["candidate"])
            } else {
                json!([])
            };
            create_version(
                &emulator,
                "selected",
                &format!("token-{version}"),
                &json!({ "Aliases": aliases, "ReleaseNotes": format!("version {version}") }),
            )
            .await;
        }

        let mut request = selector;
        request["ImageName"] = Value::String("selected".to_string());
        request["ReleaseNotes"] = Value::String("the selected version".to_string());
        emulator.ok("UpdateImageVersion", &request).await;

        for version in 1..=3 {
            let described = emulator
                .ok(
                    "DescribeImageVersion",
                    &json!({ "ImageName": "selected", "Version": version }),
                )
                .await;
            let expected = if version == selected {
                "the selected version".to_string()
            } else {
                format!("version {version}")
            };
            assert_eq!(
                str_field(&described, "ReleaseNotes"),
                expected,
                "case {case}: version {version} after the update, got {described:?}"
            );
        }
    }
}

/// RULE: `AliasesToDelete` releases the aliases it names and `AliasesToAdd` attaches the
/// ones it names, idempotently; an alias another version of the same image already holds is
/// in use, so adding it is refused with the modelled `ResourceInUse` and no alias moves.
#[tokio::test]
async fn update_image_version_moves_aliases_and_refuses_one_already_in_use() {
    let emulator = Emulator::new();
    create_image(&emulator, "aliased").await;
    create_version(
        &emulator,
        "aliased",
        "token-1",
        &json!({ "Aliases": ["stable", "legacy"] }),
    )
    .await;
    create_version(
        &emulator,
        "aliased",
        "token-2",
        &json!({ "Aliases": ["latest"] }),
    )
    .await;

    // Rows: a run of alias changes on version 1, each asserted by the alias each version
    // then resolves to.
    let run: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "delete-one",
            json!({ "AliasesToDelete": ["legacy"] }),
            vec!["stable"],
        ),
        (
            "add-one",
            json!({ "AliasesToAdd": ["candidate"] }),
            vec!["stable", "candidate"],
        ),
        (
            "add-one-it-already-holds",
            json!({ "AliasesToAdd": ["candidate"] }),
            vec!["stable", "candidate"],
        ),
        (
            "delete-one-it-does-not-hold",
            json!({ "AliasesToDelete": ["never-attached"] }),
            vec!["stable", "candidate"],
        ),
        (
            "add-and-delete-together",
            json!({ "AliasesToAdd": ["fresh"], "AliasesToDelete": ["stable"] }),
            vec!["candidate", "fresh"],
        ),
    ];

    for (case, change, held) in run {
        let mut request = change;
        request["ImageName"] = Value::String("aliased".to_string());
        request["Version"] = json!(1);
        emulator.ok("UpdateImageVersion", &request).await;

        // Every alias the version holds resolves to it, and the ones it no longer holds
        // resolve to nothing.
        for alias in &held {
            let described = emulator
                .ok(
                    "DescribeImageVersion",
                    &json!({ "ImageName": "aliased", "Alias": alias }),
                )
                .await;
            assert_eq!(
                described.get("Version"),
                Some(&json!(1)),
                "case {case}: alias {alias} must resolve to version 1, got {described:?}"
            );
        }
        for alias in ["legacy", "never-attached"] {
            if held.contains(&alias) {
                continue;
            }
            let (status, refused) = emulator
                .call(
                    "DescribeImageVersion",
                    &json!({ "ImageName": "aliased", "Alias": alias }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: alias {alias} must resolve to nothing, got {status} {refused}"
            );
        }
    }

    // `latest` belongs to version 2, so version 1 cannot take it.
    let (status, refused) = emulator
        .call(
            "UpdateImageVersion",
            &json!({
                "ImageName": "aliased",
                "Version": 1,
                "AliasesToAdd": ["latest"],
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case alias-in-use: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceInUse",
        "case alias-in-use: error code, got {refused:?}"
    );
    // Nothing moved: the alias still resolves to the version that held it.
    let described = emulator
        .ok(
            "DescribeImageVersion",
            &json!({ "ImageName": "aliased", "Alias": "latest" }),
        )
        .await;
    assert_eq!(
        described.get("Version"),
        Some(&json!(2)),
        "case alias-in-use: the alias must stay with version 2, got {described:?}"
    );
}

/// RULE: an `UpdateImageVersion` whose selection matches nothing — an unknown image, a
/// version number the image does not hold, or an alias attached to none of its versions —
/// is refused with the modelled `ResourceNotFound` (HTTP 400) and changes nothing.
#[tokio::test]
async fn update_image_version_refuses_a_selection_that_matches_nothing() {
    let emulator = Emulator::new();
    create_image(&emulator, "present").await;
    create_version(&emulator, "present", "token-1", &json!({})).await;

    // Rows: every way a selection fails to resolve.
    let rows: Vec<(&str, Value)> = vec![
        (
            "unknown-image",
            json!({ "ImageName": "absent", "VendorGuidance": "STABLE" }),
        ),
        (
            "unknown-version",
            json!({ "ImageName": "present", "Version": 7, "VendorGuidance": "STABLE" }),
        ),
        (
            "unknown-alias",
            json!({ "ImageName": "present", "Alias": "nothing", "VendorGuidance": "STABLE" }),
        ),
        (
            "image-without-versions",
            json!({ "ImageName": "empty", "VendorGuidance": "STABLE" }),
        ),
    ];
    create_image(&emulator, "empty").await;

    for (case, request) in rows {
        let (status, refused) = emulator.call("UpdateImageVersion", &request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {case}: error code, got {refused:?}"
        );
    }

    // The version that does exist is untouched.
    let described = emulator
        .ok("DescribeImageVersion", &json!({ "ImageName": "present" }))
        .await;
    assert_eq!(
        str_field(&described, "VendorGuidance"),
        "NOT_PROVIDED",
        "case store-intact: the refusals must have changed nothing, got {described:?}"
    );
    assert_eq!(
        str_field(&described, "ImageVersionArn"),
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:image-version/present/1"),
        "case store-intact: the stored version's ARN, got {described:?}"
    );
}
