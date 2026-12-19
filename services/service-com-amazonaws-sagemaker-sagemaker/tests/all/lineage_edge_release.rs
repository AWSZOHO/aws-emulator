// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for how SageMaker RELEASES an edge, and for what it answers when
//! the edge, or either end of it, is not there.
//!
//! Two rules, each asserted over a TABLE of inputs rather than over one recorded call:
//!
//! * RULE (release): an edge is identified by its PAIR and by nothing else, and releasing
//!   one resolves NEITHER end — `DeleteAssociation` over a lineage edge and
//!   `DisassociateTrialComponent` over a trial component's membership of a trial each remove
//!   the entry their pair names if the account holds it and answer 200 reporting both ends,
//!   whether or not that entry was there and whether or not the ends name anything the
//!   account holds. The state the caller asked for is the state it ends up with.
//! * RULE (listing): a listing NARROWED TO AN ENTITY asks about that entity, so
//!   `ListAssociations` resolves the `SourceArn` or `DestinationArn` the request narrowed it
//!   by and refuses an ARN naming no lineage entity this account holds with the modelled
//!   `ResourceNotFound` and `Resource '<the submitted ARN>' does not exist.` — rather than
//!   with an empty page, which a caller cannot tell from an entity that is gone.
//!
//! The two together are the asymmetry the recordings show for ONE ARN in two consecutive
//! calls: the release answers it 200 while the listing asked about it reports that it does
//! not exist.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! harness `inference_deployment_lifecycle` declares.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::lineage_entity_noun_in_refusals::{
    arn_of, association_end_sentence, create_entity, KINDS,
};

/// The Region every request of this suite signs for, unless the case says otherwise.
const REGION: &str = "us-east-1";

/// The ARN resource kind `TrialArn` is modelled with
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:experiment-trial/`, smithy_query
/// operation=DisassociateTrialComponent), spelled out here so the test pins the wire form
/// rather than echoing the constant under test.
const TRIAL_KIND: &str = "experiment-trial";

/// The ARN resource kind `TrialComponentArn` is modelled with
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:experiment-trial-component/`,
/// smithy_query operation=DisassociateTrialComponent). See [`TRIAL_KIND`].
const COMPONENT_KIND: &str = "experiment-trial-component";

/// An `arn:aws:sagemaker:<region>:<account>:<kind>/<name>` ARN, as this service mints one.
fn arn(region: &str, kind: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:{kind}/{name}")
}

/// Release the lineage edge `source` -> `destination`, signing for `region`.
async fn release_edge(
    emulator: &Emulator,
    region: &str,
    source: &str,
    destination: &str,
) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DeleteAssociation",
            &json!({ "SourceArn": source, "DestinationArn": destination }),
        )
        .await
}

/// Require that releasing `source` -> `destination` answers 200 with both ends echoed as
/// the request carried them.
async fn assert_release_echoes_both_ends(
    emulator: &Emulator,
    case: &str,
    source: &str,
    destination: &str,
) {
    let (status, answered) = release_edge(emulator, REGION, source, destination).await;
    assert_eq!(
        status, 200,
        "case {case:?}: releasing an edge must answer 200, got {status} with {answered}"
    );
    assert_eq!(
        (
            str_field(&answered, "SourceArn"),
            str_field(&answered, "DestinationArn"),
        ),
        (source.to_string(), destination.to_string()),
        "case {case:?}: the release must report both ends, got {answered:?}"
    );
}

/// How many lineage edges the account holds, read back through the listing with no end
/// filter at all, so a release that must change nothing can be shown to have changed
/// nothing.
async fn stored_edge_count(emulator: &Emulator) -> usize {
    let listed = emulator.ok("ListAssociations", &json!({ "MaxResults": 100 })).await;
    listed
        .get("AssociationSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AssociationSummaries list in {listed}"))
        .len()
}

