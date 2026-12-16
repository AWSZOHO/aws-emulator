// SPDX-License-Identifier: CC0-1.0

//! Associating a wireless GATEWAY with an AWS IoT thing, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded request:
//! `AssociateWirelessGatewayWithThing` resolves the gateway it addresses against this
//! service's own records and the thing against the plane that OWNS thing records, and stores
//! the pair on the gateway — so every reader of the gateway reports the `ThingArn` the request
//! named and the `ThingName` that ARN spells, and `GetWirelessGateway`'s `ThingName`
//! identifier kind resolves the gateway by that name. The binding is single-valued on the
//! GATEWAY and EXCLUSIVE on the THING: a gateway holds at most one thing, and pointing it at
//! another replaces what it held (204), while a thing is held by at most one gateway, so a
//! request naming a thing ANOTHER gateway holds is refused 409 `ConflictException` until that
//! holder releases it. A `ThingArn` that names no thing of that plane at all is refused 404
//! `ResourceNotFoundException`, as is an `Id` the account holds no gateway under, and a refused
//! call persists nothing.
//!
//! THIS assembly mounts AWS IoT Wireless alone, so nothing here can ANSWER whether the
//! registry holds a thing — and a question nothing answered refuses nothing, which is why a
//! well-formed thing ARN is accepted in every row below. The other half of the rule — the
//! registry's own answer deciding the association — is the same shared resolution the device
//! end uses, and is asserted in
//! `core/router/tests/all/iotwireless_device_thing_association.rs`.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are modules
//! of ONE test target, so `router`, `call`, `error_code` and `seed_gateway` are shared from
//! there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};
use super::wireless_gateway_task_lifecycle::seed_gateway;

/// The sentence a thing the AWS IoT registry does not hold is refused with. Spelled out here
/// rather than imported, so a changed sentence fails this suite.
const THING_NOT_FOUND: &str = "ThingName doesn't exist";

/// The sentence an `Id` the account holds no wireless gateway under is refused with — the one
/// fixed text every operation that addresses a gateway answers for a missing one — spelled out
/// for the same reason.
const GATEWAY_NOT_FOUND: &str = "Wireless Gateway doesn't exist";

/// The sentence an association naming a thing another wireless gateway already holds is
/// refused with, spelled out for the same reason.
const THING_ATTACHED_TO_OTHER_GATEWAY: &str = "ThingName was attached to other WirelessGateway";

/// `ThingName`'s modelled bound in the AWS IoT family (len 1..128), which is what bounds the
/// name a `ThingArn` can spell.
/// Source: `smithy_query(query="operation", operation="DescribeThing")` — `thingName`,
/// `length 1..128`, `pattern ^[a-zA-Z0-9:_-]+$`.
const MAX_THING_NAME_CHARS: usize = 128;

/// The create body one gateway of this suite is seeded from. The required `LoRaWAN` member
/// carries no settings, so no row claims a `GatewayEui` another row needs.
fn gateway_body(name: &str) -> Value {
    json!({ "Name": name, "LoRaWAN": {} })
}

/// `AssociateWirelessGatewayWithThing` over the wire.
async fn associate(
    router: &MultiServiceRouter,
    gateway_id: &str,
    thing_arn: &str,
) -> (StatusCode, Value) {
    call(
        router,
        Method::PUT,
        &format!("/wireless-gateways/{gateway_id}/thing"),
        Some(json!({ "ThingArn": thing_arn })),
    )
    .await
}

/// `DisassociateWirelessGatewayFromThing` over the wire.
async fn disassociate(router: &MultiServiceRouter, gateway_id: &str) -> (StatusCode, Value) {
    call(
        router,
        Method::DELETE,
        &format!("/wireless-gateways/{gateway_id}/thing"),
        None,
    )
    .await
}

/// `GetWirelessGateway` for one identifier kind.
async fn read_gateway(
    router: &MultiServiceRouter,
    identifier_type: &str,
    identifier: &str,
) -> (StatusCode, Value) {
    call(
        router,
        Method::GET,
        &format!("/wireless-gateways/{identifier}?identifierType={identifier_type}"),
        None,
    )
    .await
}

/// What `GetWirelessGateway` reports for the gateway `id`, which must resolve.
async fn gateway(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = read_gateway(router, "WirelessGatewayId", id).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: GetWirelessGateway({id}) must succeed, got {status} {body}"
    );
    body
}

