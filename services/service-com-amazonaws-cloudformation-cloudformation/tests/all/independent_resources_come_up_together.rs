// SPDX-License-Identifier: CC0-1.0

//! WHEN a stack operation starts the resources of one LEVEL of its dependency relation, for a
//! type whose owning service brings the resource up over a coming-up window of its own.
//!
//! RULE under test: **"a resource that depends on another is scheduled only once that one has
//! finished" is the whole of the ordering a stack operation follows, so resources with no such
//! relation between them are STARTED TOGETHER: the operation never waits for one resource's
//! owning service to report that resource ready before it asks that service to create the next
//! independent one.** A stack operation therefore costs about one coming-up window per LEVEL of
//! the relation, however many resources that level declares, rather than one window per
//! resource.
//!
//! The observable that holds it carries no wall clock, and it is the one asserted here: in the
//! stream `DescribeStackEvents` reports, EVERY resource of one level has its creation OPENED
//! before ANY resource of that level is reported `CREATE_COMPLETE`, while a resource of the NEXT
//! level has its creation opened only after every resource of the one before it was reported
//! complete. A deployment that waited out each resource's window before reaching the next
//! declaration would report one resource of a level complete before the next one of the same
//! level had even opened.
//!
//! The type the rows are built from is `AWS::DynamoDB::Table`, whose create leaves the table in
//! the window DynamoDB reports as `TableStatus` `CREATING` ("you can perform read and write
//! operations only on an ACTIVE table") and whose readiness read is `DescribeTable`, so a
//! deployment that serialises those windows is visible here where a type created ready would
//! show nothing. Every row also reads its tables back through DynamoDB's own wire: a level's
//! resources are started together AND every one of them really exists, `ACTIVE`, in the service
//! that owns it.
//!
//! The rows span what the rule generalises over: HOW MANY resources one level declares (one,
//! two, three), HOW MANY levels the relation has (one, two, three), and WHERE the wide level
//! sits — the first level of the walk, or a level the walk reaches only behind a common
//! dependency. Every wait is on the CONDITION the case needs — the stack reporting a status
//! that is no longer an operation in flight — and nothing asserts on elapsed time.

use serde_json::Value;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::{describe_table, failure_reasons};
use crate::harness::{settled_stack_status, REGION};
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, member, output_value, router, xml_blocks,
};
use crate::stack_resources::element;

/// The status DynamoDB reports for a table that takes item calls ("You can perform read and
/// write operations only on an ACTIVE table" — the `CreateTable` doc).
const ACTIVE: &str = "ACTIVE";

/// The `ResourceType` a stack's own records are reported under: those are not records of any
/// resource the template declared.
const STACK_RESOURCE_TYPE: &str = "AWS::CloudFormation::Stack";

/// One row: the stack, and the SHAPE of its dependency relation as the sizes of its successive
/// levels — every resource of a level is declared `DependsOn` every resource of the level
/// before it, and resources inside one level are related to nothing.
struct Row {
    case: &'static str,
    stack: &'static str,
    levels: &'static [usize],
}

const ROWS: &[Row] = &[
    Row {
        case: "one resource, the level of a single table",
        stack: "level-together-one",
        levels: &[1],
    },
    Row {
        case: "two tables of one level, related to nothing",
        stack: "level-together-two",
        levels: &[2],
    },
    Row {
        case: "three tables of one level, related to nothing",
        stack: "level-together-three",
        levels: &[3],
    },
    // The contrast: the same three resources, RELATED — three levels of one resource each, so
    // each resource's creation opens only once the one before it has finished.
    Row {
        case: "three levels of one table each, every table behind the one before it",
        stack: "level-together-chain",
        levels: &[1, 1, 1],
    },
    // The wide level reached BEHIND a dependency rather than at the head of the walk: the three
    // tables are withheld until the one they read has finished, and are then started together.
    Row {
        case: "three tables of one level, all behind one common dependency",
        stack: "level-together-fan-out",
        levels: &[1, 3],
    },
];

/// The logical ids one row declares, level by level: `levels[k]` ids for level `k`, numbered
/// across the whole template so no two declarations share a name.
fn ids_by_level(levels: &[usize]) -> Vec<Vec<String>> {
    let mut next = 0;
    levels
        .iter()
        .map(|width| {
            (0..*width)
                .map(|_| {
                    next += 1;
                    format!("Table{}", next - 1)
                })
                .collect()
        })
        .collect()
}

