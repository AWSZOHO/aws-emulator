// SPDX-License-Identifier: CC0-1.0

//! A replacement that CASCADES through a `Ref` chain, end to end over the awsQuery wire with
//! AWS Systems Manager mounted beside CloudFormation.
//!
//! RULE under test: **a resource whose create-only property is built from the `Ref` of another
//! resource the same update REPLACES is itself replaced, in dependency order, under the
//! identifier that resource's replacement really gets** — "if the resource is recreated, it
//! will have a new physical ID, so all references to that resource will also be updated", so
//! such a dependent has an identity of its own to be created under and the update is carried
//! out rather than refused for the name the resource it replaces still holds. A dependent whose
//! reading resource property is one the owning service can UPDATE keeps its physical id and
//! takes the new value, and the stack reaches `UPDATE_COMPLETE` with no rollback.
//!
//! The rows differ along what the rule generalises over:
//!
//! * HOW DEEP the chain goes — one link (a name read off the replaced resource) and two (a name
//!   read off the resource that link replaced);
//! * HOW the reference is spelled — `Fn::Sub` naming the resource, and `Fn::Join` over an
//!   explicit `Ref`;
//! * WHICH call applies the revision — `ExecuteChangeSet`, which is held to the plan its change
//!   set previewed, and `UpdateStack`, which computes the same plan as it goes.
//!
//! Every row carries the same negative control beside the chain: a resource whose UPDATABLE
//! property reads the replaced resource's `Ref` and whose own name reads a parameter that does
//! not change, which keeps the physical id it was created under.
//!
//! What makes the outcome real rather than reported: every name is read back through Systems
//! Manager's own `GetParameter`, so a resource reported as replaced is one that service really
//! holds under its new name and no longer holds under its old one.
//!
//! Nothing here waits out a span: the transitions this store owes are made due and materialised
//! by a read ([`crate::change_set_lifecycle::settle_the_store`]).

use std::time::Duration;

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::change_plan::{
    change_source, evaluation, replacement, requires_recreation,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{change_action, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
    stack_once_settled,
};
use crate::dynamic_references::ssm;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router_with_engine, xml_blocks, xml_text,
};

/// The value the `Prefix` parameter is created with, and the one the update states instead.
/// Both are ordinary parameter values: what the rule turns on is that the second differs from
/// the first, not which text either is.
const PREFIX_BEFORE: &str = "one";
const PREFIX_AFTER: &str = "two";

/// The value of the parameter the control resource's name is built from, which NO row changes.
const FIXED: &str = "steady";

/// How generously a settled status is waited for. The condition is what each loop waits on —
/// the stack reporting no operation in flight, Systems Manager no longer holding a name — so
/// this bounds only how long a loaded machine may take to get there.
const DEADLINE: Duration = Duration::from_secs(60);

/// Which call applies the row's revision.
enum Via {
    /// `CreateChangeSet` then `ExecuteChangeSet`: the preview is asserted before the execution,
    /// because the execution is held to the plan the change set stored.
    ChangeSet,
    /// `UpdateStack`, which computes the same plan as it applies it.
    UpdateStack,
}

/// One resource of a row: its logical id, how its NAME is built from the prefix in force, and
/// whether this update gives it a new physical resource.
struct Declared {
    logical_id: &'static str,
    /// The name the resource holds for a given `Prefix` value.
    name: fn(&str) -> String,
    /// The logical id the name is read off, for a resource whose name is built from another
    /// resource's `Ref`; `None` for one built from the template's own parameters.
    reads: Option<&'static str>,
    /// Whether the update REPLACES the resource (a new physical id) or keeps it.
    replaced: bool,
}

/// One row: the stack, the template it is created from and then updated with, every resource
/// the chain declares, and the call that applies the revision.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    declared: &'static [Declared],
    via: Via,
}

