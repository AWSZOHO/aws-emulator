// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about the error census each operation of this service
//! carries.
//!
//! The rule under test: the service-common `ValidationException` is the one error shape this
//! service answers SEVERAL distinct conditions with — `smithy_query(query="service_info")`
//! lists it among the errors every operation of this service models, and the shape's own
//! `ErrorCode` member is optional — so each operation's `## Errors` census has to enumerate
//! every condition that operation answers it with and name the `ErrorCode` that condition
//! carries, or state that it carries none. A client reading one operation's contract can
//! then predict the shape/code pairing it will be answered with, and cannot be handed a
//! third pairing the census never mentions.
//!
//! Each row below therefore drives one CONDITION over the wire and holds the answer against
//! the census text of that operation's own file: the `ErrorCode` the answer carries must be
//! the one the census names, and a condition that carries none must be stated as carrying
//! none.
//!
//! The table spans the class the rule generalises over: every condition this service answers
//! the shape with, across every operation that answers more than the shared
//! resource-identifier gate — the prose-only AWS tag-pair rules on a request's `Tags` and on
//! the AWS half of a property mapping, the per-resource tag ceiling a merge is judged
//! against, an activation key naming no activation, a pagination token no listing issued, a
//! bandwidth schedule whose intervals collide, a maintenance window naming both of its
//! alternative day members, a configuration this service will not act on, a stored
//! hypervisor no gateway serves, each of this emulator's own store ceilings — plus the
//! identifier gate itself, through operations that resolve an ARN and through the listing
//! whose ARN only filters.
//!
//! That claim is not left to hand maintenance:
//! [`the_table_spans_every_condition_the_source_constructs_the_shape_for`] derives the class
//! from the crate's own source — every place it constructs the shape to refuse a request —
//! and holds the table against that derivation, as this crate's ARN censuses are held
//! against the ARN members the model declares.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    service_state, Creation, HypervisorConfiguration, ACTIVATION_KEY_NOT_FOUND, BACKUP_VM,
    BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID, GATEWAY_OUT_OF_DATE, INVALID_PARAMETER,
    INVALID_PARAMETER_MESSAGE, INVALID_RESOURCE_ARN, INVALID_RESOURCE_ARN_MESSAGE,
    MAINTENANCE_START_TIME_INVALID, MAX_STORED_GATEWAYS, MAX_STORED_HYPERVISORS,
    MAX_TAGS_PER_RESOURCE, PAGE_TOKEN_INVALID_MESSAGE, UNEXPECTED_RESOURCE_TYPE_MESSAGE,
};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, create_body, issued_activation_key,
    never_created_arn, REGION,
};
use crate::gateway_server_association::{arn_of, associate, import, message_of};
use crate::metadata_sync_over_the_wire::role_arn;

/// Hosts the modelled `@length(min: 3, max: 128)` accepts
/// (`smithy_query(query="shape",shape="Host")`), one per hypervisor the fixture imports.
const SERVED_HOST: &str = "198.51.100.150";
const UNSERVED_HOST: &str = "198.51.100.151";

/// A resource id of the form this service mints, for an ARN nothing was ever stored under —
/// well inside the modelled pattern's `[a-zA-Z-0-9]+`, so every ARN below reaches a handler
/// rather than the boundary validator.
const ABSENT_ID: &str = "xx-0000000000000777";

/// The phrase a census states a condition that carries NO `ErrorCode` member with, so that
/// the absence of a code is documented rather than merely left out.
pub(crate) const NO_ERROR_CODE: &str = "no `ErrorCode`";

/// One condition this service answers the common `ValidationException` with.
struct Cause {
    /// The operation, as `X-Amz-Target` names it.
    operation: &'static str,
    /// The ONE file that operation is implemented in, whose census carries its contract.
    source: &'static str,
    /// What the request breaks.
    case: &'static str,
    /// The request, every member inside its modelled constraints so the handler is reached.
    body: Value,
    /// The `ErrorCode` the answer carries, `None` where the shape carries no such member.
    error_code: Option<&'static str>,
    /// What that operation's `## Errors` census must state for this cause: the name of the
    /// constant its `ErrorCode` is read off, or — for a cause carrying none — the phrase
    /// saying so beside the rule that refuses it.
    census_states: &'static [&'static str],
    /// What the STORE has to hold for this condition to be the one the request meets: a
    /// condition answered only at a store ceiling is not a fact of the request, so the row
    /// driving it brings the store the handler counts to that ceiling first.
    prepare: Prepare,
}

