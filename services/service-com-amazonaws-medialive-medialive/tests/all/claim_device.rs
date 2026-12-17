// SPDX-License-Identifier: CC0-1.0

//! `ClaimDevice` — the claim that brings an AWS Elemental Link device into this
//! account ("After the request succeeds, you will own the device"), end to end
//! over the restJson1 wire, together with the `DescribeInputDevice` and
//! `ListInputDevices` reads that prove what it persisted.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted
//! is the emulator's wire behaviour and not an internal function's return value.
//!
//! The suites are TABLES: one claim of one `hd-`-prefixed device in one region
//! is ONE row of them. The `DescribeInputDevice` reader is the
//! `input_device_maintenance_window` suite's, so the two suites cannot disagree
//! about how a device is read back.
//!
//! A claim RESOLVES the unit it names ("an AWS Elemental device that you have
//! purchased from a third-party vendor"), and the purchase that puts a unit in
//! the account's reach is told to the service out of band rather than through an
//! operation of its own, exactly as a Link unit sending a thumbnail is: a suite
//! whose rule is about what a claim persists therefore stocks the unit through
//! the store's own seam (`crate::wire::stock_claimable_device`) and then claims
//! it over the wire. How an id that resolves to NO unit is refused is the last
//! rule below, beside the same rule for the eleven operations that carry an
//! `InputDeviceId` (`crate::input_device_id_resolution`).

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{input_device_type_for_id, MAX_INPUT_DEVICES};

use crate::input_device_maintenance_window::{describe_device_in, device_in};
use crate::wire::{
    call_in_region, error_code, error_message, medialive, stock_claimable_device, Medialive,
    ACCOUNT, DEFAULT_REGION,
};

/// The URI `ClaimDevice` is bound to
/// (`smithy_query(query="operation", operation="ClaimDevice")`: POST
/// /prod/claimDevice).
const CLAIM_DEVICE: &str = "/prod/claimDevice";

/// The collection URI `ListInputDevices` is bound to
/// (`smithy_query(query="operation", operation="ListInputDevices")`: GET
/// /prod/inputDevices).
const DEVICES: &str = "/prod/inputDevices";

/// `ClaimDevice` on one device id, signed for `region`.
async fn claim(
    router: &Medialive,
    region: &str,
    id: &str,
) -> (u16, Value) {
    call_in_region(router, region, "POST", CLAIM_DEVICE, Some(json!({ "id": id }))).await
}

/// The same claim of a unit `region`'s inventory holds: a claim resolves the
/// unit it names, and the purchase that put one in the inventory reaches the
/// service out of band (`crate::wire::stock_claimable_device`), so a suite whose
/// rule is about what a claim PERSISTS stocks the unit first and then claims it
/// over the wire, the way a client brings one in.
async fn claim_stocked(router: &Medialive, region: &str, id: &str) -> (u16, Value) {
    stock_claimable_device(router, region, id);
    claim(router, region, id).await
}

/// The device ids this account holds IN `region`, as `ListInputDevices` reports
/// them. The pagination rule is the listing suite's; this suite walks every page
/// — the listing's published page ceiling is below the store's own bound — to see
/// WHICH devices a claim registered, and where.
async fn claimed_ids_in(router: &Medialive, case: &str, region: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let uri = match &next {
            Some(token) => format!("{DEVICES}?nextToken={token}"),
            None => DEVICES.to_string(),
        };
        let (status, body) = call_in_region(router, region, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListInputDevices in {region}: expected 200, got {status}: {body}"
        );
        ids.extend(
            body["inputDevices"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected an inputDevices list, got {body}"))
                .iter()
                .map(|listed| listed["id"].as_str().unwrap_or_default().to_string()),
        );
        match body["nextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => break,
        }
    }
    ids
}

/// One row of the claim table: a device id, the region the claim is signed for,
/// and the `InputDeviceType` the id's documented prefix names.
struct Row {
    case: &'static str,
    region: &'static str,
    id: &'static str,
    device_type: &'static str,
}

