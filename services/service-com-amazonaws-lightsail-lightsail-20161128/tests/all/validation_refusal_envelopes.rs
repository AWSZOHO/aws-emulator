// SPDX-License-Identifier: CC0-1.0

//! WHAT a Lightsail refusal of a well-formed request says and WHICH class it
//! names, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed. The harness is the sibling suites' own
//! ([`crate::instance_lifecycle::Emulator`]).
//!
//! The rule under test: a refusal carries the SERVICE's own sentence for that
//! error class — AWS's fixed text, with only the parts the class leaves variable
//! (a member name, a rejected value, a state the store holds) filled in from the
//! request and the store — beside, in the body's `code`, the class a client
//! branches on. An emulator-authored explanation of what went wrong is not an
//! answer this service gives, and neither is a refusal with no class at all. The
//! classes pinned here:
//!
//! * a value outside the set its member admits names the member and every value
//!   it admits, under the modelled exception's own name;
//! * a size, a count or a bound outside a range the service publishes states that
//!   range and echoes nothing;
//! * a pair of values that cannot stand together states the comparison, not the
//!   two values;
//! * more than one of a set of mutually exclusive parameters names the parameters
//!   of that set, as the model spells them, and nothing the request carried;
//! * a value no value of the attribute a request named names that value and that
//!   attribute, whichever attribute it was;
//! * a member a particular request has to supply but did not is the
//!   missing-parameter class, whichever member the model marks optional;
//! * an identifier a call has to RESOLVE, when it resolves to nothing, is
//!   reported as that identifier alone rather than as a kind and a name;
//! * a call blocked by the CURRENT STATE of a resource it addresses carries the
//!   state-blocked class, so a client can tell "retry later" from "repair the
//!   request".
//!
//! Each is a TABLE whose rows differ along what the rule generalises over: the
//! operation that refuses, the value that is wrong, and — for the ranges — each
//! published bound and the step past it.

use serde_json::{json, Value};

use crate::instance_lifecycle::{error_code, wait_for_state, Emulator};

/// The wire error (awsJson `__type`) every input refusal of this service is
/// answered in: the only client-input error its operations model
/// (`smithy_query(query="shape",shape="InvalidInputException")`, HTTP 400).
const INVALID_INPUT: &str = "InvalidInputException";

/// The wire error a call the resources' state does not allow is answered in.
const OPERATION_FAILURE: &str = "OperationFailureException";

/// The body `code` Lightsail reports for a value the service does not accept.
const INVALID_PARAMS: &str = "InvalidParams";

/// The body `code` it reports for a member a request had to supply and did not.
const MISSING_PARAMS: &str = "MissingParams";

/// The body `code` a refusal whose class is the exception's own name carries.
const INVALID_INPUT_CLASS: &str = "InvalidInputException";

/// The body `code` Lightsail reports for a call the CURRENT STATE of a resource
/// it addresses does not allow.
///
/// SOURCE: the recorded refusal of a `DetachDisk` whose disk was attached to a
/// running instance. `pub(crate)` so the suite about that one operation
/// (`disk_detach.rs`) states the class once rather than keeping a copy.
pub(crate) const INVALID_RESOURCE_STATE: &str = "InvalidResourceState";

/// The published size range of a Lightsail block storage disk, in GB: 8 GB to
/// 16 TB. The modelled `CreateDisk$sizeInGb` carries no `@range`, so these are
/// the bounds the service itself states.
const MIN_DISK_SIZE: i64 = 8;
/// See [`MIN_DISK_SIZE`].
const MAX_DISK_SIZE: i64 = 16 * 1024;

/// The sentence a `sizeInGb` outside that range is refused with.
///
/// SOURCE: the recorded refusal of a `CreateDisk` asking for less than the
/// minimum. Every word is fixed text: it states the published bounds and never
/// the size the request carried, because what the caller needs is the range.
/// `pub(crate)` so the suites about the two creates state it once.
pub(crate) const OUTSIDE_THE_RANGE: &str =
    "The size of a block storage disk must be between 8 and 16384 GB.";

/// The sentence a restore smaller than the volume its snapshot captured earns.
///
/// SOURCE: the recorded refusal of a `CreateDiskFromSnapshot` asking for less
/// than the snapshotted volume. Fixed text with nothing interpolated: the fault
/// is the comparison between the two sizes rather than either of them.
pub(crate) const SMALLER_THAN_THE_SNAPSHOT: &str =
    "You can't create a new disk that's smaller than the source disk snapshot.";

/// The published range of the instance metadata service's hop limit: 1 to 64.
const MIN_HOP_LIMIT: i64 = 1;
/// See [`MIN_HOP_LIMIT`].
const MAX_HOP_LIMIT: i64 = 64;

/// The sentence a `httpPutResponseHopLimit` outside that range is refused with.
///
/// SOURCE: the recorded refusal of an `UpdateInstanceMetadataOptions` one hop
/// past the maximum. Fixed text: the attribute as the metadata service names it
/// and both published bounds, with no value from the request.
const HOP_LIMIT_SENTENCE: &str =
    "The HttpPutResponseHopLimit attribute must be a number between 1 and 64.";

