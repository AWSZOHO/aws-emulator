// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateEndpointWeightsAndCapacities`: changing the weight and
//! the capacity of the variants an endpoint is already serving, IN PLACE.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, reusing
//! the harness in [`crate::inference_deployment_lifecycle`], so what these tests exercise
//! is what a real SDK client gets.
//!
//! The rules asserted, each over a TABLE of inputs rather than one recorded call:
//!
//! * a change asked for on a serving endpoint reports the values it asked for as each
//!   named variant's DESIRED ones and keeps reporting the fleet that is serving as the
//!   CURRENT ones, with the endpoint `Updating` and the configuration it serves unchanged;
//!   from the instant the clock owes the change complete the endpoint is `InService` and
//!   every current value is the one that was asked for;
//! * a variant name the endpoint configuration being served does not declare is refused
//!   `ValidationException` (HTTP 400) naming every such name and that configuration, and
//!   the fleet keeps running exactly what it was running;
//! * the members apply to the form of variant they size — concurrency to a serverless
//!   variant, an instance count to one running on instances — and a change past the
//!   account's hosting quota for the type a variant runs on is refused with the limit
//!   failure the operation models.
//!
//! Nothing here is weighed against how fast this host ran it: the change is waited for by
//! reading the endpoint again until it reports the status asked of it, under a deadline far
//! longer than the span this state gives a change.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::endpoint_hosting_quota::over_quota;
use crate::inference_deployment_lifecycle::{
    error_code, message, primary_container, str_field, Emulator,
};

/// How long a change is polled for before a case fails, and how often it is looked at. What
/// is waited for is the CONDITION, re-read in a loop, so a loaded host cannot fail a case
/// the clock would have served; the budget is far longer than any span this state gives a
/// change.
const SETTLE_DEADLINE: Duration = Duration::from_secs(180);
const SETTLE_POLL: Duration = Duration::from_millis(20);

/// The model every configuration below hosts.
const MODEL: &str = "weights-model";

/// The emulator's per-instance-type hosting bound for a type whose published default is not
/// zero, which is what the growth a change asks for is measured against.
const DEFAULT_QUOTA: i64 =
    service_com_amazonaws_sagemaker_sagemaker::state::DEFAULT_ENDPOINT_USAGE_QUOTA;

/// An instance-based production variant: it provisions `instances` instances of
/// `instance_type` and carries `weight` when one is given.
fn instance_variant(name: &str, instances: i64, weight: Option<f64>, instance_type: &str) -> Value {
    let mut variant = json!({
        "VariantName": name,
        "ModelName": MODEL,
        "InitialInstanceCount": instances,
        "InstanceType": instance_type,
    });
    if let Some(weight) = weight {
        variant["InitialVariantWeight"] = json!(weight);
    }
    variant
}

/// A serverless production variant. `MemorySizeInMB` is `@range 1024..6144`,
/// `MaxConcurrency` `@range 1..200` and `ProvisionedConcurrency` `@range 1..200`
/// (`smithy_query(query="shape",shape="ProductionVariantServerlessConfig")`).
fn serverless_variant(name: &str, memory_mb: i64, max_concurrency: i64) -> Value {
    json!({
        "VariantName": name,
        "ModelName": MODEL,
        "ServerlessConfig": {
            "MemorySizeInMB": memory_mb,
            "MaxConcurrency": max_concurrency,
        },
    })
}

/// Create `MODEL`, the configuration `config` with `variants`, and an endpoint on it polled
/// to `InService`; answer the endpoint's ARN.
async fn given_serving_endpoint(
    emulator: &Emulator,
    case: &str,
    endpoint: &str,
    config: &str,
    variants: &[Value],
) -> String {
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": MODEL, "PrimaryContainer": primary_container("demo:1") }),
        )
        .await;
    emulator
        .ok(
            "CreateEndpointConfig",
            &json!({ "EndpointConfigName": config, "ProductionVariants": variants }),
        )
        .await;
    let created = emulator
        .ok(
            "CreateEndpoint",
            &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
        )
        .await;
    poll_until(emulator, case, endpoint, "InService").await;
    str_field(&created, "EndpointArn")
}