/// One row of the table below: the `ThingArn` a request names, and the `ThingName` it spells
/// — `None` for a value that names no thing of the AWS IoT control plane at all.
struct Row {
    case: &'static str,
    thing_arn: String,
    names: Option<String>,
}

/// The rows: every form the rule generalises over — the partition, the Region, the
/// punctuation `ThingName` admits, the name at its published bound and one past it, a name
/// outside its character set, another resource type of the same vendor, another vendor, and
/// values that are no ARN at all.
fn rows() -> Vec<Row> {
    let longest = "a".repeat(MAX_THING_NAME_CHARS);
    let too_long = "a".repeat(MAX_THING_NAME_CHARS + 1);
    vec![
        Row {
            case: "a thing of this Region",
            thing_arn: "arn:aws:iot:us-west-2:000000000000:thing/gw-sensor-1".to_string(),
            names: Some("gw-sensor-1".to_string()),
        },
        Row {
            case: "a thing of another Region",
            thing_arn: "arn:aws:iot:eu-west-2:000000000000:thing/gw-sensor-eu".to_string(),
            names: Some("gw-sensor-eu".to_string()),
        },
        Row {
            case: "a thing of another partition, whose name carries the admitted punctuation",
            thing_arn: "arn:aws-us-gov:iot:us-gov-west-1:000000000000:thing/Gov_Gw-1".to_string(),
            names: Some("Gov_Gw-1".to_string()),
        },
        Row {
            case: "a name at the published length bound",
            thing_arn: format!("arn:aws:iot:us-west-2:000000000000:thing/{longest}"),
            names: Some(longest),
        },
        Row {
            case: "a name one character past that bound, which no reader addresses",
            thing_arn: format!("arn:aws:iot:us-west-2:000000000000:thing/{too_long}"),
            names: None,
        },
        Row {
            case: "a name outside the character set that shape admits",
            thing_arn: "arn:aws:iot:us-west-2:000000000000:thing/sp ace".to_string(),
            names: None,
        },
        Row {
            case: "a thing GROUP, which is another resource of the same vendor",
            thing_arn: "arn:aws:iot:us-west-2:000000000000:thinggroup/Fleet".to_string(),
            names: None,
        },
        Row {
            case: "a certificate of the same vendor",
            thing_arn: "arn:aws:iot:us-west-2:000000000000:certificate/abc".to_string(),
            names: None,
        },
        Row {
            case: "a thing-shaped resource of another vendor",
            thing_arn: "arn:aws:iotwireless:us-west-2:000000000000:thing/gw-sensor-1".to_string(),
            names: None,
        },
        Row {
            case: "an ARN with no name under the resource type",
            thing_arn: "arn:aws:iot:us-west-2:000000000000:thing/".to_string(),
            names: None,
        },
        Row {
            case: "a bare name that is no ARN",
            thing_arn: "gw-sensor-1".to_string(),
            names: None,
        },
    ]
}

/// An accepted association is what every reader of the gateway then reports — the `ThingArn`
/// the request named and the `ThingName` that ARN spells — and a `ThingArn` that names no
/// thing of the AWS IoT control plane is refused 404 while persisting nothing.
#[tokio::test]
async fn an_association_stores_the_thing_its_arn_names() {
    let router = router();

    for (index, row) in rows().into_iter().enumerate() {
        // One gateway per row, so what a row asserts about the gateway's own record is its own.
        let gateway_id = seed_gateway(&router, gateway_body(&format!("ThingGateway-{index}"))).await;
        let before = gateway(&router, row.case, &gateway_id).await;
        assert!(
            before.get("ThingName").is_none() && before.get("ThingArn").is_none(),
            "case {:?}: a created gateway carries no thing, got {before}",
            row.case
        );

        let (status, answered) = associate(&router, &gateway_id, &row.thing_arn).await;
        match &row.names {
            Some(thing_name) => {
                assert_eq!(
                    status,
                    StatusCode::NO_CONTENT,
                    "case {:?}: expected 204 for {:?}, got {status} {answered}",
                    row.case,
                    row.thing_arn
                );
                assert!(
                    answered.as_object().is_none_or(|members| members.is_empty()),
                    "case {:?}: a 204 carries no response members, got {answered}",
                    row.case
                );

                let read = gateway(&router, row.case, &gateway_id).await;
                assert_eq!(
                    read["ThingArn"],
                    json!(row.thing_arn),
                    "case {:?}: expected the submitted ThingArn, got {:?}",
                    row.case,
                    read["ThingArn"]
                );
                assert_eq!(
                    read["ThingName"],
                    json!(thing_name),
                    "case {:?}: expected the ThingName {thing_name:?}, got {:?}",
                    row.case,
                    read["ThingName"]
                );

                // The association is what the `ThingName` identifier kind resolves by, so
                // the same gateway is reachable through the thing it now carries.
                let (status, by_thing) = read_gateway(&router, "ThingName", thing_name).await;
                assert_eq!(
                    status,
                    StatusCode::OK,
                    "case {:?}: the gateway must resolve by its thing name, got {status} \
                     {by_thing}",
                    row.case
                );
                assert_eq!(
                    by_thing["Id"],
                    json!(gateway_id),
                    "case {:?}: expected the gateway {gateway_id}, got {:?}",
                    row.case,
                    by_thing["Id"]
                );
            }
            None => {
                assert_eq!(
                    status,
                    StatusCode::NOT_FOUND,
                    "case {:?}: expected 404 for {:?}, got {status} {answered}",
                    row.case,
                    row.thing_arn
                );
                assert_eq!(
                    error_code(&answered),
                    "ResourceNotFoundException",
                    "case {:?}: expected ResourceNotFoundException, got {answered}",
                    row.case
                );
                assert_eq!(
                    answered["Message"],
                    json!(THING_NOT_FOUND),
                    "case {:?}: expected {THING_NOT_FOUND:?}, got {:?}",
                    row.case,
                    answered["Message"]
                );

                let read = gateway(&router, row.case, &gateway_id).await;
                assert!(
                    read.get("ThingName").is_none() && read.get("ThingArn").is_none(),
                    "case {:?}: a refused association must persist nothing, got {read}",
                    row.case
                );
            }
        }
    }
}

