// SPDX-License-Identifier: CC0-1.0

//! RULE: every identifier this service ASSIGNS is DRAWN rather than derived from how many
//! records the store holds.
//!
//! An id FIS hands back for a resource a caller created is the resource kind's fixed
//! prefix (`EXT` for an experiment template, `EXP` for an experiment) followed by a run of
//! alphanumeric characters, in either case, carrying at least one letter — and nothing in
//! the response lets a caller derive the next one: consecutive creates answer unrelated
//! values, sharing no long leading run and advancing by no fixed step. That is the whole
//! of the rule, so this suite asserts it over BOTH minting operations
//! (`CreateExperimentTemplate` and `StartExperiment`, which draw through the one minter)
//! and over a RUN of consecutive calls rather than a single one, because what a counter
//! gets wrong only shows between calls.
//!
//! Every assertion goes through the router, so each case exercises routing, the handler,
//! the persisted state and serialization — the path a client takes. The drawn id is also
//! read back through the resource's own reader and compared with the ARN it was reported
//! under, because an opaque id is only useful while it stays the key of its record.

use std::collections::BTreeSet;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::experiment_lifecycle::{
    create_template, emulator, send, start_experiment, Answer, FALLBACK_REGION, WAIT_DURATION,
};

/// The account id every ARN this emulator mints carries (`::engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// How many characters follow the prefix of an id this service mints, spelled out here
/// rather than imported from the crate so a changed id form fails this suite.
const ID_SUFFIX_LEN: usize = 12;

/// The characters a drawn id suffix is written with, spelled out for the same reason: the
/// digits and the letters in both cases. Its ORDER is also how a suffix is read as a
/// base-62 numeral below.
const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// How many consecutive ids of one kind a case mints. More than two, so the DIFFERENCES
/// between successive ids are a sequence a case can look at rather than one number.
const DRAWS: usize = 4;

/// The longest leading run two ids minted back to back may share after their prefix: half
/// the suffix. A counter-derived id of this width shares all but its last position.
const SHARED_PREFIX_CEILING: usize = ID_SUFFIX_LEN / 2;

/// How far apart two drawn ids must be as base-62 numerals: a counter's successive ids
/// differ by its step, so anything this far apart cannot be a count.
const MINIMUM_DISTANCE: u128 = 62u128.pow(SHARED_PREFIX_CEILING as u32);

/// A well-formed IAM role ARN for the templates this suite creates. The emulator's IAM
/// store holds no role for it, which is what lets `StartExperiment` accept it.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/fis-drawn-ids";

/// One kind of resource this service mints an id for.
#[derive(Debug, Clone, Copy)]
struct Minted {
    /// How a failing assertion names this kind.
    label: &'static str,
    /// The fixed text every id of this kind starts with.
    prefix: &'static str,
    /// The ARN resource type the id is reported under.
    resource: &'static str,
    /// Where the record behind the id is read back.
    read_path: &'static str,
    /// The output member that reader reports the record in.
    member: &'static str,
}

/// The experiment template `CreateExperimentTemplate` mints an id for.
const TEMPLATE: Minted = Minted {
    label: "CreateExperimentTemplate",
    prefix: "EXT",
    resource: "experiment-template",
    read_path: "/experimentTemplates",
    member: "experimentTemplate",
};

/// The experiment `StartExperiment` mints an id for — the same minter, behind the other
/// prefix.
const EXPERIMENT: Minted = Minted {
    label: "StartExperiment",
    prefix: "EXP",
    resource: "experiment",
    read_path: "/experiments",
    member: "experiment",
};

/// The `id` and `arn` a create answered, with the member they arrived in asserted present.
fn reported(case: &str, kind: Minted, answer: &Answer) -> (String, String) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from {}, got {} with {:?}",
        kind.label, answer.status, answer.body
    );
    let record = answer.member(kind.member);
    let id = record["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {}.id in {:?}", kind.member, answer.body))
        .to_string();
    let arn = record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {}.arn in {:?}", kind.member, answer.body))
        .to_string();
    (id, arn)
}

