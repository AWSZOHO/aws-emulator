// SPDX-License-Identifier: CC0-1.0

//! The RULES FILE a rule groups namespace is written with, judged before it is stored —
//! end to end over HTTP, through both operations that take one.
//!
//! The rule under test: `data` is a Prometheus rule groups file, and every rule such a
//! file declares carries the PromQL its evaluation evaluates, so a rules file stating a
//! rule whose expression does not parse is refused with the modelled `ValidationException`
//! (400) naming where the file states that expression, the group, the rule's position
//! inside it, the rule's own name and the reason the parser gave — and nothing is stored:
//! a refused `PutRuleGroupsNamespace` leaves the namespace `ACTIVE` with the rules file and
//! the `modifiedAt` it already had, and a refused `CreateRuleGroupsNamespace` leaves the
//! workspace holding no such namespace at all.
//!
//! The suite spans what that rule generalises over: the kind of fault the parser reports
//! (a parenthesis, a brace and a bracket left open, and text that is no expression), the
//! kind of rule (recording and alerting), WHICH group and which rule of that group states
//! it, the operation the file arrives through, and the documents that are NOT refused (a
//! file whose rules all parse, a file declaring no rule, and a blob that is no rules file).
//!
//! The sentences are LITERALS here, as they are in `tests/all/refusal_messages.rs`: the
//! wire text is what is under test, so re-wording a constant in the service cannot keep
//! this suite green.

use crate::rule_groups_namespace_lifecycle::{create_body, create_namespace, describe_namespace};
use crate::rule_groups_namespace_update::{blob, put_body, put_namespace};
use crate::workspace_lifecycle::{text, wait_for_due_transition, Amp, Reply};
use service_com_amazonaws_amp_amazonprometheusservice::state::NAMESPACE_STATUS_ACTIVE;

/// The rules file every accepted row below stores, and the one each refused row has to
/// leave untouched.
const STORED_RULES: &[u8] = concat!(
    "groups:\n",
    "  - name: svc-recording\n",
    "    rules:\n",
    "      - record: svc:up:count\n",
    "        expr: count(up)\n",
)
.as_bytes();

/// One row of the table: the document the call carries and the sentence the service answers
/// for it, or `None` for a document it accepts.
struct Case {
    name: &'static str,
    data: &'static str,
    refused_with: Option<&'static str>,
}

/// The rows, each a rules file written in the indentation a Prometheus rules file is
/// written in — so a reader can count the line and column the refusal reports.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "an unclosed left parenthesis in the first rule",
            data: concat!(
                "groups:\n",
                "  - name: svc-recording\n",
                "    rules:\n",
                "      - record: svc:up:count\n",
                "        expr: count(up\n",
            ),
            refused_with: Some(
                "Invalid RuleGroupsNamespace data: [5:15: group \"svc-recording\", rule 1, \
                 \"svc:up:count\": could not parse expression: 1:9: parse error: unclosed left \
                 parenthesis]",
            ),
        },
        Case {
            name: "an unclosed brace in an alerting rule, the second of its group",
            data: concat!(
                "groups:\n",
                "  - name: svc-alerting\n",
                "    rules:\n",
                "      - record: svc:up:count\n",
                "        expr: count(up)\n",
                "      - alert: ServiceDown\n",
                "        expr: up{job=\"api\"\n",
            ),
            refused_with: Some(
                "Invalid RuleGroupsNamespace data: [7:15: group \"svc-alerting\", rule 2, \
                 \"ServiceDown\": could not parse expression: 1:13: parse error: unexpected end \
                 of input inside braces]",
            ),
        },
        Case {
            name: "an unclosed bracket in a rule of the second group",
            data: concat!(
                "groups:\n",
                "  - name: first\n",
                "    rules:\n",
                "      - record: a\n",
                "        expr: up\n",
                "  - name: second\n",
                "    rules:\n",
                "      - record: svc:rate\n",
                "        expr: rate(up[5m)\n",
            ),
            refused_with: Some(
                "Invalid RuleGroupsNamespace data: [9:15: group \"second\", rule 1, \"svc:rate\": \
                 could not parse expression: 1:12: parse error: unexpected character inside \
                 brackets: ')']",
            ),
        },
        Case {
            name: "a quoted expression that is no expression at all",
            data: concat!(
                "groups:\n",
                "  - name: svc-recording\n",
                "    rules:\n",
                "      - record: svc:up\n",
                "        expr: '  '\n",
            ),
            refused_with: Some(
                "Invalid RuleGroupsNamespace data: [5:15: group \"svc-recording\", rule 1, \
                 \"svc:up\": could not parse expression: 1:1: parse error: no expression found \
                 in input]",
            ),
        },
        Case {
            name: "a rules file whose rules all parse",
            data: concat!(
                "groups:\n",
                "  - name: svc-recording\n",
                "    interval: 1m\n",
                "    rules:\n",
                "      - record: svc:up:count\n",
                "        expr: count(up)\n",
                "      - alert: ServiceDown\n",
                "        expr: up{job=\"api\"} == 0\n",
            ),
            refused_with: None,
        },
        Case {
            name: "a rules file declaring no rule",
            data: "groups:\n  - name: svc-recording\n    rules: []\n",
            refused_with: None,
        },
        Case {
            name: "a blob that is no rules file",
            data: "not a rules file",
            refused_with: None,
        },
    ]
}