/// The GATEWAY end of the binding is single-valued but carries no precondition of its own: a
/// gateway holds at most one thing, and the thing a call names REPLACES whatever it held, so
/// every such call is served whether the gateway carries nothing, the same thing again, or
/// another thing — and the thing it carried before is released by the replacement.
#[tokio::test]
async fn a_new_thing_replaces_the_one_the_gateway_holds() {
    let router = router();
    let gateway_id = seed_gateway(&router, gateway_body("RepointGateway")).await;

    // The rows differ along how the thing named next relates to the one the gateway holds:
    // none yet, the same thing again, another thing of the same Region, of another Region, of
    // another partition, and one taken after an explicit release rather than by replacement.
    // (case, the thing ARN, the name it spells, whether the binding is released first)
    let series = [
        (
            "the first thing, on a gateway carrying none",
            "arn:aws:iot:us-west-2:000000000000:thing/gw-repoint-first",
            "gw-repoint-first",
            false,
        ),
        (
            "the same thing again",
            "arn:aws:iot:us-west-2:000000000000:thing/gw-repoint-first",
            "gw-repoint-first",
            false,
        ),
        (
            "another thing of the same Region",
            "arn:aws:iot:us-west-2:000000000000:thing/gw-repoint-second",
            "gw-repoint-second",
            false,
        ),
        (
            "another thing in another Region",
            "arn:aws:iot:ap-south-1:000000000000:thing/gw-repoint-third",
            "gw-repoint-third",
            false,
        ),
        (
            "another thing of another partition",
            "arn:aws-us-gov:iot:us-gov-west-1:000000000000:thing/gw-repoint-gov",
            "gw-repoint-gov",
            false,
        ),
        (
            "a thing taken after an explicit release",
            "arn:aws:iot:us-west-2:000000000000:thing/gw-repoint-released",
            "gw-repoint-released",
            true,
        ),
    ];

    let mut dropped: Option<&str> = None;
    for (case, thing_arn, thing_name, release_first) in series {
        if release_first {
            let (status, answered) = disassociate(&router, &gateway_id).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: releasing the binding expected 204, got {status} {answered}"
            );
        }

        let (status, answered) = associate(&router, &gateway_id, thing_arn).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 for {thing_arn:?}, got {status} {answered}"
        );

        let read = gateway(&router, case, &gateway_id).await;
        assert_eq!(
            (&read["ThingArn"], &read["ThingName"]),
            (&json!(thing_arn), &json!(thing_name)),
            "case {case:?}: expected ({thing_arn:?}, {thing_name:?}), got ({:?}, {:?})",
            read["ThingArn"],
            read["ThingName"]
        );
        let (status, by_thing) = read_gateway(&router, "ThingName", thing_name).await;
        assert_eq!(
            (status, &by_thing["Id"]),
            (StatusCode::OK, &json!(gateway_id)),
            "case {case:?}: the gateway must resolve by the thing it now holds, got {status} \
             {by_thing}"
        );

        // The thing the gateway held before is released by the replacement, so it resolves no
        // gateway at all any more.
        if let Some(released) = dropped.filter(|released| *released != thing_name) {
            let (status, body) = read_gateway(&router, "ThingName", released).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "case {case:?}: the replaced thing {released:?} must resolve no gateway, got \
                 {status} {body}"
            );
        }
        dropped = Some(thing_name);
    }
}