/// Read `endpoint` until it reports `wanted`, answering that reading — the wait is on the
/// CONDITION, never on a span, so a slow host cannot fail a case the clock would serve.
async fn poll_until(emulator: &Emulator, case: &str, endpoint: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let body = json!({ "EndpointName": endpoint });
    loop {
        let read = emulator.ok("DescribeEndpoint", &body).await;
        if str_field(&read, "EndpointStatus") == wanted {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the endpoint never reached {wanted}; last read {read}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The entry of `desired` that names `variant`, if the change named it at all.
fn asked_for<'desired>(desired: &'desired [Value], variant: &str) -> Option<&'desired Value> {
    desired
        .iter()
        .find(|entry| entry.get("VariantName").and_then(Value::as_str) == Some(variant))
}

/// The summary of the variant named `name` in a reported summary list.
fn summary_of<'reported>(case: &str, reported: &'reported Value, name: &str) -> &'reported Value {
    let listed = reported
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a summary list, got {reported}"));
    listed
        .iter()
        .find(|summary| summary.get("VariantName").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| panic!("case {case:?}: expected a summary for {name}, got {reported}"))
}

/// The weight the variant body `config` serves: `InitialVariantWeight`, whose model doc says
/// "If unspecified, it defaults to 1.0".
fn serving_weight(config: &Value) -> f64 {
    config
        .get("InitialVariantWeight")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
}

/// The serverless configuration the variant `config` serves once `asked` has been applied to
/// it: the two concurrency members the update config carries, over the configuration the
/// variant was created with — so a member the change omits keeps the value it serves, and
/// `MemorySizeInMB`, which no update config carries, is the one it was created with.
fn wanted_serverless(config: &Value, asked: Option<&Value>) -> Option<Value> {
    let mut wanted = config.get("ServerlessConfig")?.clone();
    let update = asked.and_then(|entry| entry.get("ServerlessUpdateConfig"));
    for member in ["MaxConcurrency", "ProvisionedConcurrency"] {
        if let Some(value) = update.and_then(|update| update.get(member)) {
            wanted[member] = value.clone();
        }
    }
    Some(wanted)
}

/// Assert the summaries `reported` for the fleet `variants` declares, given the change
/// `desired` asked for: every DESIRED member is what the change asked for (or what the
/// variant already serves, for a member it did not name), and every CURRENT member is what
/// the fleet is serving until the change is `settled`, from when it is the desired one.
fn assert_summaries(
    case: &str,
    label: &str,
    variants: &[Value],
    desired: &[Value],
    reported: Option<&Value>,
    settled: bool,
) {
    let reported = reported
        .unwrap_or_else(|| panic!("case {case:?}: expected {label} to be reported, got nothing"));
    assert_eq!(
        reported.as_array().map(Vec::len),
        Some(variants.len()),
        "case {case:?}: expected {label} to carry one summary per variant, got {reported}"
    );
    for config in variants {
        let name = config
            .get("VariantName")
            .and_then(Value::as_str)
            .expect("the row declares a variant name");
        let asked = asked_for(desired, name);
        let got = summary_of(case, reported, name);

        // The weight: what the change asked for, or the one the variant serves.
        let serving = serving_weight(config);
        let wanted = asked
            .and_then(|entry| entry.get("DesiredWeight"))
            .and_then(Value::as_f64)
            .unwrap_or(serving);
        assert_eq!(
            got.get("DesiredWeight").and_then(Value::as_f64),
            Some(wanted),
            "case {case:?}: expected {label}/{name} DesiredWeight {wanted}, got {got}"
        );
        let current = if settled { wanted } else { serving };
        assert_eq!(
            got.get("CurrentWeight").and_then(Value::as_f64),
            Some(current),
            "case {case:?}: expected {label}/{name} CurrentWeight {current}, got {got}"
        );

        // The capacity: a variant provisioning no instances reports none as desired, and
        // zero as the number associated with it.
        let declared = config.get("InitialInstanceCount").and_then(Value::as_i64);
        let wanted = asked
            .and_then(|entry| entry.get("DesiredInstanceCount"))
            .and_then(Value::as_i64)
            .or(declared);
        assert_eq!(
            got.get("DesiredInstanceCount").and_then(Value::as_i64),
            wanted,
            "case {case:?}: expected {label}/{name} DesiredInstanceCount {wanted:?}, got {got}"
        );
        let current = if settled {
            wanted.or(Some(declared.unwrap_or(0)))
        } else {
            Some(declared.unwrap_or(0))
        };
        assert_eq!(
            got.get("CurrentInstanceCount").and_then(Value::as_i64),
            current,
            "case {case:?}: expected {label}/{name} CurrentInstanceCount {current:?}, got {got}"
        );

        // The serverless concurrency: only a serverless variant reports one at all.
        let wanted = wanted_serverless(config, asked);
        assert_eq!(
            got.get("DesiredServerlessConfig"),
            wanted.as_ref(),
            "case {case:?}: expected {label}/{name} DesiredServerlessConfig {wanted:?}, got {got}"
        );
        let current = if settled {
            wanted
        } else {
            config.get("ServerlessConfig").cloned()
        };
        assert_eq!(
            got.get("CurrentServerlessConfig"),
            current.as_ref(),
            "case {case:?}: expected {label}/{name} CurrentServerlessConfig {current:?}, got {got}"
        );
    }
}

