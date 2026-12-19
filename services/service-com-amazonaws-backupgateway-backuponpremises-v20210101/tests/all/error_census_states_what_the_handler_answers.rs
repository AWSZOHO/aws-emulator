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
//! against whether the handler under it constructs that shape at all. The two tests after it
//! drive, over the wire, the operations this rule was filed against: every condition each one
//! answers, against what its own census predicts, including the shapes the census states the
//! operation never answers.
//!
//! A census entry states what EACH condition's own refusal carries, so the sentence is held
//! against it too: the two conditions of a corrected `ValidationException` entry word their
//! sentences differently — the one read off a tag pair names the offending member and the
//! value it refused, while the one that is a fact of the STORE states this emulator's own
//! ceiling and names no member — and the last two tests hold each half against the wire, the
//! second of them at stores seeded to their ceiling, over both operations that answer one.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::BTreeMap;
use std::fs;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    HYPERVISOR_NOT_FOUND, INVALID_PARAMETER, INVALID_RESOURCE_ARN, MAX_STORED_GATEWAYS,
    MAX_STORED_HYPERVISORS, MAX_TAGS_PER_RESOURCE,
};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, create_body, gateway_count, hypervisor_count,
    issued_activation_key, never_created_arn, REGION,
};
use crate::gateway_server_association::message_of;
use crate::hypervisor_credentials::import_with;
use crate::validation_census_names_every_cause::{
    error_census, fill_gateway_store, fill_hypervisor_store, ops_dir, pairs_past_the_tag_ceiling,
    NO_ERROR_CODE,
};

