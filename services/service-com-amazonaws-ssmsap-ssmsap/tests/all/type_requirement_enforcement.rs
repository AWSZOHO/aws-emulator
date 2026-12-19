// SPDX-License-Identifier: CC0-1.0

//! What a type's REQUIREMENT states and what the service enforces for it, driven over the
//! wire.
//!
//! RULE under test: the sentence this service refuses a registration of an
//! `ApplicationType` with states what a registration of that type has to specify, so the
//! service requires exactly what that sentence names — a registration leaving out any one
//! of those members is refused with the modelled `ValidationException` (HTTP 400) carrying
//! that sentence and stores nothing, and one carrying all of them is accepted and reads
//! back.
//!
//! The requirement is the service's and not the model's: the model
//! (`smithy_query(query="operation", operation="RegisterApplication",
//! model_path="services/service-com-amazonaws-ssmsap-ssmsap/smithy-model/com-amazonaws-ssmsap-ssmsap.json")`)
//! marks only `ApplicationId`, `ApplicationType` and `Instances` `@required`, because
//! which of `Sid`, `SapInstanceNumber`, `Credentials` and `DatabaseArn` a registration
//! must carry depends on the type the same request names. The catalogue under test is
//! therefore the crate's own table, [`CONDITIONALLY_REQUIRED_MEMBERS`], walked per type
//! and per member — so the rows span every modelled `ApplicationType` and, for each, every
//! single member it requires left out, plus the registration that carries none of them.
//!
//! Every case goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state` for an answer: what a
//! registration left behind is only believed when `GetApplication`, `GetOperation` and
//! `ListDatabases` report it back.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::APPLICATION_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    conditionally_required_members, type_member_rule, ConditionalMember,
    CONDITIONALLY_REQUIRED_MEMBERS,
};

use crate::application_lifecycle::{
    conditional_value, settle, tag_pairs, valid_registration, Emulator, Reply,
    VALID_REGISTRATION_DATABASE_NAME,
};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The sentence the service states the requirement of `app_type` with, spelled out here
/// rather than taken from the one place the handlers build it, so the wording a client
/// reads is pinned independently of it: the type's requirement phrase, then the condition
/// it holds under.
fn expected_requirement_sentence(app_type: &str) -> String {
    let requirement = type_member_rule(app_type).map_or("", |rule| rule.requirement);
    format!("{requirement} must be specified for SAP applications with type {app_type}.")
}

/// A `RegisterApplication` body of `app_type` carrying every member its type requires
/// except `omitted`, which it leaves out.
fn registration_without(id: &str, app_type: &str, omitted: ConditionalMember) -> Value {
    let mut body = valid_registration(id, app_type);
    body.as_object_mut()
        .expect("the body is a JSON object")
        .remove(omitted.member_name());
    body
}

/// A `RegisterApplication` body of `app_type` carrying NONE of the members its type
/// requires.
fn registration_without_any(id: &str, app_type: &str) -> Value {
    let mut body = valid_registration(id, app_type);
    let members = body.as_object_mut().expect("the body is a JSON object");
    for member in conditionally_required_members(app_type) {
        members.remove(member.member_name());
    }
    body
}

/// Assert `reply` is the modelled refusal of a registration of `app_type`: 400, the error
/// type on the header and resolvable as the code, and the sentence that type's requirement
/// is stated in.
fn assert_states_the_requirement(case: &str, app_type: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected 400 from RegisterApplication, got {reply:?}"
    );
    assert_eq!(
        reply.code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
    );
    assert_eq!(
        reply.error_type_header.as_deref(),
        Some(VALIDATION_EXCEPTION),
        "case {case:?}: the refusal must carry x-amzn-errortype, got {:?}",
        reply.error_type_header
    );
    let expected = expected_requirement_sentence(app_type);
    assert_eq!(
        message(reply),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        message(reply)
    );
}

/// The `Properties` of the operation record `operation_id` names.
async fn record_properties(emulator: &Emulator, operation_id: &str) -> BTreeMap<String, String> {
    let record = emulator
        .send("/get-operation", json!({"OperationId": operation_id}))
        .await;
    assert_eq!(
        record.status, 200,
        "expected 200 from GetOperation for {operation_id:?}, got {record:?}"
    );
    tag_pairs(record.op("Properties"))
}

