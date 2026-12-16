// SPDX-License-Identifier: CC0-1.0

//! The stack-level reason a create rolls back with when an AWS-SPECIFICALLY TYPED parameter was
//! given a value naming no resource of the account, read off the awsQuery wire.
//!
//! RULE under test: **the `ResourceStatusReason` of the event that OPENS such a rollback (the
//! one whose `LogicalResourceId` is the stack itself and whose `ResourceStatus` is
//! `ROLLBACK_IN_PROGRESS`) is CloudFormation's parameter-validation sentence followed by ONE
//! space and the fixed clause `Rollback requested by user.` — the sentence is
//! `Parameter validation failed: parameter value <value> for parameter name <name> does not
//! exist.`, whose fixed text is `Parameter validation failed: parameter value `, ` for parameter
//! name ` and ` does not exist.`, with `<name>` the parameter as the template DECLARES it and
//! `<value>` the value in force for it; CloudFormation re-punctuates nothing, so the sentence's
//! own terminating period is never doubled by the clause that follows it.**
//!
//! Why it matters: deployment tooling classifies a failed deployment by matching AWS's exact
//! sentence and pulls the parameter and the value it names out of it, so a reason carrying a
//! doubled period is reported as an unknown rollback cause and an operator reading the event
//! sees malformed prose.
//!
//! The rows differ along what the rule generalises over: which AWS-specific type the parameter
//! is declared with (and so which service was asked and which resource kind the value names),
//! whether the value is an identifier that service assigns or a name a caller chose, whether the
//! parameter is scalar or a `List<…>` of that type — whose reason names the failing ENTRY rather
//! than the whole array — where the value in force came from (the request's own value or the
//! declaration's `Default`), and the form of the parameter's declared name. The types are from
//! the CloudFormation User Guide's "AWS-specific parameter types" list, including ones the issue
//! this suite was written for never cited (a volume id, a key pair name).
//!
//! The whole expected reason is spelled out HERE rather than read off the emulator's own
//! formatter, so what the assertions pin is AWS's wording and not the implementation's agreement
//! with itself. `ec2_typed_parameter_resolution.rs` owns WHICH values resolve and what the
//! deployment does with one that does not; this suite owns the wording of the reason that
//! rollback carries.

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    create_stack, member, router, settled_stack, stack_own_events, xml_text, REGION,
};

/// The clause CloudFormation closes a rolled-back create's stack-level reason with, as AWS words
/// it.
const ROLLBACK_CLAUSE: &str = "Rollback requested by user.";

/// The whole reason the opening event of such a rollback carries: the parameter-validation
/// sentence, one space, the clause.
fn expected_reason(key: &str, value: &str) -> String {
    format!(
        "Parameter validation failed: parameter value {value} for parameter name {key} does \
         not exist. {ROLLBACK_CLAUSE}"
    )
}

/// One row: a parameter declared with an AWS-specific type, the value put in force for it, and
/// the value the reason must name.
struct Missing {
    case: &'static str,
    /// The name the template declares the parameter under, which the reason names.
    key: &'static str,
    /// The `Type` the parameter is declared with.
    declared_type: &'static str,
    /// The value put in force for it — well-formed for that type, and naming no resource.
    supplied: &'static str,
    /// Whether that value is in force as the declaration's own `Default` (so the request
    /// supplies no `Parameters` at all) rather than as the request's value.
    by_default: bool,
    /// The value the reason names: the whole value for a scalar parameter, and the entry that
    /// names nothing for a `List<…>` one.
    named: &'static str,
}