/// RULE (release): `DeleteAssociation` removes the edge its pair names if the account holds
/// it and answers 200 reporting both ends either way — for a stored edge, for a pair of
/// stored entities no edge was added between, for ends naming nothing at all, and for the
/// same release repeated.
#[tokio::test]
async fn releasing_a_lineage_edge_answers_both_ends_whether_or_not_it_is_stored() {
    let emulator = Emulator::new();

    // Two stored entities and one edge between them, plus an unrelated edge that every row
    // must leave alone.
    let source = create_entity(&emulator, REGION, &KINDS[0], "releasesource").await;
    let destination = create_entity(&emulator, REGION, &KINDS[1], "releasedestination").await;
    let spare_source = create_entity(&emulator, REGION, &KINDS[2], "sparesource").await;
    let spare_destination = create_entity(&emulator, REGION, &KINDS[3], "sparedestination").await;
    for (from, to) in [
        (&source, &destination),
        (&spare_source, &spare_destination),
    ] {
        let (status, added) = emulator
            .call_in(
                REGION,
                "AddAssociation",
                &json!({ "SourceArn": from, "DestinationArn": to }),
            )
            .await;
        assert_eq!(
            status, 200,
            "seeding the edge {from} -> {to}: expected HTTP 200, got {status} with {added}"
        );
    }
    assert_eq!(
        stored_edge_count(&emulator).await,
        2,
        "the seeded edge count"
    );

    // The one row that really removes something: the stored edge goes, and the listing
    // narrowed to its source no longer reports it.
    assert_release_echoes_both_ends(&emulator, "a-stored-edge", &source, &destination).await;
    assert_eq!(
        stored_edge_count(&emulator).await,
        1,
        "case \"a-stored-edge\": exactly the released edge must be gone"
    );

    // Rows differ along WHY the pair names no stored edge: the release just performed is
    // repeated, the two stored entities are named in the other order (the pair is ordered),
    // two stored entities with no edge between them at all, and ends that name no entity
    // this account holds — never created, created and then deleted, and an ARN of another
    // account, another partition or another Region.
    let gone_name = "releasedeleted";
    let gone = create_entity(&emulator, REGION, &KINDS[2], gone_name).await;
    emulator
        .ok("DeleteContext", &json!({ "ContextName": gone_name }))
        .await;
    let never = arn_of(REGION, &KINDS[0], ACCOUNT, "aws", "releasenever");
    let other_account = arn_of(REGION, &KINDS[1], "210987654321", "aws", "releaseforeign");
    let other_partition = arn_of(REGION, &KINDS[2], ACCOUNT, "aws-us-gov", "releasegov");
    let other_region = arn_of("eu-west-2", &KINDS[3], ACCOUNT, "aws", "releaseelsewhere");
    let rows: Vec<(&str, String, String)> = vec![
        (
            "the-same-release-repeated",
            source.clone(),
            destination.clone(),
        ),
        (
            "the-pair-in-the-other-order",
            destination.clone(),
            source.clone(),
        ),
        (
            "two-stored-entities-with-no-edge",
            source.clone(),
            spare_source.clone(),
        ),
        ("an-end-never-created", never.clone(), destination.clone()),
        ("both-ends-never-created", never.clone(), never.clone()),
        ("an-end-that-was-deleted", gone.clone(), destination.clone()),
        (
            "an-end-of-another-account",
            other_account.clone(),
            destination.clone(),
        ),
        (
            "an-end-of-another-partition",
            source.clone(),
            other_partition.clone(),
        ),
        (
            "an-end-of-another-region",
            other_region.clone(),
            destination.clone(),
        ),
    ];
    for (case, from, to) in &rows {
        assert_release_echoes_both_ends(&emulator, case, from, to).await;
        assert_eq!(
            stored_edge_count(&emulator).await,
            1,
            "case {case:?}: a release that names no stored edge must remove nothing"
        );
    }

    // And the edge nothing named is still exactly where it was.
    let listed = emulator
        .ok(
            "ListAssociations",
            &json!({ "SourceArn": spare_source, "MaxResults": 50 }),
        )
        .await;
    let summaries = listed
        .get("AssociationSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AssociationSummaries list in {listed}"));
    assert_eq!(
        summaries
            .iter()
            .map(|summary| str_field(summary, "DestinationArn"))
            .collect::<Vec<_>>(),
        vec![spare_destination],
        "the unrelated edge must survive every release above, got {listed:?}"
    );
}

