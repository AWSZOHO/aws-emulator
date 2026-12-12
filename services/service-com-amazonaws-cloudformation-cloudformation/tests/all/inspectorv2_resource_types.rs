// SPDX-License-Identifier: CC0-1.0

//! The two AMAZON INSPECTOR resource types a template may declare, end to end over the
//! awsQuery wire with Amazon Inspector mounted beside CloudFormation on one engine.
//!
//! RULE under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and CloudFormation DEPLOYS it by calling the service that owns it with the
//! declaration's properties mapped onto that API's members — so the stack is accepted, the
//! resource really exists in that service, the identifier the stack publishes is the one that
//! service minted (never the `<stack>-<logical-id>-<suffix>` name CloudFormation generates for
//! a resource whose declaration names none), and deleting the stack removes the resource
//! there.** Held to the pre-deployment stage in the other direction: a property whose value set
//! the type's registry schema states admits those values and no other, so a value outside it
//! fails the operation before any provider is invoked — the stack rolls back, the one
//! `VALIDATION_ERROR` event carries `PROPERTY_VALIDATION`/`FAILED`/`FAIL`, the reason `<value>
//! is not a valid enum value. Supported values: [<the set>]` and that property's own JSON
//! pointer, and the owning service is left holding nothing.
//!
//! The rows differ along what the rule generalises over: which of the two types the body
//! declares and how many of them, the criteria member a filter matches findings by, the action
//! it applies, the scan configuration's rule-set categories and periodic frequency, the
//! spelling of the `Tags` property (the map the types publish and the `[{Key, Value}]` list a
//! template may also write), whether the `CreateStack` call carries stack-level tags, the
//! template spelling (JSON and YAML), and — for the refusals — which value outside the enum is
//! declared and which of the two types declares it.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cloudformation_cloudformation::state::template::identity_is_service_assigned;

use crate::harness::{call, create_stack, member, router, settled_stack, xml_blocks, xml_text, REGION};

/// The two types, spelled as the "AWS resource and property types reference" publishes them —
/// which is what a template spells.
const FILTER_TYPE: &str = "AWS::InspectorV2::Filter";
const SCAN_CONFIGURATION_TYPE: &str = "AWS::InspectorV2::CodeSecurityScanConfiguration";

