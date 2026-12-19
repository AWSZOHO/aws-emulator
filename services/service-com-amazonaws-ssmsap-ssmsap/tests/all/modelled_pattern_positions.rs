// SPDX-License-Identifier: CC0-1.0

//! The unanchored `@pattern` rule on the positions the other suites of this target do not
//! reach — the ones whose declaring shape no other suite drives.
//!
//! The RULE is the one [`crate::validation_message_rendering`] states, and it is a rule
//! about the EXPRESSION rather than about a member: a value outside a modelled `@pattern`
//! is refused `400 ValidationException` whose requirement names that expression with the
//! model's OUTER `^`/`$` removed, the anchoring being how a model spells a whole-string
//! match rather than part of what the service advertises. So it holds at every position
//! that targets a shape declaring one, and the shapes this suite drives are the ones the
//! service reports an expression for that no other suite's rows pin:
//!
//! * `Arn` — the shape every resource-permission member targets — on
//!   `DeleteResourcePermission` and `GetResourcePermission`, in the required position and
//!   the optional one. (`PutResourcePermission$ResourceArn` and the path-bound
//!   `TagResource` member are rows of [`crate::validation_message_rendering`].)
//! * `SubCheckResultId` on `ListSubCheckRuleResults`.
//! * `InstanceId` reached through a STRUCTURE inside a list —
//!   `RegisterApplication$ComponentsInfo[].Ec2InstanceId` — where the clause keeps the
//!   position's own full path, unlike the scalar element of
//!   [`crate::list_element_validation_messages`].
//! * `SsmSapArn` on `RegisterApplication$DatabaseArn`, the second shape spelling that same
//!   alternation, so the two are shown to report one expression.
//!
//! Each row names the shape it is about and the expression the MODEL declares on it; a
//! helper asserts the model really declares that spelling, so a row cannot drift from the
//! model it claims to read, and the expected requirement is the stripped rendering beside
//! it.
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk and this service's refusal wording all run exactly as they do in the
//! emulator binary.

use serde_json::{json, Value};

use crate::application_lifecycle::Emulator;
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The Smithy model this crate ships, the one its handlers are generated from. Resolved at
/// compile time from the crate root and read at run time, so no test depends on the
/// working directory and no copy of the model is linked into this binary.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-ssmsap-ssmsap.json"
);

/// The namespace every shape of this service is declared in.
const NAMESPACE: &str = "com.amazonaws.ssmsap";

/// How the Smithy AST spells the `@pattern` trait.
const PATTERN_TRAIT: &str = "smithy.api#pattern";

/// An ARN inside the modelled `Arn` expression, so a row failing one ARN member is not
/// also failing another.
const VALID_ARN: &str = "arn:aws:ssm-sap:us-east-1:123456789012:application/HDB-TEST";

/// An `ApplicationId` inside its own pattern and length, so a registration row's bad
/// member is the only one that fails.
const GOOD_APPLICATION_ID: &str = "HDB-TEST";

/// An Amazon EC2 instance id inside the modelled `InstanceId` expression.
const GOOD_INSTANCE_ID: &str = "i-0123456789abcdef0";

/// A System ID inside the modelled `SID` expression, for a declared component.
const GOOD_SID: &str = "HDB";

/// One shape's declaration: the shape's name, the expression the model declares on it, and
/// the expression a requirement about it must name.
struct Declaration {
    shape: &'static str,
    modelled: &'static str,
    reported: &'static str,
}

/// `Arn`: the alternation every resource-permission and tagging member is constrained by.
/// Only the OUTER anchors go — the `$` and `^` either side of the alternation belong to its
/// branches.
const ARN: Declaration = Declaration {
    shape: "Arn",
    modelled: r"^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$",
    reported: r"arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+",
};

/// `SsmSapArn`: the same alternation, declared by the shape this service's own ARNs target.
const SSM_SAP_ARN: Declaration = Declaration {
    shape: "SsmSapArn",
    modelled: r"^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$",
    reported: r"arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+",
};

/// `SubCheckResultId`: a UUID, optionally braced.
const SUB_CHECK_RESULT_ID: Declaration = Declaration {
    shape: "SubCheckResultId",
    modelled: r"^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$",
    reported: r"[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?",
};

