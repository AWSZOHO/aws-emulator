// SPDX-License-Identifier: CC0-1.0

//! A change to a CodeCommit APPROVAL RULE TEMPLATE reaches an EventBridge rule's Amazon SQS
//! target on the emulator a client STARTS: the built binary, on its own port, with request
//! authentication on, reached over TLS with SigV4-signed calls.
//!
//! The RULE under test: **every call CodeCommit ACCEPTS that changes an approval rule template
//! — minting it, changing it, and each change to which repositories hold it — publishes exactly
//! one envelope onto the account's DEFAULT EventBridge bus as `source` `aws.codecommit` /
//! `detail-type` `CodeCommit Approval Rule Template Change`, carrying the change in
//! `detail.event`, the template as a later read of it reports the template, the identity whose
//! call made the change, and the repositories the change REACHED as `detail.repositories`
//! mapping each repository's name to its id and as `resources` listing their ARNs; a call the
//! service refuses changes nothing, so it publishes nothing.**
//!
//! [`crate::codecommit_approval_rule_template_change_reaches_a_rule_queue`] pins that rule over
//! a router assembled inside the test process, with authentication off, on a runtime the test
//! chose. The emulator a client RUNS is a different configuration of the same code: the
//! publication CodeCommit makes is signed with the credentials that process vends, EventBridge's
//! delivery to the queue is authorized by the queue's own resource policy, and both happen on the
//! binary's own multi-thread runtime, where the change's publication is handed to a task of its
//! own. This suite is the one that pins the chain THERE — the sibling of
//! [`crate::codecommit_repository_state_change_on_a_started_emulator`], which pins the same for a
//! repository's reference writes — so a template change that is published in-process and not on
//! the started emulator is a failure a test reports rather than one only a client sees.
//!
//! The wiring is the one a consumer of these events writes: a rule whose pattern lists two
//! `source` values — this service's and a probe source of the consumer's own — and narrows the
//! delivery with a content-based `prefix` filter nested under `detail`, and a queue whose grant
//! to `events.amazonaws.com` is CONDITIONED `ArnEquals` on the invoking rule's own ARN. So a
//! delivery here depends on the pattern matching and on the scoped grant admitting the send,
//! not on a rule that matches everything or a queue that accepts every sender.
//!
//! The legs differ along exactly what the rule generalises over: WHICH change was made and by
//! which operation, how many repositories it reached (none, or the one the call named), and
//! whether the call was accepted at all — the refused leg's silence being read off the probe the
//! consumer publishes from its own source after the refusal, which the queue then hands over as
//! its one envelope.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::codecommit_approval_rule_template_change_reaches_a_rule_queue::{
    assert_date, document, whole_seconds,
};
use crate::query_wire::element;

/// What the envelope says about itself, spelled out here rather than imported from the service
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.codecommit";
const TEMPLATE_CHANGE: &str = "CodeCommit Approval Rule Template Change";

/// The `detail.event` of each change this suite drives.
const TEMPLATE_CREATED: &str = "approvalRuleTemplateCreated";
const TEMPLATE_UPDATED: &str = "approvalRuleTemplateUpdated";
const ASSOCIATED: &str = "associateApprovalRuleTemplateWithRepository";
const DISASSOCIATED: &str = "disassociateApprovalRuleTemplateFromRepository";

/// A source of the consumer's OWN, which the same rule also names: a custom source is matched
/// exactly as this service's is, so a rule carrying both is live for both.
const PROBE_SOURCE: &str = "com.example.review-gates";

/// The service principal EventBridge delivers to a queue target as, which is what that queue's
/// own resource policy has to allow.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The repository, the queue, the rule and the template-name stem of this run.
const REPOSITORY: &str = "started-emulator-template-events";
const QUEUE: &str = "started-emulator-codecommit-templates";
const RULE: &str = "started-emulator-codecommit-templates";
const STEM: &str = "review-gate";

/// The repository name no call of this run creates, which the refused leg names.
const ABSENT_REPOSITORY: &str = "started-emulator-absent-repository";