/// Create `count` experiment templates, reporting each one's `(id, arn)` in the order they
/// were created.
async fn minted_templates(router: &MultiServiceRouter, count: usize) -> Vec<(String, String)> {
    let mut minted = Vec::with_capacity(count);
    for index in 0..count {
        let case = format!("template-{index}");
        let answer = create_template(
            router,
            json!({
                "clientToken": format!("drawn-ids-template-{index}"),
                "description": format!("wait-only template {index}"),
                "roleArn": ROLE_ARN,
                "stopConditions": [{ "source": "none" }],
                "targets": {},
                "actions": {
                    "pause": {
                        "actionId": "aws:fis:wait",
                        "parameters": { "duration": WAIT_DURATION }
                    }
                }
            }),
        )
        .await;
        minted.push(reported(&case, TEMPLATE, &answer));
    }
    minted
}

/// Start `count` experiments from `template_id`, reporting each one's `(id, arn)` in the
/// order they were started.
async fn minted_experiments(
    router: &MultiServiceRouter,
    template_id: &str,
    count: usize,
) -> Vec<(String, String)> {
    let mut minted = Vec::with_capacity(count);
    for index in 0..count {
        let case = format!("experiment-{index}");
        let answer = start_experiment(
            router,
            json!({
                "clientToken": format!("drawn-ids-experiment-{index}"),
                "experimentTemplateId": template_id
            }),
        )
        .await;
        minted.push(reported(&case, EXPERIMENT, &answer));
    }
    minted
}

/// A suffix read as a base-62 numeral over [`ALPHABET`], so two ids can be compared as
/// NUMBERS and not only as text. Twelve base-62 digits do not fit in 64 bits, hence `u128`.
fn base62_value(case: &str, suffix: &str) -> u128 {
    suffix.chars().fold(0u128, |value, digit| {
        let place = ALPHABET.find(digit).unwrap_or_else(|| {
            panic!("case {case:?}: {digit:?} is outside the minted alphabet in {suffix:?}")
        });
        value * 62 + place as u128
    })
}

/// How many leading characters two ids share.
fn shared_prefix(left: &str, right: &str) -> usize {
    left.chars()
        .zip(right.chars())
        .take_while(|(left, right)| left == right)
        .count()
}