/// The sentence a request that supplied no value for a member it had to supply
/// earns, naming every such member.
///
/// SOURCE: the recorded refusal of a `SetIpAddressType` that did not accept the
/// bundle update, and of the log readers that named no database.
fn missing_parameters_message(members: &[&str]) -> String {
    format!("These parameters are required: {}", members.join(", "))
}

/// The sentence a detach blocked by the state of the instance holding the disk
/// carries: fixed text closed by the state the store holds for that instance.
///
/// SOURCE: the recorded refusal of a `DetachDisk` whose instance was running.
/// `pub(crate)` so `disk_detach.rs` drives it over its own state table without
/// keeping a second copy.
pub(crate) fn instance_not_stopped_message(state: &str) -> String {
    format!(
        "You can only detach the disk when the target instance is stopped. The current state \
         of your instance is: {state}"
    )
}

/// The sentence a value outside the set its member admits earns: fixed text
/// around the member's own name in braces and every value it admits, quoted.
///
/// SOURCE: the recorded refusal of a `SetResourceAccessForBucket` whose `access`
/// was no member of the modelled `ResourceBucketAccess` enum. Written out here
/// independently of the service's own builder, so these rows pin the wording
/// rather than restating whatever the code happens to hold.
fn value_set_message(member: &str, values: &[&str]) -> String {
    let quoted: Vec<String> = values.iter().map(|value| format!("'{value}'")).collect();
    format!(
        "Sorry, parameter {{{member}}} must be one of these values: {}",
        quoted.join(", ")
    )
}

/// The blueprint and bundle every instance in this suite is created from; which
/// plan an instance runs on decides nothing about any refusal here.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "micro_3_0";
/// The bucket plan the access rows create their bucket on.
const BUCKET_BUNDLE: &str = "small_1_0";
/// The zone every resource of this suite lives in.
const ZONE: &str = "us-east-2a";
/// The Region that zone belongs to, named by the calls that resolve a resource in
/// the Region the request is made in.
const REGION: &str = "us-east-2";

/// Assert `status`/`body` is a 400 refusal in `wire_error`, carrying `class` in
/// the body's `code` and exactly `message`.
fn assert_refusal(
    case: &str,
    status: u16,
    body: &Value,
    wire_error: &str,
    class: &str,
    message: &str,
) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(body),
        wire_error,
        "case {case}: expected the wire error {wire_error}, got {body:?}"
    );
    assert_eq!(
        body["code"].as_str(),
        Some(class),
        "case {case}: expected the class {class} a client branches on, got {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(message),
        "case {case}: expected the service's sentence {message:?}, got {body:?}"
    );
}

/// Create the disk `name` at `size_in_gb` GB and wait until the clock has made it
/// `available`.
async fn available_disk(emulator: &Emulator, name: &str, size_in_gb: i64) {
    emulator
        .ok(
            "CreateDisk",
            json!({"diskName": name, "availabilityZone": ZONE, "sizeInGb": size_in_gb}),
        )
        .await;
    wait_for_disk_state(emulator, name, "available").await;
}

/// Poll `GetDisk` until it reports `want`.
///
/// The transition is owed by the clock, not by the poll: it arrives without
/// anyone asking more than once.
async fn wait_for_disk_state(emulator: &Emulator, name: &str, want: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let body = emulator.ok("GetDisk", json!({"diskName": name})).await;
        if body["disk"]["state"].as_str() == Some(want) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case waiting for the disk {name} to be {want}: got {:?}",
            body["disk"]["state"]
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// Poll `GetDiskSnapshot` until it reports `want`.
async fn wait_for_snapshot_state(emulator: &Emulator, name: &str, want: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let body = emulator
            .ok("GetDiskSnapshot", json!({"diskSnapshotName": name}))
            .await;
        if body["diskSnapshot"]["state"].as_str() == Some(want) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case waiting for the snapshot {name} to be {want}: got {:?}",
            body["diskSnapshot"]["state"]
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// Create the instance `name` and wait until it is serving.
async fn running_instance(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": [name],
                "availabilityZone": ZONE,
                "blueprintId": BLUEPRINT,
                "bundleId": BUNDLE,
            }),
        )
        .await;
    wait_for_state(emulator, name, "running").await;
}

// ---------------------------------------------------------------------------
// A published range states the range
// ---------------------------------------------------------------------------