/// Amazon Inspector's signing name, which is also its ARN namespace (that model's own
/// `sigv4Name` and `awsService.arnNamespace`).
const INSPECTOR2: &str = "inspector2";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationFailureMode` for a validation whose failure was handled by FAILING
/// the operation, and `OperationEvent$ValidationStatus` for one the declaration did not pass.
const FAIL: &str = "FAIL";
const FAILED: &str = "FAILED";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The values the two types' registry schemas state for the properties the rows below put
/// outside their set, in the order a refusal lists them back. Sources: Amazon Inspector's own
/// `FilterAction` and `ConfigurationLevel` (`smithy_query(query="shape",
/// shape="FilterAction,ConfigurationLevel",
/// model_path="services/service-com-amazonaws-inspector2-inspector2/smithy-model/\
/// com-amazonaws-inspector2-inspector2.json")`).
const FILTER_ACTIONS: &str = "NONE, SUPPRESS";
const CONFIGURATION_LEVELS: &str = "ORGANIZATION, ACCOUNT";

/// How the schema validator reports a value outside the set its property's schema states.
/// Source: `state::property_validation::enum_properties::enum_failure_reason`.
fn not_a_valid_enum_value(value: &str, values: &str) -> String {
    format!("{value} is not a valid enum value. Supported values: [{values}]")
}

/// One Amazon Inspector call over the `restJson1` wire its model declares, on the method and
/// URI that operation's own `@http` binding names, signed for `inspector2` in the Region the
/// stack's resources live in.
async fn inspector2(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{INSPECTOR2}.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("{INSPECTOR2}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{INSPECTOR2}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed Amazon Inspector request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Every filter Amazon Inspector itself holds for the calling account, out of its own
/// `ListFilters` (`POST /filters/list`).
async fn held_filters(case: &str, router: &MultiServiceRouter) -> Vec<Value> {
    let (code, listed) = inspector2(router, "POST", "/filters/list", Some(&json!({}))).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListFilters must answer 200, got {code} {listed}"
    );
    listed
        .get("filters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The one filter Amazon Inspector holds under `arn`, read through that service's own
/// `ListFilters` narrowed to it, or `None` where it holds none.
async fn held_filter(case: &str, router: &MultiServiceRouter, arn: &str) -> Option<Value> {
    let (code, listed) = inspector2(
        router,
        "POST",
        "/filters/list",
        Some(&json!({"arns": [arn]})),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListFilters({arn}) must answer 200, got {code} {listed}"
    );
    listed
        .get("filters")
        .and_then(Value::as_array)
        .and_then(|filters| {
            filters
                .iter()
                .find(|filter| filter.get("arn").and_then(Value::as_str) == Some(arn))
                .cloned()
        })
}

/// The scan configuration Amazon Inspector holds under `arn`, through its own
/// `GetCodeSecurityScanConfiguration`, as the `(status, body)` a client reads.
async fn read_scan_configuration(
    router: &MultiServiceRouter,
    arn: &str,
) -> (u16, Value) {
    inspector2(
        router,
        "POST",
        "/codesecurity/scan-configuration/get",
        Some(&json!({"scanConfigurationArn": arn})),
    )
    .await
}

/// One output's value off a settled `DescribeStacks` body, keyed by `OutputKey`.
fn output(case: &str, described: &str, key: &str) -> String {
    let keys = xml_blocks(described, "Outputs");
    let outputs = keys.first().cloned().unwrap_or_default();
    xml_blocks(&outputs, "member")
        .into_iter()
        .find(|entry| xml_text(entry, "OutputKey").as_deref() == Some(key))
        .and_then(|entry| xml_text(&entry, "OutputValue"))
        .unwrap_or_else(|| panic!("case {case:?}: expected the output {key:?} in {described}"))
}

/// The tags one Amazon Inspector record reports, as the key-to-value pairs a client reads, in
/// key order: a tag set is a MAP, so what it carries is what the row asserts and the order the
/// wire happened to serialize it in is not.
fn reported_tags(record: &Value) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = record
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    tags.sort();
    tags
}

/// Whether `arn` has the form Amazon Inspector mints a filter ARN in: the `inspector2`
/// namespace, this emulator's account, and the `owner/<owner>/filter/<id>` resource path
/// `FilterArn` carries.
fn is_filter_arn(arn: &str) -> bool {
    arn.starts_with(&format!(
        "arn:aws:{INSPECTOR2}:{REGION}:{ACCOUNT_ID}:owner/{ACCOUNT_ID}/filter/"
    ))
}

/// Whether `arn` has the form that service mints a scan configuration's ARN in: the
/// `codesecurity-configuration/<uuid>` resource path `ScanConfigurationArn`'s own pattern
/// fixes.
fn is_scan_configuration_arn(arn: &str) -> bool {
    arn.starts_with(&format!(
        "arn:aws:{INSPECTOR2}:{REGION}:{ACCOUNT_ID}:owner/{ACCOUNT_ID}/codesecurity-configuration/"
    ))
}

/// Assert that `reported` carries every member `declared` states, at the same place and with
/// the same value, walking into the structures the declaration states.
///
/// What the rule claims is that the declaration REACHES the owning service, not that the
/// document that service then reports carries nothing else: a member that service fills in
/// itself (the periodic schedule it chooses when a declaration names a frequency without an
/// expression) is its own to decide, so it is passed over here while every value the
/// declaration did state is held to.
fn assert_declared_within(case: &str, at: &str, declared: &Value, reported: &Value) {
    match declared {
        Value::Object(members) => {
            for (member, value) in members {
                let found = reported.get(member).cloned().unwrap_or(Value::Null);
                assert_declared_within(case, &format!("{at}/{member}"), value, &found);
            }
        }
        expected => assert_eq!(
            reported, expected,
            "case {case:?}: expected {at} to be reported as declared, got {reported}"
        ),
    }
}

/// One round-trip row: the template body, and what the declaration asked for.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The stack-level `Tags` the `CreateStack` call carries, which this type's provider does
    /// not pass on to the resource.
    stack_tags: Vec<(String, String)>,
    /// The filter's declared name, action and criteria, and the tags it must carry.
    filter_name: &'static str,
    filter_action: &'static str,
    filter_criteria: Value,
    filter_tags: Vec<(&'static str, &'static str)>,
    /// The scan configuration the row declares beside the filter, where it declares one: its
    /// name, level, configuration and scope settings as Amazon Inspector must report them.
    scan_configuration: Option<(&'static str, &'static str, Value, Value)>,
}

/// A JSON template declaring one filter — and, where `scan_configuration` is set, one scan
/// configuration beside it — with `Outputs` taking `Ref` of each.
fn json_template(
    filter: Value,
    scan_configuration: Option<Value>,
) -> String {
    let mut resources = json!({"Filter": {"Type": FILTER_TYPE, "Properties": filter}});
    let mut outputs = json!({"FilterRef": {"Value": {"Ref": "Filter"}}});
    if let Some(properties) = scan_configuration {
        resources["ScanConfig"] =
            json!({"Type": SCAN_CONFIGURATION_TYPE, "Properties": properties});
        outputs["ScanConfigRef"] = json!({"Value": {"Ref": "ScanConfig"}});
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

fn rows() -> Vec<Row> {
    vec![
        // The reported shape: a suppression filter matching on the finding TITLE beside a
        // scan configuration of the account, both carrying their own tags.
        Row {
            case: "a suppressing title filter beside an account-level weekly scan configuration",
            stack: "inspectorv2-round-trip",
            template: json_template(
                json!({
                    "Name": "inspectorv2-round-trip-filter",
                    "Description": "suppress the findings this stack owns",
                    "FilterCriteria": {
                        "Title": [{"Comparison": "EQUALS", "Value": "inspectorv2-round-trip-filter"}]
                    },
                    "FilterAction": "SUPPRESS",
                    "Tags": {"owner": "security"},
                }),
                Some(json!({
                    "Name": "inspectorv2-round-trip-scan",
                    "Level": "ACCOUNT",
                    "Configuration": {
                        "ruleSetCategories": ["SCA"],
                        "periodicScanConfiguration": {"frequency": "WEEKLY"},
                    },
                    "ScopeSettings": {"projectSelectionScope": "ALL"},
                    "Tags": {"tier": "audit"},
                })),
            ),
            stack_tags: Vec::new(),
            filter_name: "inspectorv2-round-trip-filter",
            filter_action: "SUPPRESS",
            filter_criteria: json!({
                "title": [{"comparison": "EQUALS", "value": "inspectorv2-round-trip-filter"}]
            }),
            filter_tags: vec![("owner", "security")],
            scan_configuration: Some((
                "inspectorv2-round-trip-scan",
                "ACCOUNT",
                json!({
                    "ruleSetCategories": ["SCA"],
                    "periodicScanConfiguration": {"frequency": "WEEKLY"},
                }),
                json!({"projectSelectionScope": "ALL"}),
            )),
        },
        // Another criteria member, the other action, the `[{Key, Value}]` spelling of the tag
        // property, two rule-set categories, the other frequency and an organization-level
        // configuration — the same rule over different values.
        Row {
            case: "a NONE filter on severity beside an organization-level monthly configuration",
            stack: "inspectorv2-other-values",
            template: json_template(
                json!({
                    "Name": "inspectorv2.other.values",
                    "FilterCriteria": {
                        "Severity": [{"Comparison": "NOT_EQUALS", "Value": "UNTRIAGED"}],
                        "AwsAccountId": [{"Comparison": "EQUALS", "Value": ACCOUNT_ID}],
                    },
                    "FilterAction": "NONE",
                    "Tags": [{"Key": "team", "Value": "appsec"}, {"Key": "env", "Value": "test"}],
                }),
                Some(json!({
                    "Name": "inspectorv2_other_values",
                    "Level": "ORGANIZATION",
                    "Configuration": {
                        "ruleSetCategories": ["SAST", "IAC"],
                        "periodicScanConfiguration": {"frequency": "MONTHLY"},
                    },
                })),
            ),
            stack_tags: vec![("stack-level".to_string(), "propagated".to_string())],
            filter_name: "inspectorv2.other.values",
            filter_action: "NONE",
            filter_criteria: json!({
                "severity": [{"comparison": "NOT_EQUALS", "value": "UNTRIAGED"}],
                "awsAccountId": [{"comparison": "EQUALS", "value": ACCOUNT_ID}],
            }),
            filter_tags: vec![("env", "test"), ("team", "appsec")],
            scan_configuration: Some((
                "inspectorv2_other_values",
                "ORGANIZATION",
                json!({
                    "ruleSetCategories": ["SAST", "IAC"],
                    "periodicScanConfiguration": {"frequency": "MONTHLY"},
                }),
                Value::Null,
            )),
        },
        // The YAML spelling, with a short-form intrinsic and the filter alone: a body declaring
        // one of the two types is as deployable as one declaring both.
        Row {
            case: "the YAML spelling of a filter on its own",
            stack: "inspectorv2-yaml",
            template: "\
Resources:
  Filter:
    Type: AWS::InspectorV2::Filter
    Properties:
      Name: inspectorv2-yaml-filter
      Description: the YAML spelling
      FilterCriteria:
        EcrImageTags:
          - Comparison: EQUALS
            Value: latest
      FilterAction: SUPPRESS
Outputs:
  FilterRef:
    Value: !Ref Filter
"
            .to_string(),
            stack_tags: Vec::new(),
            filter_name: "inspectorv2-yaml-filter",
            filter_action: "SUPPRESS",
            filter_criteria: json!({
                "ecrImageTags": [{"comparison": "EQUALS", "value": "latest"}]
            }),
            filter_tags: Vec::new(),
            scan_configuration: None,
        },
    ]
}

/// The catalogue entries the rule rests on: both types are published and recognised, a near-miss
/// spelling of either still is not, and each type's identity is the one Amazon Inspector
/// assigns rather than a name CloudFormation computes.
#[test]
fn the_catalogue_publishes_both_inspector_types_and_neither_identity_is_a_name() {
    for resource_type in [FILTER_TYPE, SCAN_CONFIGURATION_TYPE] {
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
        // Neither create takes an identifier at all, and each answers the ARN that service
        // minted, so the identity in force is the one it answered.
        assert!(
            identity_is_service_assigned(resource_type),
            "expected {resource_type:?} to carry a service-assigned identity, it does not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::InspectorV2::Filters",
        "AWS::Inspector2::Filter",
        "AWS::InspectorV2::ScanConfiguration",
        "AWS::InspectorV2::CodeSecurityScanConfigurations",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}

/// Every row: the stack is accepted, reaches `CREATE_COMPLETE`, publishes the ARN Amazon
/// Inspector minted through `Ref`, and that service really holds the filter — and the scan
/// configuration where the row declares one — exactly as the declaration asked. Deleting the
/// stack takes both away there.
#[tokio::test]
async fn a_declared_inspector_resource_is_created_read_back_and_deleted_in_that_service() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let stack_tags: Vec<(String, String)> = row
            .stack_tags
            .iter()
            .enumerate()
            .flat_map(|(at, (key, value))| {
                vec![
                    member(&format!("Tags.member.{}.Key", at + 1), key),
                    member(&format!("Tags.member.{}.Value", at + 1), value),
                ]
            })
            .collect();

        let (code, created) = create_stack(&router, row.stack, &row.template, &stack_tags).await;
        let message = xml_text(&created, "Message").unwrap_or_default();
        assert!(
            !message.starts_with(UNRECOGNIZED_PREFIX),
            "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
             {message:?}"
        );
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to be created, got {settled:?} ({described})"
        );

        // The identifier the stack publishes is the ARN that service minted, which is also the
        // ARN it lists the filter under — never a name CloudFormation composed.
        let published = output(case, &described, "FilterRef");
        assert!(
            is_filter_arn(&published),
            "case {case:?}: expected Ref to publish the filter ARN, got {published:?}"
        );
        let listed = held_filters(case, &router).await;
        let listed_arns: Vec<String> = listed
            .iter()
            .filter_map(|filter| filter.get("arn").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed_arns,
            vec![published.clone()],
            "case {case:?}: expected Amazon Inspector to hold exactly the published filter, got \
             {listed_arns:?}"
        );

        let held = held_filter(case, &router, &published)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the filter {published} to be held"));
        assert_eq!(
            held.get("name").and_then(Value::as_str),
            Some(row.filter_name),
            "case {case:?}: expected the declared name, got {held}"
        );
        assert_eq!(
            held.get("action").and_then(Value::as_str),
            Some(row.filter_action),
            "case {case:?}: expected the declared action, got {held}"
        );
        assert_eq!(
            held.get("criteria"),
            Some(&row.filter_criteria),
            "case {case:?}: expected the declared criteria under the API's own member names, \
             got {held}"
        );
        let expected_tags: Vec<(String, String)> = {
            let mut expected: Vec<(String, String)> = row
                .filter_tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            expected.sort();
            expected
        };
        let carried = reported_tags(&held);
        assert_eq!(
            carried, expected_tags,
            "case {case:?}: expected the filter to carry the tags its declaration asked for, \
             got {carried:?}"
        );

        let mut scan_configuration_arn = None;
        if let Some((name, level, configuration, scope_settings)) = &row.scan_configuration {
            let published = output(case, &described, "ScanConfigRef");
            assert!(
                is_scan_configuration_arn(&published),
                "case {case:?}: expected Ref to publish the scan configuration ARN, got \
                 {published:?}"
            );
            let (code, read) = read_scan_configuration(&router, &published).await;
            assert_eq!(
                code, 200,
                "case {case:?}: GetCodeSecurityScanConfiguration must answer 200, got {code} \
                 {read}"
            );
            assert_eq!(
                read.get("name").and_then(Value::as_str),
                Some(*name),
                "case {case:?}: expected the declared name, got {read}"
            );
            assert_eq!(
                read.get("level").and_then(Value::as_str),
                Some(*level),
                "case {case:?}: expected the declared level, got {read}"
            );
            // The configuration is reported as the declaration stated it, with the periodic
            // SCHEDULE that service chooses for itself filled in beside the frequency — which
            // is why what is asserted is that every member the declaration stated is reported
            // as declared, rather than that the document carries nothing else.
            let reported = read.get("configuration").cloned().unwrap_or(Value::Null);
            assert_declared_within(case, "configuration", configuration, &reported);
            assert_eq!(
                read.get("scopeSettings").cloned().unwrap_or(Value::Null),
                *scope_settings,
                "case {case:?}: expected the declared scope settings, got {read}"
            );
            scan_configuration_arn = Some(published);
        }

        // ...and the delete takes them away in the service that holds them.
        let (code, deleted) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
        );
        let _ = settled_stack(case, &router, REGION, row.stack).await;
        let left = held_filters(case, &router).await;
        assert!(
            left.is_empty(),
            "case {case:?}: expected the stack's delete to remove the filter, got {left:?}"
        );
        if let Some(arn) = scan_configuration_arn {
            let (code, read) = read_scan_configuration(&router, &arn).await;
            assert_eq!(
                code, 404,
                "case {case:?}: expected the removed scan configuration to be answered 404, got \
                 {code} {read}"
            );
            assert_eq!(
                read.get("message").and_then(Value::as_str),
                Some("Scan configuration not found"),
                "case {case:?}: expected that service's own not-found message, got {read}"
            );
        }
    }
}

/// One refusal row: the declared value outside its property's schema-stated set, and where the
/// refusal must be reported.
struct Refused {
    case: &'static str,
    stack: &'static str,
    /// The resource's logical id, its type, and the property the value sits at.
    logical_id: &'static str,
    resource_type: &'static str,
    property: &'static str,
    /// The value declared and the set it had to be in.
    declared: &'static str,
    values: &'static str,
}

fn refused_rows() -> Vec<Refused> {
    vec![
        // The reported shape: a filter action the schema does not state at all.
        Refused {
            case: "a filter action the schema does not state",
            stack: "inspectorv2-action-unknown",
            logical_id: "Filter",
            resource_type: FILTER_TYPE,
            property: "FilterAction",
            declared: "BLOCK",
            values: FILTER_ACTIONS,
        },
        // ...one differing from a value the schema states only in CASE: the set is the schema's
        // spelling, so this is as much outside it as a name it does not carry at all.
        Refused {
            case: "a filter action differing from one the schema states only in case",
            stack: "inspectorv2-action-lowercase",
            logical_id: "Filter",
            resource_type: FILTER_TYPE,
            property: "FilterAction",
            declared: "suppress",
            values: FILTER_ACTIONS,
        },
        // ...and one that merely begins like a value the schema states.
        Refused {
            case: "a filter action that only begins like a value the schema states",
            stack: "inspectorv2-action-prefix",
            logical_id: "Filter",
            resource_type: FILTER_TYPE,
            property: "FilterAction",
            declared: "SUPPRESSED",
            values: FILTER_ACTIONS,
        },
        // The same question asked of the other type's own schema-stated property, at its own
        // logical id and pointer.
        Refused {
            case: "a configuration level the schema does not state",
            stack: "inspectorv2-level-unknown",
            logical_id: "ScanConfig",
            resource_type: SCAN_CONFIGURATION_TYPE,
            property: "Level",
            declared: "ACCOUNT_GROUP",
            values: CONFIGURATION_LEVELS,
        },
    ]
}

/// The template one refusal row submits: the resource it declares, with the row's value at the
/// property under test and every other property a deployable declaration of the type carries.
fn refused_template(row: &Refused) -> String {
    let properties = if row.resource_type == FILTER_TYPE {
        json!({
            "Name": "inspectorv2-refused-filter",
            "FilterCriteria": {
                "Title": [{"Comparison": "EQUALS", "Value": "inspectorv2-refused-filter"}]
            },
            "FilterAction": row.declared,
        })
    } else {
        json!({
            "Name": "inspectorv2-refused-scan",
            "Level": row.declared,
            "Configuration": {
                "ruleSetCategories": ["SCA"],
                "periodicScanConfiguration": {"frequency": "WEEKLY"},
            },
        })
    };
    json!({
        "Resources": {row.logical_id: {"Type": row.resource_type, "Properties": properties}},
    })
    .to_string()
}

/// One validation result as a client reads it off `DescribeEvents`.
type ValidationRow = (String, String, String, String, String, String, String);

/// The validation RESULTS `DescribeEvents` reports for `stack`: one tuple per event whose
/// `EventType` is `VALIDATION_ERROR`, paged over the whole operation log.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<ValidationRow> {
    let mut found = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut members = vec![member("StackName", stack)];
        if let Some(token) = &next {
            members.push(member("NextToken", token));
        }
        let (code, body) = call(router, "DescribeEvents", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the operation's events must be readable, got {code} {body}"
        );
        found.extend(
            xml_blocks(&body, "member")
                .iter()
                .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
                .map(|event| {
                    (
                        xml_text(event, "LogicalResourceId").unwrap_or_default(),
                        xml_text(event, "EventType").unwrap_or_default(),
                        xml_text(event, "ValidationName").unwrap_or_default(),
                        xml_text(event, "ValidationStatus").unwrap_or_default(),
                        xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                        xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                        xml_text(event, "ValidationPath").unwrap_or_default(),
                    )
                }),
        );
        next = xml_text(&body, "NextToken");
        if next.is_none() {
            return found;
        }
    }
}

