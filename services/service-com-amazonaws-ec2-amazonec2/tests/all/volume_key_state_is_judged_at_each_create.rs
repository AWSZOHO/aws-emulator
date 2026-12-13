// SPDX-License-Identifier: CC0-1.0

//! What a client watching EBS volume notifications is told when ONE encryption key serves some
//! creates and refuses others, end to end over the wire.
//!
//! THE RULE: whether a volume's encryption key will produce that volume's data key is decided
//! at the instant of EACH create, so the outcome published for a create follows the key's state
//! AT THAT CREATE and nothing it was in before: a create the key refuses is published
//! `createVolume` / `failed` with the sentence the refusing service stated, naming in the
//! envelope's `resources` the volume AND that key, and the volume the call answered with is
//! then taken back as the SAME call's `deleteVolume` / `deleted` outcome under the create's own
//! `request-id`, after which `DescribeVolumes` refuses that volume id for good; a create the
//! same key then serves is published `available` with no cause, names the volume alone, and
//! reads back encrypted under that key.
//!
//! So a client that repairs a key and creates the volume again is told the second create
//! succeeded — and the first volume stays gone, rather than being resurrected by the repair.
//!
//! The rows span the ORDER the key's state moves in, which is what this half of the rule
//! generalises over: a key disabled and then enabled, a key that served and is then disabled,
//! and a key scheduled for deletion and then restored — each key reused across its own creates,
//! so no outcome can be explained by the key alone, and each create naming the key by the ARN
//! KMS reports for it rather than by its id.
//!
//! [`crate::volume_create_notifications`] pins the one-envelope-per-create half of the rule and
//! [`crate::volume_create_failure_withdrawal`] the failure-and-withdrawal half, one key state at
//! a time; the wiring, the queue and the event helpers are theirs, so AWS KMS, EventBridge and
//! Amazon SQS are mounted beside Amazon EC2 on one engine, every key is minted and moved through
//! KMS's own API, and every event is read off the queue a real rule on the real default bus
//! delivered it to.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::volume_create_notifications::{
    create_volume, delivered_for, emulator, key, kms_ok, only_event, p, watched_queue, AVAILABLE,
    CREATE_VOLUME_EVENT, DELETED, DELETE_VOLUME_EVENT, FAILED, REGION,
};

/// The error code `DescribeVolumes` answers for an id the account holds no volume for —
/// spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make this suite pass.
const VOLUME_NOT_FOUND: &str = "InvalidVolume.NotFound";

/// The key states KMS reports for the keys these rows use, as its own model names them
/// (`smithy_query(query="shape",shape="KeyState")` against the KMS model): what `DisableKey`,
/// `EnableKey` and `ScheduleKeyDeletion` leave a key in.
const KEY_STATE_ENABLED: &str = "Enabled";
const KEY_STATE_DISABLED: &str = "Disabled";
const KEY_STATE_PENDING_DELETION: &str = "PendingDeletion";

/// The waiting period a deletion here is scheduled with: the shortest the model allows
/// (`PendingWindowInDays`, range 7..30,
/// `smithy_query(query="operation",operation="ScheduleKeyDeletion")`), so nothing about these
/// rows depends on the default.
const PENDING_WINDOW_DAYS: i32 = 7;

/// One create made against ONE key, after the KMS calls that move that key into the state the
/// create is judged against.
struct Step {
    case: &'static str,
    /// The operations KMS is asked to perform on the key before the create, in order.
    moves: &'static [&'static str],
    /// The `KeyState` KMS must report for the key once those moves are made — the state this
    /// step's create is therefore judged against.
    key_state: &'static str,
    /// The text the published outcome's `cause` carries AFTER the key's ARN when the key
    /// refuses the volume's data key, and `None` for a key that serves, whose outcome carries
    /// no cause at all.
    refusal: Option<&'static str>,
}

impl Step {
    /// Whether this step's key refuses the volume's data key, and so whether the create's
    /// outcome is `failed` and the volume it answered with is taken back.
    fn refused(&self) -> bool {
        self.refusal.is_some()
    }
}

/// Several creates against ONE key, whose state moves between them.
struct Sequence {
    case: &'static str,
    steps: &'static [Step],
}

/// The KMS request that performs `operation` on `key_id`: scheduling a deletion names the
/// waiting period it is scheduled with, and every other move names the key alone.
fn move_body(operation: &str, key_id: &str) -> Value {
    if operation == "ScheduleKeyDeletion" {
        json!({ "KeyId": key_id, "PendingWindowInDays": PENDING_WINDOW_DAYS })
    } else {
        json!({ "KeyId": key_id })
    }
}

