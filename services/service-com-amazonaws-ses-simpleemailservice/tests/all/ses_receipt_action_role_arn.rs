// SPDX-License-Identifier: CC0-1.0

//! The role a receipt rule's action names, end to end over the wire.
//!
//! Every call here goes through `MultiServiceRouter::dispatch`, so each one is a
//! real awsQuery request: form-urlencoded body in, XML out, one shared engine
//! behind all of them. Nothing is seeded into the store — the rule set is made with
//! `CreateReceiptRuleSet` and every stored rule is read back through
//! `DescribeReceiptRule` — so what is asserted is the RULE the operation follows
//! over a SET of inputs rather than one recorded request:
//!
//! * a receipt action's role member names the ONE authority Amazon SES acts under
//!   for that action, so the value has to name a role IAM itself could hold: a name
//!   within IAM's 64-character maximum, under a path in IAM's published path form.
//!   A value outside those bounds is a parameter fault of the REQUEST
//!   (`InvalidParameterValue`), decided from the request alone and before anything
//!   the action's destinations hold is read, and nothing is stored for it;
//! * a value inside them is stored whole and read back unchanged.
//!
//! The rows differ along what the rule generalises over: which action carries the
//! member (`S3Action`, `ConnectAction`), how long the role's name is (one
//! character, each published bound, one past it, and a name filling most of the
//! member's own 2048-character ceiling) and whether the role sits under a path (none,
//! one segment, a path at the published bound and one past it).

use crate::harness::{call, element, emulator, error_envelope, field, Field};
use service_com_amazonaws_ses_simpleemailservice::state::MAX_IAM_ROLE_NAME;
use smithy_server_runtime::MultiServiceRouter;

/// The account every ARN below belongs to, which is the account this emulator
/// serves.
fn account() -> String {
    engine::EMULATOR_ACCOUNT_ID.to_string()
}

/// The longest PATH IAM holds an entity under, counting the delimiters a path is
/// written with: IAM publishes `pathType` as "either a forward slash (/) by itself
/// or a string that must begin and end with forward slashes", bounded at 512
/// characters.
const MAX_IAM_PATH: usize = 512;

/// The ARN of the role `path``name` of this account, written as IAM writes one.
///
/// `path` carries its own delimiters (`/` for a role at the account root), which is
/// how IAM reports a path.
fn role_arn(path: &str, name: &str) -> String {
    format!("arn:aws:iam::{}:role{path}{name}", account())
}

/// A path of exactly `characters` characters: the two delimiters and the segment
/// between them.
fn path_of(characters: usize) -> String {
    format!("/{}/", "p".repeat(characters - 2))
}

/// Which action of a receipt rule carries the role, and therefore which members the
/// request writes beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// `S3Action`, whose role is `IamRoleArn` beside the bucket it writes into.
    S3,
    /// `ConnectAction`, whose role is `IAMRoleARN` beside the instance it starts a
    /// contact in.
    Connect,
}

impl Action {
    /// The form fields one action of `role_arn` contributes to a request.
    fn fields(self, role_arn: &str) -> Vec<Field> {
        let at = |member: &str| match self {
            Self::S3 => format!("Rule.Actions.member.1.S3Action.{member}"),
            Self::Connect => format!("Rule.Actions.member.1.ConnectAction.{member}"),
        };
        match self {
            Self::S3 => vec![
                field(at("BucketName"), "inbound-mail"),
                field(at("ObjectKeyPrefix"), "inbound/"),
                field(at("IamRoleArn"), role_arn),
            ],
            Self::Connect => vec![
                field(
                    at("InstanceARN"),
                    format!(
                        "arn:aws:connect:us-east-1:{}:instance/\
                         11111111-2222-3333-4444-555555555555",
                        account()
                    ),
                ),
                field(at("IAMRoleARN"), role_arn),
            ],
        }
    }

    /// The element the stored action's role is reported in, which is the member the
    /// request carried it as.
    fn reported_member(self) -> &'static str {
        match self {
            Self::S3 => "IamRoleArn",
            Self::Connect => "IAMRoleARN",
        }
    }

    /// How Amazon SES words the refusal of this member's value: the `S3Action`'s
    /// sentence reproduces no part of the value, the `ConnectAction`'s names it.
    fn refusal(self, role_arn: &str) -> String {
        match self {
            Self::S3 => "Invalid role ARN".to_string(),
            Self::Connect => format!("Invalid Role ARN: {role_arn}"),
        }
    }
}

/// `CreateReceiptRule` placing a rule named `rule_name` in `rule_set_name`, whose
/// one action is `action` acting under `role_arn`.
async fn create_rule(
    router: &MultiServiceRouter,
    rule_set_name: &str,
    rule_name: &str,
    action: Action,
    role_arn: &str,
) -> (u16, String) {
    let mut params = vec![
        field("RuleSetName", rule_set_name),
        field("Rule.Name", rule_name),
    ];
    params.extend(action.fields(role_arn));
    call(router, "CreateReceiptRule", &params).await
}

/// The error code this query API answers a parameter it cannot act on with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The rule set every case below writes its rule into.
const RULE_SET: &str = "role-arn-rules";

