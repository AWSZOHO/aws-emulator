// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteProfile`: the operation that removes a
//! Well-Architected Tool profile. The `CreateProfile` / `GetProfile` pair it is exercised
//! against is pinned by `super::profile_lifecycle`; this suite is about what the DELETE
//! does.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one request:
//!
//! 1. `DeleteProfile` removes EXACTLY the profile its `ProfileArn` resolves to, answering
//!    an empty 200: that ARN answers 404 to `GetProfile` and to a later delete carrying a
//!    token this service has not spent, while every other stored profile still reports its
//!    own members unchanged.
//! 2. A `ProfileArn` is RESOLVED, not merely validated: one that names no stored profile
//!    is answered `404 ResourceNotFoundException` carrying the ARN as sent, the resource
//!    type `PROFILE` and the message this service words for a missing profile — the same
//!    answer `GetProfile` gives, since the delete resolves the profile the same way.
//! 3. A deleted profile leaves nothing keyed to it behind: the `ClientRequestToken` that
//!    created it resolves to nothing afterwards, so replaying that create mints a fresh
//!    profile instead of answering an ARN that no longer resolves.
//! 4. Deleting a profile removes the PROFILE and nothing else: a workload that was
//!    reviewed against it keeps its association exactly as it stood — the same
//!    `ProfileArn` at the same pinned `ProfileVersion` — while the profile itself stops
//!    resolving, so a read of it and a new `CreateWorkload` naming it are both 404.
//! 5. A delete changes no workload, so no workload's `Workload$UpdatedAt` moves — not even
//!    one that holds the deleted profile — because nothing about the workload changed.
//!
//! The `@idempotencyToken` rule on the delete's own `ClientRequestToken` — a retry under
//! the ORIGINAL token replays the completed delete, a token spent on another target is a
//! conflict — is the rule of every implemented delete and is pinned over all of them in
//! `super::delete_idempotency`; rule 1 below only checks that this operation takes part in
//! it.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do
//! in production. The HTTP client lives in `super::workload_harness`.

use std::time::Duration;

use serde_json::{json, Value};

use super::profile_lifecycle::{absent_profile_arn, created};
use super::workload_harness::{
    age_workload, assert_not_found_by_id, completed_answers, created_id, created_profile,
    lens_review_profiles, minimal_create, multi_choice_question_index, profiles_of,
    template_choice, template_question, updated_at_of, Answer, Client,
};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

/// Every assertion the answer to a successful `DeleteProfile` has to satisfy: the modelled
/// empty 200 (`DELETE /profiles/{ProfileArn} -> 200` over a `Unit` output).
fn assert_deleted(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected DeleteProfile 200, got {answer:?}"
    );
    assert_eq!(
        answer.body,
        Value::Null,
        "case {case:?}: DeleteProfile models no output members, so the body is empty, \
         got {answer:?}"
    );
    assert!(
        answer.error_code.is_empty(),
        "case {case:?}: a successful DeleteProfile carries no error code, got {answer:?}"
    );
}

/// The 404 envelope every operation that resolves a `ProfileArn` answers for an ARN that
/// names no stored profile, worded in ONE place by this service.
fn assert_profile_absent(answer: &Answer, profile_arn: &str, case: &str) {
    assert_not_found_by_id(case, answer, state::PROFILE_RESOURCE_TYPE, profile_arn);
}

