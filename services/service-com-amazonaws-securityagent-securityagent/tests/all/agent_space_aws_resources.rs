// SPDX-License-Identifier: CC0-1.0

//! The AWS resources an agent space is associated with, end to end over the wire:
//! `CreateAgentSpace`, `UpdateAgentSpace` and `BatchGetAgentSpaces`.
//!
//! RULE, in one sentence: an agent space keeps ONE reference per associated resource and
//! reports every resource category in BOTH forms — the bare resource name the owning AWS
//! service's own API takes, and the ARN an IAM policy takes — with every one of those
//! lists present on every answer that reports resources at all, empty where the space
//! holds no resource of that kind; a space associated with NO resource whatever carries no
//! `awsResources` member at all, on the echo of the call that wrote it and on a later read
//! alike.
//!
//! Each case asserts that rule over a TABLE of inputs: which categories the request
//! names, whether it names each resource by name or by ARN, how many it names, the region
//! the call is signed for, and whether the resources arrived on the create or on a later
//! update. The ARN forms below are written out from the way each owning AWS service
//! addresses the resource, not read off this service's own projection, so a row states
//! the expectation rather than the implementation.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call_in, emulator, member, ok, strings};

/// The account every ARN this emulator reports carries.
const ACCOUNT: &str = "000000000000";

/// The resource categories an agent space reports in both forms: the REQUEST member a
/// caller names them in, the response member carrying the bare names, and the response
/// member carrying the ARNs.
///
/// Source for the request members: `AWSResources`
/// (`smithy_query(query="shape",shape="AWSResources")` — `logGroups`, `s3Buckets`,
/// `secretArns`, `lambdaFunctionArns`, beside `vpcs` and `iamRoles`). The second member
/// of each pair is RECORDED, not modelled: the recorded 200 of an agent space carries the
/// name list and the ARN list of each category side by side.
const PAIRED: &[(&str, &str, &str)] = &[
    ("logGroups", "logGroups", "logGroupArns"),
    ("s3Buckets", "s3Buckets", "s3BucketArns"),
    ("secretArns", "secretIds", "secretArns"),
    (
        "lambdaFunctionArns",
        "lambdaFunctionNames",
        "lambdaFunctionArns",
    ),
];

/// The ARN of the resource called `name` of the category named by the request member
/// `supplied`, in `region`.
///
/// Written out per owning service: a CloudWatch log group's policy form ends in the `:*`
/// wildcard, an S3 bucket name is global to the partition so its ARN names neither Region
/// nor account, and a Secrets Manager secret and a Lambda function are both named under a
/// resource type in the Region they live in.
fn arn_for(supplied: &str, region: &str, name: &str) -> String {
    match supplied {
        "logGroups" => format!("arn:aws:logs:{region}:{ACCOUNT}:log-group:{name}:*"),
        "s3Buckets" => format!("arn:aws:s3:::{name}"),
        "secretArns" => format!("arn:aws:secretsmanager:{region}:{ACCOUNT}:secret:{name}"),
        "lambdaFunctionArns" => format!("arn:aws:lambda:{region}:{ACCOUNT}:function:{name}"),
        other => panic!("no ARN form is stated for the category {other:?}"),
    }
}

/// The `awsResources` of one agent space response, which every answer about a space that
/// holds a resource carries.
fn resources(payload: &Value, case: &str) -> Value {
    payload
        .get("awsResources")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an awsResources member, got {payload}"))
}

/// The `awsResources` of one agent space response, or `None` where the answer carries no
/// such member — the state an agent space associated with nothing is echoed in.
fn reported_resources(payload: &Value) -> Option<Value> {
    payload.get("awsResources").cloned()
}

/// Whether an `awsResources` structure a request carries names NO resource at all, a
/// request carrying the member not at all included: the state whose create and update echo
/// omits the member.
fn names_no_resource(supplied: Option<&Value>) -> bool {
    let Some(supplied) = supplied else {
        return true;
    };
    supplied.as_object().is_none_or(|members| {
        members
            .values()
            .all(|list| list.as_array().is_none_or(Vec::is_empty))
    })
}

/// `CreateAgentSpace` in `region`, as the whole 200 payload.
async fn create_in(
    router: &MultiServiceRouter,
    region: &str,
    request: &Value,
    case: &str,
) -> Value {
    let answer = call_in(router, region, "CreateAgentSpace", request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected CreateAgentSpace to answer 200, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    answer.body
}

/// The stored agent space, read back through `BatchGetAgentSpaces`.
async fn read_back(router: &MultiServiceRouter, id: &str, case: &str) -> Value {
    let payload = ok(
        router,
        "BatchGetAgentSpaces",
        &json!({"agentSpaceIds": [id]}),
        case,
    )
    .await;
    let found = payload
        .get("agentSpaces")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: BatchGetAgentSpaces answered no agentSpaces list: {payload}")
        });
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly the agent space {id:?} back, got {payload}"
    );
    found[0].clone()
}

