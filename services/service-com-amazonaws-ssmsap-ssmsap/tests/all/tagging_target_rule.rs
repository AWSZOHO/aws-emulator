// SPDX-License-Identifier: CC0-1.0

//! The ONE rule the three ARN-addressed tagging calls admit their target by, driven over
//! the wire through all three of them.
//!
//! The rule pinned here: whether a `ResourceArn` names a resource of this account and
//! Region is decided in ONE place, which also WORDS the refusal — so
//! `ListTagsForResource`, `TagResource` and `UntagResource` serve exactly the same ARNs
//! and refuse exactly the same ARNs with the same status, the same error class and the
//! same sentence, byte for byte. A route that resolved its target through a different
//! predicate, or worded its refusal differently, would show up here as two of the three
//! disagreeing about the SAME ARN.
//!
//! The rows span what the rule generalises over: the kind of resource an ARN names that
//! this Region does hold (the registered application, a SAP HANA database of that
//! registration) and the ways an ARN names nothing here (an application nothing
//! registered, a database id the registration never named, a database of an application
//! nothing registered, the registered application spelled for another Region, the
//! registered application addressed at another regional endpoint, and another service's
//! resource on either branch of the modelled `SsmSapArn` pattern).
//!
//! Every call goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns) and through the route's OWN call helper, the one its own suite drives
//! (`tests/all/resource_tags.rs`, `tests/all/tag_resource.rs`, `tests/all/untag_resource.rs`),
//! rather than a second spelling of the binding — so the restJson1 routing of
//! `/tags/{resourceArn}`, the boundary constraint walk, the handler and the error
//! serialization all run exactly as they do in the emulator binary. Nothing reaches into
//! `crate::state` directly: the resources the rows resolve are the ones a
//! `RegisterApplication` persisted, and a tag is only believed when a later
//! `ListTagsForResource` reports it back.

use std::collections::BTreeMap;

use service_com_amazonaws_ssmsap_ssmsap::scaffolded::NOT_FOUND_CODE;
use service_com_amazonaws_ssmsap_ssmsap::state::RESOURCE_NOT_FOUND_MESSAGE;

use crate::application_lifecycle::{tag_pairs, Emulator, Reply};
use crate::resource_tags::{
    application_arn, database_arn, list_tags_in_region, register, registration,
};
use crate::tag_resource::{pairs, tag_in_region};
use crate::untag_resource::untag_in_region;
use crate::validation_message_rendering::message;

/// The Region this suite signs for, which is the Region the resources it registers live
/// in.
const REGION: &str = "us-east-1";

/// A Region nothing here is registered in, so the same resource spelled for it — or
/// addressed at it — names no resource of the partition the calls run against.
const OTHER_REGION: &str = "us-west-2";

/// The status the tagging routes' own not-found class carries.
const NOT_FOUND_STATUS: u16 = 404;

/// The application whose resources the served rows name.
const APPLICATION: &str = "tag-target-present";

/// The SAP HANA database that registration names through its `Credentials`.
const DATABASE: &str = "HDB";

/// An application id nothing registers, so every ARN built from it names no resource of
/// this Region.
const UNREGISTERED_APPLICATION: &str = "tag-target-absent";

/// The tag the rows carry: one pair inside the modelled `TagKey` and `TagValue`
/// constraints, so a case is about the target the call names and not about the tag.
const KEY: &str = "env";
const VALUE: &str = "dev";

/// What each of the three routes answered for ONE ARN at ONE endpoint, each called through
/// the helper its own suite drives.
async fn answers(emulator: &Emulator, region: &str, arn: &str) -> Vec<(&'static str, Reply)> {
    vec![
        (
            "ListTagsForResource",
            list_tags_in_region(emulator, region, arn).await,
        ),
        (
            "TagResource",
            tag_in_region(emulator, region, arn, &pairs(&[(KEY, VALUE)])).await,
        ),
        (
            "UntagResource",
            untag_in_region(emulator, region, arn, &[KEY.to_string()]).await,
        ),
    ]
}

/// One row: how an assertion names it, the Region the call is made at, the ARN it carries,
/// and whether this Region holds the resource that ARN names — the one thing the rule
/// decides.
struct Target {
    label: &'static str,
    region: &'static str,
    arn: String,
    is_held: bool,
}

/// The rows: the ARNs this Region holds a resource by, and the ARNs it does not.
fn targets() -> Vec<Target> {
    let row = |label: &'static str, region: &'static str, arn: String, is_held: bool| Target {
        label,
        region,
        arn,
        is_held,
    };
    vec![
        // Served: the registration's own ARN and the ARN of a resource derived from it.
        row(
            "the registered application",
            REGION,
            application_arn(REGION, APPLICATION),
            true,
        ),
        row(
            "a SAP HANA database of that registration",
            REGION,
            database_arn(REGION, APPLICATION, DATABASE),
            true,
        ),
        // Refused: every ARN this Region holds no resource by.
        row(
            "an application nothing registered",
            REGION,
            application_arn(REGION, UNREGISTERED_APPLICATION),
            false,
        ),
        row(
            "a database id the registration never named",
            REGION,
            database_arn(REGION, APPLICATION, "TNT9"),
            false,
        ),
        row(
            "a database of an application nothing registered",
            REGION,
            database_arn(REGION, UNREGISTERED_APPLICATION, DATABASE),
            false,
        ),
        row(
            "the registered application spelled for another Region",
            REGION,
            application_arn(OTHER_REGION, APPLICATION),
            false,
        ),
        row(
            "the registered application addressed at another regional endpoint",
            OTHER_REGION,
            application_arn(REGION, APPLICATION),
            false,
        ),
        row(
            "another service's resource, on the path branch of the ARN pattern",
            REGION,
            "arn:aws:s3:::a-bucket/an-object".to_string(),
            false,
        ),
        row(
            "another service's resource, on the colon branch of the ARN pattern",
            REGION,
            format!("arn:aws:sqs:{REGION}:{}:a-queue", engine::EMULATOR_ACCOUNT_ID),
            false,
        ),
    ]
}