/// One row of the table below: a `CreateProfile` request whose profile is then deleted.
/// The rows differ along which questions the profile answers beyond the ones a create has
/// to answer, how many choices each answer selects, how many tags it carries and where its
/// name and description sit in the modelled `@length(3, 100)` — so the delete is exercised
/// over profiles that differ in everything a profile can differ in, not over four copies of
/// one.
struct Case {
    name: &'static str,
    profile_name: String,
    profile_description: String,
    questions: Vec<(&'static str, Vec<&'static str>)>,
    tags: Vec<(&'static str, &'static str)>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "only-the-questions-a-create-must-answer-no-tags",
            profile_name: "pro".to_string(),
            profile_description: "min".to_string(),
            questions: Vec::new(),
            tags: Vec::new(),
        },
        Case {
            name: "another-choice-of-one-question",
            profile_name: "single-question-profile".to_string(),
            profile_description: "answers one question its own way".to_string(),
            questions: vec![(template_question(0), vec![template_choice(0, 2)])],
            tags: vec![("owner", "platform")],
        },
        Case {
            name: "zero-one-and-two-choices-across-three-questions",
            profile_name: "many-question-profile".to_string(),
            profile_description: "answers three questions itself".to_string(),
            questions: vec![
                // The two-choice answer is to a question the published template lets an
                // answer select several choices of; a question that asks for exactly one
                // refuses a larger selection.
                (
                    template_question(multi_choice_question_index()),
                    vec![
                        template_choice(multi_choice_question_index(), 0),
                        template_choice(multi_choice_question_index(), 1),
                    ],
                ),
                (template_question(1), vec![]),
                (template_question(0), vec![template_choice(0, 0)]),
            ],
            tags: vec![("owner", "platform"), ("tier", "gold")],
        },
        Case {
            name: "name-and-description-at-the-upper-length-bound",
            profile_name: "n".repeat(100),
            profile_description: "d".repeat(100),
            questions: vec![(template_question(1), vec![template_choice(1, 0)])],
            tags: vec![("only", "")],
        },
    ]
}

/// The `CreateProfile` body for a case. `Tags` is omitted when the case carries none:
/// `TagMap` is `@length(min: 1)`, so an empty map is a request the boundary refuses. The
/// case's own answers are completed with every other question the published template asks
/// for a choice of ([`completed_answers`]), which a create has to answer.
fn create_body(case: &Case, token: &str) -> Value {
    let mut body = json!({
        "ProfileName": case.profile_name,
        "ProfileDescription": case.profile_description,
        "ProfileQuestions": completed_answers(&Value::Array(case
            .questions
            .iter()
            .map(|(question_id, choices)| json!({
                "QuestionId": question_id,
                "SelectedChoiceIds": choices,
            }))
            .collect::<Vec<Value>>())),
        "ClientRequestToken": token,
    });
    if !case.tags.is_empty() {
        body["Tags"] = Value::Object(
            case.tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), json!(value)))
                .collect(),
        );
    }
    body
}