/// Assert the whole rule over one response: every paired category reports the expected
/// bare names and the ARNs derived from them, and no list of the pair is missing.
///
/// `expected` names, per REQUEST member, the resources the space now holds, in order.
fn assert_paired(
    payload: &Value,
    region: &str,
    expected: &BTreeMap<&str, Vec<String>>,
    case: &str,
) {
    let resources = resources(payload, case);
    for (supplied, name_member, arn_member) in PAIRED {
        let held: Vec<String> = expected.get(supplied).cloned().unwrap_or_default();
        let reported = strings(&resources, name_member, case);
        assert_eq!(
            reported, held,
            "case {case:?}: expected {name_member} to hold the bare names {held:?}, got \
             {reported:?}"
        );
        let arns: Vec<String> = held
            .iter()
            .map(|name| arn_for(supplied, region, name))
            .collect();
        let reported = strings(&resources, arn_member, case);
        assert_eq!(
            reported, arns,
            "case {case:?}: expected {arn_member} to hold {arns:?}, got {reported:?}"
        );
    }
}

/// What one row expects the agent space to hold afterwards: the bare resource names, per
/// REQUEST member that names resources of that category.
type Expected = Vec<(&'static str, Vec<&'static str>)>;

/// One row of a projection case: the case label, the `awsResources` structure the request
/// carries (`None` for a request that carries the member not at all), and what the agent
/// space then holds.
type Row = (&'static str, Option<Value>, Expected);

/// The rows every projection case spans: which categories the request names, the form
/// each reference arrives in (bare name, ARN, ARN with the log group's wildcard), how
/// many it names, and a structure that names none at all.
fn rows() -> Vec<Row> {
    vec![
        ("no awsResources member at all", None, vec![]),
        (
            "an awsResources structure carrying no member",
            Some(json!({})),
            vec![],
        ),
        (
            "one bucket, named",
            Some(json!({"s3Buckets": ["sec-agent-artifacts"]})),
            vec![("s3Buckets", vec!["sec-agent-artifacts"])],
        ),
        (
            "one bucket, by ARN",
            Some(json!({"s3Buckets": ["arn:aws:s3:::sec-agent-artifacts"]})),
            vec![("s3Buckets", vec!["sec-agent-artifacts"])],
        ),
        (
            "one log group, named",
            Some(json!({"logGroups": ["/aws/securityagent/space"]})),
            vec![("logGroups", vec!["/aws/securityagent/space"])],
        ),
        (
            "one log group, by ARN",
            Some(json!({
                "logGroups": ["arn:aws:logs:us-east-1:000000000000:log-group:/sec/agent"],
            })),
            vec![("logGroups", vec!["/sec/agent"])],
        ),
        (
            "one log group, by ARN already carrying the wildcard",
            Some(json!({
                "logGroups": ["arn:aws:logs:us-east-1:000000000000:log-group:/sec/agent:*"],
            })),
            vec![("logGroups", vec!["/sec/agent"])],
        ),
        (
            "one secret and one function, by ARN",
            Some(json!({
                "secretArns": ["arn:aws:secretsmanager:us-east-1:000000000000:secret:tok-AbCdEf"],
                "lambdaFunctionArns": ["arn:aws:lambda:us-east-1:000000000000:function:scan"],
            })),
            vec![
                ("secretArns", vec!["tok-AbCdEf"]),
                ("lambdaFunctionArns", vec!["scan"]),
            ],
        ),
        (
            "one secret and one function, named",
            Some(json!({
                "secretArns": ["prod/token"],
                "lambdaFunctionArns": ["scan-handler"],
            })),
            vec![
                ("secretArns", vec!["prod/token"]),
                ("lambdaFunctionArns", vec!["scan-handler"]),
            ],
        ),
        (
            "three buckets, mixed forms, in the order supplied",
            Some(json!({
                "s3Buckets": [
                    "arn:aws:s3:::zulu-reports",
                    "alpha-artifacts",
                    "arn:aws:s3:::mike-logs",
                ],
            })),
            vec![(
                "s3Buckets",
                vec!["zulu-reports", "alpha-artifacts", "mike-logs"],
            )],
        ),
        (
            "an empty list in every category",
            Some(json!({
                "logGroups": [],
                "s3Buckets": [],
                "secretArns": [],
                "lambdaFunctionArns": [],
            })),
            vec![],
        ),
        (
            "every category at once",
            Some(json!({
                "logGroups": ["arn:aws:logs:us-east-1:000000000000:log-group:/sec/all:*"],
                "s3Buckets": ["arn:aws:s3:::sec-agent-all"],
                "secretArns": ["arn:aws:secretsmanager:us-east-1:000000000000:secret:all-Zz9"],
                "lambdaFunctionArns": ["arn:aws:lambda:us-east-1:000000000000:function:all"],
                "iamRoles": ["arn:aws:iam::000000000000:role/SecurityAgent"],
                "vpcs": [{"vpcArn": "vpc-01234567", "subnetArns": ["subnet-0123456789abcdef0"]}],
            })),
            vec![
                ("logGroups", vec!["/sec/all"]),
                ("s3Buckets", vec!["sec-agent-all"]),
                ("secretArns", vec!["all-Zz9"]),
                ("lambdaFunctionArns", vec!["all"]),
            ],
        ),
    ]
}

/// RULE: `CreateAgentSpace` stores one reference per associated resource and answers
/// every category in both forms — the bare name and the ARN derived from it — with every
/// list present, and a read of the store reports exactly that projection. A space
/// associated with no resource at all carries no `awsResources` member on either answer.
#[tokio::test]
async fn create_reports_every_resource_by_name_and_by_arn() {
    let router = emulator();

    for (case, supplied, expected) in rows() {
        let expected: BTreeMap<&str, Vec<String>> = expected
            .into_iter()
            .map(|(member, names)| {
                (member, names.into_iter().map(str::to_string).collect())
            })
            .collect();
        let mut request = json!({"name": format!("space-for-{case}")});
        if let Some(supplied) = supplied.clone() {
            request["awsResources"] = supplied;
        }

        let created = create_in(&router, "us-east-1", &request, case).await;
        let nothing = names_no_resource(supplied.as_ref());
        if nothing {
            assert!(
                reported_resources(&created).is_none(),
                "case {case:?}: expected no awsResources member for a space associated with \
                 nothing, got {created}"
            );
        } else {
            assert_paired(&created, "us-east-1", &expected, case);
        }

        let id = member(&created, "agentSpaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no agentSpaceId: {created}"));
        let read = read_back(&router, &id, case).await;
        assert_eq!(
            reported_resources(&read),
            reported_resources(&created),
            "case {case:?}: expected the stored resources to be the ones the create \
             answered {:?}, got {:?}",
            reported_resources(&created),
            reported_resources(&read)
        );

        if nothing {
            continue;
        }
        assert_paired(&read, "us-east-1", &expected, case);
        // The VPC configurations are the one list whose entries are structures the model
        // documents as either an ARN or an id, so neither form is derived from the other
        // and they are reported exactly as supplied — as an empty list where the space holds
        // other resources but no VPC.
        let vpcs = supplied
            .as_ref()
            .and_then(|supplied| supplied.get("vpcs").cloned())
            .unwrap_or_else(|| json!([]));
        assert_eq!(
            resources(&read, case).get("vpcs"),
            Some(&vpcs),
            "case {case:?}: expected the vpcs {vpcs:?}, got {}",
            resources(&read, case)
        );
    }
}