/// Assert `reply` is the modelled `ValidationException` carrying `message`.
fn assert_refused(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: an unparsable rules file must be refused 400, got {reply:?}"
    );
    assert_eq!(
        reply.error_code(),
        "ValidationException",
        "case {case:?}: unexpected error code, got {reply:?}"
    );
    assert_eq!(
        text(&reply.body["message"]),
        message,
        "case {case:?}: unexpected message, got {reply:?}"
    );
}

/// `CreateRuleGroupsNamespace` judges the rules file before it creates anything: a refused
/// create leaves the workspace holding no namespace of that name, and an accepted one
/// stores the document it carried.
#[tokio::test]
async fn a_create_refuses_a_rules_file_whose_promql_does_not_parse() {
    let amp = Amp::new();
    let region = "us-west-2";
    let workspace_id = amp.active_workspace(region, "rules-data").await;

    for (index, case) in cases().into_iter().enumerate() {
        let name = format!("ns{index}");
        let created = create_namespace(
            &amp,
            region,
            &workspace_id,
            &create_body(&name, case.data.as_bytes(), &[]),
        )
        .await;
        match case.refused_with {
            Some(message) => {
                assert_refused(case.name, &created, message);
                let described = describe_namespace(&amp, region, &workspace_id, &name).await;
                assert_eq!(
                    described.status, 404,
                    "case {:?}: a refused create must store nothing, got {described:?}",
                    case.name
                );
            }
            None => {
                assert_eq!(
                    created.status, 202,
                    "case {:?}: a rules file this rule does not refuse must be accepted, \
                     got {created:?}",
                    case.name
                );
                let described = describe_namespace(&amp, region, &workspace_id, &name).await;
                assert_eq!(
                    blob(case.name, &described.body["ruleGroupsNamespace"]["data"]),
                    case.data.as_bytes().to_vec(),
                    "case {:?}: the accepted file must be the stored one, got {described:?}",
                    case.name
                );
            }
        }
    }
}

