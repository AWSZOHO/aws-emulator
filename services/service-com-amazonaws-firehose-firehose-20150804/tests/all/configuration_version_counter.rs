// SPDX-License-Identifier: CC0-1.0

//! The stream's version counter — `DeliveryStreamDescription$VersionId`, the token a
//! conditional update states as `CurrentDeliveryStreamVersionId` — across the calls that
//! change a stream's stored configuration and the calls that do not.
//!
//! The rule under test: every ACCEPTED call that leaves a stream's stored configuration
//! different from the one its caller read advances that stream's version counter by
//! exactly one, `DescribeDeliveryStream` reports the current counter as a decimal string,
//! and a call that changes no configuration — a refused one, a tag write, a read, and the
//! clock settling a change already accepted — leaves it where it was.
//!
//! The harness ([`Emulator`]) comes from the lifecycle suite beside this one.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{error_code, Emulator};

/// What a step of the table knows about the stream it acts on: the current version the
/// stream reports and the id of its sole destination, so a conditional update can state
/// both.
struct StreamRef {
    name: String,
    version: String,
    destination_id: String,
}

/// One step of the table: a call made on the stream, and what it does to the counter.
struct Step {
    case: &'static str,
    operation: &'static str,
    /// The request body, built against the stream as it stands when the step runs.
    body: fn(&StreamRef) -> Value,
    expected_status: u16,
    /// Whether this call is an accepted configuration mutation, and so advances the
    /// counter by one.
    advances: bool,
    /// The `DeliveryStreamEncryptionConfiguration$Status` the clock owes after this step,
    /// waited out before the counter is read again: settling a change that was already
    /// accepted is the same change coming to rest, so it must move nothing.
    settles_to: Option<&'static str>,
}