/// Rule: `ClaimDevice` registers, in the region the request was signed for, the
/// device its `Id` resolves to in that region's inventory and nothing else — the
/// id is the unit's own, so it is persisted exactly as the request spelled it,
/// the device's `Type` is the one its documented id prefix names, its ARN names
/// that region, and the response itself carries no members
/// (`ClaimDeviceResponse` models none). The device belongs to that region alone:
/// no other region's endpoint reads it or lists it.
///
/// The rows differ along what the rule generalises over: both
/// `InputDeviceType`s, the case the id prefix is spelled in, the length and
/// character class of the unit identifier after it, and the region the claim is
/// signed for — because the rule is about whatever device id a claim names,
/// wherever it is signed, rather than about any one device, id or region.
#[tokio::test]
async fn a_claim_registers_the_device_its_id_names_in_the_region_it_was_signed_for() {
    // The `InputDeviceType` values are the model's own
    // (`smithy_query(query="shape", shape="InputDeviceType")`: HD | UHD), and
    // every one of them is exercised.
    let table: [Row; 4] = [
        Row {
            case: "the hd device the id member documents",
            region: DEFAULT_REGION,
            id: "hd-123456789abcdef",
            device_type: "HD",
        },
        Row {
            case: "a uhd device claimed in another region",
            region: "eu-west-1",
            id: "uhd-0a1b2c3d4e5f6071",
            device_type: "UHD",
        },
        Row {
            case: "an hd device whose label is printed in upper case",
            region: "ap-northeast-1",
            id: "HD-A1B2",
            device_type: "HD",
        },
        Row {
            case: "a uhd device with a long identifier",
            region: "us-east-1",
            id: "uhd-00112233445566778899aabbccddeeff",
            device_type: "UHD",
        },
    ];

    for Row {
        case,
        region,
        id,
        device_type,
    } in table
    {
        let router = medialive();

        // Nothing holds the device before the claim, so what a later read
        // reports is what the claim persisted: until then the id resolves to no
        // device and the read refuses it (`crate::input_device_id_resolution`).
        let (status, before) = describe_device_in(&router, region, id).await;
        assert_eq!(
            status, 422,
            "case {case:?}: expected the id to resolve to no device before the claim, got {status}: {before}"
        );

        let (status, claimed) = claim_stocked(&router, region, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ClaimDevice({id}): expected 200, got {status}: {claimed}"
        );
        assert!(
            claimed.as_object().is_some_and(|members| members.is_empty()) || claimed.is_null(),
            "case {case:?}: expected a response with no members, got {claimed}"
        );

        let stored = device_in(&router, case, region, id).await;
        assert_eq!(
            stored["id"],
            json!(id),
            "case {case:?}: expected the device to be stored under the id the claim spelled, got {:?}",
            stored["id"]
        );
        assert_eq!(
            stored["type"],
            json!(device_type),
            "case {case:?}: expected the InputDeviceType the id prefix names, got {:?}",
            stored["type"]
        );
        assert_eq!(
            stored["arn"],
            json!(format!("arn:aws:medialive:{region}:{ACCOUNT}:inputDevice:{id}")),
            "case {case:?}: expected an ARN in the region the claim was signed for, got {:?}",
            stored["arn"]
        );

        assert_eq!(
            claimed_ids_in(&router, case, region).await,
            vec![id.to_string()],
            "case {case:?}: expected the claim to register exactly the device it named"
        );

        // The claim registered the device in ITS region, so another region's
        // endpoint neither reads it nor lists it: there the id resolves to no
        // device at all, which that read refuses as an id it will not process
        // (`crate::input_device_id_resolution`).
        let elsewhere = other_region(region);
        let (status, described) = describe_device_in(&router, elsewhere, id).await;
        assert_eq!(
            status, 422,
            "case {case:?}: expected {elsewhere} to hold no device {id}, got {status}: {described}"
        );
        assert_eq!(
            claimed_ids_in(&router, case, elsewhere).await,
            Vec::<String>::new(),
            "case {case:?}: expected {elsewhere} to list no device of {region}"
        );
    }
}

