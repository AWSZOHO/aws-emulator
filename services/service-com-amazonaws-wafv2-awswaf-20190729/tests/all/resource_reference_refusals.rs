// SPDX-License-Identifier: CC0-1.0

//! WHEN the resource a WAFv2 request ADDRESSES is resolved, relative to the request
//! boundary's own report of the member carrying it — end to end over the wire.
//!
//! Two rules, each asserted over a TABLE spanning its class rather than over the one
//! request that exposed it:
//!
//! 1. A request that addresses its target by an ARN member has that ARN resolved before
//!    the boundary reports that member's modelled form, so EVERY value WAF cannot read as
//!    a resource ARN — at any length, the ones outside the member's `@length` and
//!    `@pattern` included — is the modelled `WAFInvalidParameterException` with `Field`
//!    RESOURCE_ARN, the value echoed in `Parameter` and the malformed-ARN `Reason`, and
//!    never the validator's constraint clause. A client that catches the modelled error
//!    therefore catches every unusable ARN, and is never told its ARN is too short for a
//!    value that is no ARN at any length.
//! 2. A request that addresses its target by its name and its id inside a namespace
//!    composes the ARN from exactly those, so one carrying an EMPTY name or id resolves to
//!    no ARN at all: the same refusal, with no `Parameter` member and `null` in its place
//!    in the composed message. A value that is merely outside the member's modelled form
//!    still composes an ARN, so that one stays the request validator's clause, naming the
//!    member.
//!
//! The contrast rows pin both to the FORM rather than to absence: an ARN of the same
//! shape that is well formed, and a name and id that are, reach the operation and are told
//! that the resource does not exist.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::parameter_validation::{error_code, error_message};
use crate::web_acl_lifecycle::{visibility, Waf};

/// The `ParameterExceptionField` value naming a resource ARN
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists RESOURCE_ARN among
/// its values).
const FIELD_RESOURCE_ARN: &str = "RESOURCE_ARN";

/// The `Reason` WAF carries for an ARN it will not accept. Spelled out here independently
/// of the service's own constant, so this suite pins the text and not merely its reuse.
const ARN_NOT_VALID: &str = "The ARN isn't valid. A valid ARN begins with arn: and includes \
     other information separated by colons or slashes.";

/// The error code a member-constraint failure carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code WAF answers a request about a resource that does not exist.
const NONEXISTENT_ITEM: &str = "WAFNonexistentItemException";

/// `ResourceArn`'s modelled length ceiling
/// (`smithy_query(query="shape",shape="ResourceArn")` → `@length(20..2048)`).
const RESOURCE_ARN_CEILING: usize = 2048;

/// An `EntityId`-shaped id (`^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$`) no resource
/// below carries.
const WELL_FORMED_ID: &str = "11111111-2222-3333-4444-555555555555";

/// An `EntityName`-shaped name (`^[\w\-]+$`) no resource below carries.
const WELL_FORMED_NAME: &str = "reference-probe";

/// A protected resource's ARN of a form a web ACL can be put in front of, for the rows
/// that vary the OTHER ARN their request carries.
const LOAD_BALANCER_ARN: &str =
    "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/app/probe/1111111111111111";

/// A logging destination's ARN, for the row whose request carries a configuration.
const LOG_DESTINATION_ARN: &str = "arn:aws:s3:::aws-waf-logs-probe-bucket";

/// A well-formed web ACL ARN of the endpoint's own region and namespace naming nothing
/// stored, built at `length` bytes exactly by padding the NAME segment — so the contrast
/// rows can sit on the member's length ceiling and one byte past it.
fn web_acl_arn_of_length(length: usize) -> String {
    let prefix = "arn:aws:wafv2:us-west-2:000000000000:regional/webacl/";
    let suffix = format!("/{WELL_FORMED_ID}");
    let padding = length
        .checked_sub(prefix.len() + suffix.len())
        .unwrap_or_else(|| {
            panic!(
                "a web ACL ARN carries at least {} bytes before its name, so {length} is too \
                 short to build one at",
                prefix.len() + suffix.len()
            )
        });
    format!("{prefix}{}{suffix}", "n".repeat(padding))
}