/// RULE: the requirement a type states and the requirement it enforces are the one rule, so
/// every member a row requires is named by the phrase that row's refusal is built around.
#[test]
fn the_requirement_a_type_states_names_every_member_it_enforces() {
    for rule in CONDITIONALLY_REQUIRED_MEMBERS {
        for member in rule.required {
            assert!(
                rule.requirement.contains(member.label()),
                "case {:?}: the requirement {:?} must name the {} it requires",
                rule.application_type,
                rule.requirement,
                member.label()
            );
        }
        // And the sentence a client reads states that requirement of that type.
        let sentence = expected_requirement_sentence(rule.application_type);
        assert!(
            sentence.contains(rule.requirement) && sentence.contains(rule.application_type),
            "case {:?}: the refusal must state the requirement for the type, got {sentence:?}",
            rule.application_type
        );
    }
}

/// RULE: a registration that leaves out ANY ONE member its `ApplicationType` requires is
/// refused with the sentence that type's requirement is stated in, and stores nothing —
/// for every modelled type and every member it requires.
#[tokio::test]
async fn a_registration_leaving_out_a_stated_member_is_refused_and_stores_nothing() {
    for app_type in APPLICATION_TYPE_VALUES {
        for member in conditionally_required_members(app_type) {
            let emulator = Emulator::new();
            let id = "stated-requirement-probe";
            let case = format!("{app_type} without {}", member.member_name());
            let reply = emulator
                .send(
                    "/register-application",
                    registration_without(id, app_type, *member),
                )
                .await;
            assert_states_the_requirement(&case, app_type, &reply);

            // Nothing was stored: `GetApplication` models no `ResourceNotFoundException`,
            // so an id nothing registered is refused rather than answered.
            let fetched = emulator
                .send("/get-application", json!({"ApplicationId": id}))
                .await;
            assert_eq!(
                fetched.status, 400,
                "case {case:?}: a refused registration stores no application, got {fetched:?}"
            );
            assert!(
                fetched.member("Application").is_none(),
                "case {case:?}: no Application may be synthesised, got {fetched:?}"
            );
        }
    }
}

/// RULE: the rule is about every member the type states at once as much as about one, so a
/// registration carrying NONE of them is refused with the same sentence.
#[tokio::test]
async fn a_registration_carrying_none_of_the_stated_members_is_refused() {
    for app_type in APPLICATION_TYPE_VALUES {
        if conditionally_required_members(app_type).is_empty() {
            continue;
        }
        let emulator = Emulator::new();
        let case = format!("{app_type} carrying none of the members it requires");
        let reply = emulator
            .send(
                "/register-application",
                registration_without_any("stated-requirement-none", app_type),
            )
            .await;
        assert_states_the_requirement(&case, app_type, &reply);
    }
}

/// RULE: a registration carrying every member its type states is accepted, and each of
/// those members reaches the stored registration — the record of the call reports it as a
/// parameter, and the SAP HANA database a `DatabaseArn` named is one of the application's
/// databases.
#[tokio::test]
async fn a_registration_carrying_every_stated_member_is_accepted_and_reads_back() {
    for app_type in APPLICATION_TYPE_VALUES {
        let emulator = Emulator::new();
        let id = format!("stated-{}", app_type.to_ascii_lowercase());
        let registered = emulator
            .send("/register-application", valid_registration(&id, app_type))
            .await;
        assert_eq!(
            registered.status, 200,
            "case {app_type:?}: expected 200 from RegisterApplication, got {registered:?}"
        );
        let operation_id = registered
            .member("OperationId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        // The record of the registration names every member the type required of it, which
        // is how a client reads back what the accepted call carried.
        let properties = record_properties(&emulator, &operation_id).await;
        for member in conditionally_required_members(app_type) {
            assert!(
                properties.contains_key(member.member_name()),
                "case {app_type:?}: the record must report the {} the registration carried, \
                 got {properties:?}",
                member.member_name()
            );
        }

        settle().await;
        let fetched = emulator
            .send("/get-application", json!({"ApplicationId": &id}))
            .await;
        assert_eq!(
            fetched.status, 200,
            "case {app_type:?}: expected 200 from GetApplication, got {fetched:?}"
        );
        assert_eq!(
            fetched.app_str("Type"),
            *app_type,
            "case {app_type:?}: GetApplication must report the registered type, got {fetched:?}"
        );

        // A type that must name its SAP HANA database by ARN has that database: the last
        // segment of the ARN is the database's own name.
        if conditionally_required_members(app_type).contains(&ConditionalMember::DatabaseArn) {
            let listed = emulator
                .send("/list-databases", json!({"ApplicationId": &id}))
                .await;
            assert_eq!(
                listed.status, 200,
                "case {app_type:?}: expected 200 from ListDatabases, got {listed:?}"
            );
            let ids: Vec<String> = listed
                .member("Databases")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| row.get("DatabaseId").and_then(Value::as_str))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                ids.contains(&VALID_REGISTRATION_DATABASE_NAME.to_string()),
                "case {app_type:?}: the database the registration named by ARN must be one of \
                 the application's, got {ids:?}"
            );
        }
    }
}