/// A region that is not `region`, for an assertion about what one region's
/// endpoint cannot see of another's.
fn other_region(region: &str) -> &'static str {
    if region == "eu-west-3" {
        "ca-central-1"
    } else {
        "eu-west-3"
    }
}

/// One row of the repeated-claim table: the device claimed first, and the region
/// the second claim of it is signed for.
struct Repeat {
    case: &'static str,
    id: &'static str,
    first_region: &'static str,
    second_region: &'static str,
}

/// Rule: a claim of a device the account already owns IN THE REGION the claim is
/// signed for is IDEMPOTENT — the promise that you own the device already holds
/// there, so the second claim succeeds and leaves the stored device exactly as it
/// is (ARN included, so the region the first claim recorded is not re-written)
/// and registers no second device in that region. A claim signed for ANOTHER
/// region registers the device in that region instead, under that region's ARN,
/// and leaves the first region's device exactly as it was: a regional endpoint
/// answers out of its own region's resources and has no view of another's.
///
/// The rows differ in the device's type and in whether the repeat is signed for
/// the same region as the first claim, because the rule is about a device the
/// account already owns rather than about any one claim pair.
#[tokio::test]
async fn a_repeated_claim_leaves_the_device_the_account_already_owns_as_it_is() {
    let table: [Repeat; 3] = [
        Repeat {
            case: "the same region twice",
            id: "hd-abcdef0123456789",
            first_region: DEFAULT_REGION,
            second_region: DEFAULT_REGION,
        },
        Repeat {
            case: "a uhd device re-claimed in another region",
            id: "uhd-abcdef0123456789",
            first_region: DEFAULT_REGION,
            second_region: "eu-central-1",
        },
        Repeat {
            case: "an hd device first claimed outside the default region",
            id: "hd-0f1e2d3c",
            first_region: "sa-east-1",
            second_region: "us-east-2",
        },
    ];

    for Repeat {
        case,
        id,
        first_region,
        second_region,
    } in table
    {
        let router = medialive();

        let (status, claimed) = claim_stocked(&router, first_region, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ClaimDevice({id}): expected 200, got {status}: {claimed}"
        );
        let stored = device_in(&router, case, first_region, id).await;

        let (status, repeated) = claim_stocked(&router, second_region, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a repeated claim to succeed, got {status}: {repeated}"
        );
        assert_eq!(
            device_in(&router, case, first_region, id).await,
            stored,
            "case {case:?}: expected the repeated claim to change nothing about the device the first region holds"
        );
        assert_eq!(
            claimed_ids_in(&router, case, first_region).await,
            vec![id.to_string()],
            "case {case:?}: expected the repeated claim to register no second device"
        );
        // The second claim's own region holds the device it claimed, under an
        // ARN naming that region — the same device id in the region whose
        // endpoint took the claim.
        let second = device_in(&router, case, second_region, id).await;
        assert_eq!(
            second["arn"],
            json!(format!(
                "arn:aws:medialive:{second_region}:{ACCOUNT}:inputDevice:{id}"
            )),
            "case {case:?}: expected the device the second region holds to carry its own region's ARN, got {:?}",
            second["arn"]
        );
        assert_eq!(
            claimed_ids_in(&router, case, second_region).await,
            vec![id.to_string()],
            "case {case:?}: expected the second region to hold exactly the device it claimed"
        );
    }
}