/// Every value WAF cannot read as a resource ARN, spanning what the rule generalises
/// over: which modelled constraint of the member the value breaks (its `@pattern`, its
/// length floor, its length ceiling, none of them), and which part of the ARN layout is
/// wrong (the whole value, the service, the region and account, the namespace segment, the
/// count of resource segments, an empty resource segment).
fn unusable_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "a run of blanks, which breaks the member's pattern",
            " ".repeat(24),
        ),
        (
            "the empty value, below the member's length floor",
            String::new(),
        ),
        (
            "a wafv2 ARN one byte below the member's length floor",
            "arn:aws:wafv2:::rrr".to_string(),
        ),
        (
            "a value that is no ARN at all, inside the member's bounds",
            "not-an-arn-at-all-but-long-enough".to_string(),
        ),
        (
            "another service's ARN",
            "arn:aws:s3:::a-bucket-named-like-this".to_string(),
        ),
        (
            "a wafv2 ARN naming no region and no account",
            "arn:aws:wafv2:::regional/webacl/guard/1111".to_string(),
        ),
        (
            "a namespace segment wafv2 does not have",
            "arn:aws:wafv2:us-west-2:000000000000:worldwide/webacl/guard/1111".to_string(),
        ),
        (
            "a wafv2 ARN with too few resource segments",
            "arn:aws:wafv2:us-west-2:000000000000:regional/webacl/guard".to_string(),
        ),
        (
            "a wafv2 ARN with an empty resource segment",
            "arn:aws:wafv2:us-west-2:000000000000:regional/webacl//1111".to_string(),
        ),
        (
            "a well-formed wafv2 ARN one byte past the member's length ceiling",
            web_acl_arn_of_length(RESOURCE_ARN_CEILING + 1),
        ),
    ]
}

/// One operation that addresses its target by an ARN member, and the request that
/// addresses it by `arn` — carrying every other member the model marks `@required`
/// (`smithy_query(query="operation",operation="<the operation>")`).
struct AddressedByArn {
    operation: &'static str,
    request: fn(&str) -> Value,
}

