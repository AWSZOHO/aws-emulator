// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the `## Errors` census each operation of this service carries in
//! its module doc.
//!
//! The rule under test: a census entry is the operation's own contract for the shape it
//! names, so it has to state what THAT handler really answers it for — the condition, the
//! status this service answers at and the `ErrorCode` the answer carries — or state that the
//! operation never answers it. The generated line restating the model's documentation is not
//! that statement: the shapes an operation models are the shapes it MAY answer, and this
//! service answers some of them at a status their `@httpError` does not declare and does not
//! answer others at all, so a reader holding the generated line alone is told about shapes no
//! request can produce and misled about the status of the ones it can.
//!
//! The first test spans the class on the axis the rule generalises over — every operation of
//! this service crossed with every error shape its own census lists — and holds each entry
//! against whether the handler under it constructs that shape at all. The second drives the
//! operation this rule was filed against over the wire: every condition it answers, against
//! what its census predicts, including the shape its census states it never answers.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::fs;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{HYPERVISOR_NOT_FOUND, INVALID_PARAMETER, INVALID_RESOURCE_ARN};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, never_created_arn, REGION,
};
use crate::hypervisor_credentials::import_with;
use crate::validation_census_names_every_cause::{error_census, ops_dir};

/// The file names under `src/ops/`, one per operation of this service: everything but the
/// module declarations (`mod.rs`) and the shapes (`types/`).
fn operation_sources() -> Vec<String> {
    let mut sources: Vec<String> = fs::read_dir(ops_dir())
        .expect("the operations directory must be readable")
        .map(|entry| entry.expect("an operations directory entry must be readable").path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_string();
            (name.ends_with(".rs") && name != "mod.rs").then_some(name)
        })
        .collect();
    sources.sort();
    sources
}

/// The error shape one census entry is about, read off the bullet that opens it
/// (`` * `ShapeName` (HTTP nnn) — … ``); `None` for the prose an entry carries before the
/// first bullet.
fn census_shape(entry: &str) -> Option<&str> {
    entry.strip_prefix("* `")?.split('`').next()
}

/// Whether a census entry states that its operation does not answer the shape it names.
///
/// The crate words that several ways ("so this operation never answers it", "this shape is
/// not answered here"), so what is looked for is the statement and not one spelling of it.
fn states_it_is_not_answered(entry: &str) -> bool {
    let entry = entry.to_lowercase();
    ["never answer", "not answered", "does not answer", "cannot answer"]
        .iter()
        .any(|phrase| entry.contains(phrase))
}

/// The one census entry of `source` that is about `shape`.
fn census_entry_for(source: &str, shape: &str) -> String {
    let census = error_census(source);
    let mut matching = census
        .iter()
        .filter(|entry| census_shape(entry) == Some(shape));
    let entry = matching.next().unwrap_or_else(|| {
        panic!("case {source:?}: its ## Errors census must carry an entry for {shape}, got {census:?}")
    });
    assert!(
        matching.next().is_none(),
        "case {source:?}: one entry per shape, got several for {shape} in {census:?}"
    );
    entry.clone()
}

/// RULE: every entry of every operation's census says whether the operation answers the shape
/// it names — a shape no path of the handler constructs is stated as not answered, and a
/// shape the handler does construct is never stated that way.
///
/// The span is the whole class: every operation file of this service crossed with every shape
/// its own census lists, so an operation added or a bullet left as generated text fails here.
#[test]
fn every_census_entry_says_whether_its_operation_answers_the_shape() {
    let mut checked = 0usize;
    for source in operation_sources() {
        let text = fs::read_to_string(ops_dir().join(&source))
            .unwrap_or_else(|error| panic!("case {source:?}: the file must be readable, got {error}"));
        for entry in error_census(&source) {
            let Some(shape) = census_shape(&entry) else {
                continue;
            };
            // The handler names its own generated enum to build a modelled failure
            // (`<Operation>ErrorModeled::<Shape>`), whether it builds the shape itself or
            // hands the variant to one of `crate::state`'s refusal constructors, and that
            // operation is implemented in this ONE file — so the variant's absence from the
            // whole file is the fact that no request can be answered with it.
            let constructed = text.contains(&format!("Modeled::{shape}"));
            let case = format!("{source} / {shape}");
            if constructed {
                assert!(
                    !states_it_is_not_answered(&entry),
                    "case {case:?}: the handler answers this shape, so its census entry must \
                     not state that it does not, got {entry:?}"
                );
            } else {
                assert!(
                    states_it_is_not_answered(&entry),
                    "case {case:?}: no path of the handler constructs this shape, so its \
                     census entry must state that the operation does not answer it, got \
                     {entry:?}"
                );
            }
            checked += 1;
        }
    }
    assert!(
        checked > 1,
        "case the operations directory: the census of every operation must have been read, \
         checked {checked} entries"
    );
}

/// One condition of the operation this rule was filed against, and what its census has to
/// predict for it.
struct Answer {
    /// What the request states.
    case: &'static str,
    /// The request, every member inside its modelled constraints so the handler is reached.
    body: Value,
    /// The status, the error shape and the `ErrorCode` the answer carries.
    status: u16,
    shape: &'static str,
    error_code: &'static str,
    /// What the census entry for that shape must state: the status this service answers at
    /// and the name of the constant the `ErrorCode` is read off.
    census_states: &'static [&'static str],
}