/// One row of the change table: the fleet the endpoint is created with and the change asked
/// of it.
struct Row {
    case: &'static str,
    variants: Vec<Value>,
    desired: Vec<Value>,
}

/// The rows differ along what the rule generalises over: the form of the variant
/// (serverless or instance-based), which of the three members the change names, the value
/// each asks for (up, down, and the published concurrency bounds), how many variants the
/// fleet has, and how many of them the change names.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the weight alone of an instance variant",
            variants: vec![instance_variant("AllTraffic", 2, None, "ml.m5.large")],
            desired: vec![json!({ "VariantName": "AllTraffic", "DesiredWeight": 0.5 })],
        },
        Row {
            case: "the capacity alone of an instance variant, scaled up",
            variants: vec![instance_variant("AllTraffic", 2, Some(3.5), "ml.m5.large")],
            desired: vec![json!({ "VariantName": "AllTraffic", "DesiredInstanceCount": 5 })],
        },
        Row {
            case: "the capacity alone of an instance variant, scaled in",
            variants: vec![instance_variant("AllTraffic", 4, None, "ml.c5.xlarge")],
            desired: vec![json!({ "VariantName": "AllTraffic", "DesiredInstanceCount": 1 })],
        },
        Row {
            case: "the weight and the capacity of one instance variant together",
            variants: vec![instance_variant("AllTraffic", 1, Some(1.0), "ml.m5.large")],
            desired: vec![json!({
                "VariantName": "AllTraffic",
                "DesiredWeight": 2.0,
                "DesiredInstanceCount": 3,
            })],
        },
        Row {
            case: "the concurrency alone of a serverless variant, at the published maximum",
            variants: vec![serverless_variant("AllTraffic", 2048, 4)],
            desired: vec![json!({
                "VariantName": "AllTraffic",
                "ServerlessUpdateConfig": { "MaxConcurrency": 200 },
            })],
        },
        Row {
            case: "the weight and the concurrency of a serverless variant together",
            variants: vec![serverless_variant("AllTraffic", 6144, 20)],
            desired: vec![json!({
                "VariantName": "AllTraffic",
                "DesiredWeight": 0.25,
                "ServerlessUpdateConfig": {
                    "MaxConcurrency": 1,
                    "ProvisionedConcurrency": 1,
                },
            })],
        },
        Row {
            case: "provisioned concurrency alone, keeping the maximum the variant serves",
            variants: vec![serverless_variant("AllTraffic", 1024, 200)],
            desired: vec![json!({
                "VariantName": "AllTraffic",
                "ServerlessUpdateConfig": { "ProvisionedConcurrency": 200 },
            })],
        },
        Row {
            case: "one variant of a two-variant fleet",
            variants: vec![
                instance_variant("Blue", 1, Some(1.0), "ml.m5.large"),
                instance_variant("Green", 1, Some(0.0), "ml.m5.large"),
            ],
            desired: vec![json!({ "VariantName": "Green", "DesiredWeight": 1.0 })],
        },
        Row {
            case: "both variants of a mixed fleet, each by a different member",
            variants: vec![
                serverless_variant("Serverless", 3072, 5),
                instance_variant("Provisioned", 2, Some(2.0), "ml.m5.large"),
            ],
            desired: vec![
                json!({
                    "VariantName": "Serverless",
                    "ServerlessUpdateConfig": { "MaxConcurrency": 7 },
                }),
                json!({ "VariantName": "Provisioned", "DesiredInstanceCount": 1 }),
            ],
        },
    ]
}