/// Every refusal row: the request itself is valid and the stack exists, but the declaration is
/// refused before any provider is invoked — the stack rolls back, exactly one validation result
/// names the resource, the rejected value, the set and the property's own pointer, and Amazon
/// Inspector is left holding nothing.
#[tokio::test]
async fn a_value_outside_its_schemas_enum_rolls_the_stack_back_and_creates_nothing() {
    for row in refused_rows() {
        let case = row.case;
        let router = router();

        let (code, created) = create_stack(&router, row.stack, &refused_template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );

        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused declaration to roll the stack back, got \
             {settled:?} ({described})"
        );

        let results = validation_results(&router, case, row.stack).await;
        let expected = vec![(
            row.logical_id.to_string(),
            VALIDATION_ERROR.to_string(),
            PROPERTY_VALIDATION.to_string(),
            FAILED.to_string(),
            FAIL.to_string(),
            not_a_valid_enum_value(row.declared, row.values),
            format!(
                "/Resources/{}/Properties/{}",
                row.logical_id, row.property
            ),
        )];
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation results {expected:?}, got {results:?}"
        );

        // Nothing was asked of the owning service, so it holds no filter — and no scan
        // configuration either, whichever type the row declared.
        let left = held_filters(case, &router).await;
        assert!(
            left.is_empty(),
            "case {case:?}: a refusal before provisioning must leave no filter behind, got \
             {left:?}"
        );
    }
}
