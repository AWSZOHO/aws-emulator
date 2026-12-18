// SPDX-License-Identifier: CC0-1.0

//! What a client that holds NOTHING but a distribution's published `DomainName` reads when it
//! dials that value in the CLEAR, and which of the behaviour's policies decided it.
//!
//! RULE: `Distribution$DomainName` is "the distribution's CloudFront domain name. For example:
//! `d111111abcdef8.cloudfront.net`"
//! (`smithy_query(query="doc",shape="Distribution",member="DomainName")`), so the member is a
//! bare authority a client dials exactly as it was handed it — no scheme, no URI path, nothing a
//! client would have to take apart first — and the address it names answers a viewer over either
//! scheme, "viewers can use HTTP or HTTPS" being what `ViewerProtocolPolicy` is about. A
//! cleartext viewer therefore always reads an HTTP RESPONSE at that address, and WHAT it reads
//! is what the matched cache behaviour's policies state: `ViewerProtocolPolicy` decides the
//! status — `allow-all` serves the request as it arrived, `redirect-to-https` answers `301` with
//! that same request's HTTPS URL, `https-only` answers `403` — while the response headers policy
//! the behaviour attaches decides whether that answer carries `Server-Timing`, which
//! `ServerTimingHeadersConfig$Enabled` "determines whether CloudFront adds ... to HTTP responses
//! that it sends in response to requests that match a cache behavior that's associated with this
//! response headers policy", at the share `SamplingRate` states.
//!
//! Each leg of that path is pinned on its own by a sibling suite — the FORM of the published
//! member by [`crate::assigned_cloudfront_domain_name_form`], the policy the cleartext answer
//! follows by [`crate::edge_viewer_protocol_policy`], the header by
//! [`crate::edge_server_timing_header`]. What is pinned HERE is the one path COMPOSED, walked
//! the way a client of the control plane meets it: read the member the create published, hold it
//! to being the bare address this emulator opened for that distribution, dial THAT value in the
//! clear, and read the answer off the socket. A regression in any one leg — a route encoded into
//! the published member, an address that answers only a TLS handshake, a header a served answer
//! never carries — leaves a client of this surface with no object, and each shows up as a failed
//! row here.
//!
//! The rows differ along what the rule generalises over: the `ViewerProtocolPolicy` the matched
//! behaviour states (all three values), and what the behaviour attaches as its response headers
//! policy (nothing at all, a policy stating no `Server-Timing` group, a group that is not
//! enabled, and an enabled group at each published bound of `SamplingRate`).
//!
//! The emulator, the viewer dial and the policy verdict are the sibling suites', reused rather
//! than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    awaited_deployment, create_distribution, edge_listener_authority, emulator_with_engine,
    is_published_edge_address, API_VERSION, HOST,
};
use crate::edge_server_timing_header::{timing_policy, CACHING_DISABLED};
use crate::edge_viewer_protocol_policy::{
    held_to_the_matched_policy, view, Dialled, Expected, SERVED_PATH,
};
use crate::response_headers_policy_lifecycle::ServerTiming;

/// The response header the `Server-Timing` group writes, read without regard to case (a header
/// name is case-insensitive, RFC 9110).
const SERVER_TIMING: &str = "server-timing";

/// The metric every value of that header carries: "cdn-rid" reports this request's own id, so an
/// answer carrying the header carries this metric whatever work the request caused.
const REQUEST_ID_METRIC: &str = "cdn-rid";

/// What a row's default cache behaviour attaches as its `ResponseHeadersPolicyId`.
#[derive(Debug, Clone)]
enum Attached {
    /// No response headers policy at all: the behaviour states no `ResponseHeadersPolicyId`.
    Nothing,
    /// A policy stating the `Server-Timing` group (or, for `None`, stating no group at all).
    Policy(Option<ServerTiming>),
}

/// Whether the `Server-Timing` header travels on the answer a row reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timing {
    /// The header travels, carrying the metrics of this exchange.
    Carried,
    /// No header at all.
    Absent,
}

/// One row: the policy the matched behaviour states, what it attaches, the URL the cleartext
/// viewer asks for, the answer that policy owes it and whether the header travels on it.
struct Row {
    case: &'static str,
    viewer_policy: &'static str,
    attached: Attached,
    path_and_query: &'static str,
    expected: Expected,
    timing: Timing,
}