/// What an association naming a repository that does not exist is refused with: the modelled
/// client error, whose message is the requested name, then `" for "`, then the account the
/// lookup ran in.
const REPOSITORY_MISSING: &str = "RepositoryDoesNotExistException";

/// The instant no delivered envelope names: an envelope whose `time` opens with this is one
/// whose publication instant was lost rather than carried.
const EPOCH_YEAR: &str = "1970";

/// How long a leg looks for the envelope of its own change before giving up, how often it looks
/// again inside that, and the long poll each look makes.
///
/// Generous on purpose: the deadline bounds a loop that ends as soon as the envelope is on the
/// queue, so a fast machine never waits for it and a machine running the whole workspace's tests
/// at once is not failed by it. Nothing here reads the clock or asserts how long a delivery took.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(200);
const LONG_POLL_SECONDS: u32 = 5;

/// One `X-Amz-Target` RPC call over the started emulator's signed-call plumbing, with whatever
/// status it answered.
fn rpc(
    emulator: &Started,
    signing_name: &str,
    target: &str,
    content_type: &str,
    body: &Value,
) -> (u16, Value) {
    let (status, text) = emulator.rpc(signing_name, target, content_type, body);
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The same call, which must answer 200.
fn ok(
    emulator: &Started,
    case: &str,
    signing_name: &str,
    target: &str,
    content_type: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = rpc(emulator, signing_name, target, content_type, body);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {target}, got {status} with {parsed}; the \
         log:\n{}",
        emulator.log()
    );
    parsed
}

/// One CodeCommit call, with whatever status it answered.
fn codecommit_answered(
    emulator: &Started,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(
        emulator,
        "codecommit",
        &format!("CodeCommit_20150413.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// One CodeCommit call that must answer 200.
fn codecommit(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    ok(
        emulator,
        case,
        "codecommit",
        &format!("CodeCommit_20150413.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// One EventBridge call that must answer 200.
fn events(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    ok(
        emulator,
        case,
        "events",
        &format!("AWSEvents.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// One Amazon SQS call that must answer 200.
fn sqs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    ok(
        emulator,
        case,
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    )
}

/// Every envelope the queue at `url` hands over to ONE long poll, deleting what it hands over so
/// a later look reads only what arrived since.
fn drain(emulator: &Started, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        emulator,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": LONG_POLL_SECONDS,
        }),
    );
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::with_capacity(messages.len());
    for message in &messages {
        let body = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
            panic!("case {case:?}: the body is not an event envelope ({error}): {body}")
        }));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                emulator,
                case,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            );
        }
    }
    envelopes
}