/// `(VersionId, DestinationId)` of a stream's sole destination.
async fn version_and_destination(emulator: &Emulator, stream: &str) -> (String, String) {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "describe {stream}: got {described:?}");
    let description = &described["DeliveryStreamDescription"];
    let version = description["VersionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // `DeliveryStreamVersionId` is a decimal number: @pattern ^[0-9]+$, @length 1..50
    // (smithy_query(query="shape",shape="DeliveryStreamVersionId")).
    assert!(
        !version.is_empty()
            && version.len() <= 50
            && version.chars().all(|digit| digit.is_ascii_digit()),
        "describe {stream}: VersionId is a decimal string, got {version:?}"
    );
    let destination_id = description["Destinations"][0]["DestinationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    (version, destination_id)
}

/// The version a stream reports, as the number it spells.
async fn version_of(emulator: &Emulator, stream: &str) -> u64 {
    let (version, _) = version_and_destination(emulator, stream).await;
    version.parse().expect("VersionId is a decimal number")
}

/// Create `stream` with the smallest valid Amazon S3 destination and wait for the
/// `CREATING` -> `ACTIVE` span the clock owes it, so a configuration call is served.
async fn active_stream(emulator: &Emulator, stream: &str) {
    emulator.create_stream(stream, None).await;
    emulator.await_active(stream).await;
}

#[tokio::test]
async fn only_an_accepted_configuration_mutation_advances_the_version_counter() {
    // One row per kind of call, run in order against the same stream: the mutations the
    // service accepts (an SSE enable with and without an explicit CMK, an SSE disable, a
    // destination update) and the calls that change no configuration (a refused SSE
    // disable, a refused conditional update, a tag write, a tag removal, a read).
    let steps: Vec<Step> = vec![
        Step {
            case: "a tag write",
            operation: "TagDeliveryStream",
            body: |stream| {
                json!({
                    "DeliveryStreamName": stream.name,
                    "Tags": [{ "Key": "team", "Value": "data" }],
                })
            },
            expected_status: 200,
            advances: false,
            settles_to: None,
        },
        Step {
            case: "an SSE enable that names no CMK",
            operation: "StartDeliveryStreamEncryption",
            body: |stream| json!({ "DeliveryStreamName": stream.name }),
            expected_status: 200,
            advances: true,
            settles_to: Some("ENABLED"),
        },
        Step {
            // "Even if encryption is currently enabled for a Firehose stream, you can
            // still invoke this operation on it to change the ARN of the CMK or both its
            // type and ARN": the service accepts the call and puts the stream's SSE back
            // into the transient `ENABLING` status, so it writes a new encryption
            // configuration over the one the caller read — an accepted mutation whichever
            // CMK it names.
            case: "a repeated SSE enable on an already encrypted stream",
            operation: "StartDeliveryStreamEncryption",
            body: |stream| {
                json!({
                    "DeliveryStreamName": stream.name,
                    "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
                })
            },
            expected_status: 200,
            advances: true,
            settles_to: Some("ENABLED"),
        },
        Step {
            case: "an SSE disable",
            operation: "StopDeliveryStreamEncryption",
            body: |stream| json!({ "DeliveryStreamName": stream.name }),
            expected_status: 200,
            advances: true,
            settles_to: Some("DISABLED"),
        },
        Step {
            case: "an SSE disable refused because SSE is already off",
            operation: "StopDeliveryStreamEncryption",
            body: |stream| json!({ "DeliveryStreamName": stream.name }),
            expected_status: 400,
            advances: false,
            settles_to: None,
        },
        Step {
            case: "a destination update",
            operation: "UpdateDestination",
            body: |stream| {
                json!({
                    "DeliveryStreamName": stream.name,
                    "CurrentDeliveryStreamVersionId": stream.version,
                    "DestinationId": stream.destination_id,
                    "S3DestinationUpdate": { "Prefix": "updated/" },
                })
            },
            expected_status: 200,
            advances: true,
            settles_to: None,
        },
        Step {
            case: "a destination update stating a version the stream has moved past",
            operation: "UpdateDestination",
            body: |stream| {
                json!({
                    "DeliveryStreamName": stream.name,
                    "CurrentDeliveryStreamVersionId": "1",
                    "DestinationId": stream.destination_id,
                    "S3DestinationUpdate": { "Prefix": "never-applied/" },
                })
            },
            expected_status: 400,
            advances: false,
            settles_to: None,
        },
        Step {
            case: "a tag removal",
            operation: "UntagDeliveryStream",
            body: |stream| {
                json!({ "DeliveryStreamName": stream.name, "TagKeys": ["team"] })
            },
            expected_status: 200,
            advances: false,
            settles_to: None,
        },
        Step {
            case: "a read",
            operation: "DescribeDeliveryStream",
            body: |stream| json!({ "DeliveryStreamName": stream.name }),
            expected_status: 200,
            advances: false,
            settles_to: None,
        },
    ];

    let emulator = Emulator::new();
    let name = "version-counter";
    active_stream(&emulator, name).await;

    // A freshly created stream starts at the first version.
    let mut version = version_of(&emulator, name).await;
    assert_eq!(
        version, 1,
        "a freshly created stream is at its first version, got {version}"
    );

    let mut accepted_mutations = 0u64;
    for step in steps {
        let (reported, destination_id) = version_and_destination(&emulator, name).await;
        let stream = StreamRef {
            name: name.to_string(),
            version: reported,
            destination_id,
        };
        let (status, body) = emulator.call(step.operation, (step.body)(&stream)).await;
        assert_eq!(
            status, step.expected_status,
            "case {:?}: expected HTTP {}, got {status} {body:?}",
            step.case, step.expected_status
        );
        if status != 200 {
            // A refusal is a modelled error, so the counter it leaves alone is the
            // counter of a call the service really did not act on.
            assert!(
                !error_code(&body).starts_with("no __type"),
                "case {:?}: expected a modelled error, got {body:?}",
                step.case
            );
        }
        if let Some(settled) = step.settles_to {
            emulator
                .await_reported(
                    name,
                    "DeliveryStreamDescription/DeliveryStreamEncryptionConfiguration/Status",
                    settled,
                )
                .await;
        }

        if step.advances {
            accepted_mutations += 1;
        }
        let expected = version + u64::from(step.advances);
        let actual = version_of(&emulator, name).await;
        assert_eq!(
            actual, expected,
            "case {:?}: expected VersionId {expected} after the call, got {actual}",
            step.case
        );
        version = actual;
    }

    // And the counter the whole run arrives at is the first version plus one per accepted
    // mutation: it advanced by one each time and never by anything else.
    assert_eq!(
        version,
        1 + accepted_mutations,
        "expected the counter to be the first version plus one per accepted mutation \
         ({accepted_mutations}), got {version}"
    );
}

#[tokio::test]
async fn every_encryption_round_trip_advances_the_version_counter_twice() {
    // The counter advances once per accepted encryption call, so N enable/disable round
    // trips move it by 2N whichever CMK each enable asks for. The rows differ in how many
    // round trips they make and in the configuration the enable carries.
    let cases: Vec<(&str, u64, Option<Value>)> = vec![
        ("one round trip, no configuration", 1, None),
        (
            "two round trips, an explicit service-owned CMK",
            2,
            Some(json!({ "KeyType": "AWS_OWNED_CMK" })),
        ),
    ];

    for (index, (case, rounds, configuration)) in cases.into_iter().enumerate() {
        let emulator = Emulator::new();
        let name = format!("encryption-rounds-{index}");
        active_stream(&emulator, &name).await;
        let created = version_of(&emulator, &name).await;

        for round in 0..rounds {
            let mut request = json!({ "DeliveryStreamName": name });
            if let Some(configuration) = configuration.clone() {
                request["DeliveryStreamEncryptionConfigurationInput"] = configuration;
            }
            let (status, started) = emulator
                .call("StartDeliveryStreamEncryption", request)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} round {round}: start got {started:?}"
            );
            // The enable is asynchronous, so the counter moves on the CALL and not on the
            // settling: a caller reading straight after it already sees the new version.
            let enabling = version_of(&emulator, &name).await;
            assert_eq!(
                enabling,
                created + round * 2 + 1,
                "case {case:?} round {round}: expected VersionId {} right after the \
                 enable, got {enabling}",
                created + round * 2 + 1
            );
            emulator
                .await_reported(
                    &name,
                    "DeliveryStreamDescription/DeliveryStreamEncryptionConfiguration/Status",
                    "ENABLED",
                )
                .await;
            let settled = version_of(&emulator, &name).await;
            assert_eq!(
                settled, enabling,
                "case {case:?} round {round}: settling to ENABLED is the accepted change \
                 coming to rest, so it leaves VersionId at {enabling}, got {settled}"
            );

            let (status, stopped) = emulator
                .call(
                    "StopDeliveryStreamEncryption",
                    json!({ "DeliveryStreamName": name }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} round {round}: stop got {stopped:?}"
            );
            emulator
                .await_reported(
                    &name,
                    "DeliveryStreamDescription/DeliveryStreamEncryptionConfiguration/Status",
                    "DISABLED",
                )
                .await;
        }

        let after = version_of(&emulator, &name).await;
        assert_eq!(
            after,
            created + rounds * 2,
            "case {case:?}: expected VersionId {} after {rounds} enable/disable round \
             trips, got {after}",
            created + rounds * 2
        );

        // The destination the stream delivers to is unchanged by an encryption round
        // trip, so the version the counter arrived at is the one a conditional update has
        // to state — and the one before it is not.
        let (version, destination_id) = version_and_destination(&emulator, &name).await;
        let (status, refused) = emulator
            .call(
                "UpdateDestination",
                json!({
                    "DeliveryStreamName": name,
                    "CurrentDeliveryStreamVersionId": created.to_string(),
                    "DestinationId": destination_id,
                    "S3DestinationUpdate": { "Prefix": "stale/" },
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an update stating the pre-round-trip version is refused, got \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ConcurrentModificationException",
            "case {case:?}: got {refused:?}"
        );
        let (status, accepted) = emulator
            .call(
                "UpdateDestination",
                json!({
                    "DeliveryStreamName": name,
                    "CurrentDeliveryStreamVersionId": version,
                    "DestinationId": destination_id,
                    "S3DestinationUpdate": { "Prefix": "after-the-round-trip/" },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an update stating the version the round trips left is served, \
             got {accepted:?}"
        );
    }
}