#[tokio::test]
async fn a_minted_id_is_drawn_and_carries_no_count_of_the_records_before_it() {
    let router = emulator();
    let templates = minted_templates(&router, DRAWS).await;
    let experiments = minted_experiments(&router, &templates[0].0, DRAWS).await;

    // The rows are the two minting operations: both draw through the one minter, so both
    // are held to the one form and the one absence of a counting relationship.
    for (kind, minted) in [(TEMPLATE, templates), (EXPERIMENT, experiments)] {
        let suffixes: Vec<String> = minted
            .iter()
            .enumerate()
            .map(|(index, (id, arn))| {
                let case = format!("{} draw {index}", kind.label);
                let suffix = id.strip_prefix(kind.prefix).unwrap_or_else(|| {
                    panic!("case {case:?}: expected an id behind {:?}, got {id:?}", kind.prefix)
                });
                assert_eq!(
                    suffix.chars().count(),
                    ID_SUFFIX_LEN,
                    "case {case:?}: expected {ID_SUFFIX_LEN} characters after the prefix, \
                     got {id:?}"
                );
                assert!(
                    suffix.chars().all(|c| c.is_ascii_alphanumeric()),
                    "case {case:?}: expected alphanumeric characters after the prefix, \
                     got {id:?}"
                );
                assert!(
                    suffix.chars().any(|c| c.is_ascii_alphabetic()),
                    "case {case:?}: expected a letter after the prefix, got {id:?}"
                );
                assert_eq!(
                    arn,
                    &format!(
                        "arn:aws:fis:{FALLBACK_REGION}:{ACCOUNT_ID}:{}/{id}",
                        kind.resource
                    ),
                    "case {case:?}: expected the arn to name the drawn id, got {arn:?}"
                );
                suffix.to_string()
            })
            .collect();

        // Distinct: an id is the key of exactly one record.
        let distinct: BTreeSet<&String> = suffixes.iter().collect();
        assert_eq!(
            distinct.len(),
            suffixes.len(),
            "case {}: expected {} distinct ids, got {suffixes:?}",
            kind.label,
            suffixes.len()
        );

        // No long shared leading run, and no fixed step: both are what a zero-padded
        // counter would show between consecutive creates.
        let values: Vec<u128> = suffixes
            .iter()
            .enumerate()
            .map(|(index, suffix)| base62_value(&format!("{} draw {index}", kind.label), suffix))
            .collect();
        let mut steps: Vec<u128> = Vec::new();
        for (index, pair) in suffixes.windows(2).enumerate() {
            let case = format!("{} draws {index}..{}", kind.label, index + 1);
            let shared = shared_prefix(&pair[0], &pair[1]);
            assert!(
                shared <= SHARED_PREFIX_CEILING,
                "case {case:?}: two ids minted back to back share at most \
                 {SHARED_PREFIX_CEILING} leading characters, got {shared} in \
                 {:?} and {:?}",
                pair[0],
                pair[1]
            );
            let distance = values[index].abs_diff(values[index + 1]);
            assert!(
                distance >= MINIMUM_DISTANCE,
                "case {case:?}: expected two drawn ids at least {MINIMUM_DISTANCE} apart as \
                 base-62 numerals, got {distance} between {:?} and {:?}",
                pair[0],
                pair[1]
            );
            steps.push(distance);
        }
        assert!(
            steps.iter().collect::<BTreeSet<&u128>>().len() > 1,
            "case {}: every pair of consecutive ids is the same distance apart, so the id \
             advances by a step: {steps:?}",
            kind.label
        );

        // The drawn id is the key of its record: its own reader answers it, reporting the
        // same id and the same ARN.
        for (index, (id, arn)) in minted.iter().enumerate() {
            let case = format!("{} draw {index}", kind.label);
            let answer = send(
                &router,
                "GET",
                &format!("{}/{id}", kind.read_path),
                None,
                FALLBACK_REGION,
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the drawn id to read back, got {} with {:?}",
                answer.status, answer.body
            );
            let record = answer.member(kind.member);
            assert_eq!(
                record["id"].as_str(),
                Some(id.as_str()),
                "case {case:?}: expected the reader to report the drawn id, got {:?}",
                record["id"]
            );
            assert_eq!(
                record["arn"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: expected the reader to report the reported arn, got {:?}",
                record["arn"]
            );
        }
    }
}

#[tokio::test]
async fn two_independent_stores_do_not_hand_out_the_same_first_id() {
    // A counter starts at the same place in every store, so the FIRST id of two fresh
    // emulators is the one place a counted id collides outright — and an id that collides
    // across stores is no longer a stable key for one record.
    let first = emulator();
    let second = emulator();
    let (first_template, _) = minted_templates(&first, 1).await.remove(0);
    let (second_template, _) = minted_templates(&second, 1).await.remove(0);
    assert_ne!(
        first_template, second_template,
        "expected two independently built stores to draw different first template ids, \
         got {first_template:?} from both"
    );

    let (first_experiment, _) = minted_experiments(&first, &first_template, 1)
        .await
        .remove(0);
    let (second_experiment, _) = minted_experiments(&second, &second_template, 1)
        .await
        .remove(0);
    assert_ne!(
        first_experiment, second_experiment,
        "expected two independently built stores to draw different first experiment ids, \
         got {first_experiment:?} from both"
    );
}