/// The chain of the reported case: `A` names itself from the parameter, `B`'s create-only name
/// is `Fn::Sub` over `A`'s `Ref`, and `C` — the control — names itself from the parameter no row
/// changes while its UPDATABLE value reads `A`'s `Ref`.
const SUB_CHAIN: &str = r#"{
  "Parameters": {"Prefix": {"Type": "String"}, "Fixed": {"Type": "String"}},
  "Resources": {
    "A": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "/${Prefix}-a"}, "Type": "String", "Value": "a"}},
    "B": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "${A}-b"}, "Type": "String", "Value": "b"}},
    "C": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "/${Fixed}-c"}, "Type": "String",
                         "Value": {"Ref": "A"}}}
  }
}"#;

/// The same chain with one more link: `D`'s create-only name is read off `B`, which is itself
/// only replaced because `A` is.
const DEEP_CHAIN: &str = r#"{
  "Parameters": {"Prefix": {"Type": "String"}, "Fixed": {"Type": "String"}},
  "Resources": {
    "A": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "/${Prefix}-a"}, "Type": "String", "Value": "a"}},
    "B": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "${A}-b"}, "Type": "String", "Value": "b"}},
    "D": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "${B}-d"}, "Type": "String", "Value": "d"}},
    "C": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "/${Fixed}-c"}, "Type": "String",
                         "Value": {"Ref": "A"}}}
  }
}"#;

/// The one-link chain with the reference spelled as a `Ref` inside `Fn::Join` instead.
const JOIN_CHAIN: &str = r#"{
  "Parameters": {"Prefix": {"Type": "String"}, "Fixed": {"Type": "String"}},
  "Resources": {
    "A": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Join": ["", ["/", {"Ref": "Prefix"}, "-a"]]},
                         "Type": "String", "Value": "a"}},
    "B": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Join": ["", [{"Ref": "A"}, "-b"]]},
                         "Type": "String", "Value": "b"}},
    "C": {"Type": "AWS::SSM::Parameter",
          "Properties": {"Name": {"Fn::Sub": "/${Fixed}-c"}, "Type": "String",
                         "Value": {"Ref": "A"}}}
  }
}"#;

/// The resources of a one-link chain, in the order the templates declare them.
const ONE_LINK: &[Declared] = &[
    Declared {
        logical_id: "A",
        name: |prefix| format!("/{prefix}-a"),
        reads: None,
        replaced: true,
    },
    Declared {
        logical_id: "B",
        name: |prefix| format!("/{prefix}-a-b"),
        reads: Some("A"),
        replaced: true,
    },
    Declared {
        logical_id: "C",
        name: |_| format!("/{FIXED}-c"),
        reads: None,
        replaced: false,
    },
];

/// The resources of the two-link chain.
const TWO_LINKS: &[Declared] = &[
    Declared {
        logical_id: "A",
        name: |prefix| format!("/{prefix}-a"),
        reads: None,
        replaced: true,
    },
    Declared {
        logical_id: "B",
        name: |prefix| format!("/{prefix}-a-b"),
        reads: Some("A"),
        replaced: true,
    },
    Declared {
        logical_id: "D",
        name: |prefix| format!("/{prefix}-a-b-d"),
        reads: Some("B"),
        replaced: true,
    },
    Declared {
        logical_id: "C",
        name: |_| format!("/{FIXED}-c"),
        reads: None,
        replaced: false,
    },
];

const ROWS: &[Row] = &[
    Row {
        case: "one link, the name read off the replaced resource with Fn::Sub, executed from a \
               change set",
        stack: "ref-chain-sub",
        template: SUB_CHAIN,
        declared: ONE_LINK,
        via: Via::ChangeSet,
    },
    Row {
        case: "two links, the second read off the resource the first replaced",
        stack: "ref-chain-deep",
        template: DEEP_CHAIN,
        declared: TWO_LINKS,
        via: Via::ChangeSet,
    },
    Row {
        case: "one link spelled as a Ref inside Fn::Join, applied by UpdateStack",
        stack: "ref-chain-join",
        template: JOIN_CHAIN,
        declared: ONE_LINK,
        via: Via::UpdateStack,
    },
    Row {
        case: "one link read off the replaced resource, applied by UpdateStack",
        stack: "ref-chain-direct",
        template: SUB_CHAIN,
        declared: ONE_LINK,
        via: Via::UpdateStack,
    },
];

