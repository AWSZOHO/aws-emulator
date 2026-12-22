// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESOLUTION of a subscription filter's `destinationArn` against
//! the logical destinations this account holds.
//!
//! RULE: a `destinationArn` of the logical-destination form
//! (`arn:<partition>:logs:<region>:<account>:destination:<name>`) naming this account is
//! resolved against the destinations the account holds BEFORE the filter is stored — a
//! destination is created by `PutDestination` and removed by `DeleteDestination`, so one the
//! account holds nothing under does not exist, whether no put ever created it or a delete
//! removed it — and such a put is refused with `ResourceNotFoundException` carrying the
//! service's fixed missing-destination sentence, with nothing stored. Resolution comes before
//! the destination's access policy is read: only once the destination exists is the identical
//! put judged by that policy ("By default, PutDestination does not set any access policy with
//! the destination, which means a cross-account user cannot call PutSubscriptionFilter against
//! this destination", `PutDestination`), and only once the policy admits the caller is it
//! stored.
//!
//! The rows differ along what that rule generalises over: the destination NAME, in every
//! character class the model's `DestinationName` (`@length` 1..512, `^[^:*]*$`) admits and at
//! both its published bounds; how the name came to be absent (never created, or created and
//! then deleted); whether the put would create a filter or update one the group already holds;
//! and — as the other half of the rule — the destination kinds this account holds no
//! destination record for, which resolution says nothing about and which stay accepted.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so what is
//! asserted is what a client reads off the wire.

use serde_json::{json, Value};

use crate::harness::{Logs, REGION};

/// The operations these suites drive.
const PUT_FILTER: &str = "PutSubscriptionFilter";
const DESCRIBE_FILTERS: &str = "DescribeSubscriptionFilters";
const DELETE_FILTER: &str = "DeleteSubscriptionFilter";
const PUT_DESTINATION: &str = "PutDestination";
const DELETE_DESTINATION: &str = "DeleteDestination";
const PUT_POLICY: &str = "PutDestinationPolicy";
const DESCRIBE_DESTINATIONS: &str = "DescribeDestinations";
const CREATE_GROUP: &str = "CreateLogGroup";

/// The refusals this rule is answered through.
const NOT_FOUND: &str = "ResourceNotFoundException";
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The fixed sentence CloudWatch Logs answers a subscription filter whose `destinationArn`
/// names a destination that does not exist: it carries nothing from the request.
const MISSING_DESTINATION_MESSAGE: &str = "The specified destination does not exist.";

/// The IAM action registering a subscription filter is authorized as.
const SUBSCRIBE_ACTION: &str = "logs:PutSubscriptionFilter";

/// Another account than the emulator's own, so a destination of a FOREIGN account — a resource
/// this account holds no record of either way — is distinguishable from one of its own.
const OTHER_ACCOUNT: &str = "210987654321";

/// The account every ARN this emulator mints carries, which is the account whose destinations
/// this service holds.
fn own_account() -> String {
    engine::emulator_account_id().to_string()
}

/// An ARN in the emulator's OWN account.
fn own_account_arn(service: &str, resource: &str) -> String {
    format!("arn:aws:{service}:{REGION}:{}:{resource}", own_account())
}

/// An ARN in another account, of the form the owning service publishes.
fn other_account_arn(service: &str, resource: &str) -> String {
    format!("arn:aws:{service}:{REGION}:{OTHER_ACCOUNT}:{resource}")
}

/// The ARN a logical destination named `name` carries in this account — the form
/// `TagResource$resourceArn` documents for one ("The ARN format of a destination is
/// arn:aws:logs:Region:account-id:destination:destination-name").
fn destination_arn(name: &str) -> String {
    own_account_arn("logs", &format!("destination:{name}"))
}

/// The role CloudWatch Logs impersonates to reach a destination's target — a role of the
/// caller's OWN account, the only account a role can be passed from.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/CWLtoTargetRole", own_account())
}

