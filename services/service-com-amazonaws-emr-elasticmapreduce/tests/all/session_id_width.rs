// SPDX-License-Identifier: CC0-1.0

//! What the session surface says about a `SessionId` at the widths its member admits, end to
//! end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE: a session read names the resource it is about by the PAIR of members — the
//! cluster and the session — so every refusal of a value either member carried states that
//! pair's QUALIFIED PATH, exactly as the request spelled it, whatever the width of the value
//! and whichever of the two carried it. A member carried with NOTHING in it names no session
//! at all, so there is no shape to judge: the call is answered for the resources it does name,
//! which is the cluster's own refusal under the discriminator that surface publishes.
//!
//! `tests/all/refusal_wording.rs` asserts the same rule for the short values of both classes;
//! what these rows add is the widths — the one the identifier class admits, the one the
//! member's `@length 0..256` reaches, and past both — and the empty value on every operation
//! of the surface.

use serde_json::json;

use crate::job_flow_lifecycle::{assert_refused, kept_alive_request, Emr};
use crate::refusal_messages::message;
use crate::resource_tags::error_code;

/// Amazon EMR's own modelled client-input error, which the session read declares.
const SERVICE_ERROR: &str = "InvalidRequestException";

/// The request-validation envelope's `__type`, which the session surface answers a value no
/// session of the pair could be named by under.
const REQUEST_VALIDATION: &str = "ValidationException";

/// The discriminator the cluster surface publishes for a `ClusterId` it resolves no cluster
/// for.
const MALFORMED_CLUSTER_ID: &str = "MalformedClusterId";

/// The widest value the identifier class admits, read off the service's own statement of it:
/// every member that names a resource by its id is held to the width Amazon EMR mints one at.
const LONGEST_MINTED_ID: usize =
    service_com_amazonaws_emr_elasticmapreduce::state::LONGEST_MINTED_ID;

/// The bound `SessionId`'s target declares (`smithy_query(query="shape", shape="SessionId")`:
/// `len 0..256`), which is the widest value the modelled walk admits.
const SESSION_ID_BOUND: usize = 256;

/// A cluster id this account holds no cluster under, of the form Amazon EMR mints.
const UNKNOWN_CLUSTER: &str = "j-ZZZZZZZZZZZZZ";

/// `prefix` padded with the characters a minted id is drawn from until the whole value is
/// `characters` long.
fn id_of_length(prefix: &str, characters: usize) -> String {
    format!(
        "{prefix}{}",
        "Z".repeat(characters.saturating_sub(prefix.chars().count()))
    )
}

/// RULE: a session id wider than the class admits is refused by the session pair's QUALIFIED
/// path, whatever its form and whatever its width — the sentence the surface states for a value
/// of another form, not the width envelope the member's own bound would draw.
///
/// The rows span one character past the width the class admits, the bound the member's target
/// declares, one character past that bound and far past it, on the minted prefix and on
/// another resource's prefix alike.
#[tokio::test]
async fn a_session_id_past_the_width_the_class_admits_states_the_qualified_path() {
    let emr = Emr::new();

    for prefix in ["is-", "s-"] {
        for (case, width) in [
            ("one character past the width the class admits", LONGEST_MINTED_ID + 1),
            ("at the bound the member declares", SESSION_ID_BOUND),
            ("one character past that bound", SESSION_ID_BOUND + 1),
            ("far past that bound", 4_096),
        ] {
            let session_id = id_of_length(prefix, width);
            let case = format!("GetSession with a {prefix:?} session id {case}");
            let (status, payload) = emr
                .call(
                    "GetSession",
                    json!({ "ClusterId": UNKNOWN_CLUSTER, "SessionId": &session_id }),
                )
                .await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            assert_eq!(
                message(&case, &payload),
                format!("sessionId '{UNKNOWN_CLUSTER}/session/{session_id}' is not valid."),
                "case {case:?}: unexpected message in {payload}"
            );
        }
    }
}

/// THE OTHER HALF: a session id of the minted FORM that the class admits is an identifier, so
/// it reaches the resources the request names — the cluster, when this account holds none
/// under that id, and the session, when it holds the cluster.
///
/// The rows span the width the class admits, one character below it, and the form Amazon EMR
/// mints.
#[tokio::test]
async fn a_session_id_the_class_admits_reaches_the_resources_the_request_names() {
    let emr = Emr::new();
    let live = emr.run_job_flow(kept_alive_request("session-width")).await;

    let rows: Vec<(&str, String)> = vec![
        ("at the width the class admits", id_of_length("is-", LONGEST_MINTED_ID)),
        ("one character below that width", id_of_length("is-", LONGEST_MINTED_ID - 1)),
        ("of the form Amazon EMR mints", "is-ad6bbdf71f480".to_string()),
    ];

    for (case, session_id) in &rows {
        // Leg one: a cluster this account does not hold — the refusal is about the cluster.
        let case_unknown = format!("GetSession on an unknown cluster, a session id {case}");
        let (status, payload) = emr
            .call(
                "GetSession",
                json!({ "ClusterId": UNKNOWN_CLUSTER, "SessionId": session_id }),
            )
            .await;
        assert_refused(&case_unknown, status, &payload, SERVICE_ERROR);
        assert_eq!(
            message(&case_unknown, &payload),
            format!("Cluster id '{UNKNOWN_CLUSTER}' is not valid."),
            "case {case_unknown:?}: unexpected message in {payload}"
        );
        assert_eq!(
            error_code(&payload).as_deref(),
            Some(MALFORMED_CLUSTER_ID),
            "case {case_unknown:?}: expected the cluster surface's discriminator, got {payload}"
        );

        // Leg two: a cluster this account DOES hold — the refusal is about the session.
        let case_live = format!("GetSession on a live cluster, a session id {case}");
        let (status, payload) = emr
            .call(
                "GetSession",
                json!({ "ClusterId": &live, "SessionId": session_id }),
            )
            .await;
        assert_refused(&case_live, status, &payload, SERVICE_ERROR);
        assert_eq!(
            message(&case_live, &payload),
            format!("Session id '{session_id}' is not valid."),
            "case {case_live:?}: unexpected message in {payload}"
        );
    }
}

/// THE EMPTY VALUE: a member the request carried nothing in names no session, so there is no
/// shape to judge and the cluster the request does name answers for the call — under that
/// surface's own discriminator.
///
/// The rows span the three session operations that resolve such a pair, so the rule is the
/// surface's rather than one operation's.
#[tokio::test]
async fn an_empty_session_id_leaves_the_cluster_to_answer() {
    let emr = Emr::new();

    for operation in ["GetSession", "GetSessionEndpoint", "TerminateSession"] {
        let case = format!("{operation} with an empty SessionId");
        let (status, payload) = emr
            .call(
                operation,
                json!({ "ClusterId": UNKNOWN_CLUSTER, "SessionId": "" }),
            )
            .await;
        assert_refused(&case, status, &payload, SERVICE_ERROR);
        assert_eq!(
            message(&case, &payload),
            format!("Cluster id '{UNKNOWN_CLUSTER}' is not valid."),
            "case {case:?}: unexpected message in {payload}"
        );
        assert_eq!(
            error_code(&payload).as_deref(),
            Some(MALFORMED_CLUSTER_ID),
            "case {case:?}: expected the cluster surface's discriminator, got {payload}"
        );
    }
}
