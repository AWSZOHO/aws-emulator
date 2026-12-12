// SPDX-License-Identifier: CC0-1.0

//! What a parent stack's event stream reports for a NESTED STACK its update applied IN PLACE,
//! end to end over the awsQuery wire.
//!
//! RULE: a nested `AWS::CloudFormation::Stack` resource is a stack, and a stack's update is two
//! phases — the changes are applied, and then the stack cleans up
//! (`UPDATE_COMPLETE_CLEANUP_IN_PROGRESS`) before it reaches `UPDATE_COMPLETE`. A child stack
//! goes through both INSIDE its parent's update, so the parent's stream carries that resource's
//! terminal `UPDATE_COMPLETE` twice: once when the child's changes are in force, and once more
//! in the parent's own cleanup phase, when the child's cleanup is through. Both events name the
//! child stack under the unchanged stack id it already had — nothing was replaced — and neither
//! carries a `ResourceStatusReason`. A client reconciling a nested deployment off the parent's
//! stream therefore reads one transition per phase, and can tell "the child finished" from "the
//! parent finished cleaning up".
//!
//! The rows differ along what the rule generalises over: WHAT the parent's update states
//! differently about the child (the parameters it passes down, and the template it points at),
//! HOW MANY nested stacks one update applies (one, and two siblings), and at WHAT DEPTH it
//! applies them (a chain two levels deep, where the middle level reports the level below it in
//! its own stream the same way).
//!
//! The boundaries are asserted in the same rows, so the rule is not "every terminal event is
//! recorded twice": the parent's own non-nested resource, applied in place by the same update,
//! records exactly one terminal event; a resource that update does not touch records none; and
//! the nested stack's own CREATION — which has no cleanup phase — records exactly one
//! `CREATE_COMPLETE`.
//!
//! Every observation is one a client makes over a service's own wire: the stack operations
//! through CloudFormation's awsQuery endpoint, and the parameter each child really created read
//! back through AWS Systems Manager's own `GetParameter`, so a child reported as updated is one
//! whose change landed in the service that owns its resource.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::dynamic_references::ssm;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router_with_engine, settled_stack, xml_blocks,
    xml_text, REGION,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::template_by_reference::{create_staging_bucket, stage};

/// The staged child templates: the one every row's child is created from, the REVISION one row
/// points its child at instead, and the middle level of the chain row.
const CHILD_FIRST: &str = "nested-cleanup-child-v1.json";
const CHILD_SECOND: &str = "nested-cleanup-child-v2.json";
const MIDDLE: &str = "nested-cleanup-middle.json";

/// The logical ids the templates of this suite declare: the parent's own resource, the nested
/// stacks of the sibling rows, the middle level of the chain row and the stack IT declares.
const OWN: &str = "Own";
const CHILD: &str = "Child";
const SECOND_CHILD: &str = "Other";
const MIDDLE_ID: &str = "Middle";
const DEEPEST: &str = "Deepest";

/// The value the children (and the parent's own resource) hold as created, and the one the
/// revision of the parameter passed down states.
const GREETING_FIRST: &str = "hello";
const GREETING_SECOND: &str = "bonjour";

/// The `Description` each staged child revision carries, which is what makes the revised
/// template a DIFFERENT template for the row that points its child at it.
const CHILD_FIRST_DESCRIPTION: &str = "the child as first staged";
const CHILD_SECOND_DESCRIPTION: &str = "the child as re-staged";

/// A child template: one `AWS::SSM::Parameter` whose name and value are both template
/// parameters the parent passes down, and an output naming what it created.
fn child_template(description: &str) -> String {
    json!({
        "Description": description,
        "Parameters": {"Label": {"Type": "String"}, "Greeting": {"Type": "String"}},
        "Resources": {
            "Held": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": {"Ref": "Label"},
                    "Type": "String",
                    "Value": {"Ref": "Greeting"}
                }
            }
        },
        "Outputs": {"HeldName": {"Value": {"Ref": "Held"}}}
    })
    .to_string()
}