/// RULE: what the type requires is that the member is CARRIED, not that it carries one
/// particular value — so a `DatabaseArn` of each form the modelled `SsmSapArn` pattern
/// admits satisfies the requirement, and the registration is accepted.
#[tokio::test]
async fn any_value_of_a_stated_member_satisfies_the_requirement() {
    // The forms the modelled `SsmSapArn` pattern (`^arn:(.+:){2,4}.+$|^arn:(.+:){1,3}.+\/.+$`)
    // admits: a `/`-separated resource of this service, a `:`-separated resource of
    // another, and one whose resource names no database at all.
    let arns = [
        "arn:aws:ssm-sap:us-east-1:000000000000:database/hdb-source/SYSTEMDB",
        "arn:aws:rds:us-east-1:000000000000:db:sap-prd",
        "arn:aws:ssm-sap:us-east-1:000000000000:application/hdb-source",
    ];
    for app_type in APPLICATION_TYPE_VALUES {
        if !conditionally_required_members(app_type).contains(&ConditionalMember::DatabaseArn) {
            continue;
        }
        for (index, arn) in arns.into_iter().enumerate() {
            let emulator = Emulator::new();
            let id = format!("stated-arn-form-{index}");
            let mut body = valid_registration(&id, app_type);
            body.as_object_mut()
                .expect("the body is a JSON object")
                .insert("DatabaseArn".to_string(), json!(arn));
            let reply = emulator.send("/register-application", body).await;
            assert_eq!(
                reply.status, 200,
                "case {app_type} with DatabaseArn {arn:?}: expected 200 from \
                 RegisterApplication, got {reply:?}"
            );
        }
    }
}

/// RULE: a member the type does NOT require stays optional, so leaving it out is accepted
/// — the requirement is the table's and not the whole set of optional members.
#[tokio::test]
async fn a_member_the_type_does_not_require_is_still_optional() {
    for app_type in APPLICATION_TYPE_VALUES {
        let required = conditionally_required_members(app_type);
        let optional: Vec<ConditionalMember> = [
            ConditionalMember::Sid,
            ConditionalMember::SapInstanceNumber,
            ConditionalMember::Credentials,
            ConditionalMember::DatabaseArn,
        ]
        .into_iter()
        .filter(|member| {
            !required.contains(member)
                && !type_member_rule(app_type)
                    .map_or(&[][..], |rule| rule.excluded)
                    .contains(member)
        })
        .collect();
        for member in optional {
            let emulator = Emulator::new();
            let id = "stated-optional-probe";
            // The member is carried on top of everything the type requires, so what the row
            // shows is that carrying it changes nothing about the refusal.
            let mut body = valid_registration(id, app_type);
            body.as_object_mut()
                .expect("the body is a JSON object")
                .insert(member.member_name().to_string(), conditional_value(member));
            let reply = emulator.send("/register-application", body).await;
            assert_eq!(
                reply.status,
                200,
                "case {app_type} carrying the optional {}: expected 200 from \
                 RegisterApplication, got {reply:?}",
                member.member_name()
            );
        }
    }
}
