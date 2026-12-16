// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the ML compute instance type a production variant may name.
//!
//! The rule under test: an endpoint that SUPPORTS INFERENCE COMPONENTS — one whose variant
//! names no model of its own, so what it hosts arrives as inference components, or carries
//! the members that hosting is configured with, the managed instance scaling the placement
//! grows the fleet by or the routing that spreads invocations across the copies on it —
//! cannot be sized from an instance type of the BURSTABLE generation, so
//! `CreateEndpointConfig` refuses such a variant with HTTP 400 `ValidationException` and
//! stores the configuration NOWHERE: the name it asked for stays free, and no reader replays
//! it. A PLAIN model-hosted variant carries no such configuration and is held to no such
//! rule: the type it names is the fleet it asks for, and the configuration is stored.
//!
//! That rule is the LAST word a create has, not the first: every model a variant names is
//! resolved before the fleet that variant asks for is judged, so a variant naming a model the
//! account does not hold is refused for THAT, whatever instance type it also names.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, reusing
//! the harness in [`crate::inference_deployment_lifecycle`], so what these tests exercise
//! is what a real SDK client gets.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{
    error_code, message, primary_container, str_field, Emulator, ACCOUNT,
};

/// The model every configuration below hosts.
const MODEL: &str = "component-model";

/// Instance types the burstable generation offers for hosting, derived from the modelled
/// enum rather than written out: every `ProductionVariantInstanceType` member whose family
/// — the middle segment of `ml.<family>.<size>` — is a `t<generation>` one
/// (`smithy_query(query="shape",shape="ProductionVariantInstanceType")`, read through the
/// generated constant). A type outside the enum never reaches a handler — the boundary
/// validator refuses it — so these are the whole class the rule refuses.
fn burstable_instance_types() -> Vec<&'static str> {
    service_com_amazonaws_sagemaker_sagemaker::ops::types::PRODUCTION_VARIANT_INSTANCE_TYPE_VALUES
        .iter()
        .copied()
        .filter(|instance_type| {
            let family = instance_type.split('.').nth(1).unwrap_or_default();
            family
                .strip_prefix('t')
                .is_some_and(|generation| generation.chars().all(|digit| digit.is_ascii_digit()))
        })
        .collect()
}

/// Instance types SageMaker hosts an endpoint on: dedicated-compute and accelerated
/// families the same enum declares. `ml.c5.large` is the one the recorded corrected request
/// used; the others are entries the issue never cited, spanning a general-purpose, a
/// newer-generation compute and an accelerated family.
const HOSTED_INSTANCE_TYPES: [&str; 4] = [
    "ml.c5.large",
    "ml.m5.large",
    "ml.c6i.xlarge",
    "ml.g5.xlarge",
];

/// The FORMS a variant takes beyond its instance type, and whether each one configures the
/// variant for INFERENCE COMPONENTS: a plain model-hosted one does not, and the ones that do
/// are a variant naming NO model at all — `ProductionVariant$ModelName` is optional, so such
/// a variant hosts whatever inference components are placed on its fleet — and the ones
/// carrying the members an endpoint hosting inference components is configured with: the
/// managed instance scaling the placement grows and shrinks the fleet by, and the routing
/// that spreads invocations across the copies on it. The rule is a property of the pair, so
/// each form is one row of it.
fn variant_forms() -> Vec<(&'static str, Value, bool)> {
    vec![
        ("a plain model-hosted variant", json!({}), false),
        ("no model named at all", json!({ "ModelName": null }), true),
        (
            "no model named beside managed instance scaling",
            json!({
                "ModelName": null,
                "ManagedInstanceScaling": { "Status": "ENABLED", "MaxInstanceCount": 3 },
            }),
            true,
        ),
        (
            "managed instance scaling",
            json!({
                "ManagedInstanceScaling": {
                    "Status": "ENABLED",
                    "MinInstanceCount": 1,
                    "MaxInstanceCount": 4,
                },
            }),
            true,
        ),
        (
            "routing configuration",
            json!({ "RoutingConfig": { "RoutingStrategy": "LEAST_OUTSTANDING_REQUESTS" } }),
            true,
        ),
        (
            "managed instance scaling and routing configuration",
            json!({
                "ManagedInstanceScaling": { "Status": "ENABLED", "MaxInstanceCount": 2 },
                "RoutingConfig": { "RoutingStrategy": "RANDOM" },
            }),
            true,
        ),
    ]
}