/// RULE (release): `DisassociateTrialComponent` drops the membership its pair names if the
/// account holds it and answers 200 reporting the ARN each name denotes either way — for a
/// recorded membership, for stored ends with no membership, and for names nothing created,
/// including names at each published bound of `ExperimentEntityName`.
#[tokio::test]
async fn releasing_a_membership_answers_both_ends_whether_or_not_it_is_recorded() {
    let emulator = Emulator::new();

    for (target, body) in [
        ("CreateExperiment", json!({ "ExperimentName": "release-exp" })),
        (
            "CreateTrial",
            json!({ "TrialName": "release-trial", "ExperimentName": "release-exp" }),
        ),
        (
            "CreateTrialComponent",
            json!({ "TrialComponentName": "release-component" }),
        ),
        (
            "AssociateTrialComponent",
            json!({
                "TrialName": "release-trial",
                "TrialComponentName": "release-component",
            }),
        ),
    ] {
        let (status, created) = emulator.call_in(REGION, target, &body).await;
        assert_eq!(
            status, 200,
            "seeding {target}: expected HTTP 200, got {status} with {created}"
        );
    }

    // Rows differ along whether the membership was recorded and along the SHAPE of the names
    // the request carries: the stored pair, that same release repeated, the stored trial with
    // a component nothing created, and names at each published bound of
    // `ExperimentEntityName` (`len 1..120`, pattern `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,119}$`,
    // smithy_query operation=DisassociateTrialComponent) — one character, 120 characters, a
    // digit-leading name and a hyphen-separated one — none of which names a stored entity.
    let at_the_length_bound = "t".repeat(120);
    let component_at_the_length_bound = "c".repeat(120);
    let rows: Vec<(&str, String, String)> = vec![
        (
            "the-recorded-membership",
            "release-trial".to_string(),
            "release-component".to_string(),
        ),
        (
            "the-same-release-repeated",
            "release-trial".to_string(),
            "release-component".to_string(),
        ),
        (
            "a-stored-trial-and-a-component-nothing-created",
            "release-trial".to_string(),
            "component-absent".to_string(),
        ),
        (
            "names-at-the-shortest-length",
            "t".to_string(),
            "c".to_string(),
        ),
        (
            "names-at-the-longest-length",
            at_the_length_bound.clone(),
            component_at_the_length_bound.clone(),
        ),
        (
            "a-digit-leading-name",
            "9thtrial".to_string(),
            "9thcomponent".to_string(),
        ),
        (
            "hyphen-separated-names",
            "a-b-c-trial".to_string(),
            "a-b-c-component".to_string(),
        ),
    ];

    for (case, trial, component) in &rows {
        let (status, answered) = emulator
            .call_in(
                REGION,
                "DisassociateTrialComponent",
                &json!({ "TrialName": trial, "TrialComponentName": component }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: releasing a membership must answer 200, got {status} with \
             {answered}"
        );
        assert_eq!(
            (
                str_field(&answered, "TrialArn"),
                str_field(&answered, "TrialComponentArn"),
            ),
            (
                arn(REGION, TRIAL_KIND, trial),
                arn(REGION, COMPONENT_KIND, component),
            ),
            "case {case:?}: the release must report the ARN each name denotes, got \
             {answered:?}"
        );
    }

    // Both resources themselves survive every release above: only edges go.
    for (target, member, name) in [
        ("DescribeTrial", "TrialName", "release-trial"),
        (
            "DescribeTrialComponent",
            "TrialComponentName",
            "release-component",
        ),
    ] {
        let (status, described) = emulator
            .call_in(REGION, target, &json!({ member: name }))
            .await;
        assert_eq!(
            status, 200,
            "case {target}: the resource itself must survive, got {status} with {described}"
        );
    }
}

/// RULE (listing): `ListAssociations` resolves the entity the request narrowed it to and
/// refuses an ARN naming none this account holds with `ResourceNotFound` and
/// `Resource '<the submitted ARN>' does not exist.` — at either end filter, for every entity
/// kind an `AssociationEntityArn` admits, and however the ARN came to name nothing.
#[tokio::test]
async fn a_listing_narrowed_to_an_entity_that_does_not_exist_is_refused() {
    let emulator = Emulator::new();

    // One stored entity, so the rows below are about resolution rather than about the
    // listing being refusable at all.
    let stored = create_entity(&emulator, REGION, &KINDS[0], "listingpresent").await;

    for kind in KINDS {
        // Rows differ along the entity kind and along how the ARN came to name nothing:
        // never created, and an ARN of another account, another partition or another
        // Region — one no resource of this account can be addressed by at all.
        let name = format!("listing{}", kind.segment.replace('-', ""));
        let rows = [
            ("never-created", arn_of(REGION, kind, ACCOUNT, "aws", &name)),
            (
                "another-account",
                arn_of(REGION, kind, "210987654321", "aws", &name),
            ),
            (
                "another-partition",
                arn_of(REGION, kind, ACCOUNT, "aws-us-gov", &name),
            ),
            (
                "another-region",
                arn_of("eu-west-2", kind, ACCOUNT, "aws", &name),
            ),
        ];
        for (reason, absent) in rows {
            // Both end filters, each on its own and together with the stored end, so the
            // rule covers whichever member narrowed the listing.
            for (position, narrowed) in [
                ("source-alone", json!({ "SourceArn": absent })),
                ("destination-alone", json!({ "DestinationArn": absent })),
                (
                    "source-absent-destination-stored",
                    json!({ "SourceArn": absent, "DestinationArn": stored }),
                ),
                (
                    "source-stored-destination-absent",
                    json!({ "SourceArn": stored, "DestinationArn": absent }),
                ),
            ] {
                let case = format!("{}-{reason}-{position}", kind.segment);
                let (status, refused) = emulator
                    .call_in(REGION, "ListAssociations", &narrowed)
                    .await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a listing narrowed to an absent entity must be refused, \
                     got {status} with {refused}"
                );
                assert_eq!(
                    error_code(&refused),
                    "ResourceNotFound",
                    "case {case:?}: expected ResourceNotFound, got {refused:?}"
                );
                assert_eq!(
                    message(&refused),
                    association_end_sentence(&absent),
                    "case {case:?}: expected {:?}, got {refused:?}",
                    association_end_sentence(&absent)
                );
            }
        }
    }

    // The stored entity is SERVED at either end filter, empty page and all: the refusal is
    // about an entity the account does not hold.
    for narrowed in [
        json!({ "SourceArn": stored }),
        json!({ "DestinationArn": stored }),
        json!({ "SourceArn": stored, "DestinationArn": stored }),
    ] {
        let (status, listed) = emulator
            .call_in(REGION, "ListAssociations", &narrowed)
            .await;
        assert_eq!(
            status, 200,
            "case {narrowed}: a listing narrowed to a stored entity must be served, got \
             {status} with {listed}"
        );
        assert_eq!(
            listed
                .get("AssociationSummaries")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0),
            "case {narrowed}: an entity with no edges lists an empty set, got {listed:?}"
        );
    }
}

