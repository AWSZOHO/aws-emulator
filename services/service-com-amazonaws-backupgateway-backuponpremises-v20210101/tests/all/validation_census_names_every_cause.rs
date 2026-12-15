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
//! the AWS half of a property mapping, an activation key naming no activation, a pagination
//! token no listing issued, a bandwidth schedule whose intervals collide, a maintenance
//! window naming both of its alternative day members, a configuration this service will not
//! act on, a stored hypervisor no gateway serves — plus the identifier gate itself, through
//! operations that resolve an ARN and through the listing whose ARN only filters.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    ACTIVATION_KEY_NOT_FOUND, BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID, GATEWAY_OUT_OF_DATE,
    INVALID_PARAMETER, INVALID_RESOURCE_ARN, MAINTENANCE_START_TIME_INVALID,
};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, create_body, issued_activation_key,
    never_created_arn,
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
const NO_ERROR_CODE: &str = "no `ErrorCode`";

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
        },
        Cause {
            operation: "ListHypervisors",
            source: "list_hypervisors.rs",
            case: "a NextToken this listing never issued",
            body: json!({ "NextToken": "not-a-token-this-listing-issued" }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "PAGE_TOKEN_INVALID_MESSAGE"],
        },
        Cause {
            operation: "ListVirtualMachines",
            source: "list_virtual_machines.rs",
            case: "a NextToken this listing never issued",
            body: json!({ "NextToken": "not-a-token-this-listing-issued" }),
            error_code: None,
            census_states: &[NO_ERROR_CODE, "PAGE_TOKEN_INVALID_MESSAGE"],
        },
        // The conditions that DO carry a code, each named by the census beside it.
        Cause {
            operation: "CreateGateway",
            source: "create_gateway.rs",
            case: "an activation key nothing issued",
            body: create_body("gw-census-unissued", "0000census0000", &BTreeMap::new()),
            error_code: Some(ACTIVATION_KEY_NOT_FOUND),
            census_states: &["ACTIVATION_KEY_NOT_FOUND"],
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
        },
        Cause {
            operation: "TestHypervisorConfiguration",
            source: "test_hypervisor_configuration.rs",
            case: "a gateway ARN of this region naming no gateway",
            body: json!({ "GatewayArn": never_created_arn(), "Host": SERVED_HOST }),
            error_code: Some(INVALID_PARAMETER),
            census_states: &["INVALID_PARAMETER"],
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
        },
        Cause {
            operation: "GetGateway",
            source: "get_gateway.rs",
            case: "a GatewayArn whose resource type is not a gateway",
            body: json!({ "GatewayArn": arn_of("hypervisor", ABSENT_ID) }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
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
        },
        Cause {
            operation: "ListVirtualMachines",
            source: "list_virtual_machines.rs",
            case: "a HypervisorArn filter whose resource type is not a hypervisor",
            body: json!({ "HypervisorArn": arn_of("gateway", ABSENT_ID) }),
            error_code: Some(INVALID_RESOURCE_ARN),
            census_states: &["INVALID_RESOURCE_ARN"],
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