/// The physical target a logical destination created here delivers to.
fn target_arn() -> String {
    own_account_arn("kinesis", "stream/log-events")
}

/// An access policy granting `SUBSCRIBE_ACTION` on `destination` to another account, which is
/// what `PutDestinationPolicy` attaches: "a destination controls what is written to it".
fn access_policy(destination: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowCrossAccountSubscription",
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{OTHER_ACCOUNT}:root")},
            "Action": SUBSCRIBE_ACTION,
            "Resource": destination,
        }],
    })
    .to_string()
}

/// The sentence AWS refuses an unauthorized call with: the caller's account, the action it
/// asked for and the resource it asked for.
fn not_authorized_message(resource_arn: &str) -> String {
    format!(
        "User with accountId: {} is not authorized to perform: {SUBSCRIBE_ACTION} on \
         resource: {resource_arn}",
        own_account()
    )
}

/// A log group, created.
async fn create_group(logs: &Logs, group: &str) {
    logs.ok(CREATE_GROUP, &json!({"logGroupName": group})).await;
}

/// One logical destination, created over a Kinesis stream of this account. Answers the ARN the
/// service reports for it, which is how a client learns one.
async fn create_destination(logs: &Logs, name: &str) -> String {
    let created = logs
        .ok(
            PUT_DESTINATION,
            &json!({
                "destinationName": name,
                "targetArn": target_arn(),
                "roleArn": role_arn(),
            }),
        )
        .await;
    created
        .get("destination")
        .and_then(|destination| destination.get("arn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{PUT_DESTINATION} reports the destination's arn, got {created}"))
        .to_string()
}

/// Whether the service reports a destination under `name`.
async fn destination_is_reported(logs: &Logs, name: &str) -> bool {
    let body = json!({"DestinationNamePrefix": name});
    let page = logs.ok(DESCRIBE_DESTINATIONS, &body).await;
    page.get("destinations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{DESCRIBE_DESTINATIONS} {body}: reports destinations, got {page}"))
        .iter()
        .any(|destination| destination.get("destinationName") == Some(&json!(name)))
}

/// One `PutSubscriptionFilter` body; `role` is left out of the request when it is `None`.
fn put_filter_body(group: &str, filter: &str, destination: &str, role: Option<String>) -> Value {
    let mut body = json!({
        "logGroupName": group,
        "filterName": filter,
        "filterPattern": "",
        "destinationArn": destination,
    });
    if let Some(role) = role {
        body["roleArn"] = json!(role);
    }
    body
}

/// The filters one log group holds, as the service reports them.
async fn filters_of(logs: &Logs, group: &str) -> Vec<Value> {
    let body = json!({"logGroupName": group});
    let page = logs.ok(DESCRIBE_FILTERS, &body).await;
    page.get("subscriptionFilters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("{DESCRIBE_FILTERS} {body}: reports subscriptionFilters, got {page}")
        })
        .clone()
}

/// The one filter a group holds under `filter`, or `None` when it holds none under that name.
async fn filter_of(logs: &Logs, group: &str, filter: &str) -> Option<Value> {
    filters_of(logs, group)
        .await
        .into_iter()
        .find(|held| held.get("filterName") == Some(&json!(filter)))
}

/// Names satisfying `DestinationName` (`@length` 1..512, `^[^:*]*$`) the account holds no
/// destination under, spanning the character classes the pattern admits and both published
/// bounds. `held` is a name the account DOES hold, so the rows derived from it show a
/// destination is identified by its whole name.
fn absent_names(held: &str) -> Vec<(&'static str, String)> {
    vec![
        ("a plain name never created", "absent-destination".to_string()),
        (
            "a name carrying separators and punctuation",
            "team/one.dest-2_final+x".to_string(),
        ),
        ("a name outside ASCII", "存在しない-送信先".to_string()),
        ("a name carrying a space", "no such destination".to_string()),
        ("a digits-only name", "20140328".to_string()),
        // Both published bounds of `DestinationName`.
        ("the shortest name the model admits", "x".to_string()),
        ("the longest name the model admits", "q".repeat(512)),
        // Neither a prefix of a held name nor a held name in another case names it.
        ("a prefix of a held name", held[..held.len() / 2].to_string()),
        ("a held name in another case", held.to_uppercase()),
    ]
}