/// RULE (both): ONE ARN, two answers — the release of an edge whose end it is answers 200
/// reporting it, while the listing asked about the same ARN in the next breath reports that
/// it does not exist. A deleted entity is the same ARN before and after, so the pair of
/// answers is about the OPERATION and not about the ARN.
#[tokio::test]
async fn the_release_answers_an_arn_the_listing_reports_as_absent() {
    let emulator = Emulator::new();

    // Rows: an entity nothing ever created, and one created and then deleted — the same ARN
    // either way, so what differs is only whether the account ever held it.
    let never = arn_of(REGION, &KINDS[2], ACCOUNT, "aws", "twoanswersnever");
    let gone_name = "twoanswersgone";
    let gone = create_entity(&emulator, REGION, &KINDS[2], gone_name).await;
    emulator
        .ok("DeleteContext", &json!({ "ContextName": gone_name }))
        .await;

    for (case, source) in [("never-created", &never), ("deleted", &gone)] {
        let destination = arn_of(REGION, &KINDS[2], ACCOUNT, "aws", "twoanswersother");
        assert_release_echoes_both_ends(&emulator, case, source, &destination).await;

        let (status, refused) = emulator
            .call_in(REGION, "ListAssociations", &json!({ "SourceArn": source }))
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}: the listing asked about the same ARN must refuse, got {status} \
             with {refused}"
        );
        assert_eq!(
            message(&refused),
            association_end_sentence(source),
            "case {case:?}: expected {:?}, got {refused:?}",
            association_end_sentence(source)
        );
    }
}