/// Rule 1: the delete removes exactly the profile it names, and every row of the table
/// takes its turn at being the deleted one.
#[tokio::test]
async fn deleting_a_profile_removes_exactly_that_profile() {
    let client = Client::new();
    let mut stored: Vec<(&'static str, String)> = Vec::new();
    for case in cases() {
        let answer = client
            .create_profile(create_body(&case, &format!("tok-{}", case.name)))
            .await;
        stored.push((case.name, created(&answer, case.name).0));
    }

    for (index, (case, arn)) in stored.iter().enumerate() {
        let token = format!("del-{case}");
        assert_deleted(&client.delete_profile(arn, &token).await, case);

        assert_profile_absent(
            &client.get_profile(arn, None).await,
            arn,
            &format!("{case}/GetProfile"),
        );

        // The same token is the delete's `@idempotencyToken`, so the retry replays the
        // completed delete rather than resolving an ARN the original request removed —
        // and it does not bring the profile back.
        assert_deleted(
            &client.delete_profile(arn, &token).await,
            &format!("{case}/retry-under-the-original-token"),
        );
        assert_profile_absent(
            &client.get_profile(arn, None).await,
            arn,
            &format!("{case}/after-the-retry"),
        );

        // A delete under a token this service has NOT spent is a new request, so it
        // resolves the ARN and finds nothing.
        assert_profile_absent(
            &client.delete_profile(arn, &format!("{token}-fresh")).await,
            arn,
            &format!("{case}/delete-under-a-fresh-token"),
        );

        // Every profile not yet deleted is untouched by this delete.
        for (other_case, other_arn) in &stored[index + 1..] {
            let still_there = client.get_profile(other_arn, None).await;
            assert_eq!(
                still_there.status, 200,
                "case {case:?}: deleting it must leave {other_case:?} in place, \
                 got {still_there:?}"
            );
            assert_eq!(
                still_there
                    .body
                    .get("Profile")
                    .and_then(|profile| profile.get("ProfileArn"))
                    .and_then(Value::as_str),
                Some(other_arn.as_str()),
                "case {case:?}: {other_case:?} must still report its own ARN, \
                 got {still_there:?}"
            );
        }
    }

    assert!(
        client.store().lock().profiles.is_empty(),
        "case \"table\": deleting every row empties the profile store"
    );
}

/// Rule 2: an ARN that names no stored profile is the lookup's 404, on the delete exactly
/// as on the read. The rows differ along how the absent ARN is spelled — all values the
/// modelled pattern accepts, because an identifier a route binds is RESOLVED — and one
/// profile exists throughout, so the rows fail on resolution and not on an empty store.
/// Every row carries a token this service has not spent, so each is a new request rather
/// than a retry.
#[tokio::test]
async fn deleting_an_absent_profile_is_a_not_found_naming_the_arn_and_the_type() {
    let client = Client::new();
    let (present, _) = created_profile(&client, "present-profile").await;

    let absent: Vec<(&str, String)> = vec![
        ("all-zeros", absent_profile_arn(&"0".repeat(32))),
        ("all-f", absent_profile_arn(&"f".repeat(32))),
        ("short-resource-part", absent_profile_arn("ab12")),
        (
            "another-account",
            "arn:aws:wellarchitected:us-west-2:999999999999:profile/0123456789abcdef".to_string(),
        ),
        (
            "another-region",
            format!(
                "arn:aws:wellarchitected:eu-west-1:{}:profile/0123456789abcdef",
                engine::emulator_account_id()
            ),
        ),
    ];

    for (row, arn) in absent {
        assert_ne!(
            arn, present,
            "case {row:?}: the row must not name the profile that exists"
        );
        assert_profile_absent(
            &client.delete_profile(&arn, &format!("tok-{row}")).await,
            &arn,
            &format!("{row}/DeleteProfile"),
        );
        assert_profile_absent(
            &client.get_profile(&arn, None).await,
            &arn,
            &format!("{row}/GetProfile"),
        );
    }

    // The profile that DOES exist still resolves, so no refused delete removed it.
    let fetched = client.get_profile(&present, None).await;
    assert_eq!(
        fetched.status, 200,
        "case \"present\": the stored profile must still resolve, got {fetched:?}"
    );
    assert_eq!(
        client.store().lock().profiles.len(),
        1,
        "case \"present\": a refused delete removes nothing"
    );
}

/// Rule 3: the create token of a DELETED profile resolves to nothing, so replaying that
/// create mints a fresh profile instead of answering the ARN the delete removed. Every
/// row of the table is replayed, so the rule holds whatever the profile carried.
#[tokio::test]
async fn replaying_the_create_token_of_a_deleted_profile_creates_afresh() {
    let client = Client::new();
    for case in cases() {
        let token = format!("revive-{}", case.name);
        let (arn, _) = created(
            &client.create_profile(create_body(&case, &token)).await,
            case.name,
        );
        assert_deleted(
            &client
                .delete_profile(&arn, &format!("del-{}", case.name))
                .await,
            case.name,
        );

        let replay = client.create_profile(create_body(&case, &token)).await;
        let (replay_arn, _) = created(&replay, case.name);
        assert_ne!(
            replay_arn, arn,
            "case {:?}: the deleted profile's ARN must not be answered again, got {replay:?}",
            case.name
        );
        let fetched = client.get_profile(&replay_arn, None).await;
        assert_eq!(
            fetched.status, 200,
            "case {:?}: the profile the replay created must resolve, got {fetched:?}",
            case.name
        );
        // The ARN the delete removed stays removed: the replay created a profile, it did
        // not restore one.
        assert_profile_absent(
            &client.get_profile(&arn, None).await,
            &arn,
            &format!("{}/the-deleted-arn", case.name),
        );
    }
}

/// `AssociateProfiles`: `PATCH /workloads/{WorkloadId}/associateProfiles`.
async fn associate_profiles(client: &Client, workload_id: &str, profile_arns: &[String]) -> Answer {
    client
        .send(
            "PATCH",
            &format!("/workloads/{workload_id}/associateProfiles"),
            Some(json!({ "ProfileArns": profile_arns })),
        )
        .await
}

/// Every association a workload reports, as `(ProfileArn, ProfileVersion)` pairs in the
/// order it reports them.
async fn associations_of(
    client: &Client,
    workload_id: &str,
    case: &str,
) -> Vec<(String, String)> {
    profiles_of(client, workload_id, case)
        .await
        .iter()
        .map(|profile| {
            (
                member_of(profile, "ProfileArn"),
                member_of(profile, "ProfileVersion"),
            )
        })
        .collect()
}

fn member_of(value: &Value, name: &str) -> String {
    value
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One row of the retention table below.
struct Retention {
    case: &'static str,
    /// Whether each holding workload took the association at create time
    /// (`CreateWorkload$ProfileArns`) rather than afterwards (`AssociateProfiles`) — the
    /// two ways an association comes into existence.
    at_create: bool,
    /// How many workloads hold the deleted profile: one profile can be reviewed by several
    /// workloads, while a workload holds at most one.
    holders: usize,
    /// A later `ProfileVersion` the profile is moved to before the delete, so a row can
    /// tell the version an association PINNED from the one the profile ended at.
    revised_to: Option<&'static str>,
}

/// The rows differ along every dimension the retention rule generalises over: how the
/// association was made, how many workloads hold it, and whether the profile moved past
/// the version they pinned before it was deleted.
fn retention_rows() -> Vec<Retention> {
    vec![
        Retention {
            case: "one-holder-associated-at-create",
            at_create: true,
            holders: 1,
            revised_to: None,
        },
        Retention {
            case: "two-holders-associated-after-create",
            at_create: false,
            holders: 2,
            revised_to: None,
        },
        Retention {
            case: "three-holders-profile-revised-past-the-pinned-version",
            at_create: true,
            holders: 3,
            revised_to: Some("9.1.1"),
        },
    ]
}

/// The workloads of one row, each holding `profile_arn` at `version` by the time this
/// answers — asserted before the delete, so a row that loses the association afterwards
/// cannot be one that never had it.
async fn holding_workloads(
    client: &Client,
    row: &Retention,
    profile_arn: &str,
    version: &str,
) -> Vec<String> {
    let mut workloads = Vec::with_capacity(row.holders);
    for index in 0..row.holders {
        let name = format!("holder-{}-{index}", row.case);
        let token = format!("tok-{}-{index}", row.case);
        let workload_id = if row.at_create {
            let mut body = minimal_create(&name, &token);
            body["ProfileArns"] = json!([profile_arn]);
            created_id(&client.create(body).await, row.case)
        } else {
            let workload_id =
                created_id(&client.create(minimal_create(&name, &token)).await, row.case);
            let named = vec![profile_arn.to_string()];
            let associated = associate_profiles(client, &workload_id, &named).await;
            assert_eq!(
                associated.status, 200,
                "case {:?}/holder-{index}: expected AssociateProfiles 200, got {associated:?}",
                row.case
            );
            workload_id
        };
        assert_eq!(
            associations_of(client, &workload_id, row.case).await,
            vec![(profile_arn.to_string(), version.to_string())],
            "case {:?}/holder-{index}: the workload must report the association it was given",
            row.case
        );
        workloads.push(workload_id);
    }
    workloads
}

/// Rule 4: the delete takes the profile and leaves every workload's record of it standing.
#[tokio::test]
async fn deleting_a_profile_keeps_it_on_every_workload_that_holds_it() {
    for row in retention_rows() {
        let case = row.case;
        let client = Client::new();
        let (target, pinned) = created_profile(&client, &format!("target-{case}")).await;
        let holders = holding_workloads(&client, &row, &target, &pinned).await;

        // A workload holding ANOTHER profile, and the profile it holds: neither may be
        // touched by a delete that names a different profile.
        let (bystander_profile, bystander_version) =
            created_profile(&client, &format!("bystander-{case}")).await;
        let bystander = created_id(
            &client
                .create(minimal_create(
                    &format!("bystander-workload-{case}"),
                    &format!("tok-bystander-{case}"),
                ))
                .await,
            case,
        );
        assert_eq!(
            associate_profiles(&client, &bystander, std::slice::from_ref(&bystander_profile))
                .await
                .status,
            200,
            "case {case:?}: the bystander workload must take its own association"
        );

        // A profile revised after the associations were made ends at a version none of
        // them pinned, so what the kept association reports can only be the pinned one.
        if let Some(revision) = row.revised_to {
            assert_ne!(
                revision, pinned,
                "case {case:?}: the revision must move the profile off the pinned version"
            );
            client.revise_profile_version(&target, revision);
        }

        assert_deleted(
            &client.delete_profile(&target, &format!("del-{case}")).await,
            case,
        );

        for (index, workload_id) in holders.iter().enumerate() {
            assert_eq!(
                associations_of(&client, workload_id, case).await,
                vec![(target.clone(), pinned.clone())],
                "case {case:?}/holder-{index}: deleting the profile must leave the \
                 workload's association at the version it pinned"
            );
            // "The profiles associated with the workload" is what a lens review of it
            // reports too, so the two reads have to agree about the kept association.
            assert_eq!(
                lens_review_profiles(&client, workload_id, "wellarchitected", case)
                    .await
                    .iter()
                    .map(|profile| (
                        member_of(profile, "ProfileArn"),
                        member_of(profile, "ProfileVersion")
                    ))
                    .collect::<Vec<(String, String)>>(),
                vec![(target.clone(), pinned.clone())],
                "case {case:?}/holder-{index}: the workload's lens review must report the \
                 kept association at the version it pinned too"
            );
        }

        // Only the PROFILE is gone: it no longer resolves to a read, and a workload
        // created now cannot be reviewed against it.
        assert_profile_absent(
            &client.get_profile(&target, None).await,
            &target,
            &format!("{case}/GetProfile"),
        );
        let mut late = minimal_create(&format!("late-workload-{case}"), &format!("tok-late-{case}"));
        late["ProfileArns"] = json!([target]);
        assert_profile_absent(
            &client.create(late).await,
            &target,
            &format!("{case}/CreateWorkload"),
        );

        // The bystander pair is untouched: its association still reports its own profile at
        // the version it pinned, and that profile still resolves.
        assert_eq!(
            associations_of(&client, &bystander, case).await,
            vec![(bystander_profile.clone(), bystander_version.clone())],
            "case {case:?}: a workload holding another profile keeps its association"
        );
        let fetched = client.get_profile(&bystander_profile, None).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: a profile the delete did not name must still resolve, \
             got {fetched:?}"
        );
        assert_eq!(
            fetched
                .body
                .get("Profile")
                .map(|profile| member_of(profile, "ProfileArn"))
                .unwrap_or_default(),
            bystander_profile,
            "case {case:?}: the kept profile must report its own ARN, got {fetched:?}"
        );
    }
}

/// Rule 5. The rows differ along how many workloads hold the deleted profile — none, one,
/// and several — because the instant is written per workload CHANGED and the delete changes
/// none. Every row also stands up two workloads the profile was never on (one holding
/// another profile, one holding none), so the rule is checked on a workload that holds the
/// deleted profile and on one that could not have.
#[tokio::test]
async fn deleting_a_profile_moves_no_workloads_updated_at() {
    for holders_count in [0usize, 1, 2, 3] {
        let case = format!("{holders_count}-workloads-hold-the-deleted-profile");
        let client = Client::new();
        let (target, pinned) = created_profile(&client, "updated-at-target").await;

        let mut holders: Vec<String> = Vec::new();
        for index in 0..holders_count {
            let workload_id = created_id(
                &client
                    .create(minimal_create(
                        &format!("updated-at-holder-{index}"),
                        &format!("tok-holder-{index}"),
                    ))
                    .await,
                &case,
            );
            let associated =
                associate_profiles(&client, &workload_id, std::slice::from_ref(&target)).await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}/holder-{index}: expected AssociateProfiles 200, \
                 got {associated:?}"
            );
            holders.push(workload_id);
        }

        let (other_profile, _) = created_profile(&client, "updated-at-bystander").await;
        let holding_another = created_id(
            &client
                .create(minimal_create(
                    "updated-at-holds-another",
                    "tok-holds-another",
                ))
                .await,
            &case,
        );
        let associated =
            associate_profiles(&client, &holding_another, std::slice::from_ref(&other_profile))
                .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: the bystander must take its own association, got {associated:?}"
        );
        let holding_none = created_id(
            &client
                .create(minimal_create("updated-at-holds-none", "tok-holds-none"))
                .await,
            &case,
        );
        let elsewhere = [
            ("holds-another-profile", holding_another.clone()),
            ("holds-no-profile", holding_none),
        ];

        // Every workload's instant is moved an hour into the past first, so a write the
        // handler must NOT make cannot hide behind the clock's granularity between two
        // requests.
        let mut before: Vec<(String, f64)> = Vec::new();
        for workload_id in holders
            .iter()
            .chain(elsewhere.iter().map(|(_, workload_id)| workload_id))
        {
            age_workload(&client, workload_id, Duration::from_secs(3_600));
            before.push((
                workload_id.clone(),
                updated_at_of(&client, workload_id, &case).await,
            ));
        }
        let recorded = |workload_id: &str| {
            before
                .iter()
                .find(|(key, _)| key == workload_id)
                .map(|(_, at)| *at)
                .unwrap_or_else(|| panic!("case {case:?}: {workload_id} must have been recorded"))
        };

        assert_deleted(
            &client.delete_profile(&target, &format!("del-{case}")).await,
            &case,
        );

        for (index, workload_id) in holders.iter().enumerate() {
            // The association is still there, so the instant that did not move reports a
            // workload the delete really left alone.
            assert_eq!(
                associations_of(&client, workload_id, &case).await,
                vec![(target.clone(), pinned.clone())],
                "case {case:?}/holder-{index}: the holding workload keeps the deleted \
                 profile's association"
            );
            let after = updated_at_of(&client, workload_id, &case).await;
            let was = recorded(workload_id);
            assert_eq!(
                after, was,
                "case {case:?}/holder-{index}: the delete changed nothing about this \
                 workload, so its UpdatedAt must not move, got {after} after {was}"
            );
        }

        for (label, workload_id) in &elsewhere {
            let after = updated_at_of(&client, workload_id, &case).await;
            let was = recorded(workload_id);
            assert_eq!(
                after, was,
                "case {case:?}/{label}: the delete touched no workload, so its UpdatedAt \
                 must not move, got {after} after {was}"
            );
        }

        assert_eq!(
            associations_of(&client, &holding_another, &case)
                .await
                .iter()
                .map(|(arn, _)| arn.clone())
                .collect::<Vec<String>>(),
            vec![other_profile.clone()],
            "case {case:?}: a workload holding another profile keeps its association"
        );
    }
}