/// How a refusal reads on the wire: the four things a client branches on, as a value, so
/// two routes' refusals compare as one.
#[derive(Debug, PartialEq, Eq)]
struct Refusal {
    status: u16,
    code: String,
    error_type_header: Option<String>,
    message: String,
}

impl Refusal {
    fn of(reply: &Reply) -> Self {
        Self {
            status: reply.status,
            code: reply.code().to_string(),
            error_type_header: reply.error_type_header.clone(),
            message: message(reply),
        }
    }

    /// The refusal the one place that words it produces for an ARN naming no resource
    /// here.
    fn single_homed() -> Self {
        Self {
            status: NOT_FOUND_STATUS,
            code: NOT_FOUND_CODE.to_string(),
            error_type_header: Some(NOT_FOUND_CODE.to_string()),
            message: RESOURCE_NOT_FOUND_MESSAGE.to_string(),
        }
    }
}

/// RULE: one place decides whether a `ResourceArn` names a resource of this account and
/// Region and words the refusal, so the listing, the tagging and the untagging serve the
/// same ARNs and refuse the same ARNs with the same status, class and sentence.
#[tokio::test]
async fn the_three_tagging_calls_admit_one_target() {
    let emulator = Emulator::new();
    register(
        &emulator,
        "a registered application",
        registration(APPLICATION, &[], Some(&[DATABASE])),
    )
    .await;

    for target in targets() {
        let arn = target.arn.as_str();
        // What each of the three answered for this ONE ARN, so the routes are compared
        // against each other rather than each against a restated expectation.
        let answered = answers(&emulator, target.region, arn).await;

        if target.is_held {
            for (operation, reply) in &answered {
                let case = format!("{operation}/{}", target.label);
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: the ARN names a resource this Region holds, expected \
                     HTTP 200, got {reply:?}"
                );
            }
            continue;
        }

        let expected = Refusal::single_homed();
        for (operation, reply) in &answered {
            let case = format!("{operation}/{}", target.label);
            let refusal = Refusal::of(reply);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected the refusal the one place words, {expected:?}, got \
                 {refusal:?}"
            );
            assert!(
                !refusal.message.contains(arn),
                "case {case:?}: the sentence is fixed, so it reports no part of {arn:?}, got \
                 {:?}",
                refusal.message
            );
        }
    }
}

/// RULE: the step that admits the target is the SAME step for all three routes, so an ARN
/// one of them serves is an ARN all three serve end to end — the tag the `POST` attaches
/// is the tag the `GET` reports and the `DELETE` removes — and an ARN one of them refuses
/// is persisted by none of them.
#[tokio::test]
async fn an_admitted_target_round_trips_and_a_refused_one_persists_nothing() {
    let emulator = Emulator::new();
    register(
        &emulator,
        "a registered application",
        registration(APPLICATION, &[], Some(&[DATABASE])),
    )
    .await;

    for target in targets() {
        let arn = target.arn.as_str();
        let case = target.label;

        if target.is_held {
            let tagged = tag_in_region(&emulator, target.region, arn, &pairs(&[(KEY, VALUE)])).await;
            assert_eq!(
                tagged.status, 200,
                "case {case:?}: expected HTTP 200 from TagResource, got {tagged:?}"
            );
            let read = list_tags_in_region(&emulator, target.region, arn).await;
            let reported = tag_pairs(read.member("tags"));
            let expected: BTreeMap<String, String> =
                BTreeMap::from([(KEY.to_string(), VALUE.to_string())]);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected ListTagsForResource to report {expected:?}, got \
                 {reported:?}"
            );

            let untagged = untag_in_region(&emulator, target.region, arn, &[KEY.to_string()]).await;
            assert_eq!(
                untagged.status, 200,
                "case {case:?}: expected HTTP 200 from UntagResource, got {untagged:?}"
            );
            let reread = list_tags_in_region(&emulator, target.region, arn).await;
            let left = tag_pairs(reread.member("tags"));
            assert!(
                left.is_empty(),
                "case {case:?}: the one tag was removed, expected an empty set, got {left:?}"
            );
            continue;
        }

        // A refused call wrote nothing, so the ARN is still one no route of the three
        // resolves — it did not become a resource by being tagged.
        let tagged = tag_in_region(&emulator, target.region, arn, &pairs(&[(KEY, VALUE)])).await;
        assert_eq!(
            Refusal::of(&tagged),
            Refusal::single_homed(),
            "case {case:?}: expected TagResource to refuse, got {tagged:?}"
        );
        for (operation, reply) in answers(&emulator, target.region, arn).await {
            assert_eq!(
                Refusal::of(&reply),
                Refusal::single_homed(),
                "case {case:?}: after the refused TagResource, expected {operation} to refuse \
                 the same way, got {reply:?}"
            );
        }
    }
}