/// The rows. Every value is a well-formed identifier or name of its kind; what fails the
/// deployment is that no resource of the account carries it.
const ROWS: &[Missing] = &[
    Missing {
        case: "a VPC id supplied by the request",
        key: "VpcId",
        declared_type: "AWS::EC2::VPC::Id",
        supplied: "vpc-0a1b2c3d4e5f60718",
        by_default: false,
        named: "vpc-0a1b2c3d4e5f60718",
    },
    Missing {
        case: "a security group id supplied by the request",
        key: "GroupId",
        declared_type: "AWS::EC2::SecurityGroup::Id",
        supplied: "sg-00112233445566778",
        by_default: false,
        named: "sg-00112233445566778",
    },
    Missing {
        case: "a list of subnet ids, whose first entry names nothing",
        key: "Subnets",
        declared_type: "List<AWS::EC2::Subnet::Id>",
        supplied: "subnet-0aaaaaaaaaaaaaaa1, subnet-0bbbbbbbbbbbbbbb2",
        by_default: false,
        // The value is an ARRAY, so what failed the deployment is one entry of it: that entry
        // is the value the sentence names, not the whole text the request sent.
        named: "subnet-0aaaaaaaaaaaaaaa1",
    },
    Missing {
        case: "a volume id, a type the issue never cited",
        key: "DataVolume0",
        declared_type: "AWS::EC2::Volume::Id",
        supplied: "vol-0ffffffffffffffff",
        by_default: false,
        named: "vol-0ffffffffffffffff",
    },
    Missing {
        case: "a key pair NAME a caller chose, rather than an id a service assigned",
        key: "KeyName",
        declared_type: "AWS::EC2::KeyPair::KeyName",
        supplied: "no-such-key-pair",
        by_default: false,
        named: "no-such-key-pair",
    },
    Missing {
        case: "a VPC id in force as the declaration's own Default",
        key: "DefaultedVpcId",
        declared_type: "AWS::EC2::VPC::Id",
        supplied: "vpc-0cccccccccccccccc",
        by_default: true,
        named: "vpc-0cccccccccccccccc",
    },
];

/// The body a row deploys: the parameter it declares, and one resource no owning service has to
/// provision — so what decides the outcome is the value in force for that parameter and nothing
/// else.
fn template_body(row: &Missing) -> String {
    let declared = if row.by_default {
        format!(
            r#"{{"Type":"{}","Default":"{}"}}"#,
            row.declared_type, row.supplied
        )
    } else {
        format!(r#"{{"Type":"{}"}}"#, row.declared_type)
    };
    format!(
        r#"{{"Parameters":{{"{}":{declared}}},
            "Resources":{{"Handle":{{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}}}}"#,
        row.key
    )
}

#[tokio::test]
async fn the_rollback_of_a_value_naming_nothing_joins_the_sentence_and_the_clause() {
    let router = router();
    // Every row's create is opened first: the rollback each one owes falls due at an instant
    // this service records, so the waits below overlap rather than running one after another.
    let mut opened: Vec<(&Missing, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack = format!("typed-rollback-reason-{index}");
        let supplied = if row.by_default {
            // No `Parameters` at all: the value in force is the declaration's own default.
            Vec::new()
        } else {
            vec![
                member("Parameters.member.1.ParameterKey", row.key),
                member("Parameters.member.1.ParameterValue", row.supplied),
            ]
        };
        let (code, answered) =
            create_stack(&router, &stack, &template_body(row), &supplied).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack({stack}) must be accepted — the request is valid and \
             the deployment is what fails — got {code} {answered}"
        );
        opened.push((row, stack));
    }

    for (row, stack) in opened {
        let case = row.case;
        // Polled for: the failure and the rollback it owes are each due at an instant this
        // service records.
        let described = settled_stack(case, &router, REGION, &stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: expected the value {:?} to fail the create and roll the stack back, \
             got {described}",
            row.supplied
        );

        let events = stack_own_events(&router, case, &stack).await;
        let opening: Vec<&String> = events
            .iter()
            .filter(|event| event.resource_status == status::ROLLBACK_IN_PROGRESS)
            .map(|event| &event.reason)
            .collect();
        assert_eq!(
            opening.len(),
            1,
            "case {case:?}: expected exactly one event opening the rollback, got {events:?}"
        );
        let reason = opening[0].as_str();
        let expected = expected_reason(row.key, row.named);
        assert_eq!(
            reason, expected,
            "case {case:?}: expected the rollback reason {expected:?}, got {reason:?}"
        );
        // ...and nothing of CloudFormation's own went in beside the one space: a sentence that
        // already ends with its period is followed by the clause directly.
        assert!(
            !reason.contains(".."),
            "case {case:?}: expected no doubled period in the reason, got {reason:?}"
        );
        // The clause belongs to the event that OPENED the rollback and to no other of the
        // stack's own events.
        let carrying: Vec<&String> = events
            .iter()
            .map(|event| &event.reason)
            .filter(|reason| reason.contains(ROLLBACK_CLAUSE))
            .collect();
        assert_eq!(
            carrying.len(),
            1,
            "case {case:?}: expected exactly one stack-level reason to carry the clause, got \
             {events:?}"
        );
    }
}