/// What a row brings the store to before its request is driven, through the state API
/// rather than one request per record: what a row drives is the handler's answer AT that
/// store, not the operation that filled it.
type Prepare = fn(&Fixture);

/// A condition that is a fact of the REQUEST alone needs nothing of the store.
fn nothing_to_seed(_fixture: &Fixture) {}

/// The display name and host seeded records carry, and the creator they are dated by: no
/// request wrote them, so none is a caller's, and neither value is one the rows below ask
/// for.
const SEEDED_NAME: &str = "seeded-for-the-census";
const SEEDED_HOST: &str = "198.51.100.200";
const SEEDED_CREATOR: &str = "SEEDED-CREATOR";
const SEEDED_ACTIVATION_KEY: &str = "SEEDED-ACTIVATION-KEY";

/// Bring the gateway store to [`MAX_STORED_GATEWAYS`], the ceiling `CreateGateway` answers
/// at once the store holds that many.
///
/// Reached through the ENGINE rather than through this suite's own fixture, for the reason
/// [`fill_hypervisor_store`] is.
pub(crate) fn fill_gateway_store(engine: &Arc<engine::InMemoryEngine>) {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    while store.gateway_count() < MAX_STORED_GATEWAYS {
        store.create_gateway(
            REGION,
            SEEDED_ACTIVATION_KEY,
            SEEDED_NAME,
            BACKUP_VM,
            BTreeMap::new(),
            Creation {
                by: SEEDED_CREATOR.to_string(),
                at: SystemTime::now(),
            },
        );
    }
}

/// [`fill_gateway_store`], as a row of this suite's table reaches it.
fn fill_the_gateway_store(fixture: &Fixture) {
    fill_gateway_store(&fixture.engine);
}

/// Bring the hypervisor store to [`MAX_STORED_HYPERVISORS`], the ceiling
/// `ImportHypervisorConfiguration` answers at once the store holds that many.
///
/// Reached through the ENGINE rather than through this suite's own fixture, so a sibling
/// suite that drives the same ceiling fills the store the one way — what a seeded record
/// carries cannot differ between them.
pub(crate) fn fill_hypervisor_store(engine: &Arc<engine::InMemoryEngine>) {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    while store.hypervisor_count() < MAX_STORED_HYPERVISORS {
        store.import_hypervisor(
            REGION,
            HypervisorConfiguration {
                name: SEEDED_NAME.to_string(),
                host: SEEDED_HOST.to_string(),
                // No credentials: both members are optional on the import.
                username: None,
                password: None,
                kms_key_arn: None,
                tags: BTreeMap::new(),
            },
            Creation {
                by: SEEDED_CREATOR.to_string(),
                at: SystemTime::now(),
            },
        );
    }
}

/// [`fill_hypervisor_store`], as a row of this suite's table reaches it.
fn fill_the_hypervisor_store(fixture: &Fixture) {
    fill_hypervisor_store(&fixture.engine);
}

/// One tag pair more than [`MAX_TAGS_PER_RESOURCE`] lets a resource carry, each pair
/// breaking NEITHER tag-pair rule — so what refuses the request is the per-resource ceiling,
/// which is judged against the tags the resource already carries rather than off a pair.
pub(crate) fn pairs_past_the_tag_ceiling() -> Value {
    Value::Array(
        (0..=MAX_TAGS_PER_RESOURCE)
            .map(|index| {
                json!({ "Key": format!("census-key-{index}"), "Value": index.to_string() })
            })
            .collect(),
    )
}

/// One `VmwareToAwsTagMapping`, every member inside its modelled bounds
/// (`smithy_query(query="shape",shape="VmwareToAwsTagMapping")`).
fn mapping(aws_tag_key: &str, aws_tag_value: &str) -> Value {
    json!({
        "VmwareCategory": "department",
        "VmwareTagName": "finance",
        "AwsTagKey": aws_tag_key,
        "AwsTagValue": aws_tag_value,
    })
}