/// Every operation whose request addresses its target by an ARN member, spanning the
/// kinds of call that do (a read, a delete, a put, a listing, a tagging, an association,
/// a traffic query) and the members they carry it in (`ResourceArn`, `ResourceARN`,
/// `WebACLArn`, `WebAclArn`, `ARN`, and the one nested in a `LoggingConfiguration`).
fn addressed_by_arn() -> Vec<AddressedByArn> {
    vec![
        AddressedByArn {
            operation: "DeletePermissionPolicy",
            request: |arn| json!({ "ResourceArn": arn }),
        },
        AddressedByArn {
            operation: "GetPermissionPolicy",
            request: |arn| json!({ "ResourceArn": arn }),
        },
        AddressedByArn {
            operation: "PutPermissionPolicy",
            request: |arn| json!({ "ResourceArn": arn, "Policy": "{\"Version\":\"2012-10-17\"}" }),
        },
        AddressedByArn {
            operation: "TagResource",
            request: |arn| {
                json!({ "ResourceARN": arn, "Tags": [{ "Key": "team", "Value": "edge" }] })
            },
        },
        AddressedByArn {
            operation: "UntagResource",
            request: |arn| json!({ "ResourceARN": arn, "TagKeys": ["team"] }),
        },
        AddressedByArn {
            operation: "ListTagsForResource",
            request: |arn| json!({ "ResourceARN": arn }),
        },
        AddressedByArn {
            operation: "GetLoggingConfiguration",
            request: |arn| json!({ "ResourceArn": arn }),
        },
        AddressedByArn {
            operation: "DeleteLoggingConfiguration",
            request: |arn| json!({ "ResourceArn": arn }),
        },
        AddressedByArn {
            operation: "PutLoggingConfiguration",
            request: |arn| {
                json!({
                    "LoggingConfiguration": {
                        "ResourceArn": arn,
                        "LogDestinationConfigs": [LOG_DESTINATION_ARN],
                    },
                })
            },
        },
        AddressedByArn {
            operation: "ListResourcesForWebACL",
            request: |arn| json!({ "WebACLArn": arn }),
        },
        AddressedByArn {
            operation: "DeleteFirewallManagerRuleGroups",
            request: |arn| json!({ "WebACLArn": arn, "WebACLLockToken": WELL_FORMED_ID }),
        },
        AddressedByArn {
            operation: "AssociateWebACL",
            request: |arn| json!({ "WebACLArn": arn, "ResourceArn": LOAD_BALANCER_ARN }),
        },
        AddressedByArn {
            operation: "DisassociateWebACL",
            request: |arn| json!({ "ResourceArn": arn }),
        },
        AddressedByArn {
            operation: "GetWebACLForResource",
            request: |arn| json!({ "ResourceArn": arn }),
        },
        AddressedByArn {
            operation: "GetWebACL",
            request: |arn| json!({ "ARN": arn }),
        },
        AddressedByArn {
            operation: "GetRuleGroup",
            request: |arn| json!({ "ARN": arn }),
        },
        AddressedByArn {
            operation: "GetEvent",
            request: |arn| {
                json!({ "Scope": "REGIONAL", "EventId": WELL_FORMED_ID, "WebAclArn": arn })
            },
        },
        AddressedByArn {
            operation: "ListEventsByWebACL",
            request: |arn| json!({ "Scope": "REGIONAL", "WebAclArn": arn }),
        },
        AddressedByArn {
            operation: "GetSampledRequests",
            request: |arn| {
                json!({
                    "WebAclArn": arn,
                    "RuleMetricName": "ALL",
                    "Scope": "REGIONAL",
                    "TimeWindow": { "StartTime": 1_767_225_600_i64, "EndTime": 1_767_229_200_i64 },
                    "MaxItems": 10,
                })
            },
        },
        AddressedByArn {
            operation: "GetTopPathStatisticsByTraffic",
            request: |arn| {
                json!({
                    "WebAclArn": arn,
                    "Scope": "REGIONAL",
                    "TimeWindow": { "StartTime": 1_767_225_600_i64, "EndTime": 1_767_229_200_i64 },
                    "Limit": 10,
                    "NumberOfTopTrafficBotsPerPath": 5,
                })
            },
        },
    ]
}

/// The three members the model gives `WAFInvalidParameterException`, and the message WAF
/// composes from exactly those three.
fn assert_invalid_parameter(body: &Value, parameter: Option<&str>, case: &str) {
    assert_eq!(
        (
            body["Field"].as_str(),
            body["Parameter"].as_str(),
            body["Reason"].as_str(),
        ),
        (Some(FIELD_RESOURCE_ARN), parameter, Some(ARN_NOT_VALID)),
        "case {case:?}: expected Field {FIELD_RESOURCE_ARN:?}, Parameter {parameter:?} and \
         the malformed-ARN reason, got {body}"
    );
    // A `Parameter` the request carried no value for still occupies its place in the
    // sentence WAF composes from the response's own members.
    let rendered = parameter.unwrap_or("null");
    assert_eq!(
        error_message(body),
        format!("Error reason: {ARN_NOT_VALID}, field: {FIELD_RESOURCE_ARN}, parameter: {rendered}"),
        "case {case:?}: the message must read the way WAF composes it, got {body}"
    );
}

