// SPDX-License-Identifier: CC0-1.0

//! How every MediaLive operation that addresses a Link device by its
//! `InputDeviceId` answers an id it cannot resolve to a device of this account.
//!
//! WHICH refusal such an id earns is a property of the ID rather than of the
//! operation that names it: the same id is refused the same way whether it is
//! read, configured, commanded or transferred, and whether the request asks for
//! the device or for its thumbnail sub-resource. What the id's FORM decides is
//! whether the answer reports a device that is not there (an id of the published
//! device-id form) or refuses the request as one the service will not process (an
//! id outside it). So the table below is the CROSS PRODUCT of the eleven
//! operations that carry an `InputDeviceId` and a set of ids nothing claimed,
//! spanning both sides of that form, and one claimed device is the control: the
//! same calls on it are not refused for their id.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value.
//!
//! The wire harness (`medialive`, `call`, `call_raw`, `error_code`,
//! `error_message`) and the claim helper are the crate's shared ones — reused,
//! not copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::input_device_maintenance_window::claim_device;
use crate::wire::{call, call_raw, error_code, error_message, medialive, DEFAULT_REGION};

/// The status an `InputDeviceId` outside the published device-id form earns:
/// "unprocessable entity", the `@httpError` of
/// `com.amazonaws.medialive#UnprocessableEntityException`
/// (`smithy_query(query="shape", shape="UnprocessableEntityException")`).
const UNPROCESSABLE: u16 = 422;

/// The error class that status carries, as a client reads it off the wire.
const UNPROCESSABLE_ENTITY: &str = "UnprocessableEntityException";

/// The whole message such a refusal carries: fixed text, naming neither the id
/// the request sent nor the operation that refused it.
const INVALID_ID: &str = "invalid id";

/// The status an `InputDeviceId` OF the published device-id form that this
/// account holds no device under earns: "not found", the `@httpError` of
/// `com.amazonaws.medialive#NotFoundException`.
const NOT_FOUND: u16 = 404;

/// The error class that status carries, as a client reads it off the wire.
const NOT_FOUND_EXCEPTION: &str = "NotFoundException";

/// The whole message that refusal carries: fixed text, naming no device.
const DEVICE_NOT_FOUND: &str = "InputDevice not found";

/// How one unresolvable id is answered: the status, the error class and the whole
/// message.
struct Refusal {
    status: u16,
    code: &'static str,
    message: &'static str,
}

/// The answer an id OUTSIDE the published device-id form earns.
const UNPROCESSABLE_ID: Refusal = Refusal {
    status: UNPROCESSABLE,
    code: UNPROCESSABLE_ENTITY,
    message: INVALID_ID,
};

/// The answer an id OF the published device-id form that resolves to no device
/// earns.
const ABSENT_DEVICE: Refusal = Refusal {
    status: NOT_FOUND,
    code: NOT_FOUND_EXCEPTION,
    message: DEVICE_NOT_FOUND,
};

/// One operation that addresses a device by its `InputDeviceId`, as a client
/// calls it.
struct Addressing {
    /// The operation's name, for the case label.
    op: &'static str,
    /// Its HTTP method and the path under `/prod/inputDevices/{InputDeviceId}`
    /// its binding adds (`smithy_query(query="operation", operation="<op>")`).
    method: &'static str,
    suffix: &'static str,
    /// The request body a client sends, for the two operations whose input
    /// carries members beside the id.
    body: fn() -> Option<Value>,
    /// What the SAME call answers on a device this account HAS claimed: the
    /// operation's success, or — for the three transfer resolutions, which need
    /// a transfer pending on the device — the modelled `ConflictException` (409)
    /// that says the device has none. Either way it is not a refusal of the id,
    /// which is what makes the 422 above about the id.
    on_a_claimed_device: u16,
}

/// No body: the operations whose only input member is the path id.
fn no_body() -> Option<Value> {
    None
}