/// `InstanceId`: an Amazon EC2 instance id at either of its two widths, alternated. The
/// `$|^` between the branches is the alternation's own and survives the strip.
const INSTANCE_ID: Declaration = Declaration {
    shape: "InstanceId",
    modelled: r"^i-[\w\d]{8}$|^i-[\w\d]{17}$",
    reported: r"i-[\w\d]{8}$|^i-[\w\d]{17}",
};

/// The `@pattern` the model declares on `shape`, read off the shipped model.
fn declared_pattern(shape: &str) -> String {
    let text = std::fs::read_to_string(MODEL_PATH)
        .unwrap_or_else(|error| panic!("the crate ships its model at {MODEL_PATH}: {error}"));
    let model: Value = serde_json::from_str(&text).expect("the shipped Smithy model is JSON");
    model["shapes"][format!("{NAMESPACE}#{shape}")]["traits"][PATTERN_TRAIT]
        .as_str()
        .unwrap_or_else(|| panic!("the model must declare a @pattern on {shape}"))
        .to_string()
}

/// Assert the model declares `declaration.modelled` on `declaration.shape`, so what a row
/// expects is read off the model rather than remembered.
fn assert_declared(declaration: &Declaration) {
    let declared = declared_pattern(declaration.shape);
    assert_eq!(
        declared, declaration.modelled,
        "case {:?}: expected the model to declare {:?}, got {declared:?}",
        declaration.shape, declaration.modelled
    );
}

/// A `RegisterApplication` body with every required member satisfied, plus `extra`.
fn registration(extra: (&str, Value)) -> Value {
    let mut body = json!({
        "ApplicationId": GOOD_APPLICATION_ID,
        "ApplicationType": "HANA",
        "Instances": [GOOD_INSTANCE_ID],
    });
    body.as_object_mut()
        .expect("the body is a JSON object")
        .insert(extra.0.to_string(), extra.1);
    body
}

/// A `ComponentsInfo` declaration whose `index`th entry names `instance`, the others the
/// instance every registration here runs on.
fn components_info(count: usize, index: usize, instance: &str) -> Value {
    Value::Array(
        (0..count)
            .map(|position| {
                json!({
                    "ComponentType": "WD",
                    "Sid": format!("S{position:02}"),
                    "Ec2InstanceId": if position == index { instance } else { GOOD_INSTANCE_ID },
                })
            })
            .collect(),
    )
}

/// One refused request: a label, the operation's URI path, the body, the input position the
/// walk names, the value it echoes, and the declaration whose expression it must report.
struct Case {
    label: &'static str,
    path: &'static str,
    body: Value,
    member: String,
    submitted: &'static str,
    declaration: Declaration,
}

/// The rows: one per (shape, position) this suite owns.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "DeleteResourcePermission / ResourceArn (required)",
            path: "/delete-resource-permission",
            body: json!({ "ResourceArn": "not-an-arn" }),
            member: "resourceArn".to_string(),
            submitted: "not-an-arn",
            declaration: ARN,
        },
        Case {
            label: "DeleteResourcePermission / SourceResourceArn (optional)",
            path: "/delete-resource-permission",
            body: json!({
                "ResourceArn": VALID_ARN,
                "SourceResourceArn": "arn:nope",
            }),
            member: "sourceResourceArn".to_string(),
            submitted: "arn:nope",
            declaration: ARN,
        },
        Case {
            label: "GetResourcePermission / ResourceArn",
            path: "/get-resource-permission",
            body: json!({ "ResourceArn": "arn:aws" }),
            member: "resourceArn".to_string(),
            submitted: "arn:aws",
            declaration: ARN,
        },
        Case {
            label: "ListSubCheckRuleResults / SubCheckResultId",
            path: "/list-sub-check-rule-results",
            body: json!({ "SubCheckResultId": "not-a-uuid" }),
            member: "subCheckResultId".to_string(),
            submitted: "not-a-uuid",
            declaration: SUB_CHECK_RESULT_ID,
        },
        Case {
            label: "RegisterApplication / DatabaseArn",
            path: "/register-application",
            body: registration(("DatabaseArn", json!("arn:aws:ssm-sap"))),
            member: "databaseArn".to_string(),
            submitted: "arn:aws:ssm-sap",
            declaration: SSM_SAP_ARN,
        },
        Case {
            label: "RegisterApplication / the only declared component's Ec2InstanceId",
            path: "/register-application",
            body: registration(("ComponentsInfo", components_info(1, 0, "i-nope"))),
            member: "componentsInfo.1.member.ec2InstanceId".to_string(),
            submitted: "i-nope",
            declaration: INSTANCE_ID,
        },
        Case {
            label: "RegisterApplication / the third declared component's Ec2InstanceId",
            path: "/register-application",
            body: registration(("ComponentsInfo", components_info(3, 2, "i-0123456789"))),
            member: "componentsInfo.3.member.ec2InstanceId".to_string(),
            submitted: "i-0123456789",
            declaration: INSTANCE_ID,
        },
    ]
}

