// SPDX-License-Identifier: CC0-1.0

//! Which STATUS CLASS a resource that is not there is reported in, per route family.
//!
//! The rule under test: a well-formed `ResourceArn` that resolves to no resource of this
//! service is reported by the resource-tagging layer serving `/tags/{ResourceArn}` in the
//! CLIENT-ERROR class under that layer's own refusal class, while this service's OWN resource
//! routes report the very same absent resource as the modelled `ResourceNotFoundException`,
//! whose `httpError` is 404 (smithy_query operation=GetConnector,GetChallengeMetadata). The
//! two planes are therefore in DIFFERENT status classes for one and the same ARN, so no single
//! status can serve both: a caller that dispatches on the status class takes the tag plane's
//! branch on `ListTagsForResource`, `TagResource` and `UntagResource`, and the resource
//! plane's on `GetConnector` and `GetChallengeMetadata`.
//!
//! Which code, sentence and shape each of the tag plane's own classes states is
//! `shared_tagging_refusal_classes`'s table; the status that plane answers the layer's
//! not-found class in is spelled once, in [`crate::harness::assert_tagging_not_found`]. What is
//! pinned HERE is the two planes against EACH OTHER — that the status a tagging call reports an
//! absent resource in is not the status the resource's own reader reports it in — which neither
//! plane's own table can state on its own.
//!
//! The rows differ along what the rule generalises over: the resource kind (connector,
//! challenge), and how the ARN came to name nothing (never created; created and torn down; a
//! challenge id that names none under a connector that IS there; another Region, another
//! partition, another account than the resources this emulator holds). Every row is sent to
//! all three operations that share the tag route AND to that resource kind's own reader.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router, Answer};

/// The Region every call in this suite is addressed at and signed for.
const REGION: &str = "eu-central-1";

/// The account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The wire error code this service's own missing-resource error is identified by: the modelled
/// shape's name (smithy_query operation=GetConnector), which is NOT the tag plane's class.
const MODELLED_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The status that modelled shape declares (`httpError` 404), spelled here rather than read out
/// of the implementation.
const MODELLED_NOT_FOUND_STATUS: u16 = 404;

/// A private-CA ARN of exactly the form `CertificateAuthorityArn`'s own pattern requires, for a
/// connector a row needs live state beside.
fn ca_arn(id: &str) -> String {
    format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/{id}")
}

/// A connector ARN of exactly the form `ConnectorArn`'s pattern requires.
fn connector_arn(partition: &str, region: &str, account: &str, id: &str) -> String {
    format!("arn:{partition}:pca-connector-scep:{region}:{account}:connector/{id}")
}

/// A challenge ARN, which the model spells as a challenge segment under its connector's ARN.
fn challenge_arn(connector: &str, id: &str) -> String {
    format!("{connector}/challenge/{id}")
}

/// Which resource kind a row names, and therefore which of this service's own readers answers
/// for it.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Connector,
    Challenge,
}

impl Kind {
    /// The route of THIS service's own reader of the kind — the plane whose missing-resource
    /// answer is the modelled `ResourceNotFoundException`.
    fn own_route(self, arn: &str) -> String {
        match self {
            Self::Connector => format!("/connectors/{}", label(arn)),
            Self::Challenge => format!("/challengeMetadata/{}", label(arn)),
        }
    }
}

/// The three answers to one `ResourceArn`, one per operation sharing the tag route.
async fn tag_plane_answers(router: &MultiServiceRouter, arn: &str) -> Vec<(&'static str, Answer)> {
    let encoded = label(arn);
    vec![
        (
            "ListTagsForResource",
            harness::call(router, REGION, "GET", &format!("/tags/{encoded}"), None).await,
        ),
        (
            "TagResource",
            harness::call(
                router,
                REGION,
                "POST",
                &format!("/tags/{encoded}"),
                Some(json!({ "Tags": { "owner": "platform" } })),
            )
            .await,
        ),
        (
            "UntagResource",
            harness::untag_resource(router, REGION, arn, &["owner"]).await,
        ),
    ]
}

/// One connector, created through this service's own front door.
async fn create_connector(router: &MultiServiceRouter, ca_id: &str) -> String {
    let answer = harness::call(
        router,
        REGION,
        "POST",
        "/connectors",
        Some(json!({ "CertificateAuthorityArn": ca_arn(ca_id) })),
    )
    .await;
    assert_eq!(
        answer.status, 202,
        "expected 202 from CreateConnector, got {} / {:?}",
        answer.status, answer.body
    );
    answer.text("ConnectorArn")
}

/// One challenge of `connector`, created through this service's own front door.
async fn create_challenge(router: &MultiServiceRouter, connector: &str) -> String {
    let answer = harness::call(
        router,
        REGION,
        "POST",
        "/challenges",
        Some(json!({ "ConnectorArn": connector })),
    )
    .await;
    assert_eq!(
        answer.status, 202,
        "expected 202 from CreateChallenge, got {} / {:?}",
        answer.status, answer.body
    );
    answer
        .challenge("Arn")
        .as_str()
        .unwrap_or_else(|| panic!("expected a challenge Arn in {:?}", answer.body))
        .to_string()
}