/// The eleven operations an `InputDeviceId` reaches this service through
/// (`smithy_query(query="digest")`, the operations whose input carries the
/// `InputDeviceId` `@httpLabel`).
fn addressings() -> Vec<Addressing> {
    vec![
        Addressing {
            op: "DescribeInputDevice",
            method: "GET",
            suffix: "",
            body: no_body,
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "DescribeInputDeviceThumbnail",
            method: "GET",
            suffix: "/thumbnailData",
            body: no_body,
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "UpdateInputDevice",
            method: "PUT",
            suffix: "",
            body: || Some(json!({ "name": "refusal-probe" })),
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "StartInputDevice",
            method: "POST",
            suffix: "/start",
            body: no_body,
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "StopInputDevice",
            method: "POST",
            suffix: "/stop",
            body: no_body,
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "RebootInputDevice",
            method: "POST",
            suffix: "/reboot",
            body: no_body,
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "StartInputDeviceMaintenanceWindow",
            method: "POST",
            suffix: "/startInputDeviceMaintenanceWindow",
            body: no_body,
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "TransferInputDevice",
            method: "POST",
            suffix: "/transfer",
            // "The AWS account ID (12 digits) for the recipient of the device
            // transfer."
            body: || Some(json!({ "targetCustomerId": "111122223333" })),
            on_a_claimed_device: 200,
        },
        Addressing {
            op: "AcceptInputDeviceTransfer",
            method: "POST",
            suffix: "/accept",
            body: no_body,
            on_a_claimed_device: 409,
        },
        Addressing {
            op: "CancelInputDeviceTransfer",
            method: "POST",
            suffix: "/cancel",
            body: no_body,
            on_a_claimed_device: 409,
        },
        Addressing {
            op: "RejectInputDeviceTransfer",
            method: "POST",
            suffix: "/reject",
            body: no_body,
            on_a_claimed_device: 409,
        },
    ]
}

/// Issue one of those calls against `id` and read back its status and its JSON
/// body.
///
/// The thumbnail read is the one operation with a required `Accept` header
/// ("Indicates the requested type for the thumbnail"), so it is sent the way a
/// client sends it — through the harness's raw call, whose body is the image on
/// a success and the error envelope on a refusal.
async fn address(
    router: &MultiServiceRouter,
    addressing: &Addressing,
    id: &str,
) -> (u16, Value) {
    let uri = format!("/prod/inputDevices/{id}{}", addressing.suffix);
    if addressing.suffix == "/thumbnailData" {
        let (status, bytes, _headers) = call_raw(
            router,
            DEFAULT_REGION,
            addressing.method,
            &uri,
            (addressing.body)(),
            &[("accept", "image/jpeg")],
        )
        .await;
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        return (status, body);
    }
    call(router, addressing.method, &uri, (addressing.body)()).await
}

/// The id of the one device the control store holds.
const CLAIMED: &str = "hd-claimed000001";

/// The ids nothing claims, each differing from the rest along what the rule
/// generalises over: whether the id is of the PUBLISHED device-id form (a type
/// prefix followed by the unit's twenty-four-character hexadecimal identifier,
/// `DEVICE_UNIT_IDENTIFIER_CHARS`), which `InputDeviceType` prefix it carries,
/// how long and in which character class its unit identifier is, how near it
/// comes to the id of the device that DOES exist, and whether it is of a Link id
/// form at all ("The unique ID of this input device. For example,
/// hd-123456789abcdef").
///
/// The published form is tested on each side of its length boundary — one
/// character short, exactly at it, and one character over — and on a unit
/// identifier that is the right length but not hexadecimal, because the form is
/// what decides which refusal the id earns.
fn unresolvable_ids() -> Vec<(&'static str, &'static str, &'static Refusal)> {
    vec![
        // OF the published form: the account simply holds no such device.
        (
            "an hd id of the published form",
            "hd-0123456789abcdef01234567",
            &ABSENT_DEVICE,
        ),
        (
            "a uhd id of the published form",
            "uhd-ffffffffffffffffffffffff",
            &ABSENT_DEVICE,
        ),
        (
            "a published-form id whose label is printed in upper case",
            "HD-0123456789ABCDEF01234567",
            &ABSENT_DEVICE,
        ),
        // OUTSIDE it: not an id of a unit at all.
        (
            "one character short of the published identifier",
            "hd-0123456789abcdef0123456",
            &UNPROCESSABLE_ID,
        ),
        (
            "one character over the published identifier",
            "hd-0123456789abcdef012345678",
            &UNPROCESSABLE_ID,
        ),
        (
            "the published length, not hexadecimal",
            "hd-0123456789abcdefghijklmn",
            &UNPROCESSABLE_ID,
        ),
        (
            "the hd id the member documents by example",
            "hd-123456789abcdef",
            &UNPROCESSABLE_ID,
        ),
        ("a uhd id", "uhd-0a1b2c3d4e5f6071", &UNPROCESSABLE_ID),
        ("a short unit identifier", "hd-0f1e2d3c", &UNPROCESSABLE_ID),
        (
            "a 32-character unit identifier",
            "uhd-00112233445566778899aabbccddeeff",
            &UNPROCESSABLE_ID,
        ),
        (
            "a prefix of the claimed id",
            "hd-claimed00000",
            &UNPROCESSABLE_ID,
        ),
        (
            "the claimed id with one character more",
            "hd-claimed0000012",
            &UNPROCESSABLE_ID,
        ),
        // A device id is the unit's own identifier rather than a name this
        // service assigns, so it is matched as the claim spelled it.
        (
            "the claimed id in another case",
            "HD-Claimed000001",
            &UNPROCESSABLE_ID,
        ),
        ("an id of neither Link form", "not-a-device", &UNPROCESSABLE_ID),
        (
            "a prefix with no unit identifier",
            "hd-",
            &UNPROCESSABLE_ID,
        ),
    ]
}