/// `PutRuleGroupsNamespace` judges the same body the same way, and a refused put writes
/// nothing: the namespace keeps the rules file, the `modifiedAt` and the `ACTIVE` status
/// the last accepted call left it with.
#[tokio::test]
async fn a_put_refuses_the_same_rules_file_and_leaves_the_namespace_alone() {
    let amp = Amp::new();
    let region = "eu-west-1";
    let workspace_id = amp.active_workspace(region, "rules-data").await;
    let name = "svc";

    let created = create_namespace(
        &amp,
        region,
        &workspace_id,
        &create_body(name, STORED_RULES, &[]),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case \"seed\": CreateRuleGroupsNamespace must answer 202, got {created:?}"
    );
    wait_for_due_transition();
    let settled = describe_namespace(&amp, region, &workspace_id, name).await;
    let modified_at = settled.body["ruleGroupsNamespace"]["modifiedAt"].clone();

    for case in cases() {
        let Some(message) = case.refused_with else {
            continue;
        };
        let refused = put_namespace(
            &amp,
            region,
            &workspace_id,
            name,
            &put_body(case.data.as_bytes()),
        )
        .await;
        assert_refused(case.name, &refused, message);

        let described = describe_namespace(&amp, region, &workspace_id, name).await;
        let namespace = &described.body["ruleGroupsNamespace"];
        assert_eq!(
            blob(case.name, &namespace["data"]),
            STORED_RULES.to_vec(),
            "case {:?}: the refused put must leave the stored rules file alone, \
             got {described:?}",
            case.name
        );
        assert_eq!(
            namespace["modifiedAt"], modified_at,
            "case {:?}: the refused put wrote nothing, so modifiedAt must stand, \
             got {described:?}",
            case.name
        );
        assert_eq!(
            text(&namespace["status"]["statusCode"]),
            NAMESPACE_STATUS_ACTIVE,
            "case {:?}: the refused put must not drive the namespace out of ACTIVE, \
             got {described:?}",
            case.name
        );
    }

    // The same namespace still takes a rules file that parses, so the refusals above are
    // about the document and not about the namespace.
    let accepted = put_namespace(
        &amp,
        region,
        &workspace_id,
        name,
        &put_body(b"groups:\n  - name: svc\n    rules:\n      - record: svc:up\n        expr: up\n"),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case \"a file that parses\": the put must be accepted, got {accepted:?}"
    );
}

/// A name the workspace already holds is refused with the sentence AWS words that conflict
/// with, carrying the namespace name the request asked for. The rows span the
/// `RuleGroupsNamespaceName` shape (`len 1..128`, pattern `[0-9A-Za-z][-.0-9A-Z_a-z]*`):
/// its shortest name, one carrying the punctuation the pattern allows, and one at the
/// length bound.
#[tokio::test]
async fn a_name_the_workspace_already_holds_states_the_sentence_aws_words_it_with() {
    let amp = Amp::new();
    let region = "ap-south-1";
    let workspace_id = amp.active_workspace(region, "duplicates").await;

    for name in ["a", "svc.rules_v1-2", &"n".repeat(128)] {
        let created = create_namespace(
            &amp,
            region,
            &workspace_id,
            &create_body(name, STORED_RULES, &[]),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {name:?}: the first create must be accepted, got {created:?}"
        );

        let conflict = create_namespace(
            &amp,
            region,
            &workspace_id,
            &create_body(name, b"groups: []\n", &[]),
        )
        .await;
        assert_eq!(
            conflict.status, 409,
            "case {name:?}: a second create of the same name must conflict, got {conflict:?}"
        );
        assert_eq!(
            conflict.error_code(),
            "ConflictException",
            "case {name:?}: unexpected error code, got {conflict:?}"
        );
        assert_eq!(
            text(&conflict.body["message"]),
            format!("A namespace with name {name} already exists in this workspace."),
            "case {name:?}: unexpected message, got {conflict:?}"
        );

        // The refusal stored nothing: the namespace still holds the file it was created
        // with.
        let described = describe_namespace(&amp, region, &workspace_id, name).await;
        assert_eq!(
            blob(name, &described.body["ruleGroupsNamespace"]["data"]),
            STORED_RULES.to_vec(),
            "case {name:?}: the refused create must leave the stored rules file alone, \
             got {described:?}"
        );
    }
}