/// The middle level of the chain row: a stack whose only resource is the stack below it, handed
/// the parameters it was itself handed.
fn middle_template() -> String {
    json!({
        "Parameters": {"Label": {"Type": "String"}, "Greeting": {"Type": "String"}},
        "Resources": {
            DEEPEST: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {
                    "TemplateURL": staged_url(CHILD_FIRST),
                    "Parameters": {
                        "Label": {"Ref": "Label"},
                        "Greeting": {"Ref": "Greeting"}
                    }
                }
            }
        }
    })
    .to_string()
}

/// The shape of the hierarchy one row deploys.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// One nested stack beside the parent's own resource.
    OneChild,
    /// Two nested stacks under different logical ids, both applied by the one update.
    Siblings,
    /// One nested stack holding a nested stack of its OWN, so the rule is asserted at two
    /// levels at once — each in its own parent's stream.
    Chain,
}

/// What the parent's second deployment states differently about the child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Changed {
    /// The parameters the declaration passes down — which the parent's own resource reads as
    /// well, so that resource is applied in place by the same update.
    ThePassedParameters,
    /// The template the declaration points at: a different staged object, with the parent's own
    /// resource left exactly as it was.
    TheTemplateReference,
}

/// One row: the hierarchy a parent deploys, and what its update changes.
struct Row {
    case: &'static str,
    stack: &'static str,
    shape: Shape,
    changed: Changed,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: one nested stack, re-deployed with a different
            // value passed down to it.
            case: "one nested stack, the parameters passed down changed",
            stack: "nested-cleanup-one-child",
            shape: Shape::OneChild,
            changed: Changed::ThePassedParameters,
        },
        Row {
            case: "one nested stack, the template it points at changed",
            stack: "nested-cleanup-template-moved",
            shape: Shape::OneChild,
            changed: Changed::TheTemplateReference,
        },
        Row {
            case: "two sibling nested stacks, the parameters passed down changed",
            stack: "nested-cleanup-siblings",
            shape: Shape::Siblings,
            changed: Changed::ThePassedParameters,
        },
        Row {
            case: "a chain two levels deep, the parameters passed down changed",
            stack: "nested-cleanup-chain",
            shape: Shape::Chain,
            changed: Changed::ThePassedParameters,
        },
    ]
}

impl Row {
    /// The name Systems Manager holds the parameter the parent's OWN resource creates under.
    fn own_name(&self) -> String {
        format!("/{}/own", self.stack)
    }

    /// ...and the one a child of this row holds its own parameter under.
    fn label(&self, logical_id: &str) -> String {
        format!("/{}/{logical_id}", self.stack)
    }

    /// The value passed down to the children after the deployment named by `revised`.
    fn greeting(&self, revised: bool) -> &'static str {
        if revised && self.changed == Changed::ThePassedParameters {
            GREETING_SECOND
        } else {
            GREETING_FIRST
        }
    }

    /// The staged child template the declarations point at after that deployment.
    fn child_key(&self, revised: bool) -> &'static str {
        if revised && self.changed == Changed::TheTemplateReference {
            CHILD_SECOND
        } else {
            CHILD_FIRST
        }
    }

    /// Whether this row's update applies the parent's OWN resource as well: that resource reads
    /// the value passed down, so only the row that moves it touches the resource.
    fn applies_the_parents_own(&self) -> bool {
        self.changed == Changed::ThePassedParameters
    }

    /// One nested-stack declaration of this row: the template it points at, and the parameters
    /// it passes down.
    fn nested(&self, logical_id: &str, key: &str, revised: bool) -> Value {
        json!({
            "Type": STACK_RESOURCE_TYPE,
            "Properties": {
                "TemplateURL": staged_url(key),
                "Parameters": {
                    "Label": self.label(logical_id),
                    "Greeting": self.greeting(revised)
                }
            }
        })
    }

    /// The parent's template for one of the two deployments: its own resource, and the nested
    /// stacks of its shape.
    fn parent_template(&self, revised: bool) -> String {
        let mut resources = Map::new();
        resources.insert(
            OWN.to_string(),
            json!({
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": self.own_name(),
                    "Type": "String",
                    "Value": self.greeting(revised)
                }
            }),
        );
        match self.shape {
            Shape::OneChild => {
                resources.insert(
                    CHILD.to_string(),
                    self.nested(CHILD, self.child_key(revised), revised),
                );
            }
            Shape::Siblings => {
                for logical_id in [CHILD, SECOND_CHILD] {
                    resources.insert(
                        logical_id.to_string(),
                        self.nested(logical_id, self.child_key(revised), revised),
                    );
                }
            }
            Shape::Chain => {
                resources.insert(
                    MIDDLE_ID.to_string(),
                    self.nested(MIDDLE_ID, MIDDLE, revised),
                );
            }
        }
        json!({"Resources": resources}).to_string()
    }
}