/// RULE, for the operation it was filed against: every answer a client can get from
/// `TestHypervisorConfiguration` is the answer its own census predicts — the shape, the status
/// and the `ErrorCode` — and the shape the census states it never answers is answered to no
/// request.
///
/// The rows span the conditions this handler decides: the host half (the missing hypervisor,
/// at a status the shape's `@httpError` does not declare), the resource-identifier gate (two
/// ways an ARN identifies no gateway of this endpoint), the gateway half and the credentials
/// half (one refusal of the configuration under test from either end).
#[tokio::test]
async fn the_configuration_tests_census_predicts_every_answer_a_client_can_get() {
    const SOURCE: &str = "test_hypervisor_configuration.rs";

    let engine = build_engine();
    let router = build_router(&engine);

    let gateway = create(&router, "gw-error-census").await;
    // A host whose record states no credentials, so a test of it turns on the host alone, and
    // one whose record states a pair, so a test of it turns on the credentials.
    let open_host = "198.51.100.180";
    import_with(&router, "hv-error-census", open_host, None, None).await;
    let guarded_host = "198.51.100.181";
    import_with(
        &router,
        "hv-error-census-creds",
        guarded_host,
        Some("Administrator@vsphere.local"),
        Some("Pa55word!"),
    )
    .await;

    let answers = [
        Answer {
            case: "a host this endpoint holds no configuration for",
            body: json!({ "GatewayArn": gateway, "Host": "203.0.113.180" }),
            status: 400,
            shape: "ResourceNotFoundException",
            error_code: HYPERVISOR_NOT_FOUND,
            census_states: &["HTTP 400", "HYPERVISOR_NOT_FOUND"],
        },
        Answer {
            case: "a GatewayArn of another region",
            body: json!({
                "GatewayArn": format!(
                    "arn:aws:backup-gateway:us-east-1:{}:gateway/bgw-0000000000000180",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "Host": open_host,
            }),
            status: 400,
            shape: "ValidationException",
            error_code: INVALID_RESOURCE_ARN,
            census_states: &["INVALID_RESOURCE_ARN"],
        },
        Answer {
            case: "a GatewayArn whose resource type is not a gateway",
            body: json!({
                "GatewayArn": format!(
                    "arn:aws:backup-gateway:{REGION}:{}:hypervisor/hv-0000000000000180",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "Host": open_host,
            }),
            status: 400,
            shape: "ValidationException",
            error_code: INVALID_RESOURCE_ARN,
            census_states: &["INVALID_RESOURCE_ARN"],
        },
        Answer {
            case: "a GatewayArn of this region naming no gateway",
            body: json!({ "GatewayArn": never_created_arn(), "Host": open_host }),
            status: 400,
            shape: "ValidationException",
            error_code: INVALID_PARAMETER,
            census_states: &["INVALID_PARAMETER"],
        },
        Answer {
            case: "credentials no configuration of the host accepts",
            body: json!({
                "GatewayArn": gateway,
                "Host": guarded_host,
                "Username": "Administrator@vsphere.local",
                "Password": "not-the-stored-password",
            }),
            status: 400,
            shape: "ValidationException",
            error_code: INVALID_PARAMETER,
            census_states: &["INVALID_PARAMETER"],
        },
    ];

    for answer in &answers {
        let reply = call(&router, "TestHypervisorConfiguration", &answer.body).await;
        assert_eq!(
            (
                reply.status,
                reply.code.as_deref(),
                reply.str_at("/ErrorCode")
            ),
            (answer.status, Some(answer.shape), Some(answer.error_code)),
            "case {:?}: must be answered with {} {} / ErrorCode {}, got {} {:?}",
            answer.case,
            answer.status,
            answer.shape,
            answer.error_code,
            reply.status,
            reply.body
        );

        let entry = census_entry_for(SOURCE, answer.shape);
        for stated in answer.census_states {
            assert!(
                entry.contains(stated),
                "case {:?}: the census entry for {} must state {stated:?}, got {entry:?}",
                answer.case,
                answer.shape
            );
        }
    }

    // The configuration this service does hold passes, so the refusals above are the
    // conditions they name and not the operation.
    let passed = call(
        &router,
        "TestHypervisorConfiguration",
        &json!({ "GatewayArn": gateway, "Host": open_host }),
    )
    .await;
    assert_eq!(
        passed.status, 200,
        "case a configuration this service holds: must answer 200, got {} {:?}",
        passed.status, passed.body
    );

    // The other half of this operation's census: the shape it states it never answers is
    // answered to none of the requests above, nor to the one that passes.
    let never_answered = "ConflictException";
    assert!(
        states_it_is_not_answered(&census_entry_for(SOURCE, never_answered)),
        "case {SOURCE:?}: the census must state that {never_answered} is not answered here"
    );
    for answer in &answers {
        let reply = call(&router, "TestHypervisorConfiguration", &answer.body).await;
        assert_ne!(
            reply.code.as_deref(),
            Some(never_answered),
            "case {:?}: no condition of this operation answers {never_answered}, got {} {:?}",
            answer.case,
            reply.status,
            reply.body
        );
    }
}
