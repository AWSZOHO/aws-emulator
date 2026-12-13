// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateMlflowTrackingServer`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`, and every change is read
//! back through `DescribeMlflowTrackingServer` rather than trusted from the update's own
//! answer.
//!
//! The suites assert RULES over TABLES of inputs rather than one recorded call: the
//! members an update replaces and the ones it leaves alone, for every updatable member and
//! every value of the enum among them; the ARN the update answers with for every signed
//! region; the `ResourceNotFound` refusal for a name no server was created under; the
//! `ConflictException` refusal for a server the service is already moving; and the
//! `Updating` -> `Updated` transition the clock owes.
//!
//! No case waits: the instants the clock owes a transition at are moved into the past
//! ([`due_now`]), so nothing here sleeps or asserts on elapsed time.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state as sm;

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The `TrackingServerStatus` members an updated server passes through, and the two
/// `IsTrackingServerActive` members, from
/// `smithy_query(query="shape",shape="TrackingServerStatus,IsTrackingServerActive")`.
const STATUS_UPDATING: &str = "Updating";
/// See [`STATUS_UPDATING`].
const STATUS_UPDATED: &str = "Updated";
/// See [`STATUS_UPDATING`].
const STATUS_CREATING: &str = "Creating";
/// See [`STATUS_UPDATING`].
const ACTIVE: &str = "Active";
/// See [`STATUS_UPDATING`].
const INACTIVE: &str = "Inactive";

/// The ARN resource kind a tracking server carries, as `TrackingServerArn`'s modelled
/// pattern spells it
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:mlflow-tracking-server/`).
const KIND: &str = "mlflow-tracking-server";

/// The fixed text SageMaker refuses a tracking server the account does not hold with: the
/// resource kind in title case, addressed BY ARN, closing with a colon and one space. The
/// crate's `mlflow_tracking_server_not_found_wording` suite pins this sentence for every
/// operation addressed by `TrackingServerName`; spelled out here rather than read from the
/// crate, so this suite checks the text and not just the handler against itself.
const NOT_FOUND_PREFIX: &str = "Tracking Server with the following ARN does not exist: ";

/// An account id inside `AccountId`'s modelled constraint (`len 12..12, pattern ^\d+$`)
/// that is NOT the emulator's own, so a request naming it is visibly the request's value
/// rather than the default the create supplies.
const OTHER_ACCOUNT: &str = "210987654321";

/// A role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`).
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/mlflow-artifacts")
}

/// The create every update case starts from: every member `CreateMlflowTrackingServer`
/// takes is named, so a member the update leaves out has a stored value to keep and a
/// member it names has one to replace.
fn create_body(name: &str) -> Value {
    json!({
        "TrackingServerName": name,
        "ArtifactStoreUri": "s3://created-bucket/mlflow",
        "RoleArn": role_arn(),
        "TrackingServerSize": "Small",
        "MlflowVersion": "2.16.2",
        "AutomaticModelRegistration": false,
        "WeeklyMaintenanceWindowStart": "Mon:01:00",
        "S3BucketOwnerAccountId": OTHER_ACCOUNT,
        "S3BucketOwnerVerification": true,
    })
}

/// The members a describe must report for an updated server. `CreateMlflowTrackingServer`
/// and `DescribeMlflowTrackingServer` spell each of them the same way, so one list serves
/// the create's values, the update's and the describe's.
const CARRIED_MEMBERS: [&str; 9] = [
    "TrackingServerName",
    "ArtifactStoreUri",
    "RoleArn",
    "TrackingServerSize",
    "MlflowVersion",
    "AutomaticModelRegistration",
    "WeeklyMaintenanceWindowStart",
    "S3BucketOwnerAccountId",
    "S3BucketOwnerVerification",
];

/// A member of a response body, with JSON `null` read as the absence it stands for.
fn field(body: &Value, member: &str) -> Value {
    match body.get(member) {
        None | Some(Value::Null) => Value::Null,
        Some(value) => value.clone(),
    }
}

/// The ARN a tracking server created in `region` under `name` carries.
fn expected_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:{KIND}/{name}")
}