/// RULE: a `sizeInGb` outside the range Lightsail creates a block storage disk in
/// is refused with the service's sentence for that range — the published bounds
/// and nothing from the request — by every operation that creates a disk, while
/// each published bound itself is accepted.
#[tokio::test]
async fn a_disk_size_outside_the_published_range_states_the_range() {
    let emulator = Emulator::new();
    // One finished snapshot, so the restore rows are refused for their SIZE
    // rather than for a source that is not there.
    available_disk(&emulator, "range-source", MIN_DISK_SIZE).await;
    emulator
        .ok(
            "CreateDiskSnapshot",
            json!({"diskSnapshotName": "range-snapshot", "diskName": "range-source"}),
        )
        .await;
    wait_for_snapshot_state(&emulator, "range-snapshot", "completed").await;

    // Sizes outside the range, differing along which bound they miss and by how
    // far: one GB under the minimum, zero, a negative size, one GB past the
    // maximum, and far past it.
    let sizes: &[(&str, i64)] = &[
        ("one GB below the published minimum", MIN_DISK_SIZE - 1),
        ("zero GB", 0),
        ("a negative size", -32),
        ("one GB past the published maximum", MAX_DISK_SIZE + 1),
        ("far past the published maximum", 1_000_000),
    ];

    for (index, (case, size)) in sizes.iter().enumerate() {
        for operation in ["CreateDisk", "CreateDiskFromSnapshot"] {
            let case = format!("{operation} at {case}");
            let name = format!("ranged-{operation}-{index}");
            let mut body = json!({
                "diskName": name,
                "availabilityZone": ZONE,
                "sizeInGb": size,
            });
            if operation == "CreateDiskFromSnapshot" {
                body["diskSnapshotName"] = json!("range-snapshot");
            }
            let (status, refused) = emulator.call(operation, body).await;
            assert_refusal(
                &case,
                status,
                &refused,
                INVALID_INPUT,
                INVALID_PARAMS,
                OUTSIDE_THE_RANGE,
            );
            // A refused create stores nothing, so the sentence was the whole
            // answer.
            let (read_status, read) = emulator.call("GetDisk", json!({"diskName": name})).await;
            assert_eq!(
                read_status, 400,
                "case {case}: a refused create stores nothing, got {read_status} {read:?}"
            );
        }
    }

    // Each published bound is inside the range, so neither is refused for it.
    for (case, size) in [
        ("the published minimum", MIN_DISK_SIZE),
        ("the published maximum", MAX_DISK_SIZE),
    ] {
        let name = format!("bound-{size}");
        emulator
            .ok(
                "CreateDisk",
                json!({"diskName": name, "availabilityZone": ZONE, "sizeInGb": size}),
            )
            .await;
        let stored = emulator.ok("GetDisk", json!({"diskName": name})).await;
        assert_eq!(
            stored["disk"]["sizeInGb"].as_i64(),
            Some(size),
            "case {case}: expected the bound to be accepted and stored, got {stored:?}"
        );
    }
}

