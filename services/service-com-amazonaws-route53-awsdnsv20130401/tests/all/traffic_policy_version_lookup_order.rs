// SPDX-License-Identifier: CC0-1.0

//! RULE: a traffic policy VERSION is a lookup key, not a field the request shape bounds —
//! so a request naming a version is answered by the `(Id, Version)` LOOKUP, with the
//! not-found of whichever half of that address is missing, rather than refused as a
//! malformed request.
//!
//! The three operations whose modelled `@http` URI carries both labels — the read, the
//! comment update and the delete (`smithy_query(query="operation",\
//! operation="GetTrafficPolicy,UpdateTrafficPolicyComment,DeleteTrafficPolicy")`) — all
//! declare `Version` as `TrafficPolicyVersion`, `@range 1..1000`, and all model
//! `NoSuchTrafficPolicy` (HTTP 404). A number outside that range can name no version a
//! policy holds, so the lookup is what answers it: HTTP 404 and the sentence for the half
//! of the address that is missing — the policy when the account holds none under that id,
//! the version otherwise. A client's not-found branch (treat as already deleted, stop
//! retrying, create on missing) never runs on the HTTP 400 a parameter refusal carries.
//!
//! The rows span what the rule generalises over: the three operations, both ends of the
//! range (a version below its minimum and above its maximum, and one far above it), and
//! both halves of the address (a policy the account holds, and an id it holds none
//! under). The control rows are the other half of the rule: a version the policy DOES
//! hold is served, and a version inside the range that it does not hold is the same
//! not-found — so the answer follows the store rather than the number's size.
//!
//! The harness and the two shared refusal checks come from the sibling suites, so a
//! refusal asserted here is asserted the same way as everywhere else in this crate.

use smithy_server_runtime::MultiServiceRouter;

use super::hosted_zone_records::{call, router, Reply};
use super::traffic_policy_not_found_envelope::{
    assert_no_such_traffic_policy, assert_no_such_traffic_policy_version, policy_id,
};

/// A policy id of the minted form the account holds no policy under.
const UNKNOWN_POLICY: &str = "00000000-0000-0000-0000-000000000000";

/// Which operation a row drives. Each names the same `(Id, Version)` address; only the
/// method, the path and the body differ.
#[derive(Clone, Copy)]
enum Addressed {
    Read,
    UpdateComment,
    Delete,
}

impl Addressed {
    /// Every operation whose route addresses a policy version.
    const ALL: [Self; 3] = [Self::Read, Self::UpdateComment, Self::Delete];

    /// What this operation is called, for the case of each assertion.
    fn named(self) -> &'static str {
        match self {
            Self::Read => "GetTrafficPolicy",
            Self::UpdateComment => "UpdateTrafficPolicyComment",
            Self::Delete => "DeleteTrafficPolicy",
        }
    }

    /// Send this operation's request for `(id, version)`.
    async fn send(self, router: &MultiServiceRouter, id: &str, version: &str) -> Reply {
        let uri = format!("/2013-04-01/trafficpolicy/{id}/{version}");
        match self {
            Self::Read => call(router, "GET", &uri, "").await,
            Self::UpdateComment => {
                call(
                    router,
                    "POST",
                    &uri,
                    "<UpdateTrafficPolicyCommentRequest \
                     xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
                     <Comment>a new comment</Comment></UpdateTrafficPolicyCommentRequest>",
                )
                .await
            }
            Self::Delete => call(router, "DELETE", &uri, "").await,
        }
    }
}

#[tokio::test]
async fn a_version_outside_the_range_is_answered_by_the_lookup() {
    let router = router();
    // A policy the account DOES hold, so the rows ask about versions of a real policy as
    // well as about an id that names no policy at all.
    let held = policy_id(&router, "version-address").await;

    // The versions differ along where they sit outside `TrafficPolicyVersion`'s
    // `@range 1..1000`: below its minimum, one past its maximum, and far past it.
    for version in ["0", "1001", "100000"] {
        for addressed in Addressed::ALL {
            let case = format!("{} at version {version}", addressed.named());
            let reply = addressed.send(&router, &held, version).await;
            assert_no_such_traffic_policy_version(&reply, &case);

            // The OTHER half of the address: an id the account holds no policy under is
            // reported as the missing policy, by its identity alone.
            let case = format!("{} at version {version} of an unknown policy", addressed.named());
            let reply = addressed.send(&router, UNKNOWN_POLICY, version).await;
            assert_no_such_traffic_policy(&reply, &case);
        }
    }
}

#[tokio::test]
async fn a_version_inside_the_range_is_answered_by_the_same_lookup() {
    // The control: the answer follows the STORE, not the number — a version inside the
    // range that the policy does not hold earns the same not-found, and the version it
    // does hold is served.
    let router = router();
    let held = policy_id(&router, "version-address-control").await;

    for version in ["2", "1000"] {
        for addressed in Addressed::ALL {
            let case = format!("{} at the unheld version {version}", addressed.named());
            let reply = addressed.send(&router, &held, version).await;
            assert_no_such_traffic_policy_version(&reply, &case);
        }
    }

    for addressed in Addressed::ALL {
        let case = format!("{} at the version the policy holds", addressed.named());
        let reply = addressed.send(&router, &held, "1").await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the version the policy holds must be served, got {} with body {}",
            reply.status, reply.body
        );
    }
}