/// The file names under `src/ops/`, one per operation of this service: everything but the
/// module declarations (`mod.rs`) and the shapes (`types/`).
pub(crate) fn operation_sources() -> Vec<String> {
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
pub(crate) fn census_shape(entry: &str) -> Option<&str> {
    entry.strip_prefix("* `")?.split('`').next()
}

/// Whether a census entry states that its operation does not answer the shape it names.
///
/// The crate words that several ways ("so this operation never answers it", "this shape is
/// not answered here"), so what is looked for is the statement and not one spelling of it.
pub(crate) fn states_it_is_not_answered(entry: &str) -> bool {
    let entry = entry.to_lowercase();
    ["never answer", "not answered", "does not answer", "cannot answer"]
        .iter()
        .any(|phrase| entry.contains(phrase))
}

/// The one census entry of `source` that is about `shape`.
pub(crate) fn census_entry_for(source: &str, shape: &str) -> String {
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

/// One request `ImportHypervisorConfiguration` refuses on the AWS tag rules, and what the
/// census entry its answer falls under has to state about that condition.
struct RefusedImport {
    /// What the pairs the request carries break.
    case: &'static str,
    /// The `Tags` the request carries — the ONLY member that differs between the rows, so
    /// what each row drives is the rule and not a request of its own.
    tags: Value,
    /// The validation path the refusal's sentence has to name — the member the condition is
    /// about, which for a rule read off ONE pair is that pair's own half and for the rule
    /// about the member itself is the member.
    names_at: &'static str,
    /// The value the sentence has to report as the one it refused.
    names_value: String,
    /// What the `ValidationException` entry of the import's own census must state for this
    /// condition: that the answer carries no `ErrorCode` member at all, the rule the refusal
    /// is read off, and the words naming this very pair rule.
    census_states: &'static [&'static str],
}

/// The conditions a request can meet on the import's tag rules, spanning the axis its census
/// enumerates them on: which of the three rules the `Tags` break, and — for the two that are
/// read off one pair — which pair of the list breaks it and in what form.
///
/// The space forms are the Unicode whitespace family the rule reads as a space
/// (`backup_gateway::state::validate_tag_pair`), of which the ASCII space is one; the ceiling
/// row carries pairs that break NEITHER pair rule, so what refuses it is the per-resource tag
/// ceiling alone.
fn refused_imports() -> Vec<RefusedImport> {
    vec![
        RefusedImport {
            case: "a tag key in the reserved namespace",
            tags: json!([{ "Key": "aws:owner", "Value": "platform" }]),
            names_at: "tags.1.member.key",
            names_value: "aws:owner".to_string(),
            census_states: &[NO_ERROR_CODE, "a reserved key", "tag_map"],
        },
        RefusedImport {
            case: "a tag key in the reserved namespace, in the second pair of the list",
            tags: json!([
                { "Key": "env", "Value": "prod" },
                { "Key": "aws:createdBy", "Value": "someone" },
            ]),
            names_at: "tags.2.member.key",
            names_value: "aws:createdBy".to_string(),
            census_states: &[NO_ERROR_CODE, "a reserved key", "tag_map"],
        },
        RefusedImport {
            case: "a tag value carrying an ASCII space between words",
            tags: json!([{ "Key": "Owner", "Value": "two words" }]),
            names_at: "tags.1.member.value",
            names_value: "two words".to_string(),
            census_states: &[NO_ERROR_CODE, "a value with a space", "tag_map"],
        },
        RefusedImport {
            case: "a tag value that is nothing but one ASCII space",
            tags: json!([{ "Key": "Owner", "Value": " " }]),
            names_at: "tags.1.member.value",
            names_value: " ".to_string(),
            census_states: &[NO_ERROR_CODE, "a value with a space", "tag_map"],
        },
        RefusedImport {
            case: "a tag value carrying a horizontal tab",
            tags: json!([{ "Key": "Owner", "Value": "two\tfields" }]),
            names_at: "tags.1.member.value",
            names_value: "two\tfields".to_string(),
            census_states: &[NO_ERROR_CODE, "a value with a space", "tag_map"],
        },
        RefusedImport {
            // The one rule of the three that is about the tag MEMBER rather than about one
            // pair, so its sentence names that member and reports the tag COUNT the merge
            // would have left the resource carrying.
            case: "one tag pair more than a resource may carry",
            tags: pairs_past_the_tag_ceiling(),
            names_at: "tags",
            names_value: (MAX_TAGS_PER_RESOURCE + 1).to_string(),
            census_states: &[
                NO_ERROR_CODE,
                "more tags than a resource may carry",
                "tag_map",
            ],
        },
    ]
}

/// RULE, for the operation this suite's rule was filed against: every answer a client can get
/// from `ImportHypervisorConfiguration` is the answer its own census predicts — the shape, the
/// status and the absence of an `ErrorCode` member — and the two shapes the MODEL declares for
/// this operation, which its census states it never answers, are answered to no request at
/// all, not even to the one a client would expect a conflict for.
///
/// The rows span the request-level conditions of that census; the one condition of it that is
/// a fact of the STORE rather than of a request, this emulator's own hypervisor-store ceiling,
/// is driven by [`a_store_ceiling_refusal_states_the_ceiling_and_names_no_member`].
#[tokio::test]
async fn the_imports_census_predicts_every_answer_a_client_can_get() {
    const SOURCE: &str = "import_hypervisor_configuration.rs";
    // The shapes the model declares for this operation, both of which its census states no
    // condition of this handler establishes.
    const NEVER_ANSWERED: [&str; 2] = ["AccessDeniedException", "ConflictException"];

    let engine = build_engine();
    let router = build_router(&engine);

    for shape in NEVER_ANSWERED {
        assert!(
            states_it_is_not_answered(&census_entry_for(SOURCE, shape)),
            "case {SOURCE:?}: the census must state that {shape} is not answered here"
        );
    }
    let validation_entry = census_entry_for(SOURCE, "ValidationException");

    let held_before = hypervisor_count(&engine);
    for (index, row) in refused_imports().into_iter().enumerate() {
        // `Name` and `Host` are inside their modelled constraints and differ per row, so a
        // row that was wrongly ACCEPTED would leave its own record behind rather than
        // colliding with another row's.
        let body = json!({
            "Name": format!("hv-import-census-{index}"),
            "Host": format!("198.51.100.{}", 190 + index),
            "Tags": row.tags,
        });
        let reply = call(&router, "ImportHypervisorConfiguration", &body).await;
        assert_eq!(
            (
                reply.status,
                reply.code.as_deref(),
                reply.str_at("/ErrorCode")
            ),
            (400, Some("ValidationException"), None),
            "case {:?}: the import must be refused with the common ValidationException at 400 \
             carrying no ErrorCode member, got {} {:?}",
            row.case,
            reply.status,
            reply.body
        );
        // The census now states that THIS condition's sentence names the offending member
        // and the value it refused, so the sentence is held against that: the clause this
        // service words a refused constraint in
        // (`crate::refusal_names_the_member_one_way` pins its one form), carrying the
        // member's validation path and the value.
        let sentence = message_of(&reply);
        let clause = format!(
            "Value '{}' at '{}' failed to satisfy constraint: ",
            row.names_value, row.names_at
        );
        assert!(
            sentence.contains(&clause),
            "case {:?}: the refusal must name the member it is about and the value it \
             refused ({clause:?}), got {sentence:?}",
            row.case
        );
        for stated in row.census_states {
            assert!(
                validation_entry.contains(stated),
                "case {:?}: the census entry for ValidationException must state {stated:?}, \
                 got {validation_entry:?}",
                row.case
            );
        }
        assert_eq!(
            hypervisor_count(&engine),
            held_before,
            "case {:?}: a refused import must mint no hypervisor, the store now holds {}",
            row.case,
            hypervisor_count(&engine)
        );
    }

    // A request whose pairs every rule admits is imported, so each refusal above is the
    // condition it names rather than this operation refusing every import.
    let accepted_body = json!({
        "Name": "hv-import-census-accepted",
        "Host": "198.51.100.199",
        "Tags": [{ "Key": "Owner", "Value": "platform" }],
    });
    let accepted = call(&router, "ImportHypervisorConfiguration", &accepted_body).await;
    assert_eq!(
        accepted.status, 200,
        "case a request every tag rule admits: the import must answer 200, got {} {:?}",
        accepted.status, accepted.body
    );
    let imported = accepted
        .str_at("/HypervisorArn")
        .expect("an accepted import must mint a HypervisorArn")
        .to_string();
    assert_eq!(
        hypervisor_count(&engine),
        held_before + 1,
        "case a request every tag rule admits: the accepted import must mint one record"
    );

    // The 200 is backed by the record the store now holds: the ARN it handed back resolves
    // through a later read.
    let read = call(
        &router,
        "GetHypervisor",
        &json!({ "HypervisorArn": imported }),
    )
    .await;
    assert_eq!(
        (read.status, read.str_at("/Hypervisor/Host")),
        (200, Some("198.51.100.199")),
        "case a request every tag rule admits: the minted record must read back, got {} {:?}",
        read.status,
        read.body
    );

    // The census states both modelled shapes are never answered, and the request a client
    // would most expect one of them for is the SAME configuration imported again: this
    // operation declares no uniqueness constraint and no idempotency token, so the second
    // import mints its own record instead of answering a conflict.
    let repeated = call(&router, "ImportHypervisorConfiguration", &accepted_body).await;
    assert_eq!(
        repeated.status, 200,
        "case the same configuration imported twice: the second import must answer 200, got \
         {} {:?}",
        repeated.status, repeated.body
    );
    assert_ne!(
        repeated.str_at("/HypervisorArn"),
        Some(imported.as_str()),
        "case the same configuration imported twice: the second import must mint its own \
         record, got {:?}",
        repeated.body
    );
    for shape in NEVER_ANSWERED {
        assert_ne!(
            repeated.code.as_deref(),
            Some(shape),
            "case the same configuration imported twice: no condition of this operation \
             answers {shape}, got {} {:?}",
            repeated.status,
            repeated.body
        );
    }
}

/// RULE, the other half of a corrected `ValidationException` entry: the condition that is a
/// fact of the STORE rather than of the request — this emulator's own store ceiling — is
/// answered with the same shape and no `ErrorCode` member, and its sentence states that
/// ceiling and names NO member, which is what tells a client the refusal is not about anything
/// it sent. Each census has to state that, beside the member-and-value sentence the tag rules
/// are refused with.
///
/// The rows are the two operations of this service that answer a store ceiling — the ones
/// whose censuses word both conditions in one entry — so neither can drift into attributing
/// the other condition's sentence to this one.
#[tokio::test]
async fn a_store_ceiling_refusal_states_the_ceiling_and_names_no_member() {
    let engine = build_engine();
    let router = build_router(&engine);

    // The activation a create redeems is issued by the handshake a deployed appliance makes,
    // so the gateway row names a key this service really issued and meets the ceiling rather
    // than the activation refusal that precedes it.
    let activation_key = issued_activation_key(&router).await;

    // (what it is, the operation, the file whose census carries its contract, the ceiling the
    // sentence states, the name of the constant the census cites, the request that meets it,
    // and how many records the store holds while it is refused). Every member of each request
    // is inside its modelled constraints and breaks no tag rule, so the only condition left
    // for it to meet is the ceiling.
    type Held = fn(&std::sync::Arc<engine::InMemoryEngine>) -> usize;
    let rows: [(&str, &str, &str, usize, &str, Value, Held); 2] = [
        (
            "the hypervisor store at its ceiling",
            "ImportHypervisorConfiguration",
            "import_hypervisor_configuration.rs",
            MAX_STORED_HYPERVISORS,
            "MAX_STORED_HYPERVISORS",
            json!({ "Name": "hv-census-ceiling", "Host": "198.51.100.201" }),
            hypervisor_count as Held,
        ),
        (
            "the gateway store at its ceiling",
            "CreateGateway",
            "create_gateway.rs",
            MAX_STORED_GATEWAYS,
            "MAX_STORED_GATEWAYS",
            create_body("gw-census-ceiling", &activation_key, &BTreeMap::new()),
            gateway_count as Held,
        ),
    ];

    // Both stores are brought to their ceiling through the state API rather than one request
    // per record — what a row drives is the handler's answer AT that store, not the operation
    // that filled it — by the very helpers the sibling suite fills them with, so a seeded
    // record carries the same thing in both suites.
    fill_hypervisor_store(&engine);
    fill_gateway_store(&engine);

    for (case, operation, source, ceiling, constant, body, held) in rows {
        let reply = call(&router, operation, &body).await;
        assert_eq!(
            (
                reply.status,
                reply.code.as_deref(),
                reply.str_at("/ErrorCode")
            ),
            (400, Some("ValidationException"), None),
            "case {case:?}: {operation} must be refused with the common ValidationException \
             at 400 carrying no ErrorCode member, got {} {:?}",
            reply.status,
            reply.body
        );

        let sentence = message_of(&reply);
        assert!(
            sentence.contains(&ceiling.to_string()),
            "case {case:?}: the sentence must state the ceiling it refused at ({ceiling}), \
             got {sentence:?}"
        );
        // The clause this service words a refused MEMBER in — `… at '<path>' …`
        // (`crate::refusal_names_the_member_one_way`) — is absent, because no member of the
        // request is what the refusal is about.
        assert!(
            !sentence.contains(" at '"),
            "case {case:?}: the sentence must name no member of the request, got {sentence:?}"
        );
        assert_eq!(
            held(&engine),
            ceiling,
            "case {case:?}: a refused request must mint no record"
        );

        let entry = census_entry_for(source, "ValidationException");
        for stated in [NO_ERROR_CODE, constant, "names no member"] {
            assert!(
                entry.contains(stated),
                "case {case:?}: the census entry for ValidationException must state \
                 {stated:?}, got {entry:?}"
            );
        }
    }
}