/// Rule 1: every operation that addresses its target by an ARN answers every value it
/// cannot read as one with the modelled parameter refusal, whatever the value's length.
#[tokio::test]
async fn an_unreadable_arn_is_refused_as_a_parameter_whatever_its_length() {
    let waf = Waf::new();
    for row in addressed_by_arn() {
        for (form, arn) in unusable_arns() {
            let case = format!("{} with {form}", row.operation);
            let (status, body) = waf.call(row.operation, (row.request)(&arn)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the ARN refusal, got status {status} and body {body}"
            );
            assert_eq!(
                error_code(&body),
                "WAFInvalidParameterException",
                "case {case:?}: an ARN WAF cannot read is its own parameter refusal and \
                 not the validator's clause, got {body}"
            );
            assert_invalid_parameter(&body, Some(arn.as_str()), &case);
        }
    }
}

/// Rule 1's contrast, on the member's published length bound: an ARN of the same shape
/// that IS well formed reaches the operation, which reports the resource rather than the
/// parameter — so the rows above turn on the ARN's form and not on absence.
#[tokio::test]
async fn a_well_formed_arn_on_the_length_ceiling_reaches_the_operation() {
    let waf = Waf::new();
    for (case, arn) in [
        (
            "a well-formed web ACL ARN on the member's length ceiling",
            web_acl_arn_of_length(RESOURCE_ARN_CEILING),
        ),
        (
            "a well-formed web ACL ARN well inside the member's bounds",
            web_acl_arn_of_length(96),
        ),
    ] {
        let body = waf
            .refused("GetWebACL", json!({ "ARN": &arn }), NONEXISTENT_ITEM, case)
            .await;
        assert!(
            body.get("Field").is_none(),
            "case {case:?}: a resource that does not exist carries no parameter members, \
             got {body}"
        );
    }
}

/// One operation that addresses its target by its name and its id inside a namespace, and
/// the request that addresses `(name, id)` — carrying every other member the model marks
/// `@required`.
struct AddressedByMembers {
    operation: &'static str,
    request: fn(&str, &str) -> Value,
}

/// Every operation whose request addresses one stored resource by its name and id,
/// spanning the resource kinds (IP set, regex pattern set, rule group, web ACL, managed
/// rule set) and the kinds of call (a read, a delete, an update, a publish).
fn addressed_by_members() -> Vec<AddressedByMembers> {
    vec![
        AddressedByMembers {
            operation: "DeleteIPSet",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "DeleteRegexPatternSet",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "DeleteRuleGroup",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "DeleteWebACL",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "GetIPSet",
            request: |name, id| json!({ "Name": name, "Scope": "REGIONAL", "Id": id }),
        },
        AddressedByMembers {
            operation: "GetRegexPatternSet",
            request: |name, id| json!({ "Name": name, "Scope": "REGIONAL", "Id": id }),
        },
        AddressedByMembers {
            operation: "GetManagedRuleSet",
            request: |name, id| json!({ "Name": name, "Scope": "REGIONAL", "Id": id }),
        },
        AddressedByMembers {
            operation: "UpdateIPSet",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "Addresses": ["10.0.0.0/8"],
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "UpdateRegexPatternSet",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "RegularExpressionList": [{ "RegexString": "^/api" }],
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "UpdateRuleGroup",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "Rules": [],
                    "VisibilityConfig": visibility("probe"),
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "UpdateWebACL",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "DefaultAction": { "Allow": {} },
                    "Rules": [],
                    "VisibilityConfig": visibility("probe"),
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "PutManagedRuleSetVersions",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "LockToken": WELL_FORMED_ID,
                })
            },
        },
        AddressedByMembers {
            operation: "UpdateManagedRuleSetVersionExpiryDate",
            request: |name, id| {
                json!({
                    "Name": name,
                    "Scope": "REGIONAL",
                    "Id": id,
                    "LockToken": WELL_FORMED_ID,
                    "VersionToExpire": "Version_1.0",
                    "ExpiryTimestamp": 1_767_225_600_i64,
                })
            },
        },
        AddressedByMembers {
            operation: "GetRateBasedStatementManagedKeys",
            request: |name, id| {
                json!({
                    "Scope": "REGIONAL",
                    "WebACLName": name,
                    "WebACLId": id,
                    "RuleName": "rate-rule",
                })
            },
        },
    ]
}