/// The members that submit the two template parameters, `Prefix` stated as `prefix` and `Fixed`
/// as the value no row changes.
fn parameter_members(prefix: &str) -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", "Prefix"),
        member("Parameters.member.1.ParameterValue", prefix),
        member("Parameters.member.2.ParameterKey", "Fixed"),
        member("Parameters.member.2.ParameterValue", FIXED),
    ]
}

/// Whether Systems Manager holds a parameter under `name`, with the value it answers for it.
async fn held_parameter(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    if code != 200 {
        return None;
    }
    Some(
        body.pointer("/Parameter/Value")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// Look again until Systems Manager no longer holds `name`, or fail once `DEADLINE` has passed.
///
/// The superseded physical resource of a replacement is taken down after the replacement is in
/// place, so what this waits on is that cleanup having happened — the CONDITION, never a span of
/// time.
async fn awaiting_removal(case: &str, router: &MultiServiceRouter, name: &str) {
    let giving_up = std::time::Instant::now() + DEADLINE;
    loop {
        if held_parameter(router, name).await.is_none() {
            return;
        }
        assert!(
            std::time::Instant::now() < giving_up,
            "case {case:?}: expected the superseded parameter {name:?} to be taken down"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Assert the change set's preview says what the execution then does: every resource is a
/// `Modify`, the ones the chain replaces report `Replacement` `True`, and a name read off
/// another resource reports the detail that says so — the resource's own name property, always
/// recreating it, statically evaluated, driven by a reference to the resource it reads.
fn assert_preview(case: &str, body: &str, declared: &[Declared]) {
    for resource in declared {
        let logical_id = resource.logical_id;
        let change = xml_blocks(body, "ResourceChange")
            .into_iter()
            .find(|change| {
                xml_text(change, "LogicalResourceId").as_deref() == Some(logical_id)
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a planned change for {logical_id}, got {body}")
            });
        let expected_replacement = if resource.replaced {
            replacement::TRUE
        } else {
            replacement::FALSE
        };
        assert_eq!(
            (
                xml_text(&change, "Action").unwrap_or_default(),
                xml_text(&change, "Replacement").unwrap_or_default(),
            ),
            (
                change_action::MODIFY.to_string(),
                expected_replacement.to_string()
            ),
            "case {case:?} resource {logical_id}: expected a Modify whose Replacement is \
             {expected_replacement}, got {change}"
        );
        let Some(reads) = resource.reads else {
            continue;
        };
        let detail = xml_blocks(&change, "Details")
            .first()
            .map(|details| xml_blocks(details, "member"))
            .unwrap_or_default()
            .into_iter()
            .find(|detail| xml_text(detail, "Name").as_deref() == Some("Name"))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?} resource {logical_id}: expected a detail on the Name property, \
                     got {change}"
                )
            });
        let reported = (
            xml_text(&detail, "RequiresRecreation").unwrap_or_default(),
            xml_text(&detail, "Evaluation").unwrap_or_default(),
            xml_text(&detail, "ChangeSource").unwrap_or_default(),
            xml_text(&detail, "CausingEntity").unwrap_or_default(),
        );
        assert_eq!(
            reported,
            (
                requires_recreation::ALWAYS.to_string(),
                evaluation::STATIC.to_string(),
                change_source::RESOURCE_REFERENCE.to_string(),
                reads.to_string(),
            ),
            "case {case:?} resource {logical_id}: expected the Name detail to name {reads} as the \
             reference that recreates it, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_replacement_cascades_through_a_ref_chain_instead_of_rolling_the_update_back() {
    for row in ROWS {
        let case = row.case;
        // One engine per row: every row deploys parameters under the same names, and Systems
        // Manager holds one parameter per name.
        let (router, engine) = router_with_engine();

        let (code, body) =
            create_stack(&router, row.stack, row.template, &parameter_members(PREFIX_BEFORE)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the stack to be created, got {code} {body}"
        );
        let settled = stack_once_settled(case, &router, &engine, row.stack, DEADLINE).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {settled}"
        );

        // What the stack is in force with: every resource under the name the prefix created it
        // with, really held by Systems Manager.
        let mut created = Vec::new();
        for resource in row.declared {
            let logical_id = resource.logical_id;
            let expected = (resource.name)(PREFIX_BEFORE);
            let reported = physical_resource_id(&router, case, row.stack, logical_id).await;
            assert_eq!(
                reported, expected,
                "case {case:?} resource {logical_id}: expected the created parameter to be named \
                 {expected:?}, got {reported:?}"
            );
            assert!(
                held_parameter(&router, &expected).await.is_some(),
                "case {case:?} resource {logical_id}: expected Systems Manager to hold \
                 {expected:?}"
            );
            created.push(reported);
        }

        // The revision that changes nothing but the prefix, applied either way a client applies
        // one.
        match row.via {
            Via::ChangeSet => {
                let mut members = vec![
                    member("ChangeSetType", "UPDATE"),
                    member("UsePreviousTemplate", "true"),
                ];
                members.extend(parameter_members(PREFIX_AFTER));
                let (code, body) =
                    create_change_set(&router, row.stack, "cascade", &members).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected the change set to be created, got {code} {body}"
                );
                settle_the_store(&router, &engine).await;
                let (code, body) = describe_change_set(&router, "cascade", Some(row.stack)).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected the change set to be describable, got {code} {body}"
                );
                assert_preview(case, &body, row.declared);
                let (code, body) = execute_change_set(&router, "cascade", Some(row.stack)).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected the change set to execute, got {code} {body}"
                );
            }
            Via::UpdateStack => {
                let mut members = vec![
                    member("StackName", row.stack),
                    member("UsePreviousTemplate", "true"),
                ];
                members.extend(parameter_members(PREFIX_AFTER));
                let (code, body) = call(&router, "UpdateStack", &members).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected the update to be accepted, got {code} {body}"
                );
            }
        }

        // The update goes through: the previewed change is applied rather than rolled back.
        let settled = stack_once_settled(case, &router, &engine, row.stack, DEADLINE).await;
        assert_eq!(
            (
                xml_text(&settled, "StackStatus").unwrap_or_default(),
                xml_text(&settled, "StackStatusReason").unwrap_or_default(),
            ),
            (status::UPDATE_COMPLETE.to_string(), String::new()),
            "case {case:?}: expected the update to complete, got {settled}"
        );

        // ...and every resource of the chain carries the name built from the new prefix, while
        // the control keeps the physical id it was created under.
        for (resource, was) in row.declared.iter().zip(&created) {
            let logical_id = resource.logical_id;
            let expected = (resource.name)(PREFIX_AFTER);
            let reported = physical_resource_id(&router, case, row.stack, logical_id).await;
            assert_eq!(
                reported, expected,
                "case {case:?} resource {logical_id}: expected the updated parameter to be named \
                 {expected:?}, got {reported:?}"
            );
            assert_eq!(
                reported != *was,
                resource.replaced,
                "case {case:?} resource {logical_id}: expected replaced={}, got {was:?} then \
                 {reported:?}",
                resource.replaced
            );
            assert!(
                held_parameter(&router, &expected).await.is_some(),
                "case {case:?} resource {logical_id}: expected Systems Manager to hold \
                 {expected:?} after the update"
            );
            if resource.replaced {
                awaiting_removal(case, &router, was).await;
            }
        }

        // ...and the control's value is the Ref it reads, which is the identifier the
        // replacement of the resource it reads really got. Both ends are selected by what
        // the row SAYS about them rather than by position, so the tables stay reorderable:
        // the control is the resource this update keeps, and the head of the chain is the
        // replaced resource whose own name is built from the template's parameters.
        let control = row
            .declared
            .iter()
            .find(|resource| !resource.replaced)
            .expect("every row declares the control the chain is read beside");
        let head = row
            .declared
            .iter()
            .find(|resource| resource.replaced && resource.reads.is_none())
            .expect("every row declares the head of its chain");
        let read = held_parameter(&router, &(control.name)(PREFIX_AFTER)).await;
        let expected = (head.name)(PREFIX_AFTER);
        assert_eq!(
            read.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the updatable value reading the replaced resource to be \
             {expected:?}, got {read:?}"
        );
    }
}