/// One recorded event of one logical resource, as the three members this rule is read off:
/// `StackEvent$ResourceStatus`, `ResourceStatusReason` ("success/failure message associated with
/// the resource") and `PhysicalResourceId`.
///
/// A member the stack reports no value for reads as the empty string, which is what a client's
/// `event.get(member, "")` sees.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    status: String,
    reason: String,
    physical_id: String,
}

impl Record {
    fn of(status: &str, physical_id: &str) -> Self {
        Self {
            status: status.to_string(),
            reason: String::new(),
            physical_id: physical_id.to_string(),
        }
    }
}

/// Every event `stack` recorded for `logical_id`, OLDEST FIRST — `DescribeStackEvents` "returns
/// all stack related events for a specified stack in reverse chronological order", so the stream
/// is un-reversed here to read as the deployment made it.
async fn records_of(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<Record> {
    let mut oldest_first: Vec<Record> = events_of(router, case, stack)
        .await
        .into_iter()
        .filter(|(reported, _)| reported == logical_id)
        .map(|(_, record)| record)
        .collect();
    oldest_first.reverse();
    oldest_first
}

/// Every event `stack` recorded, newest first as `DescribeStackEvents` answers them, each as the
/// logical resource it is about and the record it carries.
async fn events_of(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, Record)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "NextToken"),
        None,
        "case {case:?}: expected the whole event stream of {stack} in one page, got {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| {
            Some((
                xml_text(event, "LogicalResourceId")?,
                Record {
                    status: xml_text(event, "ResourceStatus").unwrap_or_default(),
                    reason: xml_text(event, "ResourceStatusReason").unwrap_or_default(),
                    physical_id: xml_text(event, "PhysicalResourceId").unwrap_or_default(),
                },
            ))
        })
        .collect()
}