/// Rule: the device store is BOUNDED, so once it holds as many devices as it
/// keeps a claim of a unit that is not already in it is refused with the
/// operation's own modelled `TooManyRequestsException` (HTTP 429) and registers
/// nothing, while a claim of a device the account already owns still succeeds —
/// it needs no room.
#[tokio::test]
async fn a_claim_past_the_stores_bound_is_refused_and_registers_nothing() {
    let router = medialive();
    let case = "a full device store";

    // Both documented id prefixes, so the full store is not one device type's.
    let ids: Vec<String> = (0..MAX_INPUT_DEVICES)
        .map(|index| {
            let prefix = if index % 2 == 0 { "hd" } else { "uhd" };
            format!("{prefix}-full{index:04}")
        })
        .collect();
    for id in &ids {
        let (status, claimed) = claim_stocked(&router, DEFAULT_REGION, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ClaimDevice({id}): expected 200 while there is room, got {status}: {claimed}"
        );
    }

    let full = claimed_ids_in(&router, case, DEFAULT_REGION).await;
    assert_eq!(
        full.len(),
        MAX_INPUT_DEVICES,
        "case {case:?}: expected the store to hold {MAX_INPUT_DEVICES} devices, got {}",
        full.len()
    );

    // One more device, of either documented type: the inventory holds the unit,
    // and the store has no room for it.
    for id in ["hd-overflow0001", "uhd-overflow0001"] {
        let (status, refused) = claim_stocked(&router, DEFAULT_REGION, id).await;
        assert_eq!(
            status, 429,
            "case {case:?}: expected a claim past the bound to be refused, got {status}: {refused}"
        );
        assert_eq!(
            error_code(status, &refused),
            "TooManyRequestsException",
            "case {case:?}: expected the operation's modelled TooManyRequestsException, got {refused}"
        );
        let (status, described) = describe_device_in(&router, DEFAULT_REGION, id).await;
        assert_eq!(
            status, 422,
            "case {case:?}: expected the refused claim to register nothing, got {status}: {described}"
        );
    }

    // A device already owned is still claimable, and still unchanged.
    let owned = &ids[0];
    let stored = device_in(&router, case, DEFAULT_REGION, owned).await;
    let (status, repeated) = claim_stocked(&router, DEFAULT_REGION, owned).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a claim of an owned device to succeed with the store full, got {status}: {repeated}"
    );
    assert_eq!(
        device_in(&router, case, DEFAULT_REGION, owned).await,
        stored,
        "case {case:?}: expected the owned device to be left as it is"
    );
    assert_eq!(
        claimed_ids_in(&router, case, DEFAULT_REGION).await,
        full,
        "case {case:?}: expected the refused and repeated claims to leave the store as it was"
    );
}

/// The status, error class and whole message a claim of an id that resolves to
/// no unit earns. `NotFoundException` and `UnprocessableEntityException` are
/// both modelled on this operation (`smithy_query(query="operation",
/// operation="ClaimDevice")`), at `@httpError` 404 and 422; the messages are the
/// fixed text AWS words each refusal with, and the claim's not-found sentence is
/// the operation's own rather than the one every `InputDeviceId` operation
/// carries ("InputDevice not found", `crate::input_device_id_resolution`).
struct Refusal {
    status: u16,
    code: &'static str,
    message: &'static str,
}

/// The answer an id OF the published device-id form that resolves to no unit
/// earns: a device that is not there.
const NO_SUCH_DEVICE: Refusal = Refusal {
    status: 404,
    code: "NotFoundException",
    message: "device not found",
};

/// The answer an id OUTSIDE that form earns: it is no unit id at all, so the
/// request itself is what cannot be processed.
const UNPROCESSABLE_ID: Refusal = Refusal {
    status: 422,
    code: "UnprocessableEntityException",
    message: "invalid id",
};

/// One row of the unresolved-claim table: the id the claim names, and how the
/// service answers it.
struct Unresolved {
    case: &'static str,
    id: &'static str,
    refusal: &'static Refusal,
}

