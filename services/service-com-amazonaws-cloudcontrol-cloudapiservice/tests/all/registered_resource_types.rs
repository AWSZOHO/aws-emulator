// SPDX-License-Identifier: CC0-1.0

//! Which `TypeName`s this emulator's CloudFormation registry holds a record for.
//!
//! The rule under test: **a resource type's registry record is keyed by the WHOLE
//! `TypeName`, so an operation that names a type the registry publishes no record for is
//! refused with the modelled `TypeNotFoundException` — "The type '<TypeName>' cannot be
//! found." — before the identifier it carries, the page it would report or the request it
//! would mint is resolved; a name of the right shape under a namespace that does publish
//! types is such a name unless the registry publishes that very name.**
//!
//! That is a rule about the CATALOGUE rather than about one namespace, which is what the
//! rows here span: a resource segment nothing publishes under a namespace full of published
//! types, a published name spelled in another case, a namespace nothing publishes under and
//! an organization that is no publisher — each against every operation that names a type,
//! and each carrying a different identifier or desired state, because the refusal is reached
//! before either is read. The positive control is a published type of a namespace a refused
//! row also uses, so what is asserted is a rule about the type.
//!
//! The sibling suite `refusal_wording` states the same refusal for the namespace-level rows;
//! this one is about the per-TYPE reading the registry is keyed by.

use serde_json::{json, Value};

use super::emulator::{code, descriptions, message, progress, text, Emulator};

/// The modelled refusal of a type the registry holds no record for.
const TYPE_NOT_FOUND: &str = "TypeNotFoundException";

/// A patch that changes nothing: a case about the type never reaches the patch.
fn inert_patch() -> Value {
    json!([{ "op": "add", "path": "/Tags", "value": [] }])
}

#[tokio::test]
async fn a_type_the_registry_publishes_no_record_for_is_refused_by_every_operation() {
    let emulator = Emulator::new();
    // (case, the type name, the identifier a read/update/delete carries, the desired state a
    // create carries) — the rows differ along HOW the name fails to be a published type, and
    // along what else the request carries, which no row reaches.
    let rows: [(&str, &str, &str, Value); 6] = [
        (
            "a resource segment nothing publishes, under a namespace that publishes types",
            "AWS::Logs::Absentkind",
            "sim2real-probe-cc-absent",
            json!({ "LogGroupName": "x" }),
        ),
        (
            "another unpublished resource of that same namespace",
            "AWS::Logs::LogGroupItem",
            "/orders/v2",
            json!({ "LogGroupName": "x" }),
        ),
        (
            "an unpublished resource of a second published namespace",
            "AWS::Kinesis::Streamlet",
            "stream/whatever/0123456789abcdef",
            json!({ "Name": "whatever" }),
        ),
        (
            "a published type spelled in another case",
            "AWS::Logs::Loggroup",
            "WhateverTheCallerHappenedToName",
            json!({}),
        ),
        (
            "a namespace nothing publishes under",
            "AWS::NoSuchService::FakeResource",
            "anything",
            json!({ "Name": "whatever" }),
        ),
        (
            "an organization that is no publisher",
            "Organisation::Service::Resource",
            "anything",
            json!({ "Tags": [], "Timeout": 300 }),
        ),
    ];

    for (case, type_name, identifier, desired) in &rows {
        let answers = [
            (
                "CreateResource",
                emulator.create(type_name, desired, None).await,
            ),
            ("GetResource", emulator.get(type_name, identifier).await),
            (
                "ListResources",
                emulator
                    .cc(
                        "ListResources",
                        Emulator::list_request(type_name, None, None, None),
                    )
                    .await,
            ),
            (
                "UpdateResource",
                emulator
                    .update(type_name, identifier, &inert_patch(), None)
                    .await,
            ),
            ("DeleteResource", emulator.delete(type_name, identifier).await),
        ];
        for (operation, (status, body)) in answers {
            let case = format!("{case} ({type_name}, {operation})");
            // RECORDED behaviour: the model annotates `TypeNotFoundException`
            // `@httpError 404`, and this awsJson1_0 service answers it with 400.
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
            );
            assert!(
                code(&body).contains(TYPE_NOT_FOUND),
                "case {case:?}: expected {TYPE_NOT_FOUND}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                format!("The type '{type_name}' cannot be found."),
                "case {case:?}: unexpected wording"
            );
            assert!(
                progress(&body).is_null(),
                "case {case:?}: a refused request mints no resource operation, got {body:?}"
            );
        }
    }

    // And nothing was minted for any of them: a refusal reached before the type is resolved
    // leaves no request for a caller to poll.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let summaries = listed["ResourceRequestStatusSummaries"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a refused request must mint no resource operation, got {listed:?}"
    );
}

#[tokio::test]
async fn a_published_type_of_the_same_namespace_is_served() {
    let emulator = Emulator::new();
    // The control for the rows above: a type the registry DOES publish a record for, taken
    // from a namespace a refused row uses (`AWS::Kinesis`), from another publisher's
    // namespace entirely, and from a service whose own catalogue entry no other suite here
    // names — so what is asserted is the catalogue rather than the types one suite happens
    // to use. Every row is a type whose resources live in THIS service's own store.
    for (type_name, desired) in [
        (
            "AWS::Kinesis::Channel",
            json!({ "ChannelName": "published" }),
        ),
        ("AWS::Lambda::Alias", json!({ "Name": "published" })),
        ("Alexa::ASK::Skill", json!({ "Id": "published-skill" })),
    ] {
        let identifier = emulator.provision(type_name, &desired).await;
        let stored = emulator.properties(type_name, &identifier).await;
        assert_eq!(
            stored, desired,
            "type {type_name:?}: the created resource must read back, got {stored:?}"
        );
        let listed = emulator.list(type_name, None, None).await;
        let identifiers: Vec<String> = descriptions(&listed)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        assert_eq!(
            identifiers,
            vec![identifier],
            "type {type_name:?}: the listing must report the resource that was created, got \
             {listed:?}"
        );
    }
}