/// Assert `answer` is this service's OWN missing-resource error: the modelled shape, at the
/// status the model declares for it, carrying the `Message` that shape declares.
fn assert_modelled_not_found(answer: &Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_str()),
        (MODELLED_NOT_FOUND_STATUS, MODELLED_NOT_FOUND_CODE),
        "case {case:?}: the resource's own reader must answer the modelled \
         {MODELLED_NOT_FOUND_STATUS} {MODELLED_NOT_FOUND_CODE}, got {} / {:?}",
        answer.status,
        answer.body
    );
    assert!(
        answer
            .body
            .get("Message")
            .and_then(Value::as_str)
            .is_some_and(|stated| !stated.is_empty()),
        "case {case:?}: the modelled error states its own `Message`, got {:?}",
        answer.body
    );
}

#[tokio::test]
async fn the_tag_plane_and_the_resource_plane_report_an_absent_resource_in_different_classes() {
    let (router, engine) = new_router();

    // Resources that DO exist, so no row below is answered out of an empty store.
    let live = create_connector(&router, "11111111-2222-3333-4444-555555555555").await;
    harness::release_pending(&engine, &live);
    let live_challenge = create_challenge(&router, &live).await;

    // And a pair this service held and tore down, so two rows name something that WAS there.
    let doomed = create_connector(&router, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee").await;
    harness::release_pending(&engine, &doomed);
    let doomed_challenge = create_challenge(&router, &doomed).await;
    let accepted = harness::call(
        &router,
        REGION,
        "DELETE",
        &format!("/connectors/{}", label(&doomed)),
        None,
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "the teardown of the connector two rows name must be accepted, got {} / {:?}",
        accepted.status, accepted.body
    );
    harness::release_pending(&engine, &doomed);

    let rows: Vec<(&str, Kind, String)> = vec![
        (
            "a connector ARN nothing was created under",
            Kind::Connector,
            connector_arn(
                "aws",
                REGION,
                ACCOUNT,
                "0123456f-89ab-cdef-0123-456789abcdef",
            ),
        ),
        (
            "a challenge ARN nothing was created under",
            Kind::Challenge,
            challenge_arn(
                &connector_arn(
                    "aws",
                    REGION,
                    ACCOUNT,
                    "ffffffff-eeee-dddd-cccc-bbbbbbbbbbbb",
                ),
                "99999999-8888-7777-6666-555544443333",
            ),
        ),
        (
            "a challenge id that names none under a connector that IS there",
            Kind::Challenge,
            challenge_arn(&live, "22222222-3333-4444-5555-666666666666"),
        ),
        (
            "a connector whose teardown has come due",
            Kind::Connector,
            doomed.clone(),
        ),
        (
            "a challenge its connector's teardown took with it",
            Kind::Challenge,
            doomed_challenge.clone(),
        ),
        (
            "a connector ARN of another Region than the one addressed",
            Kind::Connector,
            connector_arn(
                "aws",
                "ap-southeast-2",
                ACCOUNT,
                "0123456f-89ab-cdef-0123-456789abcdef",
            ),
        ),
        (
            "a connector ARN of another partition",
            Kind::Connector,
            connector_arn(
                "aws-us-gov",
                "us-gov-west-1",
                ACCOUNT,
                "0123456f-89ab-cdef-0123-456789abcdef",
            ),
        ),
        (
            "a challenge ARN of another account",
            Kind::Challenge,
            challenge_arn(
                &connector_arn(
                    "aws",
                    REGION,
                    "123456789012",
                    "0123456f-89ab-cdef-0123-456789abcdef",
                ),
                "44444444-5555-6666-7777-888888888888",
            ),
        ),
    ];

    for (case, kind, arn) in &rows {
        let tagged = tag_plane_answers(&router, arn).await;
        for (operation, answer) in &tagged {
            harness::assert_tagging_not_found(answer, &format!("{case} / {operation}"));
        }

        let own = harness::call(&router, REGION, "GET", &kind.own_route(arn), None).await;
        assert_modelled_not_found(&own, &format!("{case} / {kind:?}"));

        // The crux: one ARN, two planes, two status CLASSES — so a status that served the
        // resource plane would mis-report the tag plane, and the other way round.
        for (operation, answer) in &tagged {
            assert_ne!(
                answer.status, own.status,
                "case {case:?}: the tag plane's {operation} and the {kind:?}'s own reader must \
                 not report a missing resource in one status, got {} from both",
                own.status
            );
            assert_ne!(
                answer.error_type, MODELLED_NOT_FOUND_CODE,
                "case {case:?}: {operation} answers the tag plane's own class, not the \
                 modelled one, got {:?}",
                answer.body
            );
        }
    }

    // None of those refusals touched what IS there: both live resources are still served by the
    // tag route and by their own reader.
    for (what, kind, arn) in [
        ("connector", Kind::Connector, &live),
        ("challenge", Kind::Challenge, &live_challenge),
    ] {
        let listed = harness::call(
            &router,
            REGION,
            "GET",
            &format!("/tags/{}", label(arn)),
            None,
        )
        .await;
        assert_eq!(
            listed.status, 200,
            "the live {what} must still be served by the tag route, got {} / {:?}",
            listed.status, listed.body
        );
        let read = harness::call(&router, REGION, "GET", &kind.own_route(arn), None).await;
        assert_eq!(
            read.status, 200,
            "the live {what} must still be served by its own reader, got {} / {:?}",
            read.status, read.body
        );
    }
}