/// Call `target` in `region` through the shared harness and require a 200, returning the
/// parsed output.
async fn ok_in(emulator: &Emulator, region: &str, target: &str, body: &Value) -> Value {
    let (status, parsed) = emulator.call_in(region, target, body).await;
    assert_eq!(
        status, 200,
        "case {target} in {region} {body}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// Move whichever instant the clock owes the stored server a transition at into the past,
/// so the transition is already due and the next call materialises it. The clock is what
/// owes the transition, so a test that drives it this way waits on nothing and asserts on
/// no elapsed time.
fn due_now(emulator: &Emulator, name: &str) {
    let state =
        sm::service_state(&*emulator.engine).expect("the SageMaker store is on the shared engine");
    let mut guard = state.lock();
    let server = guard
        .mlflow_tracking_servers
        .get_mut(name)
        .expect("the created tracking server is in the store");
    server.created_due_at -= sm::TRACKING_SERVER_CREATED_AFTER;
    if let Some(due_at) = server.updated_due_at {
        server.updated_due_at = Some(due_at - sm::TRACKING_SERVER_UPDATED_AFTER);
    }
}

/// Create a server under `name` in `region` and leave it settled, i.e. in the status the
/// clock owes its creation, so a change can be started on it.
async fn settled_server(emulator: &Emulator, region: &str, name: &str) {
    ok_in(
        emulator,
        region,
        "CreateMlflowTrackingServer",
        &create_body(name),
    )
    .await;
    due_now(emulator, name);
}

/// RULE: an update replaces exactly the members the request names on the stored resource,
/// leaves every member it does not name as stored, and answers the resource's ARN — so a
/// later read replays the merge of the create's values and the update's.
#[tokio::test]
async fn an_update_replaces_the_members_it_names_and_keeps_the_rest() {
    let emulator = Emulator::new();

    // Rows differ along which members the request names (none, one, several, all of
    // them), along the member's type (string, enum, boolean, account id) and along the
    // signed region. `TrackingServerSize`'s whole value set — Small | Medium | Large,
    // from smithy_query(query="shape",shape="TrackingServerSize") — appears across the
    // rows, including the value the server was created with.
    let rows: Vec<(&str, &str, Value)> = vec![
        ("only-the-name", "us-east-1", json!({})),
        (
            "artifact-store-only",
            "eu-west-3",
            json!({ "ArtifactStoreUri": "s3://updated-bucket/runs/" }),
        ),
        (
            "size-medium",
            "ap-southeast-2",
            json!({ "TrackingServerSize": "Medium" }),
        ),
        (
            "size-large",
            "us-west-2",
            json!({ "TrackingServerSize": "Large" }),
        ),
        (
            "size-set-to-what-it-already-is",
            "us-east-1",
            json!({ "TrackingServerSize": "Small" }),
        ),
        (
            "both-booleans-flipped",
            "eu-central-1",
            json!({ "AutomaticModelRegistration": true, "S3BucketOwnerVerification": false }),
        ),
        (
            "maintenance-window-at-the-pattern-bounds",
            "us-gov-west-1",
            json!({ "WeeklyMaintenanceWindowStart": "Sun:23:59" }),
        ),
        (
            "bucket-owner-account",
            "ca-central-1",
            json!({ "S3BucketOwnerAccountId": "110000000011" }),
        ),
        (
            "every-updatable-member-at-once",
            "ap-northeast-1",
            json!({
                "ArtifactStoreUri": "s3://every-member/mlflow",
                "TrackingServerSize": "Large",
                "AutomaticModelRegistration": true,
                "WeeklyMaintenanceWindowStart": "Thu:00:00",
                "S3BucketOwnerAccountId": "110000000011",
                "S3BucketOwnerVerification": false,
            }),
        ),
    ];

    for (case, region, changes) in &rows {
        let name = format!("updated-{case}");
        settled_server(&emulator, region, &name).await;

        let mut request = changes.clone();
        request["TrackingServerName"] = json!(name);
        let answered = ok_in(
            &emulator,
            region,
            "UpdateMlflowTrackingServer",
            &request,
        )
        .await;
        assert_eq!(
            field(&answered, "TrackingServerArn"),
            json!(expected_arn(region, &name)),
            "case {case}: the update must answer the stored server's ARN, got {answered:?}"
        );

        // The members the server must report: what its create stored, with every member
        // this request named replacing the stored one.
        let mut expected = create_body(&name);
        for (member, value) in changes.as_object().expect("the changes are an object") {
            expected[member] = value.clone();
        }

        due_now(&emulator, &name);
        let described = ok_in(
            &emulator,
            region,
            "DescribeMlflowTrackingServer",
            &json!({ "TrackingServerName": name }),
        )
        .await;
        for member in CARRIED_MEMBERS {
            assert_eq!(
                field(&described, member),
                field(&expected, member),
                "case {case}: {member} after the update, got {described:?}"
            );
        }
        assert_eq!(
            field(&described, "TrackingServerStatus"),
            json!(STATUS_UPDATED),
            "case {case}: the settled status after an update, got {described:?}"
        );
        let created_at = field(&described, "CreationTime")
            .as_f64()
            .expect("CreationTime is a timestamp");
        let modified_at = field(&described, "LastModifiedTime")
            .as_f64()
            .expect("LastModifiedTime is a timestamp");
        assert!(
            modified_at >= created_at,
            "case {case}: LastModifiedTime {modified_at} must not precede CreationTime \
             {created_at}"
        );
    }
}

/// RULE: an update of a name the account holds no resource under is refused with the
/// modelled `ResourceNotFound` at HTTP 400, addressed to the ARN the name resolves to, and
/// the refusal brings no resource into being.
#[tokio::test]
async fn updating_an_unknown_tracking_server_is_refused_with_resource_not_found() {
    let emulator = Emulator::new();
    settled_server(&emulator, "us-east-1", "held").await;

    // Rows: a name never created, one differing from a stored name only in case, one
    // differing by a single character, and both published bounds of `TrackingServerName`
    // (len 1..256, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,255}$).
    let longest = format!("z{}", "y".repeat(255));
    let rows: Vec<(&str, &str, String)> = vec![
        ("never-created", "us-east-1", "absent".to_string()),
        ("case-differs-from-a-stored-name", "us-east-1", "Held".to_string()),
        ("one-character-off", "eu-west-3", "hel".to_string()),
        ("name-at-the-lower-bound", "ap-southeast-2", "z".to_string()),
        ("name-at-the-upper-bound", "us-gov-west-1", longest),
    ];

    for (case, region, name) in &rows {
        let (status, parsed) = emulator
            .call_in(
                region,
                "UpdateMlflowTrackingServer",
                &json!({ "TrackingServerName": name, "TrackingServerSize": "Large" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ResourceNotFound",
            "case {case}: expected the modelled ResourceNotFound, got {parsed}"
        );
        // The sentence addresses the server by the ARN the requested name and signed
        // region resolve to, the one wording this service has for a missing tracking
        // server.
        assert_eq!(
            message(&parsed),
            format!("{NOT_FOUND_PREFIX}{}", expected_arn(region, name)),
            "case {case}: the refusal must name the ARN the request resolves to, got {parsed}"
        );

        let (described_status, described) = emulator
            .call_in(
                region,
                "DescribeMlflowTrackingServer",
                &json!({ "TrackingServerName": name }),
            )
            .await;
        assert_eq!(
            described_status, 400,
            "case {case}: a refused update must create nothing, got {described_status} with \
             {described}"
        );
    }

    // The stored server is untouched by every refusal above.
    let described = emulator
        .ok(
            "DescribeMlflowTrackingServer",
            &json!({ "TrackingServerName": "held" }),
        )
        .await;
    assert_eq!(
        field(&described, "ArtifactStoreUri"),
        json!("s3://created-bucket/mlflow"),
        "a refused update must leave the stored server as its create left it, got {described:?}"
    );
}

/// RULE: a change cannot be started on a resource the service is already moving — the
/// request is refused with the modelled `ConflictException` at HTTP 400, naming the status
/// the resource is in, and nothing it asked for is written.
#[tokio::test]
async fn updating_a_server_the_service_is_already_moving_is_refused_with_a_conflict() {
    let emulator = Emulator::new();

    // Row 1: a server whose own creation is still in flight — created here and NOT made
    // due, so it is `Creating` when the update arrives.
    emulator
        .ok("CreateMlflowTrackingServer", &create_body("still-creating"))
        .await;
    // Row 2: a server whose previous update is still in flight — settled, updated once,
    // and not made due again, so it is `Updating` when the second update arrives.
    settled_server(&emulator, "us-east-1", "still-updating").await;
    emulator
        .ok(
            "UpdateMlflowTrackingServer",
            &json!({ "TrackingServerName": "still-updating", "TrackingServerSize": "Medium" }),
        )
        .await;

    let rows: [(&str, &str, &str); 2] = [
        ("creation-in-flight", "still-creating", STATUS_CREATING),
        ("update-in-flight", "still-updating", STATUS_UPDATING),
    ];

    for (case, name, status_in) in rows {
        let (status, parsed) = emulator
            .call(
                "UpdateMlflowTrackingServer",
                &json!({ "TrackingServerName": name, "ArtifactStoreUri": "s3://refused/x" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ConflictException",
            "case {case}: expected the modelled ConflictException, got {parsed}"
        );
        assert_eq!(
            message(&parsed),
            format!(
                "Tracking Server [{}] cannot be updated while it is in {status_in} status.",
                expected_arn("us-east-1", name)
            ),
            "case {case}: the refusal must name the server's ARN and the status it is in, \
             got {parsed}"
        );

        // Nothing the refused request asked for was written: the server still reports the
        // transient status it was in, and the artifact store the refused update named is
        // not the one it reports.
        let described = emulator
            .ok(
                "DescribeMlflowTrackingServer",
                &json!({ "TrackingServerName": name }),
            )
            .await;
        assert_eq!(
            field(&described, "TrackingServerStatus"),
            json!(status_in),
            "case {case}: a refused update must not move the status, got {described:?}"
        );
        assert_ne!(
            field(&described, "ArtifactStoreUri"),
            json!("s3://refused/x"),
            "case {case}: a refused update must write none of its members, got {described:?}"
        );
    }
}

/// RULE: a resource an update leaves mid-change is reported in its transient status, and
/// advances to the settled status once the clock owes the transition — the caller that
/// reads straight after the update still observes the transient status, and a settled
/// resource then reads back identically.
#[tokio::test]
async fn an_updated_server_advances_from_updating_to_updated_once_the_clock_owes_it() {
    let emulator = Emulator::new();
    settled_server(&emulator, "us-east-1", "waiter").await;

    emulator
        .ok(
            "UpdateMlflowTrackingServer",
            &json!({ "TrackingServerName": "waiter", "TrackingServerSize": "Large" }),
        )
        .await;

    let updating = emulator
        .ok(
            "DescribeMlflowTrackingServer",
            &json!({ "TrackingServerName": "waiter" }),
        )
        .await;
    assert_eq!(
        field(&updating, "TrackingServerStatus"),
        json!(STATUS_UPDATING),
        "case immediately-after-update: TrackingServerStatus, got {updating:?}"
    );
    assert_eq!(
        field(&updating, "IsActive"),
        json!(INACTIVE),
        "case immediately-after-update: IsActive, got {updating:?}"
    );
    // The members the update named are stored from the moment it is accepted; it is the
    // STATUS the clock owes, not the change itself.
    assert_eq!(
        field(&updating, "TrackingServerSize"),
        json!("Large"),
        "case immediately-after-update: TrackingServerSize, got {updating:?}"
    );

    due_now(&emulator, "waiter");

    let settled = emulator
        .ok(
            "DescribeMlflowTrackingServer",
            &json!({ "TrackingServerName": "waiter" }),
        )
        .await;
    assert_eq!(
        field(&settled, "TrackingServerStatus"),
        json!(STATUS_UPDATED),
        "case after-the-due-span: TrackingServerStatus, got {settled:?}"
    );
    assert_eq!(
        field(&settled, "IsActive"),
        json!(ACTIVE),
        "case after-the-due-span: IsActive, got {settled:?}"
    );
    assert_eq!(
        field(&settled, "CreationTime"),
        field(&updating, "CreationTime"),
        "case after-the-due-span: CreationTime must not move, got {settled:?}"
    );

    let again = emulator
        .ok(
            "DescribeMlflowTrackingServer",
            &json!({ "TrackingServerName": "waiter" }),
        )
        .await;
    assert_eq!(
        again, settled,
        "case repeated-read: a settled tracking server must read back identically"
    );

    // A settled server takes a further change, so the conflict above is the transient
    // status talking and not a server that can never be updated again.
    let answered = emulator
        .ok(
            "UpdateMlflowTrackingServer",
            &json!({ "TrackingServerName": "waiter", "TrackingServerSize": "Medium" }),
        )
        .await;
    assert_eq!(
        field(&answered, "TrackingServerArn"),
        json!(expected_arn("us-east-1", "waiter")),
        "case update-after-settling: the update must be accepted, got {answered:?}"
    );
}