/// RULE: `UpdateEndpointWeightsAndCapacities` changes the weight and the capacity of the
/// variants an endpoint is already serving IN PLACE — the endpoint goes `Updating`, keeps
/// serving the configuration it was serving and keeps reporting the fleet that is running
/// as every variant's CURRENT values while reporting what was asked for as its DESIRED
/// ones, and from the instant the clock owes the change complete it is `InService` with
/// each current value the one that was asked for. The ARN it answers is the endpoint's own.
#[tokio::test]
async fn a_weight_and_capacity_change_applies_in_place_once_the_clock_owes_it() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        let endpoint_arn =
            given_serving_endpoint(&emulator, case, "weights-ep", "weights-cfg", &row.variants)
                .await;

        let answered = emulator
            .ok(
                "UpdateEndpointWeightsAndCapacities",
                &json!({
                    "EndpointName": "weights-ep",
                    "DesiredWeightsAndCapacities": row.desired,
                }),
            )
            .await;
        assert_eq!(
            str_field(&answered, "EndpointArn"),
            endpoint_arn,
            "case {case:?}: the change answers the endpoint's own ARN, got {answered}"
        );

        // While the change is in flight the fleet is still running what it was running, and
        // nothing is being DEPLOYED: no configuration changed hands.
        let updating = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": "weights-ep" }))
            .await;
        assert_eq!(
            str_field(&updating, "EndpointStatus"),
            "Updating",
            "case {case:?}: the endpoint is Updating until the change is due, got {updating}"
        );
        assert_eq!(
            str_field(&updating, "EndpointConfigName"),
            "weights-cfg",
            "case {case:?}: the configuration being served is unchanged, got {updating}"
        );
        assert!(
            updating.get("PendingDeploymentSummary").is_none(),
            "case {case:?}: an in-place change deploys no configuration, got {updating}"
        );
        assert_summaries(
            case,
            "ProductionVariants while updating",
            &row.variants,
            &row.desired,
            updating.get("ProductionVariants"),
            false,
        );

        // Once the change the clock owed falls due, every variant serves what it was asked
        // to serve, and the endpoint still serves its own configuration.
        let settled = poll_until(&emulator, case, "weights-ep", "InService").await;
        assert_eq!(
            str_field(&settled, "EndpointConfigName"),
            "weights-cfg",
            "case {case:?}: an in-place change leaves the configuration served, got {settled}"
        );
        assert_summaries(
            case,
            "ProductionVariants once settled",
            &row.variants,
            &row.desired,
            settled.get("ProductionVariants"),
            true,
        );

        // Read twice: what the change wrote is stored, not an artefact of the first read.
        let again = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": "weights-ep" }))
            .await;
        assert_eq!(
            again.get("ProductionVariants"),
            settled.get("ProductionVariants"),
            "case {case:?}: a second read reports the same fleet, got {again}"
        );
    }
}