/// One `BandwidthRateLimitInterval`, every member inside its modelled bounds
/// (`smithy_query(query="shape",shape="BandwidthRateLimitInterval")`: the rate limit's
/// `@range(min: 51200, …)`, the hours' `0..23`, the minutes' `0..59` and `DaysOfWeek`'s
/// `@length(min: 1, max: 7)`).
fn interval(start_hour: i32, end_hour: i32, days: &[i32]) -> Value {
    json!({
        "StartHourOfDay": start_hour,
        "StartMinuteOfHour": 0,
        "EndHourOfDay": end_hour,
        "EndMinuteOfHour": 59,
        "DaysOfWeek": days,
        "AverageUploadRateLimitInBitsPerSec": 51_200,
    })
}

/// A tag list for a request's `Tags` member, from one key/value pair.
fn tags(key: &str, value: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(key.to_string(), value.to_string())])
}

/// A gateway, a hypervisor the gateway serves, a hypervisor no gateway serves, and an
/// activation key this service really issued — so every row below breaks exactly the one
/// rule it is a row for.
struct Fixture {
    /// The store behind the router, so a row whose condition is answered only at a store
    /// ceiling can bring that store to it.
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    gateway: String,
    served_hypervisor: String,
    unserved_hypervisor: String,
    activation_key: String,
}

async fn fixture() -> Fixture {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-validation-census").await;
    let served_hypervisor = import(&router, "hv-validation-census", SERVED_HOST).await;
    let associated = associate(&router, &gateway, &served_hypervisor).await;
    assert_eq!(
        associated.status, 200,
        "the fixture's association must be accepted, got {} {:?}",
        associated.status, associated.body
    );
    let unserved_hypervisor = import(&router, "hv-validation-unserved", UNSERVED_HOST).await;
    let activation_key = issued_activation_key(&router).await;
    Fixture {
        engine,
        router,
        gateway,
        served_hypervisor,
        unserved_hypervisor,
        activation_key,
    }
}