/// RULE: `iamRoles` is the one category with no name companion — the member holds the
/// ARN of a role the service may assume — so it is reported exactly as supplied, and a
/// space that lists no role reports no `iamRoles` member at all.
#[tokio::test]
async fn iam_roles_are_echoed_and_absent_when_none_are_listed() {
    let router = emulator();

    // Rows: how many roles the space lists, from none to several.
    let rows: Vec<(&str, Option<Value>)> = vec![
        ("no awsResources at all", None),
        ("no iamRoles member", Some(json!({"s3Buckets": ["roles-none"]}))),
        ("an empty iamRoles list", Some(json!({"iamRoles": []}))),
        (
            "one role",
            Some(json!({"iamRoles": ["arn:aws:iam::000000000000:role/SecurityAgent"]})),
        ),
        (
            "three roles",
            Some(json!({
                "iamRoles": [
                    "arn:aws:iam::000000000000:role/Alpha",
                    "arn:aws:iam::000000000000:role/Bravo",
                    "arn:aws:iam::000000000000:role/Charlie",
                ],
            })),
        ),
    ];

    for (case, supplied) in rows {
        let mut request = json!({"name": format!("roles-{case}")});
        if let Some(supplied) = supplied.clone() {
            request["awsResources"] = supplied;
        }
        let created = create_in(&router, "us-east-1", &request, case).await;
        let listed = supplied
            .as_ref()
            .and_then(|supplied| supplied.get("iamRoles").cloned())
            .filter(|roles| roles.as_array().is_some_and(|roles| !roles.is_empty()));
        assert_eq!(
            reported_resources(&created)
                .as_ref()
                .and_then(|resources| resources.get("iamRoles"))
                .cloned()
                .as_ref(),
            listed.as_ref(),
            "case {case:?}: expected iamRoles {listed:?}, got {created}"
        );

        let id = member(&created, "agentSpaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no agentSpaceId: {created}"));
        let read = read_back(&router, &id, case).await;
        assert_eq!(
            reported_resources(&read)
                .as_ref()
                .and_then(|resources| resources.get("iamRoles"))
                .cloned()
                .as_ref(),
            listed.as_ref(),
            "case {case:?}: expected the stored iamRoles {listed:?}, got {read}"
        );
    }
}