/// A one-variant configuration body: the variant names `instance_type` and carries the
/// members of `form` — a member of `form` whose value is `null` is REMOVED from the variant,
/// which is how a row states a variant that names no model.
fn config_body(name: &str, instance_type: &str, form: &Value) -> Value {
    let mut variant = json!({
        "VariantName": "AllTraffic",
        "ModelName": MODEL,
        "InitialInstanceCount": 1,
        "InstanceType": instance_type,
    });
    for (member, value) in form.as_object().into_iter().flatten() {
        if value.is_null() {
            variant
                .as_object_mut()
                .expect("the variant is an object")
                .remove(member);
        } else {
            variant[member] = value.clone();
        }
    }
    json!({ "EndpointConfigName": name, "ProductionVariants": [variant] })
}

/// The sentence SageMaker refuses the type with: the type as the caller sent it, then the
/// fixed text naming the hosting that cannot run it and the specification to drop.
fn refusal(instance_type: &str) -> String {
    format!(
        "The instance type {instance_type} is not supported for an inference component \
         supported endpoint. Please disable the instance type specification."
    )
}

/// How the service states a configuration the account does not hold.
fn not_found(name: &str) -> String {
    format!("Could not find endpoint configuration \"{name}\".")
}

/// How the service states a MODEL the account does not hold.
fn model_not_found(model: &str) -> String {
    format!("Could not find model \"{model}\".")
}

/// A model name no `CreateModel` minted here. It satisfies `ModelName`'s modelled pattern, so
/// the boundary validator admits it and the handler is what resolves it.
const MISSING_MODEL: &str = "absent-model";

async fn given_model(emulator: &Emulator) {
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": MODEL, "PrimaryContainer": primary_container("demo:1") }),
        )
        .await;
}