/// Look again until ONE envelope has arrived on the queue at `url`, failing the case at the
/// deadline — and failing it too when a look hands over more than one, since a change publishes
/// exactly one event and every envelope a look hands over is deleted: a second one in the same
/// batch is a publication this leg would otherwise discard unexamined.
fn delivered_one(emulator: &Started, case: &str, url: &str) -> Value {
    let giving_up_at = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let envelopes = drain(emulator, case, url);
        assert!(
            envelopes.len() <= 1,
            "case {case:?}: expected one envelope on {url:?}, got {}: {envelopes:?}",
            envelopes.len()
        );
        if let Some(envelope) = envelopes.into_iter().next() {
            return envelope;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the envelope of this change on {url:?} within \
             {DELIVERY_DEADLINE:?}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The template as a READ of it reports it: what every `detail` member about the template is
/// asserted against, so the event cannot report a template the API does not.
struct Reported {
    template_id: String,
    content_sha256: String,
    creation_date: i64,
    last_modified_date: i64,
    last_modified_user: String,
}

/// `GetApprovalRuleTemplate` for `name`, as [`Reported`].
fn reported(emulator: &Started, case: &str, name: &str) -> Reported {
    let read = codecommit(
        emulator,
        case,
        "GetApprovalRuleTemplate",
        &json!({ "approvalRuleTemplateName": name }),
    );
    let template = &read["approvalRuleTemplate"];
    let text = |member: &str| {
        template[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no approvalRuleTemplate.{member} in {read}"))
            .to_string()
    };
    let instant = |member: &str| {
        whole_seconds(
            template[member]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: no approvalRuleTemplate.{member} in {read}")),
        )
    };
    Reported {
        template_id: text("approvalRuleTemplateId"),
        content_sha256: text("ruleContentSha256"),
        creation_date: instant("creationDate"),
        last_modified_date: instant("lastModifiedDate"),
        last_modified_user: text("lastModifiedUser"),
    }
}

/// One leg of the sequence: the call it makes and what the queue must hand over for it.
struct Leg {
    case: &'static str,
    operation: &'static str,
    /// The request body, which names only this run's own resources.
    body: Value,
    /// The `detail.event` the change publishes, or `None` for a call the service REFUSES —
    /// which changes nothing and so publishes nothing.
    event: Option<&'static str>,
    /// Whether the change reached the repository this run created, which is what
    /// `detail.repositories` and `resources` report.
    reaches_repository: bool,
}

/// The repository a change REACHED, as `CreateRepository` reported it: the name and the id
/// `detail.repositories` maps, and the ARN `resources` names.
struct Reached<'a> {
    name: &'a str,
    repository_id: &'a str,
    arn: &'a str,
}

/// What one envelope must say, read off this run's own calls.
struct Published<'a> {
    event: &'a str,
    template: &'a str,
    reported: &'a Reported,
    account: &'a str,
    caller_arn: &'a str,
    /// The repository the change reached, or `None` for a change that reached none.
    repository: Option<Reached<'a>>,
}

/// Assert the envelope's own members and every `detail` member this suite reads.
fn assert_envelope(case: &str, envelope: &Value, published: &Published<'_>) {
    for (member, expected) in [
        ("source", EVENT_SOURCE),
        ("detail-type", TEMPLATE_CHANGE),
        ("region", REGION),
        ("account", published.account),
    ] {
        assert_eq!(
            envelope[member].as_str(),
            Some(expected),
            "case {case:?}: {member} must be {expected:?}, got {envelope}"
        );
    }
    assert!(
        envelope["id"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: the envelope must carry the id the bus minted, got {envelope}"
    );
    let time = envelope["time"].as_str().unwrap_or_default();
    assert!(
        !time.is_empty() && !time.starts_with(EPOCH_YEAR),
        "case {case:?}: time must be the instant of the change, got {time:?} in {envelope}"
    );
    let (resources, repositories) = match &published.repository {
        Some(reached) => (
            json!([reached.arn]),
            json!({ reached.name.to_string(): reached.repository_id }),
        ),
        None => (json!([]), json!({})),
    };
    assert_eq!(
        envelope["resources"], resources,
        "case {case:?}: resources must name the repositories the change reached, got {envelope}"
    );
    let detail = &envelope["detail"];
    for (member, expected) in [
        ("event", published.event),
        ("approvalRuleTemplateName", published.template),
        ("approvalRuleTemplateId", &published.reported.template_id),
        (
            "approvalRuleTemplateContentSha256",
            &published.reported.content_sha256,
        ),
        ("callerUserArn", published.caller_arn),
    ] {
        assert_eq!(
            detail[member].as_str(),
            Some(expected),
            "case {case:?}: detail.{member} must be {expected:?}, got {envelope}"
        );
    }
    // The identity the event names is the one the read of the template names as the maker of its
    // most recent change, so the two faces cannot disagree about who changed it.
    assert_eq!(
        detail["callerUserArn"].as_str(),
        Some(published.reported.last_modified_user.as_str()),
        "case {case:?}: detail.callerUserArn must be the template's lastModifiedUser, got \
         {envelope}"
    );
    assert_eq!(
        detail["repositories"], repositories,
        "case {case:?}: detail.repositories must map each reached repository to its id, got \
         {envelope}"
    );
    assert_date(
        case,
        envelope,
        "creationDate",
        published.reported.creation_date,
    );
    assert_date(
        case,
        envelope,
        "lastModifiedDate",
        published.reported.last_modified_date,
    );
}

/// RULE: on the emulator a client starts, under the wiring a consumer of these events writes —
/// a rule naming this service's source beside a probe source of the consumer's own and narrowing
/// the delivery with a nested `prefix` filter, and a queue granting `events.amazonaws.com` the
/// send only for that rule — every accepted change to an approval rule template is published as
/// exactly one envelope carrying the change, the template as a later read reports it, the
/// identity that made it and the repositories it reached, while the association naming a
/// repository that does not exist is refused and publishes nothing.
#[test]
fn template_changes_reach_their_rules_queue_on_the_emulator_a_client_starts() {
    let setup = "the wiring a consumer of these events writes";
    let emulator = Started::start();

    let created = codecommit(
        &emulator,
        setup,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    );
    let repository_arn = created["repositoryMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: no repositoryMetadata.Arn in {created}"))
        .to_string();
    let repository_id = created["repositoryMetadata"]["repositoryId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {setup:?}: no repositoryMetadata.repositoryId in {created}")
        })
        .to_string();

    let queue = sqs(
        &emulator,
        setup,
        "CreateQueue",
        &json!({ "QueueName": QUEUE }),
    );
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: no QueueUrl in {queue}"))
        .to_string();
    let attributes = sqs(
        &emulator,
        setup,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &queue_url, "AttributeNames": ["QueueArn"] }),
    );
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: no QueueArn in {attributes}"))
        .to_string();

    let rule = events(
        &emulator,
        setup,
        "PutRule",
        &json!({
            "Name": RULE,
            "State": "ENABLED",
            "EventPattern": json!({
                "source": [EVENT_SOURCE, PROBE_SOURCE],
                "detail-type": [TEMPLATE_CHANGE],
                "detail": { "approvalRuleTemplateName": [{ "prefix": STEM }] },
            })
            .to_string(),
        }),
    );
    let rule_arn = rule["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: no RuleArn in {rule}"))
        .to_string();

    // EventBridge delivers as its own service principal, so the queue's resource-based policy is
    // what lets the target through — granted here to the invoking rule alone.
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": &rule_arn } },
        }],
    })
    .to_string();
    sqs(
        &emulator,
        setup,
        "SetQueueAttributes",
        &json!({ "QueueUrl": &queue_url, "Attributes": { "Policy": policy } }),
    );
    let targets = events(
        &emulator,
        setup,
        "PutTargets",
        &json!({
            "Rule": RULE,
            "Targets": [{ "Id": "sqs-target", "Arn": &queue_arn }],
        }),
    );
    assert_eq!(
        targets["FailedEntryCount"],
        json!(0),
        "case {setup:?}: PutTargets reported a failed entry: {targets}"
    );

    // The identity the events must name as the one whose call made the change, and the account
    // the envelope must name as the one it was published in.
    let (status, identity) = emulator.form_call("sts", "2011-06-15", "GetCallerIdentity", &[]);
    assert_eq!(
        status, 200,
        "case {setup:?}: expected HTTP 200 from STS GetCallerIdentity, got {status} with \
         {identity}"
    );
    let caller_arn = element(&identity, "Arn");
    let account = element(&identity, "Account");

    let template = format!("{STEM}-two-reviewers");
    let legs = [
        Leg {
            case: "the template is minted, holding no repository yet",
            operation: "CreateApprovalRuleTemplate",
            body: json!({
                "approvalRuleTemplateName": &template,
                "approvalRuleTemplateContent": document(2, &["refs/heads/release"]),
            }),
            event: Some(TEMPLATE_CREATED),
            reaches_repository: false,
        },
        Leg {
            case: "an association naming a repository that does not exist",
            operation: "AssociateApprovalRuleTemplateWithRepository",
            body: json!({
                "approvalRuleTemplateName": &template,
                "repositoryName": ABSENT_REPOSITORY,
            }),
            event: None,
            reaches_repository: false,
        },
        Leg {
            case: "the template is associated with the repository",
            operation: "AssociateApprovalRuleTemplateWithRepository",
            body: json!({
                "approvalRuleTemplateName": &template,
                "repositoryName": REPOSITORY,
            }),
            event: Some(ASSOCIATED),
            reaches_repository: true,
        },
        Leg {
            case: "the template is changed while that repository holds it",
            operation: "UpdateApprovalRuleTemplateDescription",
            body: json!({
                "approvalRuleTemplateName": &template,
                "approvalRuleTemplateDescription": "two reviewers on every release branch",
            }),
            event: Some(TEMPLATE_UPDATED),
            reaches_repository: true,
        },
        Leg {
            case: "the template is disassociated from the repository",
            operation: "DisassociateApprovalRuleTemplateFromRepository",
            body: json!({
                "approvalRuleTemplateName": &template,
                "repositoryName": REPOSITORY,
            }),
            // The repository the template LEAVES is the one the change reached, so the
            // disassociation names it exactly as the association did: a consumer rebuilding the
            // name-to-id mapping reads the repository out of both halves.
            event: Some(DISASSOCIATED),
            reaches_repository: true,
        },
    ];

    for leg in &legs {
        let Leg {
            case,
            operation,
            body,
            event,
            reaches_repository,
        } = leg;
        let Some(event) = event else {
            // A refused call: it is answered with its modelled code and the sentence that class
            // carries, and it publishes nothing — which the probe published after it, and handed
            // over as the queue's ONE envelope, is what establishes.
            let (status, refused) = codecommit_answered(&emulator, operation, body);
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 from {operation}, got {status} with {refused}; \
                 the log:\n{}",
                emulator.log()
            );
            let code = refused["__type"].as_str().unwrap_or_default();
            assert!(
                code.ends_with(REPOSITORY_MISSING),
                "case {case:?}: expected {REPOSITORY_MISSING}, got {code:?} in {refused}"
            );
            assert_eq!(
                refused["message"].as_str(),
                Some(format!("{ABSENT_REPOSITORY} for {account}").as_str()),
                "case {case:?}: expected the refusal to name the repository and the account, got \
                 {refused}"
            );
            // The probe is published AFTER the refusal, through the public API and from the
            // consumer's OWN source — which the same rule names beside this service's — so its
            // delivery is what establishes both that the rule is live for either source and that
            // the refused call's own event would have been on the queue by now had one been
            // published.
            let liveness = format!("{STEM}-liveness");
            let probe = events(
                &emulator,
                case,
                "PutEvents",
                &json!({
                    "Entries": [{
                        "Source": PROBE_SOURCE,
                        "DetailType": TEMPLATE_CHANGE,
                        "Detail": json!({ "approvalRuleTemplateName": &liveness }).to_string(),
                    }],
                }),
            );
            assert_eq!(
                probe["FailedEntryCount"],
                json!(0),
                "case {case:?}: the probe entry must be accepted for publication, got {probe}"
            );
            let envelope = delivered_one(&emulator, case, &queue_url);
            assert_eq!(
                envelope["source"].as_str(),
                Some(PROBE_SOURCE),
                "case {case:?}: the refused association publishes nothing, so the probe published \
                 after it must be the one envelope the queue hands over, got {envelope}"
            );
            assert_eq!(
                envelope["detail"]["approvalRuleTemplateName"].as_str(),
                Some(liveness.as_str()),
                "case {case:?}: expected the probe's own detail, got {envelope}"
            );
            continue;
        };
        codecommit(&emulator, case, operation, body);
        let reported = reported(&emulator, case, &template);
        let envelope = delivered_one(&emulator, case, &queue_url);
        assert_envelope(
            case,
            &envelope,
            &Published {
                event,
                template: &template,
                reported: &reported,
                account: &account,
                caller_arn: &caller_arn,
                repository: reaches_repository.then_some(Reached {
                    name: REPOSITORY,
                    repository_id: &repository_id,
                    arn: &repository_arn,
                }),
            },
        );
    }
}