/// RULE: the ARN companion of a resource names the Region the call that associated it was
/// signed for — except an S3 bucket's, which is global to the partition and names no
/// Region at all.
#[tokio::test]
async fn the_arn_companions_name_the_region_the_call_was_signed_for() {
    let router = emulator();

    // Rows: the Region the create is signed for, including one that is not the default.
    for region in ["us-east-1", "eu-west-2", "ap-southeast-4"] {
        let case = format!("a create signed for {region}");
        let created = create_in(
            &router,
            region,
            &json!({
                "name": format!("space-in-{region}"),
                "awsResources": {
                    "logGroups": ["/sec/region"],
                    "s3Buckets": ["sec-agent-region"],
                    "secretArns": ["region-token"],
                    "lambdaFunctionArns": ["region-scan"],
                },
            }),
            &case,
        )
        .await;

        let expected: BTreeMap<&str, Vec<String>> = PAIRED
            .iter()
            .map(|(supplied, _, _)| {
                let name = match *supplied {
                    "logGroups" => "/sec/region",
                    "s3Buckets" => "sec-agent-region",
                    "secretArns" => "region-token",
                    _ => "region-scan",
                };
                (*supplied, vec![name.to_string()])
            })
            .collect();
        assert_paired(&created, region, &expected, &case);

        // The bucket's ARN carries no Region however the call was signed, where the
        // others carry the one it was signed for.
        let resources = resources(&created, &case);
        assert_eq!(
            strings(&resources, "s3BucketArns", &case),
            vec!["arn:aws:s3:::sec-agent-region".to_string()],
            "case {case:?}: expected the partition-global bucket ARN, got {resources}"
        );
    }
}

/// RULE: `UpdateAgentSpace` writes the resources it carries through the SAME
/// normalisation the create applies — a wholesale replacement of the stored set, reported
/// in both forms — and leaves the stored resources untouched when it carries none.
#[tokio::test]
async fn update_renormalises_the_resources_it_writes() {
    let router = emulator();

    // Rows: the patch's awsResources (or none), and the bare names the space then holds.
    let rows: Vec<Row> = vec![
        (
            "no awsResources member: the created resources survive",
            None,
            vec![("s3Buckets", vec!["sec-agent-created"])],
        ),
        (
            "an empty structure: the created resources are cleared",
            Some(json!({})),
            vec![],
        ),
        (
            "another bucket, by ARN",
            Some(json!({"s3Buckets": ["arn:aws:s3:::sec-agent-updated"]})),
            vec![("s3Buckets", vec!["sec-agent-updated"])],
        ),
        (
            "a log group and a function, mixed forms",
            Some(json!({
                "logGroups": ["arn:aws:logs:us-east-1:000000000000:log-group:/sec/updated"],
                "lambdaFunctionArns": ["updated-scan"],
            })),
            vec![
                ("logGroups", vec!["/sec/updated"]),
                ("lambdaFunctionArns", vec!["updated-scan"]),
            ],
        ),
    ];

    for (case, patch, expected) in rows {
        let expected: BTreeMap<&str, Vec<String>> = expected
            .into_iter()
            .map(|(member, names)| {
                (member, names.into_iter().map(str::to_string).collect())
            })
            .collect();
        let created = create_in(
            &router,
            "us-east-1",
            &json!({
                "name": "space-before-the-update",
                "awsResources": {"s3Buckets": ["arn:aws:s3:::sec-agent-created"]},
            }),
            case,
        )
        .await;
        let id = member(&created, "agentSpaceId")
            .unwrap_or_else(|| panic!("case {case:?}: no agentSpaceId: {created}"));

        let mut request = json!({"agentSpaceId": id});
        if let Some(patch) = patch {
            request["awsResources"] = patch;
        }
        let patched = ok(&router, "UpdateAgentSpace", &request, case).await;
        let nothing = expected.is_empty();
        if nothing {
            assert!(
                reported_resources(&patched).is_none(),
                "case {case:?}: expected no awsResources member for a space associated with \
                 nothing, got {patched}"
            );
        } else {
            assert_paired(&patched, "us-east-1", &expected, case);
        }

        let read = read_back(&router, &id, case).await;
        assert_eq!(
            reported_resources(&read),
            reported_resources(&patched),
            "case {case:?}: expected the stored resources to be the ones the update \
             answered {:?}, got {:?}",
            reported_resources(&patched),
            reported_resources(&read)
        );
        if !nothing {
            assert_paired(&read, "us-east-1", &expected, case);
        }
    }
}