/// RULE: a variant CONFIGURED FOR INFERENCE COMPONENTS that names a burstable instance type
/// is refused with the service's sentence, and NOTHING is stored — the configuration cannot
/// be read back, the name is still free for a corrected request, and what that request
/// created is what a later reader reports. A PLAIN model-hosted variant naming the same type
/// is stored and read back.
#[tokio::test]
async fn a_variant_naming_a_burstable_instance_type_stores_nothing() {
    let burstable = burstable_instance_types();
    assert!(
        !burstable.is_empty(),
        "case \"the modelled enum offers a burstable family\": expected at least one \
         burstable member, got none"
    );

    for refused_type in burstable {
        for (form, members, for_components) in variant_forms() {
            let case = format!("instance_type={refused_type} form={form:?}");
            let emulator = Emulator::new();
            given_model(&emulator).await;

            // The name the caller chose, asked for twice: once wrongly, once corrected.
            let name = "component-config";
            if !for_components {
                // A plain model-hosted variant asks for a fleet of the type it names, so the
                // configuration is stored and read back.
                let created = emulator
                    .ok(
                        "CreateEndpointConfig",
                        &config_body(name, refused_type, &members),
                    )
                    .await;
                assert_eq!(
                    str_field(&created, "EndpointConfigArn"),
                    format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
                    "case {case}: expected the create to mint the ARN, got {created:?}"
                );
                let described = emulator
                    .ok(
                        "DescribeEndpointConfig",
                        &json!({ "EndpointConfigName": name }),
                    )
                    .await;
                let reported = described["ProductionVariants"][0]["InstanceType"].as_str();
                assert_eq!(
                    reported,
                    Some(refused_type),
                    "case {case}: expected the stored instance type, got {reported:?}"
                );
                continue;
            }
            let (status, refused) = emulator
                .call(
                    "CreateEndpointConfig",
                    &config_body(name, refused_type, &members),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} with {refused:?}"
            );
            assert_eq!(
                message(&refused),
                refusal(refused_type),
                "case {case}: expected the service's sentence, got {:?}",
                message(&refused)
            );
            assert_eq!(
                refused.get("EndpointConfigArn"),
                None,
                "case {case}: a refused create mints no ARN, got {refused:?}"
            );

            // Nothing was stored: the reader reports the configuration does not exist.
            let (status, missing) = emulator
                .call(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            assert_eq!(
                (status, error_code(&missing).as_str()),
                (400, "ValidationException"),
                "case {case}: expected the describe refused, got {status} with {missing:?}"
            );
            assert_eq!(
                message(&missing),
                not_found(name),
                "case {case}: expected the not-found sentence, got {:?}",
                message(&missing)
            );

            // The name is still free: the corrected request, under the SAME name, is
            // accepted, and the reader reports what it created.
            let accepted_type = HOSTED_INSTANCE_TYPES[0];
            let created = emulator
                .ok(
                    "CreateEndpointConfig",
                    &config_body(name, accepted_type, &members),
                )
                .await;
            assert_eq!(
                str_field(&created, "EndpointConfigArn"),
                format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
                "case {case}: expected the corrected create to mint the ARN, got {created:?}"
            );

            let described = emulator
                .ok(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            let reported = described["ProductionVariants"][0]["InstanceType"].as_str();
            assert_eq!(
                reported,
                Some(accepted_type),
                "case {case}: expected the accepted variant's instance type, got {reported:?}"
            );
        }
    }
}

/// RULE: the refusal is a property of the pair — the instance FAMILY and the
/// inference-component configuration — and of nothing else: a type SageMaker hosts an
/// endpoint on is stored and read back in every variant form, including the ones a burstable
/// type is refused in.
#[tokio::test]
async fn an_instance_type_the_hosting_supports_is_stored_and_read_back() {
    let mut rows: Vec<(String, &str, Value)> = Vec::new();
    for hosted in HOSTED_INSTANCE_TYPES {
        for (form, members, _for_components) in variant_forms() {
            rows.push((format!("{hosted} with {form}"), hosted, members));
        }
    }

    for (index, (case, instance_type, members)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        given_model(&emulator).await;
        let name = format!("cfg{index}");

        let created = emulator
            .ok(
                "CreateEndpointConfig",
                &config_body(&name, instance_type, &members),
            )
            .await;
        assert_eq!(
            str_field(&created, "EndpointConfigArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
            "case {case:?}: expected the create to mint the ARN, got {created:?}"
        );

        let described = emulator
            .ok(
                "DescribeEndpointConfig",
                &json!({ "EndpointConfigName": name }),
            )
            .await;
        let reported = described["ProductionVariants"][0]["InstanceType"].as_str();
        assert_eq!(
            reported,
            Some(instance_type),
            "case {case:?}: expected the stored instance type, got {reported:?}"
        );
    }
}

/// RULE: the refused create WRITES NOTHING, so the name it asked for holds afterwards
/// exactly what it held before — for every reader of it, not only the describe: the lister
/// does not report it, the deleter and a deployment from it report it absent when it held
/// nothing, and when it already held a configuration an accepted create stored, that
/// configuration is replayed unchanged, instance type included.
#[tokio::test]
async fn a_refused_create_leaves_the_name_exactly_as_it_found_it() {
    for refused_type in burstable_instance_types() {
        for (form, members, for_components) in variant_forms() {
            if !for_components {
                // A plain model-hosted variant earns no refusal, so there is nothing for
                // this rule to say about it; the suite's first test stores and reads it back.
                continue;
            }
            let case = format!("instance_type={refused_type} form={form:?}");
            let name = "component-config";

            // The name held NOTHING: after the refusal every reader still says so.
            let emulator = Emulator::new();
            given_model(&emulator).await;
            let (status, refused) = emulator
                .call(
                    "CreateEndpointConfig",
                    &config_body(name, refused_type, &members),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused), message(&refused)),
                (400, "ValidationException".to_string(), refusal(refused_type)),
                "case {case}: expected the service's refusal, got {status} with {refused:?}"
            );

            let listed = emulator.ok("ListEndpointConfigs", &json!({})).await;
            let summaries = listed["EndpointConfigs"].as_array();
            assert_eq!(
                summaries.map(Vec::len),
                Some(0),
                "case {case}: a refused create is listed nowhere, got {listed:?}"
            );

            let (status, undeletable) = emulator
                .call(
                    "DeleteEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            assert_eq!(
                (status, error_code(&undeletable), message(&undeletable)),
                (400, "ValidationException".to_string(), not_found(name)),
                "case {case}: expected the delete refused as absent, got {status} with \
                 {undeletable:?}"
            );

            let (status, undeployable) = emulator
                .call(
                    "CreateEndpoint",
                    &json!({ "EndpointName": "component-endpoint", "EndpointConfigName": name }),
                )
                .await;
            assert_eq!(
                (status, error_code(&undeployable), message(&undeployable)),
                (400, "ValidationException".to_string(), not_found(name)),
                "case {case}: expected no endpoint deployable from the refused name, got \
                 {status} with {undeployable:?}"
            );

            // The name HELD a configuration: the refusal neither replaces nor removes it.
            let emulator = Emulator::new();
            given_model(&emulator).await;
            let stored_type = HOSTED_INSTANCE_TYPES[1];
            emulator
                .ok(
                    "CreateEndpointConfig",
                    &config_body(name, stored_type, &members),
                )
                .await;
            let (status, refused) = emulator
                .call(
                    "CreateEndpointConfig",
                    &config_body(name, refused_type, &members),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused), message(&refused)),
                (400, "ValidationException".to_string(), refusal(refused_type)),
                "case {case}: expected the service's refusal over an occupied name, got \
                 {status} with {refused:?}"
            );

            let described = emulator
                .ok(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            let reported = described["ProductionVariants"][0]["InstanceType"].as_str();
            assert_eq!(
                reported,
                Some(stored_type),
                "case {case}: expected the configuration the accepted create stored, got \
                 {reported:?}"
            );
            let listed = emulator.ok("ListEndpointConfigs", &json!({})).await;
            let names: Vec<&str> = listed["EndpointConfigs"]
                .as_array()
                .map(|summaries| {
                    summaries
                        .iter()
                        .filter_map(|summary| summary["EndpointConfigName"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                names,
                vec![name],
                "case {case}: expected only the stored configuration listed, got {listed:?}"
            );
        }
    }
}

/// RULE: the rule holds for EVERY variant list a configuration carries — a SHADOW variant
/// configured for inference components that names a burstable instance type is refused with
/// the same sentence and the configuration is stored nowhere, while a plain shadow variant
/// naming the same type is stored.
#[tokio::test]
async fn a_shadow_variant_carries_the_same_rule() {
    for refused_type in burstable_instance_types() {
        for (form, members, for_components) in variant_forms() {
            let case = format!("shadow instance_type={refused_type} form={form:?}");
            let emulator = Emulator::new();
            given_model(&emulator).await;

            let name = "shadow-config";
            // The production variant names a type the hosting supports, so the only reason
            // to refuse is the SHADOW variant. A configuration using shadow variants names
            // one of each ("you can only specify one variant for ProductionVariants and one
            // variant for ShadowProductionVariants").
            let mut body = config_body(name, HOSTED_INSTANCE_TYPES[1], &members);
            body["ShadowProductionVariants"] =
                config_body(name, refused_type, &members)["ProductionVariants"].clone();
            body["ShadowProductionVariants"][0]["VariantName"] = json!("Shadow");

            if !for_components {
                let created = emulator.ok("CreateEndpointConfig", &body).await;
                assert_eq!(
                    str_field(&created, "EndpointConfigArn"),
                    format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
                    "case {case}: expected the create to mint the ARN, got {created:?}"
                );
                continue;
            }

            let (status, refused) = emulator.call("CreateEndpointConfig", &body).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} with {refused:?}"
            );
            assert_eq!(
                message(&refused),
                refusal(refused_type),
                "case {case}: expected the service's sentence, got {:?}",
                message(&refused)
            );

            let (status, missing) = emulator
                .call(
                    "DescribeEndpointConfig",
                    &json!({ "EndpointConfigName": name }),
                )
                .await;
            assert_eq!(
                (status, error_code(&missing).as_str()),
                (400, "ValidationException"),
                "case {case}: expected the describe refused, got {status} with {missing:?}"
            );
            assert_eq!(
                message(&missing),
                not_found(name),
                "case {case}: expected the not-found sentence, got {:?}",
                message(&missing)
            );
        }
    }
}