/// Rule 2: a request whose identifying members compose no ARN is the same refusal with no
/// `Parameter`, while one whose members are merely outside their modelled form keeps the
/// validator's clause.
#[tokio::test]
async fn an_identifier_that_composes_no_arn_is_refused_as_a_parameter() {
    let waf = Waf::new();
    // The ways an identifier can carry nothing to compose an ARN segment from, and the
    // ways it can carry something the member's own form does not admit — the contrast
    // that pins the refusal to the composition rather than to the member.
    let composes_nothing: [(&str, &str, &str); 3] = [
        ("an empty id", WELL_FORMED_NAME, ""),
        ("an empty name", "", WELL_FORMED_ID),
        ("an empty name and an empty id", "", ""),
    ];
    let outside_the_members_form: [(&str, &str, &str, &str); 3] = [
        ("an id that is no UUID", WELL_FORMED_NAME, "not-a-uuid", "id"),
        (
            "an id one byte past its length ceiling",
            WELL_FORMED_NAME,
            "0000000000000000000000000000000000000",
            "id",
        ),
        (
            "a name outside its pattern",
            "not a legal name!",
            WELL_FORMED_ID,
            "name",
        ),
    ];

    for row in addressed_by_members() {
        for (form, name, id) in composes_nothing {
            let case = format!("{} with {form}", row.operation);
            let (status, body) = waf.call(row.operation, (row.request)(name, id)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the reference refusal, got status {status} and \
                 body {body}"
            );
            assert_eq!(
                error_code(&body),
                "WAFInvalidParameterException",
                "case {case:?}: an identifier composing no ARN is WAF's own parameter \
                 refusal, got {body}"
            );
            assert_invalid_parameter(&body, None, &case);
        }

        for (form, name, id, member) in outside_the_members_form {
            let case = format!("{} with {form}", row.operation);
            let (status, body) = waf.call(row.operation, (row.request)(name, id)).await;
            // `GetRateBasedStatementManagedKeys` names the web ACL's members
            // `WebACLName`/`WebACLId`, so the clause names those paths instead.
            let named = if row.operation == "GetRateBasedStatementManagedKeys" {
                match member {
                    "id" => "webACLId".to_string(),
                    _ => "webACLName".to_string(),
                }
            } else {
                member.to_string()
            };
            assert_eq!(
                status, 400,
                "case {case:?}: expected the validator's refusal, got status {status} and \
                 body {body}"
            );
            assert_eq!(
                error_code(&body),
                VALIDATION_EXCEPTION,
                "case {case:?}: a value that still composes an ARN is the request \
                 validator's own refusal, got {body}"
            );
            let message = error_message(&body);
            assert!(
                message.contains(&format!("at '{named}' failed to satisfy constraint:")),
                "case {case:?}: the clause must name {named:?}, got {message:?}"
            );
        }

        // A request that OMITS an identifying member carries no value for it at all, which
        // is the request boundary's own missing-member refusal and not this one.
        let mut without_id = (row.request)(WELL_FORMED_NAME, WELL_FORMED_ID);
        if let Some(members) = without_id.as_object_mut() {
            members.remove("Id");
            members.remove("WebACLId");
        }
        let case = format!("{}, with no id member at all", row.operation);
        let (status, body) = waf.call(row.operation, without_id).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a member the request does not carry is the boundary's own \
             refusal, got status {status} and body {body}"
        );

        // The contrast: a name and an id that DO compose an ARN reach the operation,
        // which reports the resource nothing holds.
        let case = format!("{}, addressing a resource nothing holds", row.operation);
        let body = waf
            .refused(
                row.operation,
                (row.request)(WELL_FORMED_NAME, WELL_FORMED_ID),
                NONEXISTENT_ITEM,
                &case,
            )
            .await;
        assert!(
            body.get("Field").is_none(),
            "case {case:?}: a resource that does not exist carries no parameter members, \
             got {body}"
        );
    }
}
