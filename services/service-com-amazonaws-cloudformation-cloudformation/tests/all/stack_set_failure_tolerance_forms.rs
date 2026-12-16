// SPDX-License-Identifier: CC0-1.0

//! The failure TOLERANCE a StackSet deployment's conclusion is counted against, whichever of
//! the two ways a request states it.
//!
//! RULE under test: a `CREATE`/`UPDATE` StackSet operation IS the deployment of its instances'
//! own stacks, so its terminal `StackSetOperation$Status` and its
//! `StatusDetails$FailedStackInstancesCount` ("the number of stack instances for which the
//! StackSet operation failed") are counted off what those stacks REACHED, per Region, against
//! the failure tolerance the request asked for: "FAILED: The operation exceeded the specified
//! failure tolerance … if the number of failed stacks within a Region exceeds the failure
//! tolerance, the status of the operation in the Region is set to FAILED. This in turn sets
//! the status of the operation as a whole to FAILED" (`StackSetOperation$Status`). The count
//! of failed instances is reported whether or not the tolerance absorbed them.
//!
//! The tolerance has TWO spellings, and the rule is one rule over both
//! (`StackSetOperationPreferences`, read with
//! `smithy_query(query="shape",shape="StackSetOperationPreferences")`):
//!
//! * `FailureToleranceCount` — "the number of accounts per Region this operation can fail in
//!   before CloudFormation stops the operation in that Region", `@range(min: 0)`; and
//! * `FailureTolerancePercentage` — "the percentage of accounts per Region this stack
//!   operation can fail in", `@range(min: 0, max: 100)`, where "when calculating the number of
//!   accounts based on the specified percentage, CloudFormation rounds *down* to the next
//!   whole number".
//!
//! Both document the same default — "by default, `0` is specified" — which the suite beside
//! this one (`stack_set_failed_instance_outcome.rs`) pins for the request that states neither,
//! together with the explanation a failed instance carries. What THIS suite owns is the
//! tolerance as the request SPELLS it: the rows differ along the spelling (a count, a
//! percentage), the published bounds of the percentage (0 and 100) and the rounding just
//! inside the upper one (99 of one account, which rounds down to none tolerated), and the
//! number of accounts the percentage is a percentage OF (one, two) — since a percentage is
//! read against the accounts the operation acts on in the Region, while a count is not. The
//! last test takes the percentage one past its published bound, which is no tolerance at all
//! but a malformed request.
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client sees.

use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    detailed_status, instance_status, operation_status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, member, router, xml_text, REGION};

/// Target accounts beside the emulator's own (`Account` is `@pattern("^[0-9]{12}$")`).
const ACCOUNT_A: &str = "111111111111";
const ACCOUNT_B: &str = "222222222222";

/// The logical id of the wait condition every row declares.
const GATE: &str = "Gate";

/// How long a row gives a deployment to reach its terminal status: far longer than any span
/// this emulator gives a transition, so a loaded host cannot fail a row — what each row waits
/// for is the CONDITION, a terminal status, never a length of time.
const SETTLED_DEADLINE: Duration = Duration::from_secs(120);

/// How often the loop below looks again.
const POLL_EVERY: Duration = Duration::from_millis(25);

/// A template whose create cannot complete: a wait condition nothing ever signals, whose
/// `Timeout` (in seconds) runs out after `CreateStackInstances` has answered, so every
/// instance of these rows fails and the only thing left to decide is what the tolerance makes
/// of those failures.
fn unsignalled_wait() -> String {
    json!({
        "Resources": {
            "Handle": {"Type": "AWS::CloudFormation::WaitConditionHandle"},
            GATE: {
                "Type": "AWS::CloudFormation::WaitCondition",
                "Properties": {"Handle": {"Ref": "Handle"}, "Timeout": "1"},
            },
        },
    })
    .to_string()
}

/// How a row's request spells the failure tolerance it asks for.
#[derive(Debug, Clone, Copy)]
enum Tolerance {
    /// `OperationPreferences$FailureToleranceCount`.
    Count(i32),
    /// `OperationPreferences$FailureTolerancePercentage`.
    Percentage(i32),
}

impl Tolerance {
    /// The request member that states this tolerance.
    fn member(self) -> (String, String) {
        match self {
            Self::Count(count) => member(
                "OperationPreferences.FailureToleranceCount",
                &count.to_string(),
            ),
            Self::Percentage(percentage) => member(
                "OperationPreferences.FailureTolerancePercentage",
                &percentage.to_string(),
            ),
        }
    }