/// The same body with every dangling `ModelName` pointed at the model that DOES exist, in
/// both variant lists: the one input difference between a request whose reference does not
/// resolve and the same request whose reference does.
fn with_the_model_present(body: &Value) -> Value {
    let mut body = body.clone();
    for list in ["ProductionVariants", "ShadowProductionVariants"] {
        let Some(variants) = body.get_mut(list).and_then(Value::as_array_mut) else {
            continue;
        };
        for variant in variants {
            if variant.get("ModelName").and_then(Value::as_str) == Some(MISSING_MODEL) {
                variant["ModelName"] = json!(MODEL);
            }
        }
    }
    body
}

/// RULE: a create resolves the resources its request REFERENCES before it judges what that
/// request asks for, so a variant naming a model the account does not hold is refused with
/// `Could not find model "<ModelName>".` whatever instance type it, or any sibling or shadow
/// variant, also names — and the instance-type sentence is reached only once every named
/// model resolves. Each case asserts both halves over one body: with the reference dangling
/// and with it pointed at a model that exists.
#[tokio::test]
async fn a_model_a_variant_names_is_resolved_before_the_instance_type_rule() {
    let name = "order-config";
    // Rows: which variant carries the dangling reference (the burstable variant itself, a
    // sibling production variant, the shadow variant) x the burstable type x the variant form.
    let mut rows: Vec<(String, Value, bool, &str)> = Vec::new();
    for refused_type in burstable_instance_types() {
        for (form, members, for_components) in variant_forms() {
            let base = config_body(name, refused_type, &members);

            // The variant that asks for the burstable fleet names the missing model itself —
            // open to every form that leaves the variant a model to name.
            if base["ProductionVariants"][0].get("ModelName").is_some() {
                let mut body = base.clone();
                body["ProductionVariants"][0]["ModelName"] = json!(MISSING_MODEL);
                rows.push((
                    format!("{form}, {refused_type}, dangling model on that variant"),
                    body,
                    for_components,
                    refused_type,
                ));
            }

            // A SIBLING production variant names it, so the dangling reference and the
            // burstable fleet sit on different variants.
            let mut body = base.clone();
            body["ProductionVariants"]
                .as_array_mut()
                .expect("the body carries a list of production variants")
                .push(json!({
                    "VariantName": "Second",
                    "ModelName": MISSING_MODEL,
                    "InitialInstanceCount": 1,
                    "InstanceType": HOSTED_INSTANCE_TYPES[2],
                }));
            rows.push((
                format!("{form}, {refused_type}, dangling model on a sibling variant"),
                body,
                for_components,
                refused_type,
            ));

            // The SHADOW variant names it ("you can only specify one variant for
            // ProductionVariants and one variant for ShadowProductionVariants").
            let mut body = base.clone();
            body["ShadowProductionVariants"] = json!([{
                "VariantName": "Shadow",
                "ModelName": MISSING_MODEL,
                "InitialInstanceCount": 1,
                "InstanceType": HOSTED_INSTANCE_TYPES[3],
            }]);
            rows.push((
                format!("{form}, {refused_type}, dangling model on the shadow variant"),
                body,
                for_components,
                refused_type,
            ));
        }
    }

    for (case, body, for_components, refused_type) in rows {
        let emulator = Emulator::new();
        given_model(&emulator).await;

        let (status, refused) = emulator.call("CreateEndpointConfig", &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {refused:?}"
        );
        assert_eq!(
            message(&refused),
            model_not_found(MISSING_MODEL),
            "case {case:?}: expected the model-not-found sentence, got {:?}",
            message(&refused)
        );

        // The refused create stored nothing, so the name is free for the corrected request.
        let (status, missing) = emulator
            .call(
                "DescribeEndpointConfig",
                &json!({ "EndpointConfigName": name }),
            )
            .await;
        assert_eq!(
            (status, message(&missing)),
            (400, not_found(name)),
            "case {case:?}: expected the refused create to store nothing, got {status} with \
             {missing:?}"
        );

        // With the reference resolving, the request is judged on what it ASKS FOR: the
        // instance-type sentence where the variant is configured for inference components,
        // and the configuration stored where it is not.
        let resolved = with_the_model_present(&body);
        let (status, answered) = emulator.call("CreateEndpointConfig", &resolved).await;
        if for_components {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: with the model present, expected the instance-type refusal, \
                 got {status} with {answered:?}"
            );
            assert_eq!(
                message(&answered),
                refusal(refused_type),
                "case {case:?}: with the model present, expected the instance-type sentence, \
                 got {:?}",
                message(&answered)
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: with the model present, a plain model-hosted variant is \
                 stored, got {status} with {answered:?}"
            );
            assert_eq!(
                str_field(&answered, "EndpointConfigArn"),
                format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint-config/{name}"),
                "case {case:?}: expected the create to mint the ARN, got {answered:?}"
            );
        }
    }
}