/// Rule: a claim brings in a device that EXISTS, so `ClaimDevice` resolves its
/// `Id` against the units this account can claim in the region the request was
/// signed for — the devices it already holds and the units it was sold — and an
/// id that resolves to none registers NOTHING and is refused by the form of the
/// id: an id of the published device-id form is a device that is not there (HTTP
/// 404 `NotFoundException`, the fixed message "device not found"), and an id
/// outside that form is no unit id at all (HTTP 422
/// `UnprocessableEntityException`, the fixed message "invalid id") — the same
/// classification every operation that names a device id applies, worded as this
/// operation words it.
///
/// The rows differ along what the rule generalises over: both `InputDeviceType`
/// prefixes, the case the prefix is printed in, each side of the published
/// identifier's length boundary, a unit identifier of the published length that
/// is not hexadecimal, an id with a prefix but no unit identifier, an id that is
/// no Link id at all, and a unit stocked in ANOTHER region — because what a
/// claim resolves against is the inventory of its own region, and a device the
/// account does hold is the control the first suite above covers.
#[tokio::test]
async fn a_claim_of_a_unit_the_account_cannot_claim_registers_nothing() {
    // The published device-id form is a type prefix followed by the unit's
    // twenty-four-character hexadecimal identifier
    // (`state::DEVICE_UNIT_IDENTIFIER_CHARS`), so it is spanned on each side of
    // that boundary and on a non-hexadecimal identifier of the same length.
    let table: [Unresolved; 10] = [
        Unresolved {
            case: "an hd id of the published form",
            id: "hd-0123456789abcdef01234567",
            refusal: &NO_SUCH_DEVICE,
        },
        Unresolved {
            case: "a uhd id of the published form",
            id: "uhd-ffffffffffffffffffffffff",
            refusal: &NO_SUCH_DEVICE,
        },
        Unresolved {
            case: "a published-form id whose label is printed in upper case",
            id: "HD-0123456789ABCDEF01234567",
            refusal: &NO_SUCH_DEVICE,
        },
        Unresolved {
            case: "one character short of the published identifier",
            id: "hd-0123456789abcdef0123456",
            refusal: &UNPROCESSABLE_ID,
        },
        Unresolved {
            case: "one character over the published identifier",
            id: "hd-0123456789abcdef012345678",
            refusal: &UNPROCESSABLE_ID,
        },
        Unresolved {
            case: "the published length, not hexadecimal",
            id: "uhd-0123456789abcdefghijklmn",
            refusal: &UNPROCESSABLE_ID,
        },
        Unresolved {
            case: "the hd id the member documents by example",
            id: "hd-123456789abcdef",
            refusal: &UNPROCESSABLE_ID,
        },
        Unresolved {
            case: "an id of neither Link form",
            id: "not-a-device",
            refusal: &UNPROCESSABLE_ID,
        },
        Unresolved {
            case: "an hd prefix with no unit identifier",
            id: "hd-",
            refusal: &UNPROCESSABLE_ID,
        },
        Unresolved {
            case: "a uhd prefix with no unit identifier",
            id: "uhd-",
            refusal: &UNPROCESSABLE_ID,
        },
    ];

    for Unresolved { case, id, refusal } in table {
        let router = medialive();
        // One device the account DOES hold, so what the refusal is about is the
        // id the claim named rather than an empty store, and the bystander is
        // there to be left alone.
        let bystander = "hd-bystander0001";
        let (status, claimed) = claim_stocked(&router, DEFAULT_REGION, bystander).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the bystander's claim to succeed, got {status}: {claimed}"
        );
        // The unit is stocked in ANOTHER region, which is no inventory of this
        // request's region: a resource belongs to the region its endpoint took
        // it in. An id that carries no Link type prefix names no unit anywhere,
        // so there is nothing to stock for it.
        if input_device_type_for_id(id).is_some() {
            stock_claimable_device(&router, "eu-west-1", id);
        }

        let (status, refused) = claim(&router, DEFAULT_REGION, id).await;
        assert_eq!(
            status, refusal.status,
            "case {case:?}: ClaimDevice({id}): expected {}, got {status}: {refused}",
            refusal.status
        );
        assert_eq!(
            error_code(status, &refused),
            refusal.code,
            "case {case:?}: expected {}, got {refused}",
            refusal.code
        );
        assert_eq!(
            error_message(&refused),
            refusal.message,
            "case {case:?}: expected the message {:?}, got {:?}",
            refusal.message,
            error_message(&refused)
        );

        // Nothing was registered: the id still resolves to no device, and the
        // listing reports the bystander alone.
        let (status, described) = describe_device_in(&router, DEFAULT_REGION, id).await;
        assert_eq!(
            status, refusal.status,
            "case {case:?}: expected the refused claim to register nothing, got {status}: {described}"
        );
        assert_eq!(
            claimed_ids_in(&router, case, DEFAULT_REGION).await,
            vec![bystander.to_string()],
            "case {case:?}: expected the refused claim to leave the store as it was"
        );
    }
}