/// The THING end of the binding is EXCLUSIVE: a thing is held by at most one wireless
/// gateway, so a request naming a thing another gateway holds is refused 409
/// `ConflictException` with both bindings left exactly as they stand — and the thing becomes
/// available to another gateway only once its holder gives it up.
#[tokio::test]
async fn a_thing_another_gateway_holds_is_refused() {
    let router = router();
    let holder = seed_gateway(&router, gateway_body("HoldingGateway")).await;
    let taker = seed_gateway(&router, gateway_body("TakingGateway")).await;

    let held_name = "gw-held-sensor";
    let held_arn = "arn:aws:iot:us-west-2:000000000000:thing/gw-held-sensor";
    let (status, answered) = associate(&router, &holder, held_arn).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "setup: the first gateway must take the thing, got {status} {answered}"
    );

    // The rows differ along how the ARN the second gateway names relates to the thing the
    // first one holds: the very ARN it holds, another ARN spelling the same name, and a name
    // no gateway holds at all. The served row comes last, so every refusal is answered with
    // the taker carrying nothing.
    // (case, the ARN the second gateway names, whether the call is refused)
    let rows = [
        ("the very ARN the other gateway holds", held_arn, true),
        (
            "an ARN of another Region spelling the name it holds",
            "arn:aws:iot:eu-west-1:000000000000:thing/gw-held-sensor",
            true,
        ),
        (
            "an ARN of another partition spelling that name",
            "arn:aws-us-gov:iot:us-gov-west-1:000000000000:thing/gw-held-sensor",
            true,
        ),
        (
            "a thing no gateway holds",
            "arn:aws:iot:us-west-2:000000000000:thing/gw-unheld-sensor",
            false,
        ),
    ];

    for (case, thing_arn, refused) in rows {
        let (status, answered) = associate(&router, &taker, thing_arn).await;
        if refused {
            assert_eq!(
                status,
                StatusCode::CONFLICT,
                "case {case:?}: expected 409 for a thing another gateway holds, got {status} \
                 {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {answered}"
            );
            assert_eq!(
                answered["Message"],
                json!(THING_ATTACHED_TO_OTHER_GATEWAY),
                "case {case:?}: expected {THING_ATTACHED_TO_OTHER_GATEWAY:?}, got {:?}",
                answered["Message"]
            );
            assert!(
                answered.get("ResourceId").is_none() && answered.get("ResourceType").is_none(),
                "case {case:?}: the conflict carries neither optional member, got {answered}"
            );

            // The refused call wrote nothing: the thing stays with the gateway that holds it
            // and the refused gateway carries none.
            let read = gateway(&router, case, &taker).await;
            assert!(
                read.get("ThingName").is_none() && read.get("ThingArn").is_none(),
                "case {case:?}: a refused association must persist nothing, got {read}"
            );
        } else {
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: expected 204 for {thing_arn:?}, got {status} {answered}"
            );
        }

        let read = gateway(&router, case, &holder).await;
        assert_eq!(
            (&read["ThingArn"], &read["ThingName"]),
            (&json!(held_arn), &json!(held_name)),
            "case {case:?}: the holding gateway must keep the thing it holds, got {read}"
        );
        let (status, by_thing) = read_gateway(&router, "ThingName", held_name).await;
        assert_eq!(
            (status, &by_thing["Id"]),
            (StatusCode::OK, &json!(holder)),
            "case {case:?}: the held thing must resolve its holder, got {status} {by_thing}"
        );
    }

    // Once the holder gives the thing up — by releasing it, and equally by being pointed at
    // another thing — the thing is free and the other gateway takes it.
    let (status, answered) = disassociate(&router, &holder).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "releasing the binding expected 204, got {status} {answered}"
    );
    let (status, answered) = associate(&router, &taker, held_arn).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "a released thing must be takeable by another gateway, got {status} {answered}"
    );
    let (status, by_thing) = read_gateway(&router, "ThingName", held_name).await;
    assert_eq!(
        (status, &by_thing["Id"]),
        (StatusCode::OK, &json!(taker)),
        "the thing must resolve the gateway that took it, got {status} {by_thing}"
    );

    // And the gateway that gave it up is itself refused the thing it once held.
    let (status, answered) = associate(&router, &holder, held_arn).await;
    assert_eq!(
        (status, answered["Message"].clone()),
        (
            StatusCode::CONFLICT,
            json!(THING_ATTACHED_TO_OTHER_GATEWAY)
        ),
        "the former holder must be refused the thing it gave up, got {status} {answered}"
    );
}