/// The table. `SamplingRate` is "a number 0–100 (inclusive)"
/// (`smithy_query(query="doc",shape="ResponseHeadersPolicyServerTimingHeadersConfig",
/// member="SamplingRate")`), so both published bounds are rows: the whole rate adds the header
/// to every response, the zero rate to none.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "allow-all under a group enabled at the whole sampling rate",
            viewer_policy: "allow-all",
            attached: Attached::Policy(Some(ServerTiming {
                enabled: true,
                sampling_rate: Some(100.0),
            })),
            path_and_query: SERVED_PATH,
            expected: Expected::Served,
            timing: Timing::Carried,
        },
        Row {
            case: "allow-all under a group enabled with no sampling rate stated",
            viewer_policy: "allow-all",
            attached: Attached::Policy(Some(ServerTiming {
                enabled: true,
                sampling_rate: None,
            })),
            path_and_query: SERVED_PATH,
            expected: Expected::Served,
            timing: Timing::Carried,
        },
        Row {
            case: "allow-all under a group enabled at the zero sampling rate",
            viewer_policy: "allow-all",
            attached: Attached::Policy(Some(ServerTiming {
                enabled: true,
                sampling_rate: Some(0.0),
            })),
            path_and_query: SERVED_PATH,
            expected: Expected::Served,
            timing: Timing::Absent,
        },
        Row {
            case: "allow-all under a group that is not enabled",
            viewer_policy: "allow-all",
            attached: Attached::Policy(Some(ServerTiming {
                enabled: false,
                sampling_rate: Some(100.0),
            })),
            path_and_query: SERVED_PATH,
            expected: Expected::Served,
            timing: Timing::Absent,
        },
        Row {
            case: "allow-all under a policy stating no group at all",
            viewer_policy: "allow-all",
            attached: Attached::Policy(None),
            path_and_query: SERVED_PATH,
            expected: Expected::Served,
            timing: Timing::Absent,
        },
        Row {
            case: "allow-all with no response headers policy attached",
            viewer_policy: "allow-all",
            attached: Attached::Nothing,
            path_and_query: SERVED_PATH,
            expected: Expected::Served,
            timing: Timing::Absent,
        },
        Row {
            case: "redirect-to-https, a nested path with a query dialled in the clear",
            viewer_policy: "redirect-to-https",
            attached: Attached::Nothing,
            path_and_query: "/a/b/c.txt?one=1&two=2",
            expected: Expected::Redirected,
            timing: Timing::Absent,
        },
        Row {
            case: "https-only, an object path dialled in the clear",
            viewer_policy: "https-only",
            attached: Attached::Nothing,
            path_and_query: "/index.html",
            expected: Expected::Forbidden,
            timing: Timing::Absent,
        },
    ]
}

/// One `DistributionConfig`: one origin this emulator really serves — this service's own
/// control-plane host — a default cache behaviour under `viewer_policy` and the managed
/// `CachingDisabled` cache policy, so every dial is answered by the origin rather than out of the
/// edge cache, and the `ResponseHeadersPolicyId` the row attaches.
fn config_xml(reference: &str, viewer_policy: &str, attachment: Option<&str>) -> String {
    let attached = attachment
        .map(|id| format!("<ResponseHeadersPolicyId>{id}</ResponseHeadersPolicyId>"))
        .unwrap_or_default();
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>{viewer_policy}</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_DISABLED}</CachePolicyId>{attached}\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    )
}

/// Create one row's distribution, let the clock deploy it, and answer the `(DomainName it
/// published, address this emulator opened for its edge)` — having held the published member to
/// being that very address, stated as a bare authority.
async fn published(
    router: &MultiServiceRouter,
    engine: &::std::sync::Arc<engine::InMemoryEngine>,
    case: &str,
    reference: &str,
    viewer_policy: &str,
    attachment: Option<&str>,
) -> (String, String) {
    let created =
        create_distribution(router, &config_xml(reference, viewer_policy, attachment)).await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected the create to be accepted with 201, got {} with {}",
        created.status, created.raw
    );
    let read = |member: &str| {
        created
            .root()
            .find_text(member)
            .unwrap_or_else(|| {
                panic!("case {case}: the create reports no {member}: {}", created.raw)
            })
            .to_string()
    };
    let (id, domain) = (read("Id"), read("DomainName"));
    // The value a client is handed is dialled AS GIVEN, so it carries an authority and nothing
    // else: no scheme, no userinfo, no path, no query.
    for carried in ["://", "/", "?", "#", " ", "@"] {
        assert!(
            !domain.contains(carried),
            "case {case}: an address a client dials as given carries no {carried:?}, got \
             {domain:?}"
        );
    }
    assert!(
        is_published_edge_address(&domain),
        "case {case}: expected an address a client of this emulator can dial, got {domain:?}"
    );
    let address = edge_listener_authority(engine, case, &id);
    assert_eq!(
        domain, address,
        "case {case}: expected the published DomainName to be the address this emulator opened \
         for {id} ({address:?}), got {domain:?}"
    );
    // A configuration that has not reached the edge locations serves no viewer.
    awaited_deployment(router, case, &id).await;
    (domain, address)
}

/// A client holding only the published `DomainName` dials it in the clear and reads the answer
/// the matched behaviour's `ViewerProtocolPolicy` owes it, carrying the `Server-Timing` header
/// exactly while the response headers policy it attaches asks for one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cleartext_viewer_of_the_published_name_reads_what_the_policies_state() {
    let (router, engine) = emulator_with_engine();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let attachment = match &row.attached {
            Attached::Nothing => None,
            Attached::Policy(group) => Some(
                timing_policy(&router, &format!("cleartext-dial-{index}"), group.clone()).await,
            ),
        };
        let (domain, address) = published(
            &router,
            &engine,
            case,
            &format!("cleartext-dial-{index}"),
            row.viewer_policy,
            attachment.as_deref(),
        )
        .await;

        // The dial: a socket to the address that name resolves to on this machine, stating the
        // published name as the host it addressed, speaking HTTP/1.1 in the clear.
        let answered = view(case, &address, &domain, Dialled::Plaintext, row.path_and_query).await;
        held_to_the_matched_policy(case, &answered, &domain, row.path_and_query, row.expected);

        let timing = answered.header(SERVER_TIMING);
        match row.timing {
            Timing::Carried => {
                let carried = timing.unwrap_or_else(|| {
                    panic!("case {case}: expected a Server-Timing header on the answer, got none")
                });
                assert!(
                    carried.contains(REQUEST_ID_METRIC),
                    "case {case}: expected the metrics of this exchange in the header, got \
                     {carried:?}"
                );
            }
            Timing::Absent => assert_eq!(
                timing, None,
                "case {case}: expected no Server-Timing header, got {timing:?}"
            ),
        }
    }
}