/// RULE: a variant name the endpoint configuration being served does not declare is refused
/// `ValidationException` (HTTP 400) naming EVERY such name, in the order the request sent
/// them, and the configuration they are not in; nothing the request asked for is applied.
#[tokio::test]
async fn naming_a_variant_the_served_configuration_does_not_declare_is_refused() {
    // Rows differ along how many names are wrong, where they sit in the request, and
    // whether the request also names a variant the fleet does carry.
    let rows: [(&str, Vec<Value>, &str); 4] = [
        (
            "the only name is unknown",
            vec![json!({ "VariantName": "absent", "DesiredWeight": 1.0 })],
            "The variant name(s) \"absent\" is/are not present within endpoint configuration \
             \"refused-cfg\".",
        ),
        (
            "an unknown name after a known one",
            vec![
                json!({ "VariantName": "Blue", "DesiredWeight": 0.5 }),
                json!({ "VariantName": "Teal", "DesiredInstanceCount": 2 }),
            ],
            "The variant name(s) \"Teal\" is/are not present within endpoint configuration \
             \"refused-cfg\".",
        ),
        (
            "an unknown name before a known one",
            vec![
                json!({ "VariantName": "blue", "DesiredWeight": 0.5 }),
                json!({ "VariantName": "Green", "DesiredWeight": 0.5 }),
            ],
            "The variant name(s) \"blue\" is/are not present within endpoint configuration \
             \"refused-cfg\".",
        ),
        (
            "every name is unknown",
            vec![
                json!({ "VariantName": "Red", "DesiredWeight": 0.5 }),
                json!({ "VariantName": "Amber", "DesiredInstanceCount": 2 }),
            ],
            "The variant name(s) \"Red\", \"Amber\" is/are not present within endpoint \
             configuration \"refused-cfg\".",
        ),
    ];

    let variants = vec![
        instance_variant("Blue", 2, Some(1.0), "ml.m5.large"),
        instance_variant("Green", 1, Some(0.0), "ml.m5.large"),
    ];

    for (case, desired, expected) in rows {
        let emulator = Emulator::new();
        given_serving_endpoint(&emulator, case, "refused-ep", "refused-cfg", &variants).await;
        let serving = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": "refused-ep" }))
            .await;

        let (status, body) = emulator
            .call(
                "UpdateEndpointWeightsAndCapacities",
                &json!({
                    "EndpointName": "refused-ep",
                    "DesiredWeightsAndCapacities": desired,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} {body}"
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected the refusal to name every unknown variant and the \
             configuration, got {body}"
        );

        // A refused request changes nothing: not even the variant it named correctly.
        let after = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": "refused-ep" }))
            .await;
        assert_eq!(
            str_field(&after, "EndpointStatus"),
            "InService",
            "case {case:?}: a refused change leaves the endpoint serving, got {after}"
        );
        assert_eq!(
            after.get("ProductionVariants"),
            serving.get("ProductionVariants"),
            "case {case:?}: a refused change leaves the fleet as it was, got {after}"
        );
    }
}

/// RULE (the same rule, at the edges the operation models): a change is admitted only
/// against a resource this account holds, against a variant of the form the member it
/// names sizes, and within the account's hosting quota for the instance type a variant
/// runs on — each refusal naming what it refused and leaving the fleet as it was.
#[tokio::test]
async fn a_change_the_account_cannot_satisfy_is_refused_and_changes_nothing() {
    // Rows differ along WHICH precondition fails and which error channel reports it: an
    // endpoint the account does not hold, a member that does not size the variant's form
    // (either way round), and a capacity past the account's hosting quota.
    let rows: [(&str, &str, Value, &str, &str); 4] = [
        (
            "an endpoint the account does not hold",
            "absent-ep",
            json!({ "VariantName": "Provisioned", "DesiredWeight": 1.0 }),
            "ValidationException",
            "Could not find endpoint \"absent-ep\".",
        ),
        (
            "concurrency asked of a variant running on instances",
            "edge-ep",
            json!({
                "VariantName": "Provisioned",
                "ServerlessUpdateConfig": { "MaxConcurrency": 8 },
            }),
            "ValidationException",
            "Cannot apply ServerlessUpdateConfig to variant \"Provisioned\" on endpoint \
             \"<arn>\": the variant is not configured for serverless inference.",
        ),
        (
            "an instance count asked of a serverless variant",
            "edge-ep",
            json!({ "VariantName": "Serverless", "DesiredInstanceCount": 2 }),
            "ValidationException",
            "Cannot apply DesiredInstanceCount to variant \"Serverless\" on endpoint \
             \"<arn>\": the variant is configured for serverless inference.",
        ),
        (
            "a capacity past the account's hosting quota",
            "edge-ep",
            json!({
                "VariantName": "Provisioned",
                "DesiredInstanceCount": DEFAULT_QUOTA + 1,
            }),
            "ResourceLimitExceeded",
            "<quota>",
        ),
    ];

    let variants = vec![
        serverless_variant("Serverless", 2048, 4),
        instance_variant("Provisioned", 1, Some(1.0), "ml.m5.large"),
    ];

    for (case, endpoint, desired, code, expected) in rows {
        let emulator = Emulator::new();
        let endpoint_arn =
            given_serving_endpoint(&emulator, case, "edge-ep", "edge-cfg", &variants).await;
        let serving = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": "edge-ep" }))
            .await;

        let (status, body) = emulator
            .call(
                "UpdateEndpointWeightsAndCapacities",
                &json!({
                    "EndpointName": endpoint,
                    "DesiredWeightsAndCapacities": [desired],
                }),
            )
            .await;
        // The hosting refusal states the quota, its limit, what the account already holds
        // and the growth this change asks for; the others are built per row.
        let expected = match expected {
            "<quota>" => over_quota("ml.m5.large", DEFAULT_QUOTA, 1, DEFAULT_QUOTA),
            other => other.replace("<arn>", &endpoint_arn),
        };
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected a 400 {code}, got {status} {body}"
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected the refusal to name what it refused, got {body}"
        );

        let after = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": "edge-ep" }))
            .await;
        assert_eq!(
            str_field(&after, "EndpointStatus"),
            "InService",
            "case {case:?}: a refused change leaves the endpoint serving, got {after}"
        );
        assert_eq!(
            after.get("ProductionVariants"),
            serving.get("ProductionVariants"),
            "case {case:?}: a refused change leaves the fleet as it was, got {after}"
        );
    }
}