    /// The tag `DescribeStackSetOperation` reports this tolerance back under, so a row can
    /// check the operation ran under the preference its request stated.
    fn reported_as(self) -> (&'static str, String) {
        match self {
            Self::Count(count) => ("FailureToleranceCount", count.to_string()),
            Self::Percentage(percentage) => {
                ("FailureTolerancePercentage", percentage.to_string())
            }
        }
    }
}

/// `CreateStackSet` from the template every row deploys.
async fn create_stack_set(router: &MultiServiceRouter, stack_set: &str) -> (u16, String) {
    call_in(
        router,
        REGION,
        "CreateStackSet",
        &[
            member("StackSetName", stack_set),
            member("TemplateBody", &unsignalled_wait()),
        ],
    )
    .await
}

/// `CreateStackInstances` over `accounts` in the request's own Region, under `tolerance`.
async fn deploy(
    router: &MultiServiceRouter,
    stack_set: &str,
    accounts: &[&str],
    tolerance: Tolerance,
) -> (u16, String) {
    let mut members = vec![
        member("StackSetName", stack_set),
        member("Regions.member.1", REGION),
        tolerance.member(),
    ];
    for (index, account) in accounts.iter().enumerate() {
        members.push(member(&format!("Accounts.member.{}", index + 1), account));
    }
    call_in(router, REGION, "CreateStackInstances", &members).await
}

/// The `DescribeStackSetOperation` body of `operation_id` once its `Status` is terminal,
/// looked for again until it is.
async fn settled_operation(
    case: &str,
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: &str,
) -> String {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        let (http_status, body) = call_in(
            router,
            REGION,
            "DescribeStackSetOperation",
            &[
                member("StackSetName", stack_set),
                member("OperationId", operation_id),
            ],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected DescribeStackSetOperation to succeed, got {http_status} \
             {body}"
        );
        if !operation_status::is_in_flight(&xml_text(&body, "Status").unwrap_or_default()) {
            return body;
        }
        last = body;
        tokio::time::sleep(POLL_EVERY).await;
    }
    panic!("case {case:?}: the deployment never left its in-flight status: {last}")
}

/// `ListStackInstances` for ONE account and this Region, so the answer carries that instance's
/// summary alone.
async fn list_instance(
    router: &MultiServiceRouter,
    stack_set: &str,
    account: &str,
) -> (u16, String) {
    call_in(
        router,
        REGION,
        "ListStackInstances",
        &[
            member("StackSetName", stack_set),
            member("StackInstanceAccount", account),
            member("StackInstanceRegion", REGION),
        ],
    )
    .await
}

/// One row: the accounts a deployment targets, the tolerance its request spells, and the
/// conclusion that tolerance gives it.
struct Row {
    case: &'static str,
    stack_set: &'static str,
    /// The accounts the deployment targets, one instance each in the request's Region — every
    /// one of which fails, since they all deploy the same unsignalled wait.
    accounts: &'static [&'static str],
    tolerance: Tolerance,
    /// The terminal `StackSetOperation$Status` the deployment reaches.
    status: &'static str,
    /// `StatusDetails$FailedStackInstancesCount`, which counts the failures whether or not the
    /// tolerance absorbed them.
    failed_count: &'static str,
}

/// The class the rule covers: the tolerance as a request can spell it, against the failures of
/// the accounts the operation acts on in the Region.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a tolerance of 0 accounts, stated as a count",
            stack_set: "tolerance-count-zero",
            accounts: &[ACCOUNT_A],
            tolerance: Tolerance::Count(0),
            status: operation_status::FAILED,
            failed_count: "1",
        },
        Row {
            case: "a tolerance of 2 accounts, stated as a count that absorbs both failures",
            stack_set: "tolerance-count-two",
            accounts: &[ACCOUNT_A, ACCOUNT_B],
            tolerance: Tolerance::Count(2),
            status: operation_status::SUCCEEDED,
            failed_count: "2",
        },
        Row {
            case: "a tolerance of 0 percent, the lower bound of the percentage",
            stack_set: "tolerance-percent-zero",
            accounts: &[ACCOUNT_A],
            tolerance: Tolerance::Percentage(0),
            status: operation_status::FAILED,
            failed_count: "1",
        },
        Row {
            case: "a tolerance of 99 percent of one account, which rounds down to none",
            stack_set: "tolerance-percent-rounds-down",
            accounts: &[ACCOUNT_A],
            tolerance: Tolerance::Percentage(99),
            status: operation_status::FAILED,
            failed_count: "1",
        },
        Row {
            case: "a tolerance of 100 percent, the upper bound of the percentage",
            stack_set: "tolerance-percent-hundred",
            accounts: &[ACCOUNT_A],
            tolerance: Tolerance::Percentage(100),
            status: operation_status::SUCCEEDED,
            failed_count: "1",
        },
        Row {
            case: "a tolerance of 50 percent of two accounts, which both fail",
            stack_set: "tolerance-percent-half-of-two",
            accounts: &[ACCOUNT_A, ACCOUNT_B],
            tolerance: Tolerance::Percentage(50),
            status: operation_status::FAILED,
            failed_count: "2",
        },
        Row {
            case: "a tolerance of 100 percent of two accounts, which both fail",
            stack_set: "tolerance-percent-all-of-two",
            accounts: &[ACCOUNT_A, ACCOUNT_B],
            tolerance: Tolerance::Percentage(100),
            status: operation_status::SUCCEEDED,
            failed_count: "2",
        },
    ]
}