/// A put whose `destinationArn` names a logical destination of this account that was never
/// created is refused for the destination not existing, whatever the name, and stores nothing.
#[tokio::test]
async fn a_filter_naming_a_destination_that_does_not_exist_is_refused() {
    let logs = Logs::new();
    let group = "resolution-group";
    create_group(&logs, group).await;

    // A destination the account DOES hold, so every row below is refused for naming no
    // destination rather than because the account holds none at all.
    let held = "held-destination";
    create_destination(&logs, held).await;

    for (case, name) in absent_names(held) {
        let arn = destination_arn(&name);
        let (code, message) = logs
            .refusal(PUT_FILTER, &put_filter_body(group, "to-destination", &arn, None))
            .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (NOT_FOUND, MISSING_DESTINATION_MESSAGE),
            "case {case:?}: expected ({NOT_FOUND}, {MISSING_DESTINATION_MESSAGE:?}), \
             got ({code}, {message:?})"
        );
        let held_filters = filters_of(&logs, group).await;
        assert_eq!(
            held_filters,
            Vec::<Value>::new(),
            "case {case:?}: a refused put stores nothing, got {held_filters:?}"
        );
    }
}

/// The ordering the rule states, walked per destination: the put is refused for the
/// destination not existing, then — once it exists but carries no access policy — as
/// unauthorized, then accepted once the policy admits the caller; a delete puts it back to the
/// first refusal, and re-creating the destination walks the same ladder again.
#[tokio::test]
async fn resolution_comes_before_the_access_policy_and_follows_the_destination() {
    let logs = Logs::new();
    let group = "ladder-group";
    create_group(&logs, group).await;

    // Several destinations, differing in name class: the ladder holds per destination, not
    // for one name.
    let names = [
        ("a plain name", "ladder-destination".to_string()),
        ("a name carrying separators", "team/two.dest_final".to_string()),
        ("a name outside ASCII", "送信先-2".to_string()),
        ("the longest name the model admits", "z".repeat(512)),
    ];

    for (index, (case, name)) in names.iter().enumerate() {
        let filter = format!("to-destination-{index}");
        let arn = destination_arn(name);
        let body = put_filter_body(group, &filter, &arn, None);

        // Before the destination exists: refused for the destination, nothing stored.
        let (code, message) = logs.refusal(PUT_FILTER, &body).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (NOT_FOUND, MISSING_DESTINATION_MESSAGE),
            "case {case:?} before it is created: expected ({NOT_FOUND}, \
             {MISSING_DESTINATION_MESSAGE:?}), got ({code}, {message:?})"
        );
        let stored = filter_of(&logs, group, &filter).await;
        assert!(
            stored.is_none(),
            "case {case:?} before it is created: nothing is stored, got {stored:?}"
        );

        // Created, with no access policy: the destination now exists, so the identical put is
        // judged by the policy instead — and a destination carrying none authorizes nobody.
        let created_arn = create_destination(&logs, name).await;
        assert_eq!(
            created_arn, arn,
            "case {case:?}: the destination reports the ARN the filter names, got {created_arn}"
        );
        let (code, message) = logs.refusal(PUT_FILTER, &body).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, not_authorized_message(&arn).as_str()),
            "case {case:?} with no access policy: expected ({ACCESS_DENIED}, {:?}), \
             got ({code}, {message:?})",
            not_authorized_message(&arn)
        );

        // With a policy attached, the identical put is accepted and reads back with the
        // destination it names.
        logs.ok(
            PUT_POLICY,
            &json!({"destinationName": name, "accessPolicy": access_policy(&arn)}),
        )
        .await;
        logs.ok(PUT_FILTER, &body).await;
        let stored = filter_of(&logs, group, &filter)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the accepted put attaches the filter"));
        assert_eq!(
            stored.get("destinationArn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: the filter reports the destination it was pointed at, got {stored}"
        );

        // Deleted: the ARN resolves to nothing again, so the identical put — which would now
        // UPDATE the filter the group holds — is refused for the destination and leaves that
        // stored filter exactly as it was.
        logs.ok(DELETE_DESTINATION, &json!({"destinationName": name}))
            .await;
        assert!(
            !destination_is_reported(&logs, name).await,
            "case {case:?}: the deleted destination is no longer reported"
        );
        let (code, message) = logs.refusal(PUT_FILTER, &body).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (NOT_FOUND, MISSING_DESTINATION_MESSAGE),
            "case {case:?} once deleted: expected ({NOT_FOUND}, \
             {MISSING_DESTINATION_MESSAGE:?}), got ({code}, {message:?})"
        );
        let after = filter_of(&logs, group, &filter).await;
        assert_eq!(
            after,
            Some(stored.clone()),
            "case {case:?} once deleted: a refused update changes nothing, got {after:?}"
        );

        // Created again under the same name: the ladder starts over — unauthorized until a
        // policy is attached, accepted after.
        create_destination(&logs, name).await;
        let (code, message) = logs.refusal(PUT_FILTER, &body).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, not_authorized_message(&arn).as_str()),
            "case {case:?} re-created without a policy: expected ({ACCESS_DENIED}, {:?}), \
             got ({code}, {message:?})",
            not_authorized_message(&arn)
        );
        logs.ok(
            PUT_POLICY,
            &json!({"destinationName": name, "accessPolicy": access_policy(&arn)}),
        )
        .await;
        logs.ok(PUT_FILTER, &body).await;
        assert!(
            filter_of(&logs, group, &filter).await.is_some(),
            "case {case:?} re-created with a policy: the identical put is accepted"
        );
        logs.ok(
            DELETE_FILTER,
            &json!({"logGroupName": group, "filterName": filter}),
        )
        .await;
    }
}