/// An emulator holding that rule set, made through the operation that makes one.
async fn emulator_with_rule_set() -> MultiServiceRouter {
    let router = emulator();
    let (status, body) = call(
        &router,
        "CreateReceiptRuleSet",
        &[field("RuleSetName", RULE_SET)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup CreateReceiptRuleSet: expected 200, got {status} with {body}"
    );
    router
}

#[tokio::test]
async fn a_receipt_action_role_must_name_a_role_iam_could_hold() {
    let router = emulator_with_rule_set().await;
    // Every row's value satisfies the member's own modelled form (the `iam` vendor,
    // the `role` resource type and the role charset its `@pattern` states, inside
    // the 20..2048 characters its `@length` states), so what decides each row is
    // the reading under test rather than the boundary walk.
    let longest_name = "n".repeat(MAX_IAM_ROLE_NAME);
    let past_the_name = "n".repeat(MAX_IAM_ROLE_NAME + 1);
    let longest_path = path_of(MAX_IAM_PATH);
    let past_the_path = path_of(MAX_IAM_PATH + 1);
    // A name filling most of the member's own ceiling: inside `@length`, so the
    // boundary walk admits it, and far past any name IAM could hold.
    let name_filling_the_member = "n".repeat(1_900);
    let rows: Vec<(&str, Action, String, bool)> = vec![
        (
            "a one-character role name at the account root",
            Action::S3,
            role_arn("/", "r"),
            true,
        ),
        (
            "a role name at IAM's maximum",
            Action::S3,
            role_arn("/", &longest_name),
            true,
        ),
        (
            "a role name one character past IAM's maximum",
            Action::S3,
            role_arn("/", &past_the_name),
            false,
        ),
        (
            "a role under a one-segment path",
            Action::S3,
            role_arn("/service-role/", "Harvester"),
            true,
        ),
        (
            "a role under a path at IAM's maximum",
            Action::S3,
            role_arn(&longest_path, "Harvester"),
            true,
        ),
        (
            "a role under a path one character past IAM's maximum",
            Action::S3,
            role_arn(&past_the_path, "Harvester"),
            false,
        ),
        (
            "a role name filling most of the member's own ceiling",
            Action::S3,
            role_arn("/", &name_filling_the_member),
            false,
        ),
        (
            "the sibling action's role, inside IAM's form",
            Action::Connect,
            role_arn("/", "Contacts"),
            true,
        ),
        (
            "the sibling action's role, past IAM's name maximum",
            Action::Connect,
            role_arn("/", &past_the_name),
            false,
        ),
    ];

    for (index, (case, action, role, accepted)) in rows.iter().enumerate() {
        let rule_name = format!("rule-{index}");
        let (status, body) = create_rule(&router, RULE_SET, &rule_name, *action, role).await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body}"
            );
            // The stored rule is what proves the value was taken: the reader reports
            // the role back exactly as the request wrote it.
            let (read_status, read_body) = call(
                &router,
                "DescribeReceiptRule",
                &[
                    field("RuleSetName", RULE_SET),
                    field("RuleName", &rule_name),
                ],
            )
            .await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: expected the stored rule to be readable, got {read_status} \
                 with {read_body}"
            );
            assert_eq!(
                element(&read_body, action.reported_member()).as_deref(),
                Some(role.as_str()),
                "case {case:?}: expected the stored role {role:?}, got {read_body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        let (code, message) = error_envelope(&body);
        assert_eq!(
            (code.as_deref(), message.as_deref()),
            (
                Some(INVALID_PARAMETER_VALUE),
                Some(action.refusal(role).as_str())
            ),
            "case {case:?}: expected {INVALID_PARAMETER_VALUE} and {:?}, got {body}",
            action.refusal(role)
        );
        // A refused rule is a rule that was never stored.
        let (read_status, read_body) = call(
            &router,
            "DescribeReceiptRule",
            &[
                field("RuleSetName", RULE_SET),
                field("RuleName", &rule_name),
            ],
        )
        .await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: expected the refused rule to be absent, got {read_status} with \
             {read_body}"
        );
    }
}

#[tokio::test]
async fn an_s3_action_role_is_read_before_the_bucket_it_writes_into() {
    // The destination's own reachability is a question for the service that owns the
    // bucket; the role is a question about the REQUEST, so a request carrying both
    // faults is refused for the role and says nothing about the bucket.
    let router = emulator_with_rule_set().await;
    let role = role_arn("/", &"n".repeat(MAX_IAM_ROLE_NAME + 1));
    let params = vec![
        field("RuleSetName", RULE_SET),
        field("Rule.Name", "blames-the-role"),
        field("Rule.Enabled", "true"),
        field("Rule.Actions.member.1.S3Action.BucketName", "   "),
        field("Rule.Actions.member.1.S3Action.IamRoleArn", &role),
    ];
    let (status, body) = call(&router, "CreateReceiptRule", &params).await;
    let (code, message) = error_envelope(&body);
    assert_eq!(
        (status, code.as_deref(), message.as_deref()),
        (400, Some(INVALID_PARAMETER_VALUE), Some("Invalid role ARN")),
        "case a bad role beside a bucket that names nothing: got {status} with {body}"
    );
}