/// The template one row deploys: a table per declaration, named by CloudFormation itself and
/// published under an output a client reads its name back through, each one declared
/// `DependsOn` every table of the level before it.
fn template(levels: &[Vec<String>]) -> String {
    let mut declarations: Vec<String> = Vec::new();
    let mut outputs: Vec<String> = Vec::new();
    for (level, ids) in levels.iter().enumerate() {
        for id in ids {
            let depends = match level {
                0 => String::new(),
                _ => {
                    let behind: Vec<String> = levels[level - 1]
                        .iter()
                        .map(|earlier| format!("\"{earlier}\""))
                        .collect();
                    format!(r#","DependsOn":[{}]"#, behind.join(","))
                }
            };
            declarations.push(format!(
                r#""{id}":{{"Type":"AWS::DynamoDB::Table"{depends},"Properties":{{
                   "BillingMode":"PAY_PER_REQUEST",
                   "KeySchema":[{{"AttributeName":"pk","KeyType":"HASH"}}],
                   "AttributeDefinitions":[{{"AttributeName":"pk","AttributeType":"S"}}]}}}}"#
            ));
            outputs.push(format!(r#""{id}Name":{{"Value":{{"Ref":"{id}"}}}}"#));
        }
    }
    format!(
        r#"{{"Resources":{{{}}},"Outputs":{{{}}}}}"#,
        declarations.join(","),
        outputs.join(",")
    )
}

/// Every record of one stack's event stream in the order the operation MADE them — oldest
/// first, the reverse of the order `DescribeStackEvents` reports — as pairs of the logical
/// resource id and the status the record carries, with the stack's own records left out.
async fn resource_records(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    let mut records: Vec<(String, String)> = xml_blocks(&body, "member")
        .iter()
        .filter(|entry| element(entry, "ResourceType").as_deref() != Some(STACK_RESOURCE_TYPE))
        .map(|entry| {
            (
                element(entry, "LogicalResourceId").unwrap_or_default(),
                element(entry, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect();
    records.reverse();
    records
}

/// Where in `records` the first record about `id` carrying `status` is.
fn position_of(
    case: &str,
    records: &[(String, String)],
    id: &str,
    status: &str,
) -> usize {
    records
        .iter()
        .position(|(logical, reported)| logical == id && reported == status)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a {status} record about {id}, got {records:?}")
        })
}

/// The resources of ONE level of a stack's dependency relation are all started before any of
/// them is reported created, and a resource of the next level starts only once every resource
/// of the level before it has finished.
#[tokio::test]
async fn a_level_of_independent_resources_is_started_before_any_of_them_completes() {
    for row in ROWS {
        let Row {
            case,
            stack,
            levels,
        } = row;
        let ids = ids_by_level(levels);
        let router = router();
        let (code, body) = create_stack(&router, stack, &template(&ids), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to succeed, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?} because {:?}",
            failure_reasons(&router, stack).await
        );

        let records = resource_records(case, &router, stack).await;
        // Where each level's resources opened and where each of them was reported complete.
        let opened: Vec<Vec<usize>> = ids
            .iter()
            .map(|level| {
                level
                    .iter()
                    .map(|id| {
                        position_of(case, &records, id, resource_status::CREATE_IN_PROGRESS)
                    })
                    .collect()
            })
            .collect();
        let completed: Vec<Vec<usize>> = ids
            .iter()
            .map(|level| {
                level
                    .iter()
                    .map(|id| position_of(case, &records, id, resource_status::CREATE_COMPLETE))
                    .collect()
            })
            .collect();

        for (level, level_ids) in ids.iter().enumerate() {
            // Nothing relates the resources inside one level, so the operation starts all of
            // them before it reports any of them created: it does not wait out one resource's
            // coming-up window before asking the owning service for the next.
            let first_completion = completed[level].iter().copied().min().unwrap_or_default();
            for (at, id) in level_ids.iter().enumerate() {
                assert!(
                    opened[level][at] < first_completion,
                    "case {case:?}: expected {id} to be started before any resource of its own \
                     level was reported created (it opened at {}, the level's first completion \
                     is at {first_completion}), got the stream {records:?}",
                    opened[level][at]
                );
            }
            // ...and a resource is scheduled only once everything it depends on has finished,
            // so no resource of this level opened before the previous level was complete.
            let Some(previous) = level.checked_sub(1) else {
                continue;
            };
            let last_completion = completed[previous].iter().copied().max().unwrap_or_default();
            for (at, id) in level_ids.iter().enumerate() {
                assert!(
                    opened[level][at] > last_completion,
                    "case {case:?}: expected {id} to be started only once every resource it \
                     depends on was reported created (it opened at {}, the level before it \
                     completed at {last_completion}), got the stream {records:?}",
                    opened[level][at]
                );
            }
        }

        // ...and every declared resource really exists in the service that owns it, out of that
        // service's own coming-up window, under the name the stack published for it.
        let (code, described) = describe_stack(&router, stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the stack to be readable, got {code} {described}"
        );
        for id in ids.iter().flatten() {
            let name = output_value(&described, &format!("{id}Name")).unwrap_or_default();
            let table = describe_table(&router, &name).await.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected DynamoDB to hold the table {name:?} the stack \
                     published for {id}, got no table at all"
                )
            });
            let reported = table.get("TableStatus").and_then(Value::as_str);
            assert_eq!(
                reported,
                Some(ACTIVE),
                "case {case:?}: expected DynamoDB to report {id}'s table {ACTIVE} once the \
                 stack reports it created, got {reported:?}"
            );
        }
    }
}