/// The other half of the rule: resolution is about the logical destinations THIS account
/// holds, so a `destinationArn` naming anything else — a physical resource of another service,
/// or a logical destination of another account, which this account holds no record of either
/// way — is not refused by it.
#[tokio::test]
async fn a_destination_this_account_holds_no_record_of_is_not_resolved() {
    let logs = Logs::new();
    let group = "unresolved-group";
    create_group(&logs, group).await;
    let role = role_arn();

    // (case, destinationArn, roleArn) — the two streaming vendors are delivered to under the
    // role the put names; the other kinds carry their own authorization.
    let rows: Vec<(&str, String, Option<String>)> = vec![
        (
            "a Kinesis stream of this account",
            own_account_arn("kinesis", "stream/log-events"),
            Some(role.clone()),
        ),
        (
            "a Firehose delivery stream of this account",
            own_account_arn("firehose", "deliverystream/log-events"),
            Some(role.clone()),
        ),
        (
            "a Lambda function of this account",
            own_account_arn("lambda", "function:log-consumer"),
            None,
        ),
        (
            "a logical destination of another account",
            other_account_arn("logs", "destination:cross-account-destination"),
            None,
        ),
        (
            "a logical destination of another account whose name carries separators",
            other_account_arn("logs", "destination:team/three.dest_final"),
            None,
        ),
    ];

    for (index, (case, destination, role)) in rows.iter().enumerate() {
        let filter = format!("unresolved-{index}");
        logs.ok(
            PUT_FILTER,
            &put_filter_body(group, &filter, destination, role.clone()),
        )
        .await;
        let stored = filter_of(&logs, group, &filter)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the put is accepted and the filter held"));
        assert_eq!(
            stored.get("destinationArn").and_then(Value::as_str),
            Some(destination.as_str()),
            "case {case:?}: the filter reports the destination it names, got {stored}"
        );
        logs.ok(
            DELETE_FILTER,
            &json!({"logGroupName": group, "filterName": filter}),
        )
        .await;
    }
}