/// The statuses `stack` recorded for `logical_id`, oldest first.
async fn statuses_of(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<String> {
    records_of(router, case, stack, logical_id)
        .await
        .into_iter()
        .map(|record| record.status)
        .collect()
}

/// One level of a row's hierarchy: the stack that DECLARES a nested stack, and the stack that
/// declaration created.
#[derive(Debug, Clone)]
struct Level {
    /// What this level is, for the assertions to name.
    what: String,
    /// How the declaring stack is addressed.
    holder: String,
    /// ...and the name its OWN events carry as their `LogicalResourceId`.
    holder_name: String,
    /// The logical id the nested stack is declared under in it.
    logical_id: String,
    /// The child stack's id, as the declaring stack published it BEFORE the update.
    child_id: String,
    /// The name Systems Manager holds the parameter this child's OWN template created under,
    /// where that child's template creates one — the read that says the child's update really
    /// landed in the service that owns its resource. `None` for a level whose child holds
    /// nothing but the stack below it.
    parameter: Option<String>,
}

/// Every level of one row's hierarchy, read off the stacks themselves: a child is the
/// `PhysicalResourceId` the stack above it reports for its nested-stack resource, which is the
/// documented way to follow a parent to the stack it provisioned.
async fn levels(router: &MultiServiceRouter, case: &str, row: &Row) -> Vec<Level> {
    let parent_name = stack_name(router, case, row.stack).await;
    let mut levels = Vec::new();
    match row.shape {
        Shape::OneChild => levels.push(
            level(
                router,
                case,
                "the parent",
                row.stack,
                &parent_name,
                CHILD,
                Some(row.label(CHILD)),
            )
            .await,
        ),
        Shape::Siblings => {
            for logical_id in [CHILD, SECOND_CHILD] {
                levels.push(
                    level(
                        router,
                        case,
                        &format!("the parent's {logical_id} resource"),
                        row.stack,
                        &parent_name,
                        logical_id,
                        Some(row.label(logical_id)),
                    )
                    .await,
                );
            }
        }
        Shape::Chain => {
            // The middle level holds nothing but the stack below it, so the parameter this
            // row's tree creates is the DEEPEST level's, under the name handed down to it.
            let top = level(
                router,
                case,
                "the parent",
                row.stack,
                &parent_name,
                MIDDLE_ID,
                None,
            )
            .await;
            let middle_name = stack_name(router, case, &top.child_id).await;
            let below = level(
                router,
                case,
                "the middle level",
                &top.child_id,
                &middle_name,
                DEEPEST,
                Some(row.label(MIDDLE_ID)),
            )
            .await;
            levels.push(top);
            levels.push(below);
        }
    }
    levels
}

/// One level, with the child stack the declaration created read off the declaring stack.
#[allow(clippy::too_many_arguments)]
async fn level(
    router: &MultiServiceRouter,
    case: &str,
    what: &str,
    holder: &str,
    holder_name: &str,
    logical_id: &str,
    parameter: Option<String>,
) -> Level {
    Level {
        what: what.to_string(),
        holder: holder.to_string(),
        holder_name: holder_name.to_string(),
        logical_id: logical_id.to_string(),
        child_id: physical_resource_id(router, case, holder, logical_id).await,
        parameter,
    }
}

/// The `StackName` a stack reports for itself once it has settled, which is the
/// `LogicalResourceId` its own events carry.
async fn stack_name(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let body = settled_stack(case, router, REGION, stack).await;
    xml_text(&body, "StackName")
        .unwrap_or_else(|| panic!("case {case:?}: expected a StackName for {stack}, got {body}"))
}

/// The value Systems Manager holds under `name`, or `None` where it holds no such parameter.
async fn parameter_value(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    if code != 200 {
        return None;
    }
    body.pointer("/Parameter/Value")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Assert that the two terminal records of `level`'s nested stack sit on either side of the
/// declaring stack's own CLEANUP PHASE event, which is what says the second one belongs to that
/// phase rather than being a repeat of the first.
async fn assert_recorded_in_the_cleanup_phase(
    router: &MultiServiceRouter,
    case: &str,
    level: &Level,
) {
    let mut oldest_first = events_of(router, case, &level.holder).await;
    oldest_first.reverse();
    let at = |logical_id: &str, resource_status: &str| -> Vec<usize> {
        oldest_first
            .iter()
            .enumerate()
            .filter(|(_, (reported, record))| {
                reported == logical_id && record.status == resource_status
            })
            .map(|(index, _)| index)
            .collect()
    };
    let completions = at(&level.logical_id, resource_status::UPDATE_COMPLETE);
    let phase = at(&level.holder_name, status::UPDATE_COMPLETE_CLEANUP_IN_PROGRESS);
    let settled = at(&level.holder_name, status::UPDATE_COMPLETE);
    assert_eq!(
        (completions.len(), phase.len(), settled.len()),
        (2, 1, 1),
        "case {case:?}: expected {} to record two completions of {}, the one cleanup phase of \
         the update and its own completion, got {oldest_first:?}",
        level.what,
        level.logical_id
    );
    assert!(
        completions[0] < phase[0] && phase[0] < completions[1] && completions[1] < settled[0],
        "case {case:?}: expected {}'s second {} of {} inside the cleanup phase and ahead of \
         the stack's own completion, got completions at {completions:?}, the phase at \
         {phase:?} and the completion at {settled:?} in {oldest_first:?}",
        level.what,
        resource_status::UPDATE_COMPLETE,
        level.logical_id
    );
}

#[tokio::test]
async fn a_nested_stack_applied_in_place_completes_once_per_update_phase() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, CHILD_FIRST, &child_template(CHILD_FIRST_DESCRIPTION)).await;
    stage(
        &router,
        CHILD_SECOND,
        &child_template(CHILD_SECOND_DESCRIPTION),
    )
    .await;
    stage(&router, MIDDLE, &middle_template()).await;

    for row in rows() {
        let case = row.case;
        let (code, body) = create_stack(&router, row.stack, &row.parent_template(false), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let created = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&created, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the premise is a hierarchy that came up, got {created}"
        );
        let levels = levels(&router, case, &row).await;

        // The BOUNDARY the creation is: a create has no cleanup phase, so the nested stack's
        // own creation records its terminal status exactly once.
        for level in &levels {
            let statuses = statuses_of(&router, case, &level.holder, &level.logical_id).await;
            assert_eq!(
                statuses
                    .iter()
                    .filter(|reported| *reported == resource_status::CREATE_COMPLETE)
                    .count(),
                1,
                "case {case:?}: expected {} to record one {} of {} for its creation, got \
                 {statuses:?}",
                level.what,
                resource_status::CREATE_COMPLETE,
                level.logical_id
            );
        }

        // The update this row asks for, which applies every nested stack of the hierarchy in
        // place.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &row.parent_template(true)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must be accepted, got {code} {body}"
        );
        let updated = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&updated, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the parent's update to complete, got {updated}"
        );

        for level in &levels {
            // Every level settles before the stack above it does, so each one's own stream is
            // read once that stack reports its own update through.
            let settled = settled_stack(case, &router, REGION, &level.holder).await;
            assert_eq!(
                xml_text(&settled, "StackStatus").as_deref(),
                Some(status::UPDATE_COMPLETE),
                "case {case:?}: expected {} to report its update through, got {settled}",
                level.what
            );

            // ...and nothing about the child was replaced: the declaring stack publishes the
            // stack id it already had.
            let after =
                physical_resource_id(&router, case, &level.holder, &level.logical_id).await;
            assert_eq!(
                after, level.child_id,
                "case {case:?}: expected {} to keep the child stack it had, got {after:?} after \
                 {:?}",
                level.what, level.child_id
            );

            // THE RULE: the nested stack's records of this update are its opening transition
            // and its terminal status TWICE — one completion per phase of the child's own
            // update — each naming that child stack and carrying no reason.
            let records: Vec<Record> = records_of(&router, case, &level.holder, &level.logical_id)
                .await
                .into_iter()
                .filter(|record| record.status.starts_with("UPDATE_"))
                .collect();
            let want = vec![
                Record::of(resource_status::UPDATE_IN_PROGRESS, &level.child_id),
                Record::of(resource_status::UPDATE_COMPLETE, &level.child_id),
                Record::of(resource_status::UPDATE_COMPLETE, &level.child_id),
            ];
            assert_eq!(
                records, want,
                "case {case:?}: expected {} to record {want:?} for {}, got {records:?}",
                level.what, level.logical_id
            );
            assert_recorded_in_the_cleanup_phase(&router, case, level).await;

            // ...and the child really did update: the parameter its own template created
            // carries what this deployment passed down, read back from the service that owns
            // it.
            if let Some(name) = &level.parameter {
                assert_eq!(
                    parameter_value(&router, name).await.as_deref(),
                    Some(row.greeting(true)),
                    "case {case:?}: expected the parameter {} created to hold what the update \
                     passed down",
                    level.logical_id
                );
            }
        }

        // The other BOUNDARY: the parent's own resource is no nested stack, so the same update
        // records its terminal status once — and a resource this update does not touch records
        // nothing at all.
        let own = statuses_of(&router, case, row.stack, OWN).await;
        let own_update: Vec<&str> = own
            .iter()
            .map(String::as_str)
            .filter(|reported| reported.starts_with("UPDATE_"))
            .collect();
        if row.applies_the_parents_own() {
            assert_eq!(
                own_update,
                vec![
                    resource_status::UPDATE_IN_PROGRESS,
                    resource_status::UPDATE_COMPLETE
                ],
                "case {case:?}: expected the parent's own resource to record one terminal \
                 event, got {own:?}"
            );
        } else {
            assert!(
                own_update.is_empty(),
                "case {case:?}: expected the parent's own resource, which this update does not \
                 touch, to record nothing, got {own:?}"
            );
        }
        assert_eq!(
            parameter_value(&router, &row.own_name()).await.as_deref(),
            Some(row.greeting(true)),
            "case {case:?}: expected the parent's own resource to hold what the deployment \
             asked for"
        );
    }
}