#[tokio::test]
async fn a_deployment_is_concluded_against_the_tolerance_its_request_spelled() {
    for row in rows() {
        let case = row.case;
        // A fresh emulator per row, so one row's instances never decide another's outcome.
        let router = router();
        let (http_status, body) = create_stack_set(&router, row.stack_set).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {http_status} {body}"
        );
        let (http_status, body) = deploy(&router, row.stack_set, row.accounts, row.tolerance).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStackInstances to succeed, got {http_status} {body}"
        );
        let operation_id = xml_text(&body, "OperationId")
            .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"));

        let settled = settled_operation(case, &router, row.stack_set, &operation_id).await;
        // The operation ran under the preference the request stated, so the tolerance the
        // conclusion was counted against is the one the client asked for.
        let (tag, expected) = row.tolerance.reported_as();
        let reported = xml_text(&settled, tag).unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the operation to report {tag} {expected:?}, got \
             {reported:?} in {settled}"
        );
        let concluded = xml_text(&settled, "Status").unwrap_or_default();
        assert_eq!(
            concluded, row.status,
            "case {case:?}: expected the deployment to conclude {:?}, got {concluded:?} in \
             {settled}",
            row.status
        );
        let counted = xml_text(&settled, "FailedStackInstancesCount").unwrap_or_default();
        assert_eq!(
            counted, row.failed_count,
            "case {case:?}: expected FailedStackInstancesCount {:?}, got {counted:?} in \
             {settled}",
            row.failed_count
        );

        // ...and every instance reports the failure of its own stack, whether or not the
        // tolerance absorbed it: the tolerance decides the OPERATION's status, never what
        // became of an instance.
        for account in row.accounts {
            let (http_status, listed) = list_instance(&router, row.stack_set, account).await;
            assert_eq!(
                http_status, 200,
                "case {case:?}: expected ListStackInstances({account}) to succeed, got \
                 {http_status} {listed}"
            );
            let status = xml_text(&listed, "Status").unwrap_or_default();
            assert_eq!(
                status,
                instance_status::OUTDATED,
                "case {case:?}: expected instance {account} to report Status {:?}, got \
                 {status:?} in {listed}",
                instance_status::OUTDATED
            );
            let detailed = xml_text(&listed, "DetailedStatus").unwrap_or_default();
            assert_eq!(
                detailed,
                detailed_status::FAILED,
                "case {case:?}: expected instance {account} to report DetailedStatus {:?}, got \
                 {detailed:?} in {listed}",
                detailed_status::FAILED
            );
            let reason = xml_text(&listed, "StatusReason").unwrap_or_default();
            assert!(
                reason.contains(&format!("ResourceLogicalId:{GATE}")),
                "case {case:?}: expected instance {account} to explain the failure of {GATE}, \
                 got {reason:?} in {listed}"
            );
        }
    }
}

#[tokio::test]
async fn a_failure_tolerance_percentage_past_its_bound_is_refused() {
    // `FailureTolerancePercentage` is `@range(min: 0, max: 100)`, so a percentage outside it
    // states no tolerance a deployment could be held to: the request is refused rather than
    // read as some tolerance of the service's own choosing, and no deployment is started.
    for percentage in [-1, 101] {
        let case = format!("a failure tolerance of {percentage} percent");
        let router = router();
        let stack_set = "tolerance-out-of-range";
        let (http_status, body) = create_stack_set(&router, stack_set).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {http_status} {body}"
        );
        let (http_status, body) = deploy(
            &router,
            stack_set,
            &[ACCOUNT_A],
            Tolerance::Percentage(percentage),
        )
        .await;
        assert_eq!(
            http_status, 400,
            "case {case:?}: expected the request to be refused, got {http_status} {body}"
        );

        // ...and nothing was deployed for it.
        let (http_status, listed) = list_instance(&router, stack_set, ACCOUNT_A).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected ListStackInstances to succeed, got {http_status} {listed}"
        );
        assert!(
            xml_text(&listed, "Account").is_none(),
            "case {case:?}: a refused request may deploy no instance, got {listed}"
        );
    }
}