/// RULE: a `httpPutResponseHopLimit` outside the range the instance metadata
/// service publishes is refused with that range's own sentence — the attribute
/// and both bounds, with no value from the request — while each published bound
/// is accepted and applied.
#[tokio::test]
async fn a_hop_limit_outside_the_published_range_states_the_attribute_and_the_bounds() {
    let emulator = Emulator::new();
    let name = "hop-limit-host";
    running_instance(&emulator, name).await;

    // One short of each published bound, and the two values a caller most easily
    // sends by mistake.
    for (case, hop_limit) in [
        ("one below the published minimum", MIN_HOP_LIMIT - 1),
        ("one past the published maximum", MAX_HOP_LIMIT + 1),
        ("a negative hop limit", -1),
        ("the smallest integer the member carries", i64::from(i32::MIN)),
    ] {
        let (status, refused) = emulator
            .call(
                "UpdateInstanceMetadataOptions",
                json!({"instanceName": name, "httpPutResponseHopLimit": hop_limit}),
            )
            .await;
        assert_refusal(
            &format!("a hop limit {case}"),
            status,
            &refused,
            INVALID_INPUT,
            INVALID_PARAMS,
            HOP_LIMIT_SENTENCE,
        );
    }

    // Each published bound is inside the range, so neither is refused for it.
    for hop_limit in [MIN_HOP_LIMIT, MAX_HOP_LIMIT] {
        let (status, body) = emulator
            .call(
                "UpdateInstanceMetadataOptions",
                json!({"instanceName": name, "httpPutResponseHopLimit": hop_limit}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case a hop limit at the published bound {hop_limit}: expected it to be accepted, \
             got {status} {body:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A pair that cannot stand together states the comparison
// ---------------------------------------------------------------------------

/// RULE: a restore of less than the volume its snapshot captured is refused with
/// the sentence about that comparison — fixed text naming neither size — and a
/// size from the snapshotted volume's own up is accepted.
#[tokio::test]
async fn a_restore_smaller_than_the_snapshot_states_the_comparison() {
    let emulator = Emulator::new();
    // A snapshot of a volume well above the published minimum, so a size BELOW
    // it is still a size Lightsail creates a disk in.
    available_disk(&emulator, "restore-source", 16).await;
    emulator
        .ok(
            "CreateDiskSnapshot",
            json!({"diskSnapshotName": "restore-snapshot", "diskName": "restore-source"}),
        )
        .await;
    wait_for_snapshot_state(&emulator, "restore-snapshot", "completed").await;

    // Sizes under the snapshotted volume, differing along how far under they are:
    // the published minimum, and one GB short.
    for (case, size) in [
        ("the published minimum, well under the snapshot", MIN_DISK_SIZE),
        ("one GB under the snapshotted volume", 15),
    ] {
        let name = format!("restored-{size}");
        let (status, refused) = emulator
            .call(
                "CreateDiskFromSnapshot",
                json!({
                    "diskName": name,
                    "diskSnapshotName": "restore-snapshot",
                    "availabilityZone": ZONE,
                    "sizeInGb": size,
                }),
            )
            .await;
        assert_refusal(
            &format!("a restore at {case}"),
            status,
            &refused,
            INVALID_INPUT,
            INVALID_PARAMS,
            SMALLER_THAN_THE_SNAPSHOT,
        );
    }

    // The snapshotted volume's own size, and one above it, are accepted: the
    // refusals above were about the comparison.
    for size in [16, 17] {
        let name = format!("accepted-{size}");
        emulator
            .ok(
                "CreateDiskFromSnapshot",
                json!({
                    "diskName": name,
                    "diskSnapshotName": "restore-snapshot",
                    "availabilityZone": ZONE,
                    "sizeInGb": size,
                }),
            )
            .await;
        let stored = emulator.ok("GetDisk", json!({"diskName": name})).await;
        assert_eq!(
            stored["disk"]["sizeInGb"].as_i64(),
            Some(size),
            "case a restore at {size} GB: expected it to be stored, got {stored:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A value outside the set its member admits
// ---------------------------------------------------------------------------

/// RULE: a value outside the set its member admits is refused with the service's
/// parameter sentence — the member's own name and every value it admits — under
/// the modelled `InvalidInputException` and the exception's own name as the
/// class, never with a machine-generated constraint sentence; while each value
/// the member admits is served.
#[tokio::test]
async fn a_value_outside_the_set_its_member_admits_names_the_member_and_its_values() {
    let emulator = Emulator::new();
    // A bucket and an instance of ONE Region: this operation "supports setting
    // access for Lightsail instances in the same Amazon Web Services Region", so
    // every call below is made in the Region the zone belongs to.
    emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateBucket",
            json!({"bucketName": "value-set-bucket", "bundleId": BUCKET_BUNDLE}),
        )
        .await;
    running_instance(&emulator, "value-set-host").await;

    // The two values the modelled `ResourceBucketAccess` enum admits, in the
    // order the model declares them
    // (`smithy_query(query="shape",shape="ResourceBucketAccess")`).
    let accepted = ["allow", "deny"];
    let expected = value_set_message("access", &accepted);

    // Values outside the set, differing along what the rule generalises over: a
    // member of the set in the wrong case, a word of no Lightsail enum, a value
    // carrying a separator, and one carrying trailing space.
    for value in ["Allow", "readonly", "read-only", "allow "] {
        let (status, refused) = emulator
            .call_in(
                Some(REGION),
                "SetResourceAccessForBucket",
                json!({
                    "bucketName": "value-set-bucket",
                    "resourceName": "value-set-host",
                    "access": value,
                }),
            )
            .await;
        assert_refusal(
            &format!("an access setting of {value:?}"),
            status,
            &refused,
            INVALID_INPUT,
            INVALID_INPUT_CLASS,
            &expected,
        );
    }

    // A member that supplies NO value is the missing-parameter refusal instead:
    // the repair is to supply it, not to change what was sent.
    let (status, refused) = emulator
        .call_in(
            Some(REGION),
            "SetResourceAccessForBucket",
            json!({
                "bucketName": "value-set-bucket",
                "resourceName": "value-set-host",
                "access": "",
            }),
        )
        .await;
    assert_refusal(
        "an empty access setting",
        status,
        &refused,
        INVALID_INPUT,
        MISSING_PARAMS,
        &missing_parameters_message(&["access"]),
    );

    // Both values the set admits are served, so the refusals above were about the
    // value and not about the call.
    for value in accepted {
        let (status, body) = emulator
            .call_in(
                Some(REGION),
                "SetResourceAccessForBucket",
                json!({
                    "bucketName": "value-set-bucket",
                    "resourceName": "value-set-host",
                    "access": value,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case the access setting {value:?}: expected it to be served, got {status} {body:?}"
        );
    }
}

/// RULE: a name a call has to RESOLVE is refused, when it resolves to nothing, by
/// reporting that identifier alone, braced and with no resource type named, under
/// the modelled exception's own name as the class — the one refusal the bucket
/// surface answers an unresolved identifier with, whichever of its members carried
/// it.
#[tokio::test]
async fn an_identifier_that_resolves_to_nothing_reports_the_identifier_alone() {
    let emulator = Emulator::new();
    emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateBucket",
            json!({"bucketName": "resolve-bucket", "bundleId": BUCKET_BUNDLE}),
        )
        .await;
    // An instance of ANOTHER Region: a name that is a resource of this account,
    // but not one a request made in this Region resolves.
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": ["resolve-elsewhere"],
                "availabilityZone": "eu-west-1a",
                "blueprintId": BLUEPRINT,
                "bundleId": BUNDLE,
            }),
        )
        .await;

    // The rows differ along why the name resolves to nothing: never created, and
    // a resource of another Region.
    for (case, resource) in [
        ("a name nothing was created under", "resolve-absent"),
        ("an instance of another Region", "resolve-elsewhere"),
    ] {
        let (status, refused) = emulator
            .call_in(
                Some(REGION),
                "SetResourceAccessForBucket",
                json!({
                    "bucketName": "resolve-bucket",
                    "resourceName": resource,
                    "access": "allow",
                }),
            )
            .await;
        assert_refusal(
            &format!("setting access for {case}"),
            status,
            &refused,
            "NotFoundException",
            "NotFoundException",
            &format!("Requested resource not found: {{{resource}}}"),
        );
    }

    // The bucket the call ACTS on is an identifier it resolves too, so a bucket
    // this Region holds none of earns the same refusal, naming that identifier.
    let (status, refused) = emulator
        .call_in(
            Some(REGION),
            "SetResourceAccessForBucket",
            json!({
                "bucketName": "resolve-absent-bucket",
                "resourceName": "resolve-elsewhere",
                "access": "allow",
            }),
        )
        .await;
    assert_refusal(
        "setting access on a bucket this Region holds none of",
        status,
        &refused,
        "NotFoundException",
        "NotFoundException",
        "Requested resource not found: {resolve-absent-bucket}",
    );
}

/// RULE: an alarm watches a metric the monitored resource's type publishes, so a
/// pair the catalog does not hold is refused with the sentence naming that metric
/// and that resource type — and nothing else — under the exception's own name as
/// the class.
#[tokio::test]
async fn a_metric_the_resource_type_does_not_publish_names_the_metric_and_the_type() {
    let emulator = Emulator::new();
    running_instance(&emulator, "alarm-host").await;
    emulator
        .ok(
            "CreateLoadBalancer",
            json!({"loadBalancerName": "alarm-balancer", "instancePort": 80}),
        )
        .await;

    // (the monitored resource, its modelled `ResourceType`, a metric of ANOTHER
    // type) — the rows cross both kinds of monitored resource this suite holds
    // with metrics the other one publishes, which is what makes the refusal about
    // the PAIR.
    let rows: &[(&str, &str, &str)] = &[
        ("alarm-host", "Instance", "HealthyHostCount"),
        ("alarm-host", "Instance", "DatabaseConnections"),
        ("alarm-balancer", "LoadBalancer", "NetworkIn"),
        ("alarm-balancer", "LoadBalancer", "BurstCapacityPercentage"),
    ];

    for (monitored, resource_type, metric) in rows {
        let (status, refused) = emulator
            .call(
                "PutAlarm",
                json!({
                    "alarmName": format!("alarm-on-{metric}"),
                    "monitoredResourceName": monitored,
                    "metricName": metric,
                    "comparisonOperator": "GreaterThanThreshold",
                    "threshold": 1.0,
                    "evaluationPeriods": 2,
                }),
            )
            .await;
        assert_refusal(
            &format!("{metric} on the {resource_type} {monitored}"),
            status,
            &refused,
            INVALID_INPUT,
            INVALID_INPUT_CLASS,
            &format!(
                "The specified metric {metric} is not supported for resource type \
                 {resource_type}."
            ),
        );
    }

    // A metric each type DOES publish is accepted, so the refusals above were
    // about the pair rather than about the alarm.
    for (monitored, metric) in [
        ("alarm-host", "CPUUtilization"),
        ("alarm-balancer", "HealthyHostCount"),
    ] {
        let (status, body) = emulator
            .call(
                "PutAlarm",
                json!({
                    "alarmName": format!("published-{metric}-{monitored}"),
                    "monitoredResourceName": monitored,
                    "metricName": metric,
                    "comparisonOperator": "GreaterThanThreshold",
                    "threshold": 1.0,
                    "evaluationPeriods": 2,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {metric} on {monitored}: expected the published metric to be accepted, got \
             {status} {body:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A member this request had to supply
// ---------------------------------------------------------------------------

/// RULE: a member the model marks optional that a PARTICULAR request has to
/// supply is refused as the missing parameter it is — the service's sentence
/// naming that member and the missing-parameter class — rather than as a value
/// the caller got wrong; and the same call carrying it is served.
#[tokio::test]
async fn a_member_this_request_had_to_supply_is_refused_as_a_missing_parameter() {
    let emulator = Emulator::new();
    let expected = missing_parameters_message(&["acceptBundleUpdate"]);

    // The address types whose change takes the instance's IPv4 addressing away or
    // gives it back — the change that moves the instance bundle — in both
    // directions, and with the flag left out as well as sent as `false`.
    let rows: &[(&str, &str)] = &[("ipv4", "ipv6"), ("dualstack", "ipv6"), ("ipv6", "ipv4")];

    for (from, to) in rows {
        for (case, accept) in [("left out", None), ("sent as false", Some(false))] {
            let name = format!("bundle-{from}-{to}-{}", accept.is_some());
            emulator
                .ok(
                    "CreateInstances",
                    json!({
                        "instanceNames": [name],
                        "availabilityZone": ZONE,
                        "blueprintId": BLUEPRINT,
                        "bundleId": BUNDLE,
                        "ipAddressType": from,
                    }),
                )
                .await;
            wait_for_state(&emulator, &name, "running").await;

            let mut body = json!({
                "resourceType": "Instance",
                "resourceName": name,
                "ipAddressType": to,
            });
            if let Some(accept) = accept {
                body["acceptBundleUpdate"] = json!(accept);
            }
            let (status, refused) = emulator.call("SetIpAddressType", body).await;
            assert_refusal(
                &format!("{from} -> {to} with the acceptance {case}"),
                status,
                &refused,
                INVALID_INPUT,
                MISSING_PARAMS,
                &expected,
            );

            // The same call that accepts the update is served, so the refusal was
            // about the member and not about the change.
            emulator
                .ok(
                    "SetIpAddressType",
                    json!({
                        "resourceType": "Instance",
                        "resourceName": name,
                        "ipAddressType": to,
                        "acceptBundleUpdate": true,
                    }),
                )
                .await;
        }
    }
}

// ---------------------------------------------------------------------------
// A call the current state of a resource does not allow
// ---------------------------------------------------------------------------

/// RULE: a disk call blocked by the CURRENT STATE of the disk, or of the instance
/// holding it, is answered as the modelled `OperationFailureException` carrying
/// the state-blocked class in the body's `code` — the discriminator that tells a
/// client to retry the same request once that state has moved — whichever of the
/// disk calls was made.
#[tokio::test]
async fn a_call_blocked_by_a_resources_state_carries_the_state_blocked_class() {
    let emulator = Emulator::new();
    running_instance(&emulator, "state-class-host").await;
    available_disk(&emulator, "state-class-free-disk", MIN_DISK_SIZE).await;
    available_disk(&emulator, "state-class-held-disk", MIN_DISK_SIZE).await;
    emulator
        .ok(
            "AttachDisk",
            json!({
                "diskName": "state-class-held-disk",
                "instanceName": "state-class-host",
                "diskPath": "/dev/xvdf",
            }),
        )
        .await;

    // (case, operation, request) — one row per way a resource's own state blocks
    // a disk call: the disk is attached to nothing, the disk is already held, and
    // the instance holding it is not stopped. A disk the clock is still
    // provisioning is the same class, driven in `state_guard_refusal_messages.rs`
    // where the store holds it in that state rather than racing the clock.
    let rows: &[(&str, &str, Value)] = &[
        (
            "a detach of a disk no instance holds",
            "DetachDisk",
            json!({"diskName": "state-class-free-disk"}),
        ),
        (
            "an attach of a disk another instance already holds",
            "AttachDisk",
            json!({
                "diskName": "state-class-held-disk",
                "instanceName": "state-class-host",
                "diskPath": "/dev/xvdg",
            }),
        ),
        (
            "a delete of a disk an instance still holds",
            "DeleteDisk",
            json!({"diskName": "state-class-held-disk"}),
        ),
        (
            "a detach from an instance that is not stopped",
            "DetachDisk",
            json!({"diskName": "state-class-held-disk"}),
        ),
    ];

    for (case, operation, request) in rows {
        let (status, refused) = emulator.call(operation, request.clone()).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            OPERATION_FAILURE,
            "case {case}: expected the wire error {OPERATION_FAILURE}, got {refused:?}"
        );
        assert_eq!(
            refused["code"].as_str(),
            Some(INVALID_RESOURCE_STATE),
            "case {case}: expected the state-blocked class a client branches on, got {refused:?}"
        );
        assert!(
            refused["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty()),
            "case {case}: expected the service's sentence for the condition, got {refused:?}"
        );
    }

    // The detach the instance's state blocked states that state, read from the
    // instance's own record rather than from the request.
    let (_, refused) = emulator
        .call("DetachDisk", json!({"diskName": "state-class-held-disk"}))
        .await;
    assert_eq!(
        refused["message"].as_str(),
        Some(instance_not_stopped_message("running").as_str()),
        "case a detach from a running instance: expected the instance's current state in the \
         sentence, got {refused:?}"
    );
}

// ---------------------------------------------------------------------------
// More than one of a set of mutually exclusive parameters
// ---------------------------------------------------------------------------

/// The sentence a request that supplied more than one of a set of MUTUALLY
/// EXCLUSIVE parameters is refused with: fixed text closed by the names of the
/// parameters of that set, as the MODEL spells them and in the order it declares
/// the members, with nothing from the request.
///
/// SOURCE: the recorded refusal of a `CreateDiskSnapshot` that named both a disk
/// and an instance. Written out here independently of the service's own builder,
/// so these rows pin the wording rather than restating whatever the code happens
/// to hold.
fn only_one_parameter_message(parameters: &[&str]) -> String {
    format!(
        "Only 1 of the following parameters can be provided in the same request: {}.",
        parameters.join(" and ")
    )
}

/// The restore date and the point in time the rows below carry, each well formed
/// for its member: `YYYY-MM-DD` for the modelled `restoreDate` string, and
/// seconds since the epoch for the modelled `restoreTime` timestamp.
const RESTORE_DATE: &str = "2026-10-24";
/// See [`RESTORE_DATE`].
const RESTORE_TIME: i64 = 1_538_424_000;

/// RULE: a request that supplies more than one of a set of mutually exclusive
/// parameters is refused with the service's one sentence for that fault, which
/// names the parameters of the set and nothing the request carried — at every
/// operation of this service that takes such a set, and for every set it takes.
#[tokio::test]
async fn more_than_one_of_a_mutually_exclusive_set_names_the_parameters_of_the_set() {
    let emulator = Emulator::new();

    // (case, operation, request, the set the request broke). The rows differ
    // along the operation that judges the set, along which set of that operation
    // was broken — the two sources, or the two members that say WHICH copy of an
    // automatic source — and along the kind of resource the call creates.
    let rows: &[(&str, &str, Value, &[&str])] = &[
        (
            "a disk snapshot of both a disk and an instance",
            "CreateDiskSnapshot",
            json!({
                "diskSnapshotName": "exclusive-snapshot",
                "diskName": "exclusive-disk",
                "instanceName": "exclusive-host",
            }),
            &["diskName", "instanceName"],
        ),
        (
            "a copy of both a manual snapshot and an automatic source",
            "CopySnapshot",
            json!({
                "targetSnapshotName": "exclusive-copy",
                "sourceRegion": REGION,
                "sourceSnapshotName": "exclusive-snapshot",
                "sourceResourceName": "exclusive-disk",
            }),
            &["sourceSnapshotName", "sourceResourceName"],
        ),
        (
            "a copy asking for both a date and the latest restorable copy",
            "CopySnapshot",
            json!({
                "targetSnapshotName": "exclusive-copy",
                "sourceRegion": REGION,
                "sourceResourceName": "exclusive-disk",
                "restoreDate": RESTORE_DATE,
                "useLatestRestorableAutoSnapshot": true,
            }),
            &["restoreDate", "useLatestRestorableAutoSnapshot"],
        ),
        (
            "a disk restored from both a manual snapshot and an automatic source",
            "CreateDiskFromSnapshot",
            json!({
                "diskName": "exclusive-new-disk",
                "availabilityZone": ZONE,
                "sizeInGb": MIN_DISK_SIZE,
                "diskSnapshotName": "exclusive-snapshot",
                "sourceDiskName": "exclusive-disk",
            }),
            &["diskSnapshotName", "sourceDiskName"],
        ),
        (
            "a disk restore asking for both a date and the latest restorable copy",
            "CreateDiskFromSnapshot",
            json!({
                "diskName": "exclusive-new-disk",
                "availabilityZone": ZONE,
                "sizeInGb": MIN_DISK_SIZE,
                "sourceDiskName": "exclusive-disk",
                "restoreDate": RESTORE_DATE,
                "useLatestRestorableAutoSnapshot": true,
            }),
            &["restoreDate", "useLatestRestorableAutoSnapshot"],
        ),
        (
            "an instance restored from both a manual snapshot and an automatic source",
            "CreateInstancesFromSnapshot",
            json!({
                "instanceNames": ["exclusive-new-host"],
                "availabilityZone": ZONE,
                "bundleId": BUNDLE,
                "instanceSnapshotName": "exclusive-snapshot",
                "sourceInstanceName": "exclusive-host",
            }),
            &["instanceSnapshotName", "sourceInstanceName"],
        ),
        (
            "an instance restore asking for both a date and the latest restorable copy",
            "CreateInstancesFromSnapshot",
            json!({
                "instanceNames": ["exclusive-new-host"],
                "availabilityZone": ZONE,
                "bundleId": BUNDLE,
                "sourceInstanceName": "exclusive-host",
                "restoreDate": RESTORE_DATE,
                "useLatestRestorableAutoSnapshot": true,
            }),
            &["restoreDate", "useLatestRestorableAutoSnapshot"],
        ),
        (
            "a database restored from both a snapshot and a source database",
            "CreateRelationalDatabaseFromSnapshot",
            json!({
                "relationalDatabaseName": "exclusive-database",
                "relationalDatabaseSnapshotName": "exclusive-snapshot",
                "sourceRelationalDatabaseName": "exclusive-source-database",
            }),
            &[
                "relationalDatabaseSnapshotName",
                "sourceRelationalDatabaseName",
            ],
        ),
        (
            "a database restore asking for both a time and the latest restorable one",
            "CreateRelationalDatabaseFromSnapshot",
            json!({
                "relationalDatabaseName": "exclusive-database",
                "sourceRelationalDatabaseName": "exclusive-source-database",
                "restoreTime": RESTORE_TIME,
                "useLatestRestorableTime": true,
            }),
            &["restoreTime", "useLatestRestorableTime"],
        ),
    ];

    for (case, operation, request, parameters) in rows {
        let expected = only_one_parameter_message(parameters);
        let (status, refused) = emulator.call(operation, request.clone()).await;
        assert_refusal(
            case,
            status,
            &refused,
            INVALID_INPUT,
            INVALID_PARAMS,
            &expected,
        );

        // The refusal is about the SET: the same request carrying only the first
        // of the two parameters is answered about something else (nothing
        // resolves the source it names), never about parameters that cannot
        // stand together.
        let mut one_of_them = request.clone();
        one_of_them
            .as_object_mut()
            .expect("the request is an object")
            .remove(parameters[parameters.len() - 1]);
        let (_, answered) = emulator.call(operation, one_of_them).await;
        assert_ne!(
            answered["message"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected one of the parameters alone not to break the set, got \
             {answered:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A value outside the domain of the attribute the request named
// ---------------------------------------------------------------------------

/// The sentence an `attributeValue` that is no value of the attribute the request
/// named is refused with: fixed text around the request's own `attributeValue`,
/// single-quoted, and the `attributeName` it named.
///
/// SOURCE: the recorded refusal of an `UpdateLoadBalancerAttribute` that set the
/// session-stickiness cookie duration to a word. One sentence for every member of
/// the modelled `LoadBalancerAttributeName` enum
/// (`smithy_query(query="shape",shape="LoadBalancerAttributeName")`): the
/// attribute whose domain was missed is a variable part of it, not a wording of
/// its own.
fn invalid_attribute_value_message(attribute_value: &str, attribute_name: &str) -> String {
    format!("The given attributeValue '{attribute_value}' is invalid for {attribute_name}.")
}

/// RULE: an `attributeValue` outside the domain the attribute the request named
/// documents is refused with that one sentence, whichever attribute it named and
/// however the value misses that domain, and the load balancer keeps every
/// configuration option it had.
#[tokio::test]
async fn an_attribute_value_outside_the_attributes_domain_names_the_value_and_the_attribute() {
    let emulator = Emulator::new();
    let name = "attribute-value-lb";
    emulator
        .ok(
            "CreateLoadBalancer",
            json!({"loadBalancerName": name, "instancePort": 80}),
        )
        .await;
    let options = |body: &Value| body["loadBalancer"]["configurationOptions"].clone();
    let before = options(
        &emulator
            .ok("GetLoadBalancer", json!({"loadBalancerName": name}))
            .await,
    );

    // (attribute, the value sent) — one row per member of the modelled enum, the
    // rows differing along how the value misses the attribute's own domain: a
    // path of nothing but whitespace, a word and a number where a boolean
    // belongs, a word and each step past each published bound where an integer in
    // range belongs, and a policy name the published catalog does not report.
    let rows: &[(&str, &str)] = &[
        ("HealthCheckPath", "   "),
        ("SessionStickinessEnabled", "yes"),
        ("HttpsRedirectionEnabled", "1"),
        ("SessionStickiness_LB_CookieDurationSeconds", "not-a-number"),
        ("SessionStickiness_LB_CookieDurationSeconds", "0"),
        ("SessionStickiness_LB_CookieDurationSeconds", "604801"),
        ("TlsPolicyName", "TLS-FS-1-2-Res-2099-01"),
    ];
    for (attribute, value) in rows {
        let (status, refused) = emulator
            .call(
                "UpdateLoadBalancerAttribute",
                json!({
                    "loadBalancerName": name,
                    "attributeName": attribute,
                    "attributeValue": value,
                }),
            )
            .await;
        assert_refusal(
            &format!("{attribute} set to {value:?}"),
            status,
            &refused,
            INVALID_INPUT,
            INVALID_PARAMS,
            &invalid_attribute_value_message(value, attribute),
        );
    }

    // Nothing the refused calls asked for was written: every configuration option
    // is the one the create left.
    let after = options(
        &emulator
            .ok("GetLoadBalancer", json!({"loadBalancerName": name}))
            .await,
    );
    assert_eq!(
        after, before,
        "case the refused calls: expected the load balancer's options untouched, got {after:?}"
    );

    // A value each attribute DOES admit is served, so the refusals above are
    // about the value rather than about the call.
    for (attribute, value) in [
        ("HealthCheckPath", "/health"),
        ("SessionStickinessEnabled", "true"),
        ("HttpsRedirectionEnabled", "false"),
        ("SessionStickiness_LB_CookieDurationSeconds", "600"),
        ("TlsPolicyName", "TLS-FS-1-2-Res-2019-08"),
    ] {
        let (status, body) = emulator
            .call(
                "UpdateLoadBalancerAttribute",
                json!({
                    "loadBalancerName": name,
                    "attributeName": attribute,
                    "attributeValue": value,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {attribute} set to {value:?}: expected it to be served, got {status} {body:?}"
        );
    }
}