/// The gateway end of the association is resolved against real state: an `Id` the account
/// holds no gateway under is a 404 that persists nothing, whatever form that id takes — for
/// taking the binding and for releasing it alike.
#[tokio::test]
async fn an_absent_gateway_is_not_found() {
    let router = router();
    let gateway_id = seed_gateway(&router, gateway_body("MissingThingGateway")).await;
    let thing_arn = "arn:aws:iot:us-west-2:000000000000:thing/gw-missing-thing";

    let cases = [
        (
            "an id nothing was created under",
            "00000000-0000-4000-8000-000000000000".to_string(),
        ),
        (
            "the gateway's id in the wrong case",
            gateway_id.to_uppercase(),
        ),
        ("an id that is not a uuid", "not-a-gateway".to_string()),
        ("an id that is one character", "x".to_string()),
    ];

    for (case, id) in &cases {
        for (verb, (status, answered)) in [
            ("taking the binding", associate(&router, id, thing_arn).await),
            ("releasing it", disassociate(&router, id).await),
        ] {
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "case {case:?} ({verb}): expected 404, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {case:?} ({verb}): expected ResourceNotFoundException, got {answered}"
            );
            assert_eq!(
                answered["Message"],
                json!(GATEWAY_NOT_FOUND),
                "case {case:?} ({verb}): expected {GATEWAY_NOT_FOUND:?}, got {:?}",
                answered["Message"]
            );
        }

        let read = gateway(&router, case, &gateway_id).await;
        assert!(
            read.get("ThingName").is_none() && read.get("ThingArn").is_none(),
            "case {case:?}: a refused call must leave the real gateway untouched, got {read}"
        );
    }

    // The real gateway still associates after every refusal.
    let (status, answered) = associate(&router, &gateway_id, thing_arn).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "the real gateway must still associate, got {status} {answered}"
    );
}

/// A release clears BOTH halves of the association at once, so the gateway stops reporting a
/// thing and the name it carried resolves no gateway; a gateway that carries none is left with
/// none, which is the same success again; and the gateway can be associated afresh afterwards.
#[tokio::test]
async fn a_release_clears_the_gateways_thing() {
    let router = router();

    // The rows differ along the state the gateway is released FROM: one carrying a thing, and
    // one carrying none at all.
    let associated = seed_gateway(&router, gateway_body("ReleaseGateway")).await;
    let thing_arn = "arn:aws:iot:us-west-2:000000000000:thing/gw-release-sensor";
    let thing_name = "gw-release-sensor";
    let (status, answered) = associate(&router, &associated, thing_arn).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "setup: the association must succeed, got {status} {answered}"
    );
    let never = seed_gateway(&router, gateway_body("NeverAssociatedGateway")).await;

    for (case, id) in [
        ("a gateway carrying a thing", associated.clone()),
        ("a gateway carrying none", never),
    ] {
        // Twice, so releasing what is already released is the same success.
        for attempt in 1..=2 {
            let (status, answered) = disassociate(&router, &id).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?} attempt {attempt}: expected 204, got {status} {answered}"
            );
            let read = gateway(&router, case, &id).await;
            assert!(
                read.get("ThingName").is_none() && read.get("ThingArn").is_none(),
                "case {case:?} attempt {attempt}: a released gateway reports no thing, got \
                 {read}"
            );
        }
    }

    // The released name resolves no gateway, and the gateway takes an association again.
    let (status, body) = read_gateway(&router, "ThingName", thing_name).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the released thing {thing_name:?} must resolve no gateway, got {status} {body}"
    );
    let (status, answered) = associate(&router, &associated, thing_arn).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "a released gateway must associate again, got {status} {answered}"
    );
    let read = gateway(&router, "a re-associated gateway", &associated).await;
    assert_eq!(
        (&read["ThingArn"], &read["ThingName"]),
        (&json!(thing_arn), &json!(thing_name)),
        "a re-associated gateway must report the thing again, got {read}"
    );
}