/// Rule: an operation that addresses a Link device by its `InputDeviceId`
/// resolves that id against the devices this account holds, and answers one that
/// resolves to none by the FORM of the id: an id of the published device-id form
/// is a device that is not there (HTTP 404 `NotFoundException`, the fixed message
/// "InputDevice not found"), and an id outside that form is not an id of a unit
/// at all, so the request itself is what cannot be processed (HTTP 422
/// `UnprocessableEntityException`, the fixed message "invalid id"). Neither
/// reports a device.
///
/// The table is every such operation against every id above, because which
/// refusal an unresolvable id earns is a property of the ID and not of the
/// operation that names it, nor of whether the store holds other devices.
#[tokio::test]
async fn an_unresolvable_input_device_id_is_refused_by_its_form() {
    let router = medialive();
    // A device DOES exist, so the refusals below are about the id the request
    // sent and not about an empty store.
    claim_device(&router, "the control device", CLAIMED).await;
    let empty = medialive();

    for addressing in addressings() {
        for (shape, id, refusal) in unresolvable_ids() {
            for (store, holding) in [
                (&router, "a store holding another device"),
                (&empty, "an empty store"),
            ] {
                let case = format!("{}/{shape}/{holding}", addressing.op);
                let (status, body) = address(store, &addressing, id).await;
                assert_eq!(
                    status, refusal.status,
                    "case {case:?}: expected {} for {id:?}, got {status}: {body}",
                    refusal.status
                );
                assert_eq!(
                    error_code(status, &body),
                    refusal.code,
                    "case {case:?}: expected {} for {id:?}, got {body}",
                    refusal.code
                );
                assert_eq!(
                    error_message(&body),
                    refusal.message,
                    "case {case:?}: expected the fixed message {:?}, got {:?}",
                    refusal.message,
                    error_message(&body)
                );
                // The refusal says nothing about the id it was given and
                // reports no device.
                for member in ["id", "arn", "type", "validationErrors"] {
                    assert!(
                        body.get(member).is_none(),
                        "case {case:?}: expected the refusal to carry no {member}, got {body}"
                    );
                }
                assert!(
                    !error_message(&body).contains(id),
                    "case {case:?}: expected the message not to repeat the id, got {:?}",
                    error_message(&body)
                );
            }
        }
    }
}

/// Rule, the other side of it: an id the service CAN resolve is not refused —
/// the same eleven calls on a device this account claimed answer that
/// operation's own outcome, so the refusals above are about the id and not about
/// the operation.
#[tokio::test]
async fn the_same_calls_on_a_claimed_device_are_not_refused_for_their_id() {
    for addressing in addressings() {
        // One store per operation: the commands write the device, and what this
        // suite is about is how each of them answers a resolvable id.
        let router = medialive();
        claim_device(&router, addressing.op, CLAIMED).await;

        let (status, body) = address(&router, &addressing, CLAIMED).await;
        assert_eq!(
            status, addressing.on_a_claimed_device,
            "case {:?}: expected {} on a claimed device, got {status}: {body}",
            addressing.op, addressing.on_a_claimed_device
        );
        for refused in [UNPROCESSABLE_ENTITY, NOT_FOUND_EXCEPTION] {
            assert_ne!(
                error_code(status, &body),
                refused,
                "case {:?}: expected a resolvable id not to be refused, got {body}",
                addressing.op
            );
        }
    }
}

/// Rule: a refused request changes nothing — a refusal of the id leaves the
/// devices the account does hold exactly as they were, so the store a later
/// caller reads is the one the refused calls never reached.
#[tokio::test]
async fn refusing_the_id_leaves_the_stored_devices_alone() {
    let router = medialive();
    claim_device(&router, "the control device", CLAIMED).await;

    let (status, before) = call(&router, "GET", "/prod/inputDevices", None).await;
    assert_eq!(
        status, 200,
        "setup: ListInputDevices: expected 200, got {status}: {before}"
    );

    for addressing in addressings() {
        for (_shape, id, refusal) in unresolvable_ids() {
            let (status, body) = address(&router, &addressing, id).await;
            assert_eq!(
                status, refusal.status,
                "case {:?}/{id:?}: expected {}, got {status}: {body}",
                addressing.op, refusal.status
            );
        }
    }

    let (status, after) = call(&router, "GET", "/prod/inputDevices", None).await;
    assert_eq!(
        status, 200,
        "ListInputDevices after the refusals: expected 200, got {status}: {after}"
    );
    assert_eq!(
        after, before,
        "expected the refused calls to leave the listing alone, got {after}"
    );
}