/// Every condition this service answers the common `ValidationException` with, with the
/// request that reaches it and what the operation's census has to state about it.
fn causes(fixture: &Fixture) -> Vec<Cause> {
    let role = role_arn("aws", "backup-gateway-validation-census");
    vec![
        // The prose-only tag-pair rules, on each member of this model that carries an AWS
        // tag pair: a key may not start with the reserved prefix and a value may not carry
        // spaces (`smithy_query(query="doc",shape="Tag")`). None of the three carries an
        // `ErrorCode`: the sentence names the member and the value instead.
        Cause {
            operation: "CreateGateway",
            source: "create_gateway.rs",
            case: "a tag key with the reserved prefix",
            body: create_body(
                "gw-census-reserved",
                &fixture.activation_key,
                &tags("aws:owner", "platform"),
            ),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "tag_map"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "ImportHypervisorConfiguration",
            source: "import_hypervisor_configuration.rs",
            case: "a tag value carrying a space",
            body: json!({
                "Name": "hv-census-spaced",
                "Host": "198.51.100.152",
                "Tags": [{ "Key": "Owner", "Value": "two words" }],
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "tag_map"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "TagResource",
            source: "tag_resource.rs",
            case: "a tag key with the reserved prefix",
            body: json!({
                "ResourceARN": fixture.gateway,
                "Tags": [{ "Key": "aws:owner", "Value": "platform" }],
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "validate_tags"],
            prepare: nothing_to_seed,
        },
        // The one tag rule that is NOT a fact of the request: the per-resource ceiling, read
        // off the tags the resource already carries once the ARN has resolved and the store
        // has been looked in, and so a condition of its own beside the pair rules above.
        Cause {
            operation: "TagResource",
            source: "tag_resource.rs",
            case: "one tag pair more than a resource may carry",
            body: json!({
                "ResourceARN": fixture.gateway,
                "Tags": pairs_past_the_tag_ceiling(),
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "merged_tags"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "PutHypervisorPropertyMappings",
            source: "put_hypervisor_property_mappings.rs",
            case: "an AWS tag key with the reserved prefix in a mapping",
            body: json!({
                "HypervisorArn": fixture.served_hypervisor,
                "IamRoleArn": role,
                "VmwareToAwsTagMappings": [mapping("aws:owner", "platform")],
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "validate_tag_mappings"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "PutHypervisorPropertyMappings",
            source: "put_hypervisor_property_mappings.rs",
            case: "an AWS tag value carrying a space in a mapping",
            body: json!({
                "HypervisorArn": fixture.served_hypervisor,
                "IamRoleArn": role,
                "VmwareToAwsTagMappings": [mapping("Department", "two words")],
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "validate_tag_mappings"],
            prepare: nothing_to_seed,
        },
        // A pagination token is resolved against the store that issued it, so a token no
        // listing of this service handed out is refused — again with no `ErrorCode`.
        Cause {
            operation: "ListGateways",
            source: "list_gateways.rs",
            case: "a NextToken this listing never issued",
            body: json!({ "NextToken": "not-a-token-this-listing-issued" }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "PAGE_TOKEN_INVALID_MESSAGE"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "ListHypervisors",
            source: "list_hypervisors.rs",
            case: "a NextToken this listing never issued",
            body: json!({ "NextToken": "not-a-token-this-listing-issued" }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "PAGE_TOKEN_INVALID_MESSAGE"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "ListVirtualMachines",
            source: "list_virtual_machines.rs",
            case: "a NextToken this listing never issued",
            body: json!({ "NextToken": "not-a-token-this-listing-issued" }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "PAGE_TOKEN_INVALID_MESSAGE"],
            prepare: nothing_to_seed,
        },
        // The conditions that DO carry a code, each named by the census beside it.
        Cause {
            operation: "CreateGateway",
            source: "create_gateway.rs",
            case: "an activation key nothing issued",
            body: create_body("gw-census-unissued", "0000census0000", &BTreeMap::new()),
            error_code: Some(ACTIVATION_KEY_NOT_FOUND),
            census_states: &["ACTIVATION_KEY_NOT_FOUND"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "PutHypervisorPropertyMappings",
            source: "put_hypervisor_property_mappings.rs",
            case: "a stored hypervisor no gateway serves",
            body: json!({
                "HypervisorArn": fixture.unserved_hypervisor,
                "IamRoleArn": role,
                "VmwareToAwsTagMappings": [mapping("Department", "finance")],
            }),
            error_code: Some(GATEWAY_OUT_OF_DATE),
            census_states: &["GATEWAY_OUT_OF_DATE"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "PutBandwidthRateLimitSchedule",
            source: "put_bandwidth_rate_limit_schedule.rs",
            case: "two intervals covering one minute of one day",
            body: json!({
                "GatewayArn": fixture.gateway,
                "BandwidthRateLimitIntervals": [
                    interval(9, 17, &[1]),
                    interval(10, 12, &[1]),
                ],
            }),
            error_code: Some(BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID),
            census_states: &["BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "PutMaintenanceStartTime",
            source: "put_maintenance_start_time.rs",
            case: "both of the alternative day members",
            body: json!({
                "GatewayArn": fixture.gateway,
                "HourOfDay": 3,
                "MinuteOfHour": 30,
                "DayOfWeek": 2,
                "DayOfMonth": 15,
            }),
            error_code: Some(MAINTENANCE_START_TIME_INVALID),
            census_states: &["MAINTENANCE_START_TIME_INVALID"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "TestHypervisorConfiguration",
            source: "test_hypervisor_configuration.rs",
            case: "a gateway ARN of this region naming no gateway",
            body: json!({ "GatewayArn": never_created_arn(), "Host": SERVED_HOST }),
            error_code: Some(INVALID_PARAMETER),
            census_states: &["INVALID_PARAMETER"],
            prepare: nothing_to_seed,
        },
        // The shared resource-identifier gate, the one cause every operation carrying one of
        // this service's ARNs answers — including the listing whose ARN only filters.
        Cause {
            operation: "TestHypervisorConfiguration",
            source: "test_hypervisor_configuration.rs",
            case: "a GatewayArn whose resource type is not a gateway",
            body: json!({
                "GatewayArn": arn_of("hypervisor", ABSENT_ID),
                "Host": SERVED_HOST,
            }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "PutHypervisorPropertyMappings",
            source: "put_hypervisor_property_mappings.rs",
            case: "a HypervisorArn whose resource type is not a hypervisor",
            body: json!({
                "HypervisorArn": arn_of("gateway", ABSENT_ID),
                "IamRoleArn": role,
                "VmwareToAwsTagMappings": [mapping("Department", "finance")],
            }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "GetGateway",
            source: "get_gateway.rs",
            case: "a GatewayArn whose resource type is not a gateway",
            body: json!({ "GatewayArn": arn_of("hypervisor", ABSENT_ID) }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "UntagResource",
            source: "untag_resource.rs",
            case: "a ResourceARN of a kind this service does not hold",
            body: json!({
                "ResourceARN": arn_of("appliance", ABSENT_ID),
                "TagKeys": ["env"],
            }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
            prepare: nothing_to_seed,
        },
        Cause {
            operation: "ListVirtualMachines",
            source: "list_virtual_machines.rs",
            case: "a HypervisorArn filter whose resource type is not a hypervisor",
            body: json!({ "HypervisorArn": arn_of("gateway", ABSENT_ID) }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
            prepare: nothing_to_seed,
        },
        // This emulator's own store ceilings, the one condition of the two operations that
        // grow resident memory: judged on how much the store HOLDS rather than on anything
        // the request carries, so each row brings the store it is about to its ceiling
        // first. They are the last rows of the table because what a row seeds stays in the
        // store the rows share.
        Cause {
            operation: "CreateGateway",
            source: "create_gateway.rs",
            case: "a create with the store already holding every gateway it keeps",
            body: create_body(
                "gw-census-over-ceiling",
                // An activation this service really issued and has not redeemed, so what
                // refuses the create is the ceiling and not the key beside it.
                &fixture.activation_key,
                &BTreeMap::new(),
            ),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "MAX_STORED_GATEWAYS"],
            prepare: fill_the_gateway_store,
        },
        Cause {
            operation: "ImportHypervisorConfiguration",
            source: "import_hypervisor_configuration.rs",
            case: "an import with the store already holding every hypervisor it keeps",
            body: json!({
                "Name": "hv-census-over-ceiling",
                "Host": "198.51.100.153",
            }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "MAX_STORED_HYPERVISORS"],
            prepare: fill_the_hypervisor_store,
        },
    ]
}

/// The directory holding one file per operation of this service.
pub(crate) fn ops_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops")
}

/// The `## Errors` census of one operation's file, one ENTRY per error shape it lists: the
/// documentation lines from the heading to the end of the module doc, cut at each `*` bullet,
/// which is where an operation states what the shape that bullet names is answered FOR.
///
/// Each entry is read as one run of words — the comment markers dropped and every run of
/// whitespace reduced to one space — so that what the entry STATES is what is asserted,
/// wherever its lines happen to wrap.
pub(crate) fn error_census(source: &str) -> Vec<String> {
    let path = ops_dir().join(source);
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case {source:?}: the operation's own file must be readable at {}, got {error}",
            path.display()
        )
    });
    let mut entries: Vec<Vec<&str>> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.trim_end() == "//! ## Errors" {
            inside = true;
            continue;
        }
        if inside {
            let Some(doc) = line.strip_prefix("//!") else {
                break;
            };
            // A bullet opens the entry for one error shape and everything under it belongs to
            // that entry; prose before the first bullet is an entry of its own.
            if doc.trim_start().starts_with("* ") || entries.is_empty() {
                entries.push(Vec::new());
            }
            let entry = entries.last_mut().expect("an entry was just opened");
            entry.extend(doc.split_whitespace());
        }
    }
    entries.into_iter().map(|words| words.join(" ")).collect()
}

#[tokio::test]
async fn every_validation_cause_is_answered_as_its_own_census_states() {
    let fixture = fixture().await;

    for cause in causes(&fixture) {
        let case = format!("{} on {}", cause.operation, cause.case);

        (cause.prepare)(&fixture);
        let reply = call(&fixture.router, cause.operation, &cause.body).await;
        let observed = (
            reply.status,
            reply.code.as_deref(),
            reply.str_at("/ErrorCode"),
        );
        assert_eq!(
            observed,
            (400, Some("ValidationException"), cause.error_code),
            "case {case:?}: must be refused with the common ValidationException at 400 carrying \
             ErrorCode {:?}, got {:?}",
            cause.error_code,
            reply.body
        );
        assert!(
            !message_of(&reply).is_empty(),
            "case {case:?}: the refusal must state why the request was refused, got {:?}",
            reply.body
        );

        // The other half of the rule: the answer a client gets is the answer that operation's
        // own contract predicts — and the ONE entry naming this shape is where the cause and
        // the code it carries are stated together, so a phrase under another shape's entry
        // does not satisfy the row.
        let census = error_census(cause.source);
        assert!(
            census.iter().any(|entry| cause
                .census_states
                .iter()
                .all(|stated| entry.contains(stated))),
            "case {case:?}: one ## Errors entry of {} must state this cause and what it carries \
             ({:?}), got {census:?}",
            cause.source,
            cause.census_states
        );
    }
}

/// The span of the table above, on the axis the rule is about: no operation of this service
/// may answer the common `ValidationException` without its census saying so at all — the
/// shape is one this SERVICE models for every operation, so every operation's error channel
/// carries it and every operation's census has to list it.
#[test]
fn every_operation_states_the_common_validation_exception_in_its_census() {
    let mut operations = 0usize;
    let entries = fs::read_dir(ops_dir()).expect("the operations directory must be readable");
    for entry in entries {
        let path = entry.expect("an operations directory entry must be readable").path();
        let Some(source) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        // `mod.rs` declares the modules and `types/` holds the shapes: neither is an
        // operation.
        if !source.ends_with(".rs") || source == "mod.rs" {
            continue;
        }
        let text = fs::read_to_string(&path).expect("an operation file must be readable");
        assert!(
            text.contains("ValidationException(ValidationException),"),
            "case {source:?}: every operation of this service answers the common \
             ValidationException, so its error channel must carry the variant"
        );
        let census = error_census(source);
        assert!(
            census
                .iter()
                .any(|entry| entry.contains("`ValidationException` (HTTP 400)")),
            "case {source:?}: an operation that answers the common ValidationException must \
             state it in its ## Errors census, got {census:?}"
        );
        operations += 1;
    }
    assert!(
        operations > 1,
        "case the operations directory: the census must have been read for every operation of \
         this service, read {operations}"
    );
}

/// The directory holding this crate's own source.
pub(crate) fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file of this crate's own source, as a path under `src/` — walked rather than
/// written out, so a file this crate gains is read here without being listed.
///
/// Shared with the other censuses of this crate that are held against the source itself,
/// so one walk answers "which files is this crate written in?".
pub(crate) fn source_files() -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![src_dir()];
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory).unwrap_or_else(|error| {
            panic!("the source directory {} must be readable, got {error}", directory.display())
        });
        for entry in entries {
            let path = entry.expect("a source directory entry must be readable").path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
                continue;
            }
            let relative = path
                .strip_prefix(src_dir())
                .expect("a walked source file is under src/")
                .to_string_lossy()
                .replace('\\', "/");
            files.push(relative);
        }
    }
    files.sort();
    files
}

/// The text that opens a construction of the service-common `ValidationException`: a
/// handler or a shared constructor writes one per CONDITION it answers the shape for.
const CONSTRUCTS_THE_SHAPE: &str = "ValidationException {";

/// The keywords of a line that DECLARES the shape, or an implementation on it, rather than
/// constructing one to refuse a request with: a declaration answers nothing.
const DECLARES_RATHER_THAN_REFUSES: [&str; 4] = ["struct ", "impl ", "enum ", "trait "];

/// How many conditions one line of source refuses the shape for.
fn constructions_in(line: &str) -> usize {
    let code = line.trim_start();
    let declares = DECLARES_RATHER_THAN_REFUSES
        .iter()
        .any(|keyword| code.starts_with(keyword) || code.contains(&format!(" {keyword}")));
    if code.starts_with("//") || declares {
        return 0;
    }
    code.matches(CONSTRUCTS_THE_SHAPE).count()
}

/// Every place this crate's own source constructs the common `ValidationException` to
/// refuse a request with — one per CONDITION it answers there — counted per file of `src/`.
///
/// This is the class a census of those conditions claims to span, derived rather than
/// listed: a handler's own refusal is written in that operation's file, and a condition
/// several operations answer one way is written once in the module that composes it.
fn refusal_sites() -> BTreeMap<String, usize> {
    let mut sites = BTreeMap::new();
    for file in source_files() {
        let path = src_dir().join(&file);
        let text = fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!("the source file {} must be readable, got {error}", path.display())
        });
        let constructions: usize = text.lines().map(constructions_in).sum();
        if constructions > 0 {
            sites.insert(file, constructions);
        }
    }
    sites
}

/// The file of this crate's source that composes the refusals several operations share, so
/// that one condition has one answer across the service.
const SHARED_SOURCE: &str = "state.rs";

/// The sentences those shared refusals state, each read off the constant this crate words it
/// in: a refusal carrying one of them was constructed in [`SHARED_SOURCE`] and not in the
/// operation's own file, which is where the refusal it drives is counted.
const SHARED_SENTENCES: [&str; 4] = [
    INVALID_PARAMETER_MESSAGE,
    INVALID_RESOURCE_ARN_MESSAGE,
    PAGE_TOKEN_INVALID_MESSAGE,
    UNEXPECTED_RESOURCE_TYPE_MESSAGE,
];

/// What the table really drives, read off the ANSWERS rather than written out beside them:
/// for each file of this crate's source, the distinct refusals — the `ErrorCode` and the
/// sentence together — the rows reach a construction in that file with.
async fn refusals_driven_by_the_table() -> BTreeMap<String, BTreeSet<(Option<String>, String)>> {
    let fixture = fixture().await;
    let mut driven: BTreeMap<String, BTreeSet<(Option<String>, String)>> = BTreeMap::new();
    for cause in causes(&fixture) {
        (cause.prepare)(&fixture);
        let reply = call(&fixture.router, cause.operation, &cause.body).await;
        let stated = message_of(&reply);
        let source = if SHARED_SENTENCES.contains(&stated.as_str()) {
            SHARED_SOURCE.to_string()
        } else {
            format!("ops/{}", cause.source)
        };
        driven.entry(source).or_default().insert((
            reply.str_at("/ErrorCode").map(str::to_string),
            stated,
        ));
    }
    driven
}

/// RULE: a census of this crate that claims to span every condition this service answers one
/// error shape with is COMPLETE exactly when its table drives, for every file of this crate's
/// source, at least as many DISTINCT refusals as that file has places constructing the shape
/// — so the claim is held against that one derivation instead of being maintained by hand,
/// and a condition this service gains, or one a table drops, fails here rather than leaving
/// the sentence over the table stale.
///
/// At LEAST as many, because one construction can word more than one sentence (the
/// identifier gate words an ARN of another region and an ARN of another kind) while one
/// condition can be driven through more than one operation.
#[tokio::test]
async fn the_table_spans_every_condition_the_source_constructs_the_shape_for() {
    let sites = refusal_sites();
    assert!(
        sites.len() > 1,
        "case the derivation: this crate refuses the common ValidationException in more than \
         one file of its source, got {sites:?}"
    );

    let driven = refusals_driven_by_the_table().await;
    let uncovered: BTreeMap<&str, (usize, usize)> = sites
        .iter()
        .filter_map(|(file, constructions)| {
            let answered = driven.get(file).map_or(0, BTreeSet::len);
            (answered < *constructions).then_some((file.as_str(), (*constructions, answered)))
        })
        .collect();
    assert!(
        uncovered.is_empty(),
        "case the census of {}: every condition this crate constructs the shape for must be \
         driven by a row of the table, got {uncovered:?} as (constructions, distinct refusals \
         driven) against the whole derivation {sites:?} and {driven:?}",
        module_path!()
    );
}