/// RULE: an endpoint that is not serving is part-way through a change of its own, so
/// another cannot be started over it — the second change is refused and the first one still
/// completes, which is what makes the refusal a precondition rather than a lost write.
#[tokio::test]
async fn a_change_over_one_already_in_flight_is_refused_and_the_first_one_completes() {
    let case = "a second change while the first is in flight";
    let emulator = Emulator::new();
    let variants = vec![instance_variant("AllTraffic", 2, Some(1.0), "ml.m5.large")];
    let endpoint_arn =
        given_serving_endpoint(&emulator, case, "busy-ep", "busy-cfg", &variants).await;

    let first = vec![json!({ "VariantName": "AllTraffic", "DesiredInstanceCount": 4 })];
    emulator
        .ok(
            "UpdateEndpointWeightsAndCapacities",
            &json!({ "EndpointName": "busy-ep", "DesiredWeightsAndCapacities": first }),
        )
        .await;

    let (status, body) = emulator
        .call(
            "UpdateEndpointWeightsAndCapacities",
            &json!({
                "EndpointName": "busy-ep",
                "DesiredWeightsAndCapacities": [
                    json!({ "VariantName": "AllTraffic", "DesiredInstanceCount": 1 }),
                ],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected a 400 ValidationException, got {status} {body}"
    );
    assert_eq!(
        message(&body),
        format!("Cannot update in-progress endpoint \"{endpoint_arn}\"."),
        "case {case:?}: expected the refusal to name the endpoint being changed, got {body}"
    );

    // The change that WAS accepted still falls due, with the value it asked for.
    let settled = poll_until(&emulator, case, "busy-ep", "InService").await;
    assert_summaries(
        case,
        "ProductionVariants once settled",
        &variants,
        &first,
        settled.get("ProductionVariants"),
        true,
    );
}