/// What `DescribeVolumes` answers about the volume `volume_id`: the status and the body.
async fn described(router: &MultiServiceRouter, volume_id: &str) -> (u16, String) {
    call(
        router,
        REGION,
        "DescribeVolumes",
        &[p("VolumeId.1", volume_id)],
    )
    .await
}

/// THE RULE over the orders one key's state can move in.
#[tokio::test]
async fn a_keys_refusal_is_decided_at_every_create() {
    let setup = "the volume notification wiring";
    let router = emulator();
    let url = watched_queue(&router, setup, "ebs-volume-key-state-per-create").await;

    // The sentences KMS states about a key it will not produce a data key under: what follows
    // the ARN that names the key, which is what the outcome's cause carries.
    const DISABLED: &str = " is disabled.";
    const PENDING_DELETION: &str = " is pending deletion.";

    let sequences = [
        Sequence {
            case: "a key disabled, then enabled",
            steps: &[
                Step {
                    case: "the create the disabled key refuses",
                    moves: &["DisableKey"],
                    key_state: KEY_STATE_DISABLED,
                    refusal: Some(DISABLED),
                },
                Step {
                    case: "the identical create once the key is enabled again",
                    moves: &["EnableKey"],
                    key_state: KEY_STATE_ENABLED,
                    refusal: None,
                },
            ],
        },
        Sequence {
            case: "a key that served, then disabled",
            steps: &[
                Step {
                    case: "the create the key as minted serves",
                    moves: &[],
                    key_state: KEY_STATE_ENABLED,
                    refusal: None,
                },
                Step {
                    case: "the identical create once the key is disabled",
                    moves: &["DisableKey"],
                    key_state: KEY_STATE_DISABLED,
                    refusal: Some(DISABLED),
                },
            ],
        },
        Sequence {
            case: "a key scheduled for deletion, then restored",
            steps: &[
                Step {
                    case: "the create the key pending deletion refuses",
                    moves: &["ScheduleKeyDeletion"],
                    key_state: KEY_STATE_PENDING_DELETION,
                    refusal: Some(PENDING_DELETION),
                },
                Step {
                    // Cancelling a deletion leaves the key disabled, so the repair is both
                    // calls — and the create is judged against where that leaves it.
                    case: "the identical create once the deletion is cancelled and the key enabled",
                    moves: &["CancelKeyDeletion", "EnableKey"],
                    key_state: KEY_STATE_ENABLED,
                    refusal: None,
                },
            ],
        },
    ];

    // Every envelope drained while one step's own events were being waited for, so nothing
    // another step published is lost to this step's poll.
    let mut spare: Vec<Value> = Vec::new();
    // The id each create's own outcome reported: the ids tell two calls apart, so no two
    // creates may report the same one — not even two under the same key.
    let mut request_ids: Vec<String> = Vec::new();

    for sequence in &sequences {
        let (key_id, key_arn) = key(&router, sequence.case).await;
        // The volumes this sequence's refused creates were answered with: once withdrawn they
        // stay gone, whatever the key is moved to afterwards.
        let mut withdrawn: Vec<String> = Vec::new();

        for step in sequence.steps {
            let case = format!("{}: {}", sequence.case, step.case);
            let case = case.as_str();

            // The key is moved through KMS's own API, and KMS's own report of the state it is
            // now in is what this step's create is judged against.
            for operation in step.moves {
                kms_ok(&router, case, operation, move_body(operation, &key_id)).await;
            }
            let metadata = kms_ok(&router, case, "DescribeKey", json!({ "KeyId": &key_id })).await;
            assert_eq!(
                metadata["KeyMetadata"]["KeyState"].as_str(),
                Some(step.key_state),
                "case {case:?}: expected the KeyState {:?}, got {metadata}",
                step.key_state
            );

            let (volume_id, volume_arn) = create_volume(
                &router,
                case,
                vec![p("Encrypted", "true"), p("KmsKeyId", key_arn.clone())],
            )
            .await;

            // A refused create publishes its outcome AND the withdrawal of the volume it
            // answered with; one the key serves publishes the outcome only.
            let want = if step.refused() { 2 } else { 1 };
            let delivered = delivered_for(&router, case, &url, &volume_arn, want, &mut spare).await;
            assert_eq!(
                delivered.len(),
                want,
                "case {case:?}: exactly {want} notification(s) are published for {volume_id}, got \
                 {delivered:?}"
            );

            let outcome = only_event(case, &delivered, CREATE_VOLUME_EVENT);
            let expected_result = if step.refused() { FAILED } else { AVAILABLE };
            assert_eq!(
                outcome["detail"]["result"].as_str(),
                Some(expected_result),
                "case {case:?}: expected the result {expected_result}, got {outcome}"
            );
            let expected_cause = step
                .refusal
                .map(|stated| format!("{key_arn}{stated}"))
                .unwrap_or_default();
            assert_eq!(
                outcome["detail"]["cause"].as_str(),
                Some(expected_cause.as_str()),
                "case {case:?}: expected the cause {expected_cause:?}, got {outcome}"
            );
            // The resources the outcome IMPLICATES: the volume, and the key where the key is
            // what decided the outcome.
            let mut expected_resources = vec![volume_arn.clone()];
            if step.refused() {
                expected_resources.push(key_arn.clone());
            }
            assert_eq!(
                outcome["resources"],
                json!(expected_resources),
                "case {case:?}: expected the resources {expected_resources:?}, got {outcome}"
            );

            let request_id = outcome["detail"]["request-id"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the outcome names its call, got {outcome}")
                })
                .to_string();
            assert!(
                !request_ids.contains(&request_id),
                "case {case:?}: {request_id:?} was already reported for another create, got \
                 {request_ids:?}"
            );
            request_ids.push(request_id.clone());

            if step.refused() {
                // THE WITHDRAWAL belongs to THIS create, under the id of the call it is what
                // became of.
                let withdrawal = only_event(case, &delivered, DELETE_VOLUME_EVENT);
                assert_eq!(
                    withdrawal["detail"]["result"].as_str(),
                    Some(DELETED),
                    "case {case:?}: expected the result {DELETED}, got {withdrawal}"
                );
                assert_eq!(
                    withdrawal["detail"]["cause"].as_str(),
                    Some(""),
                    "case {case:?}: the withdrawal itself failed at nothing, got {withdrawal}"
                );
                assert_eq!(
                    withdrawal["detail"]["request-id"].as_str(),
                    Some(request_id.as_str()),
                    "case {case:?}: the withdrawal is what became of the create {request_id:?}, \
                     got {withdrawal}"
                );
                assert_eq!(
                    withdrawal["resources"],
                    json!([volume_arn.clone()]),
                    "case {case:?}: the withdrawal names the one volume that left, got \
                     {withdrawal}"
                );

                // AND THE VOLUME IS GONE: the account's own view of that id agrees with the
                // withdrawal the events reported.
                let (status, body) = described(&router, &volume_id).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a withdrawn volume is refused, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    VOLUME_NOT_FOUND,
                    "case {case:?}: expected {VOLUME_NOT_FOUND}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!("The volume '{volume_id}' does not exist."),
                    "case {case:?}: expected the sentence naming {volume_id}, got {body}"
                );
                withdrawn.push(volume_id.clone());
            } else {
                // A create the key served produced the volume: the outcome was published once
                // it fell due, so the account holds it `available` and encrypted under that
                // very key.
                let (status, body) = described(&router, &volume_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: {volume_id} is still held by the account, got {status} with \
                     {body}"
                );
                assert_eq!(
                    element(&body, "status").as_deref(),
                    Some(AVAILABLE),
                    "case {case:?}: {volume_id} reports the state its outcome did, got {body}"
                );
                assert_eq!(
                    element(&body, "encrypted").as_deref(),
                    Some("true"),
                    "case {case:?}: {volume_id} is encrypted, got {body}"
                );
                let reported = element(&body, "kmsKeyId").unwrap_or_default();
                assert!(
                    reported.contains(&key_id),
                    "case {case:?}: expected the volume's key to name {key_id:?}, got \
                     {reported:?} in {body}"
                );
            }

            // Repairing the key does not bring back a volume its earlier refusal took away.
            for gone in &withdrawn {
                let (status, body) = described(&router, gone).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: the withdrawn volume {gone} stays gone, got {status} with \
                     {body}"
                );
                assert_eq!(
                    error_code(&body),
                    VOLUME_NOT_FOUND,
                    "case {case:?}: expected {VOLUME_NOT_FOUND} for {gone}, got {body}"
                );
            }
        }
    }
}