/// RULE: a value outside a modelled `@pattern` is refused `400 ValidationException` whose
/// requirement names that expression with the model's outer `^`/`$` removed, at whichever
/// position of whichever operation the value arrived on.
#[tokio::test]
async fn a_pattern_violation_reports_the_expression_without_the_models_outer_anchors() {
    let emulator = Emulator::new();

    for case in cases() {
        let Case {
            label,
            path,
            body,
            member,
            submitted,
            declaration,
        } = case;
        assert_declared(&declaration);

        let reply = emulator.send(path, body).await;
        assert_eq!(
            reply.status, 400,
            "case {label:?}: expected 400, got {reply:?}"
        );
        assert_eq!(
            reply.code(),
            VALIDATION_EXCEPTION,
            "case {label:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
        );

        let expected = format!(
            "1 validation error detected: Value '{submitted}' at '{member}' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: {}",
            declaration.reported
        );
        let actual = message(&reply);
        assert_eq!(
            actual, expected,
            "case {label:?}: expected {expected:?}, got {actual:?}"
        );
        // The model's own anchored spelling is gone, not merely followed by the stripped
        // one: a message carrying `^…$` around the expression is the divergence this rule
        // exists for.
        assert!(
            !actual.contains(&format!("pattern: {}", declaration.modelled)),
            "case {label:?}: the message still reports the model's anchors, got {actual:?}"
        );
    }
}

/// RULE, the other side: a value INSIDE one of these expressions is never refused for it —
/// at each form the expression admits, so the refusal is the pattern's and not the member's.
#[tokio::test]
async fn a_value_inside_its_pattern_is_not_refused_for_it() {
    let emulator = Emulator::new();

    // (label, path, body): an ARN of each branch of the alternation (2 to 4 colon-separated
    // groups, and the `/`-separated resource form), a UUID braced and bare, and an instance
    // id at each of the two widths `InstanceId` admits.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "an ARN of four colon groups",
            "/get-resource-permission",
            json!({ "ResourceArn": "arn:aws:ssm-sap:us-east-1:123456789012:HDB" }),
        ),
        (
            "an ARN naming a resource after a slash",
            "/delete-resource-permission",
            json!({ "ResourceArn": VALID_ARN, "SourceResourceArn": VALID_ARN }),
        ),
        (
            "a bare UUID",
            "/list-sub-check-rule-results",
            json!({ "SubCheckResultId": "4c6e5f1a-0b2d-4e3f-8a9b-1c2d3e4f5a6b" }),
        ),
        (
            "a braced UUID",
            "/list-sub-check-rule-results",
            json!({ "SubCheckResultId": "{4c6e5f1a-0b2d-4e3f-8a9b-1c2d3e4f5a6b}" }),
        ),
        (
            "a declared component on an 8-character instance id",
            "/register-application",
            registration((
                "ComponentsInfo",
                json!([{ "ComponentType": "WD", "Sid": GOOD_SID, "Ec2InstanceId": "i-0a1b2c3d" }]),
            )),
        ),
        (
            "a declared component on a 17-character instance id",
            "/register-application",
            registration((
                "ComponentsInfo",
                json!([{
                    "ComponentType": "WD",
                    "Sid": GOOD_SID,
                    "Ec2InstanceId": GOOD_INSTANCE_ID,
                }]),
            )),
        ),
    ];

    for (label, path, body) in rows {
        let reply = emulator.send(path, body).await;
        // A tolerant read: whether a row reaches a 200 or a handler's own refusal (a
        // database this account never registered, a result id it never minted) is another
        // suite's rule, and this one only asserts that no CONSTRAINT refusal names a
        // pattern.
        let stated = reply
            .member("message")
            .or_else(|| reply.member("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !stated.contains("regular expression pattern"),
            "case {label:?}: a value inside its pattern must not be refused for it, got \
             {stated:?}"
        );
    }
}
