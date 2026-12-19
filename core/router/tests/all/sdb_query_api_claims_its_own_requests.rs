// SPDX-License-Identifier: CC0-1.0

//! The Amazon SimpleDB 2009-04-15 AWS Query API, driven through the WHOLE assembled
//! emulator — by a client that names no service at all, and with request authentication both
//! off and on.
//!
//! RULE: a request whose resolved routing key names NO service — it carries no SigV4
//! credential scope, no `X-Amz-Target`, and reaches the emulator on a loopback host, which
//! names nothing — is served by the service whose own API the request's form-encoded body
//! names in its `Action` and `Version` fields; a peer that claims the same query wire form
//! keeps the requests that name ITS API; and every refusal of such a request is stated in
//! THAT API's own query error document (`<Response><Errors><Error><Code>…`), never in the
//! JSON `__type` envelope the modelled `/v2/*` operations answer in — whichever layer judged
//! it, the surface itself or the emulator's own authentication layer.
//!
//! A conforming client of this API is exactly that case. Amazon SimpleDB 2009-04-15 is
//! signed with Signature Version 2, which carries the caller's credential among the
//! request's own parameters instead of in an `Authorization` header, so such a request
//! brings no credential scope for a routing key to come from — and the client is pointed
//! at this emulator's own address, so the host tier names nothing either. All that is left
//! naming the API is the body, which only the operation-resolution seam sees.
//!
//! Why this suite lives here rather than in the simpledbv2 crate: every per-service suite
//! builds a router holding its OWN service alone, where a request nobody claims and a
//! request a PEER claims look alike — nothing is mounted to claim it — and a credential is
//! verified by the ROUTER, so the two halves meet as a client meets them only on the
//! assembled emulator with authentication on. Both defects pinned here are of that kind: on
//! the assembled router another service also claims the shared query wire form and answered
//! these calls `400 InvalidAction` in its own envelope, and a credential-bearing call was
//! refused in a JSON body a query-protocol client's parser rejects outright — either way the
//! whole 2009-04-15 surface was unreachable from a conforming client even though the service
//! that implements it was mounted beside it.
//!
//! What this suite does NOT read, because the crate that owns the API already does: the
//! per-action semantics, the forms of an admitted domain name, every refusal of a value and
//! the paging
//! (`services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/simpledb_query_api.rs`,
//! `sdb_signature_version_2_reached_endpoint.rs` and `sdb_header_signed_query_request.rs`).
//! What is read here is what only the assembled emulator shows: which service claims a
//! request under each way of naming this endpoint, that a peer keeps its own, that a
//! credential this router refuses is answered in this API's document, and that a domain
//! created on this wire is the domain the modelled export operations resolve.
//!
//! The request plumbing and the client-side signing are `zz_sdb_probe.rs`; the rows below
//! are the rule.

use serde_json::json;

use crate::query_wire::{elements, opt_element};
use crate::zz_sdb_probe::{
    emulator, emulator_verifying, modelled, on_a_sized_thread, published_credentials, query,
    served, signed_query, Addressed, Answer, API_VERSION, SDB_NAMESPACE,
};

/// The router's own refusals: nobody claimed the request, and several did. No case below
/// may be answered either one.
const UNKNOWN_SERVICE: &str = "UnknownService";
const AMBIGUOUS_SERVICE: &str = "AmbiguousService";

/// STS's own query API version, which its anonymous calls name.
const STS_API_VERSION: &str = "2011-06-15";

/// The bucket the export case names — a name the modelled `S3BucketName` pattern admits.
const BUCKET: &str = "sdb-unattributed-export-bucket";

/// The codes this API publishes for the credential classes the rows below present, and the
/// sentences AWS states for them: the published sentences for a call this API's own surface
/// judged — no credential at all, a key it does not hold, a signature that does not verify —
/// and, for a credential the emulator's own SigV4 layer judged, the fixed text that layer
/// carries, held once by `service_common::authentication_refusal`.
const MISSING_AUTHENTICATION_TOKEN: &str = "MissingAuthenticationToken";
const MISSING_AUTHENTICATION_SENTENCE: &str =
    "The request must contain either a valid (registered) AWS access key ID or X.509 \
     certificate.";
const INVALID_CLIENT_TOKEN_ID: &str = "InvalidClientTokenId";
const SIGNATURE_DOES_NOT_MATCH: &str = "SignatureDoesNotMatch";

/// However the request names this endpoint — by a credential scope, by the endpoint host,
/// or by nothing at all — the 2009-04-15 API is the API that claims it, and it is served
/// from the one store, so what one call writes is what a later call reads.
#[test]
fn the_2009_04_15_api_is_served_however_a_request_names_this_endpoint() {
    on_a_sized_thread("sdb-query-api-claim", || {
        let (router, runtime) = emulator();

        for addressed in [
            Addressed::Nothing,
            Addressed::CredentialScope,
            Addressed::EndpointHost,
        ] {
            let domain = format!("{}-claimed-domain", addressed.tag());

            // CREATE, and read the domain back through this API's own listing: the create
            // reached the service that implements this API, and so did the read.
            served(
                &router,
                &runtime,
                addressed,
                "CreateDomain",
                &[("DomainName", &domain)],
            );
            let listed = served(&router, &runtime, addressed, "ListDomains", &[]);
            assert!(
                elements(&listed, "DomainName").contains(&domain),
                "case addressed {addressed:?}: the created domain must be listed, got {listed}"
            );

            // WRITE an item and read it back, so the store a claimed request reached is the
            // one the next claimed request reads.
            served(
                &router,
                &runtime,
                addressed,
                "PutAttributes",
                &[
                    ("DomainName", &domain),
                    ("ItemName", "item-widget"),
                    ("Attribute.0.Name", "colour"),
                    ("Attribute.0.Value", "blue"),
                ],
            );
            let fetched = served(
                &router,
                &runtime,
                addressed,
                "GetAttributes",
                &[("DomainName", &domain), ("ItemName", "item-widget")],
            );
            assert_eq!(
                (
                    opt_element(&fetched, "Name").as_deref(),
                    opt_element(&fetched, "Value").as_deref()
                ),
                (Some("colour"), Some("blue")),
                "case addressed {addressed:?}: the written pair must be read back, got {fetched}"
            );

            // DELETE, and the domain is gone from the listing.
            served(
                &router,
                &runtime,
                addressed,
                "DeleteDomain",
                &[("DomainName", &domain)],
            );
            let after = served(&router, &runtime, addressed, "ListDomains", &[]);
            assert!(
                !elements(&after, "DomainName").contains(&domain),
                "case addressed {addressed:?}: the deleted domain must be gone from the \
                 listing, got {after}"
            );
        }
    });
}

/// A request that names no service is answered by the API its BODY names: this API's own
/// action by this API, a peer's own action by that peer, and neither by the router's
/// refusals.
#[test]
fn a_request_that_names_no_service_reaches_the_api_its_body_names() {
    on_a_sized_thread("sdb-query-api-peers", || {
        let (router, runtime) = emulator();

        // This API's own request: served, in this API's envelope.
        let created = query(
            &router,
            &runtime,
            Addressed::Nothing,
            &[
                ("Action", "CreateDomain"),
                ("Version", API_VERSION),
                ("DomainName", "named-by-its-body"),
            ],
        );
        assert_eq!(
            (created.status, created.body.contains(SDB_NAMESPACE)),
            (200, true),
            "case this API's own action: expected a 200 in the 2009-04-15 namespace, got \
             {created:?}"
        );

        // An action this API publishes, under a version no Amazon SimpleDB API declares:
        // still this API's request — it names one of this API's own actions — so it is this
        // API's own refusal of that version, not a peer's refusal of the action.
        let versioned = query(
            &router,
            &runtime,
            Addressed::Nothing,
            &[("Action", "ListDomains"), ("Version", "2007-11-07")],
        );
        assert_eq!(
            (
                versioned.status,
                opt_element(&versioned.body, "Code").as_deref()
            ),
            (400, Some("NoSuchVersion")),
            "case an action of this API under a version it does not declare: expected this API's \
             own refusal, got {versioned:?}"
        );

        // A PEER's unattributed query request, in the same wire form: STS's anonymous
        // `AssumeRoleWithWebIdentity`, which names STS's API in its own `Action` and
        // `Version`. Claiming the shared wire form may not take it away from that peer —
        // with its version stated, and with no version stated at all, since this API is
        // named only by POSITIVE signals of its own.
        for (case, version) in [
            ("a peer's own action under its own version", Some(STS_API_VERSION)),
            ("a peer's own action under no version at all", None),
        ] {
            let mut parameters: Vec<(&str, &str)> = vec![
                ("Action", "AssumeRoleWithWebIdentity"),
                ("RoleArn", "arn:aws:iam::000000000000:role/unattributed-peer"),
                ("RoleSessionName", "peer-session"),
                ("WebIdentityToken", "not-a-jwt"),
            ];
            if let Some(version) = version {
                parameters.push(("Version", version));
            }
            let peer = query(&router, &runtime, Addressed::Nothing, &parameters);
            assert!(
                !peer.body.contains(SDB_NAMESPACE),
                "case {case}: it must not be answered in the 2009-04-15 namespace, got {peer:?}"
            );
            assert_eq!(
                opt_element(&peer.body, "Code").as_deref(),
                Some("InvalidIdentityToken"),
                "case {case}: expected the peer's own modelled refusal, got {peer:?}"
            );
            for router_refusal in [UNKNOWN_SERVICE, AMBIGUOUS_SERVICE] {
                assert!(
                    !peer.body.contains(router_refusal),
                    "case {case}: exactly one service may claim it, got {peer:?}"
                );
            }
        }
    });
}

/// One row of [`a_credential_this_emulator_refuses_is_stated_in_this_apis_own_document`]:
/// how the request is addressed, the action it names, the credential it presents, and the
/// class and sentence this wire states its refusal in.
struct CredentialCase<'c> {
    case: &'c str,
    addressed: Addressed,
    parameters: Vec<(&'c str, &'c str)>,
    credential: Vec<(&'c str, &'c str)>,
    code: &'c str,
    message: &'c str,
}

/// One call that must be SERVED: HTTP 200 and that action's own response envelope in this
/// API's namespace, naming the request it answers.
fn assert_served(answer: &Answer, case: &str, action: &str) {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 from the {action} this client signed, got {answer:?}"
    );
    assert!(
        answer
            .body
            .contains(&format!("<{action}Response xmlns=\"{SDB_NAMESPACE}\">")),
        "case {case}: expected the {action}Response envelope in the 2009-04-15 namespace, \
         got {answer:?}"
    );
    assert!(
        opt_element(&answer.body, "RequestId").is_some_and(|id| !id.is_empty()),
        "case {case}: every answer names the request it answers, got {answer:?}"
    );
}

/// One call that must be REFUSED for its credential: this API's own error document, naming
/// `code` and stating `message`, and nothing of the modelled surface's JSON envelope.
fn assert_refused_credential(answer: &Answer, case: &str, code: &str, message: &str) {
    assert_eq!(
        answer.status, 403,
        "case {case}: expected HTTP 403 for a credential this emulator refuses, got {answer:?}"
    );
    assert!(
        !answer.body.contains("__type"),
        "case {case}: a refusal on this wire is never the JSON error document of the \
         modelled surface, got {answer:?}"
    );
    assert!(
        answer.body.contains("<Response><Errors><Error>"),
        "case {case}: a refusal is this API's own query error envelope, got {answer:?}"
    );
    assert_eq!(
        opt_element(&answer.body, "Code").as_deref(),
        Some(code),
        "case {case}: expected the code this API publishes for that class, got {answer:?}"
    );
    assert_eq!(
        opt_element(&answer.body, "Message").as_deref(),
        Some(message),
        "case {case}: expected the sentence AWS states for {code}, got {answer:?}"
    );
    assert!(
        opt_element(&answer.body, "RequestID").is_some_and(|id| !id.is_empty()),
        "case {case}: the refusal names the request it answers, got {answer:?}"
    );
}

/// A conforming Signature Version 2 client is served the whole 2009-04-15 lifecycle on the
/// assembled, AUTHENTICATING emulator — whatever address it dialled this emulator on, and
/// whatever characters the values it writes carry (the canonical string the signature covers
/// escapes them, so a value a client really sends is one the signature still verifies over).
#[test]
fn a_conforming_signature_version_2_client_is_served_on_the_assembled_emulator() {
    on_a_sized_thread("sdb-sigv2-assembled-served", || {
        let (router, runtime) = emulator_verifying();

        for addressed in [Addressed::Nothing, Addressed::EndpointHost] {
            for (index, (value_case, value)) in [
                ("a plain value", "blue"),
                ("a value carrying reserved characters", "a/b+c=d?e: f"),
                ("a value outside ASCII", "bleu profond \u{e9}t\u{e9}"),
            ]
            .into_iter()
            .enumerate()
            {
                let case = format!("{value_case} addressed {addressed:?}");
                let domain = format!("{}-sigv2-domain-{index}", addressed.tag());

                let created = signed_query(
                    &router,
                    &runtime,
                    addressed,
                    &[
                        ("Action", "CreateDomain"),
                        ("Version", API_VERSION),
                        ("DomainName", &domain),
                    ],
                );
                assert_served(&created, &case, "CreateDomain");

                let written = signed_query(
                    &router,
                    &runtime,
                    addressed,
                    &[
                        ("Action", "PutAttributes"),
                        ("Version", API_VERSION),
                        ("DomainName", &domain),
                        ("ItemName", "item-widget"),
                        ("Attribute.0.Name", "colour"),
                        ("Attribute.0.Value", value),
                    ],
                );
                assert_served(&written, &case, "PutAttributes");

                let read = signed_query(
                    &router,
                    &runtime,
                    addressed,
                    &[
                        ("Action", "GetAttributes"),
                        ("Version", API_VERSION),
                        ("DomainName", &domain),
                        ("ItemName", "item-widget"),
                    ],
                );
                assert_served(&read, &case, "GetAttributes");
                assert_eq!(
                    opt_element(&read.body, "Value").as_deref(),
                    Some(value),
                    "case {case}: the value written over this wire must be read back \
                     verbatim, got {read:?}"
                );

                let listed = signed_query(
                    &router,
                    &runtime,
                    addressed,
                    &[("Action", "ListDomains"), ("Version", API_VERSION)],
                );
                assert_served(&listed, &case, "ListDomains");
                assert!(
                    elements(&listed.body, "DomainName").contains(&domain),
                    "case {case}: the domain this client created must be one the account \
                     holds, got {listed:?}"
                );

                let deleted = signed_query(
                    &router,
                    &runtime,
                    addressed,
                    &[
                        ("Action", "DeleteDomain"),
                        ("Version", API_VERSION),
                        ("DomainName", &domain),
                    ],
                );
                assert_served(&deleted, &case, "DeleteDomain");
            }
        }
    });
}

/// Claiming the query wire form opens no door, and the refusal it opens is readable: with
/// request authentication ON, a request to this surface whose credential this emulator does
/// not accept is refused before any handler runs — in THIS API's own error document, under
/// the class that credential failed as — whatever action it names, and it writes nothing.
#[test]
fn a_credential_this_emulator_refuses_is_stated_in_this_apis_own_document() {
    on_a_sized_thread("sdb-query-api-auth", || {
        let (router, runtime) = emulator_verifying();

        // One row per way a request of this API can carry a credential this emulator does
        // not accept, under the actions a refused call can name: no credential at all and a
        // credential among the parameters whose signature does not verify (which this API's
        // own surface answers), and a SigV4 credential in the `Authorization` header naming a
        // key this emulator never minted (which the ROUTER judges, and whose refusal is
        // re-stated on this wire).
        let (published_key, _) = published_credentials();
        let signature_version_2: Vec<(&str, &str)> = vec![
            ("AWSAccessKeyId", published_key.as_str()),
            ("SignatureVersion", "2"),
            ("SignatureMethod", "HmacSHA256"),
            ("Timestamp", "2026-01-01T00:00:00Z"),
            ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
        ];
        let unminted_key: Vec<(&str, &str)> = vec![
            ("AWSAccessKeyId", "AKIDSDBTESTKEY"),
            ("SignatureVersion", "2"),
            ("SignatureMethod", "HmacSHA256"),
            ("Timestamp", "2026-01-01T00:00:00Z"),
            ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
        ];
        let rows: Vec<CredentialCase<'_>> = vec![
            CredentialCase {
                case: "CreateDomain presenting no credential at all",
                addressed: Addressed::Nothing,
                parameters: vec![
                    ("Action", "CreateDomain"),
                    ("Version", API_VERSION),
                    ("DomainName", "never-admitted"),
                ],
                credential: Vec::new(),
                code: MISSING_AUTHENTICATION_TOKEN,
                message: MISSING_AUTHENTICATION_SENTENCE,
            },
            CredentialCase {
                case: "PutAttributes presenting no credential at all",
                addressed: Addressed::Nothing,
                parameters: vec![
                    ("Action", "PutAttributes"),
                    ("Version", API_VERSION),
                    ("DomainName", "never-admitted"),
                    ("ItemName", "item-widget"),
                    ("Attribute.0.Name", "colour"),
                    ("Attribute.0.Value", "blue"),
                ],
                credential: Vec::new(),
                code: MISSING_AUTHENTICATION_TOKEN,
                message: MISSING_AUTHENTICATION_SENTENCE,
            },
            CredentialCase {
                case: "an action this API has that this emulator does not serve yet, whose \
                       own 501 the credential is judged before",
                addressed: Addressed::Nothing,
                parameters: vec![("Action", "Select"), ("Version", API_VERSION)],
                credential: Vec::new(),
                code: MISSING_AUTHENTICATION_TOKEN,
                message: MISSING_AUTHENTICATION_SENTENCE,
            },
            CredentialCase {
                case: "an action this API does not have, whose InvalidAction the credential \
                       is judged before",
                addressed: Addressed::Nothing,
                parameters: vec![("Action", "NotAnAction"), ("Version", API_VERSION)],
                credential: Vec::new(),
                code: MISSING_AUTHENTICATION_TOKEN,
                message: MISSING_AUTHENTICATION_SENTENCE,
            },
            CredentialCase {
                case: "a request naming no version either, so only its action states this API",
                addressed: Addressed::Nothing,
                parameters: vec![("Action", "CreateDomain"), ("DomainName", "never-admitted")],
                credential: Vec::new(),
                code: MISSING_AUTHENTICATION_TOKEN,
                message: MISSING_AUTHENTICATION_SENTENCE,
            },
            CredentialCase {
                case: "the parameters this API's own signing process carries, with a \
                       signature they do not sign to",
                addressed: Addressed::Nothing,
                parameters: vec![
                    ("Action", "CreateDomain"),
                    ("Version", API_VERSION),
                    ("DomainName", "never-admitted"),
                ],
                credential: signature_version_2.clone(),
                code: SIGNATURE_DOES_NOT_MATCH,
                message: "The request signature we calculated does not match the signature \
                          you provided. Check your AWS Secret Access Key and signing method.",
            },
            CredentialCase {
                case: "those same parameters naming an access key this emulator never minted",
                addressed: Addressed::Nothing,
                parameters: vec![
                    ("Action", "CreateDomain"),
                    ("Version", API_VERSION),
                    ("DomainName", "never-admitted"),
                ],
                credential: unminted_key.clone(),
                code: INVALID_CLIENT_TOKEN_ID,
                message: "The AWS Access Key Id you provided does not exist in our records.",
            },
            CredentialCase {
                case: "a SigV4 credential in the header naming a key this emulator never \
                       minted, which the router judges",
                addressed: Addressed::CredentialScope,
                parameters: vec![
                    ("Action", "CreateDomain"),
                    ("Version", API_VERSION),
                    ("DomainName", "never-admitted"),
                ],
                credential: Vec::new(),
                code: INVALID_CLIENT_TOKEN_ID,
                message: "The security token included in the request is invalid.",
            },
        ];

        for row in rows {
            let mut sent = row.parameters.clone();
            sent.extend_from_slice(&row.credential);
            let refused = query(&router, &runtime, row.addressed, &sent);
            assert_refused_credential(&refused, row.case, row.code, row.message);
        }

        // The refusals above are about the credential, not about this wire: the same
        // emulator serves a signed read, and it shows no row wrote anything.
        let listed = signed_query(
            &router,
            &runtime,
            Addressed::Nothing,
            &[("Action", "ListDomains"), ("Version", API_VERSION)],
        );
        assert_served(&listed, "after every row", "ListDomains");
        assert!(
            elements(&listed.body, "DomainName").is_empty(),
            "case after every row: a request refused for its credential writes nothing, got \
             {listed:?}"
        );
    });
}

/// The domain a client created on the 2009-04-15 wire is the domain the modelled `/v2/*`
/// export operations resolve `domainName` against — and a domain nobody created is still
/// refused, so claiming that wire opened no door.
#[test]
fn a_domain_created_by_a_client_that_names_no_service_is_exportable() {
    on_a_sized_thread("sdb-query-api-export", || {
        let (router, runtime) = emulator();
        let domain = "export-source-domain";

        served(
            &router,
            &runtime,
            Addressed::Nothing,
            "CreateDomain",
            &[("DomainName", domain)],
        );
        for item in ["item-one", "item-two"] {
            served(
                &router,
                &runtime,
                Addressed::Nothing,
                "PutAttributes",
                &[
                    ("DomainName", domain),
                    ("ItemName", item),
                    ("Attribute.0.Name", "colour"),
                    ("Attribute.0.Value", "blue"),
                ],
            );
        }

        let (status, started) = modelled(
            &router,
            &runtime,
            "StartDomainExport",
            &json!({"domainName": domain, "s3Bucket": BUCKET}),
        );
        assert_eq!(
            status, 200,
            "case a client-created domain: StartDomainExport must accept it, got {status} with \
             {started:?}"
        );
        for member in ["clientToken", "exportArn", "requestedAt"] {
            assert!(
                started.get(member).is_some(),
                "case a client-created domain: the output must report {member}, got {started:?}"
            );
        }
        let export_arn = started["exportArn"]
            .as_str()
            .expect("StartDomainExport reports an exportArn")
            .to_string();

        let (status, listed) = modelled(
            &router,
            &runtime,
            "ListExports",
            &json!({"domainName": domain}),
        );
        assert_eq!(
            status, 200,
            "case a client-created domain: ListExports must enumerate its exports, got {status} \
             with {listed:?}"
        );
        let summaries = listed["exportSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            summaries.iter().any(|summary| {
                summary["exportArn"].as_str() == Some(export_arn.as_str())
                    && summary["domainName"].as_str() == Some(domain)
            }),
            "case a client-created domain: the started export must be summarised for it, got \
             {listed:?}"
        );

        let (status, refused) = modelled(
            &router,
            &runtime,
            "StartDomainExport",
            &json!({"domainName": "never-created-domain", "s3Bucket": BUCKET}),
        );
        assert_eq!(
            status, 400,
            "case a domain nobody created: the export must be refused, got {status} with \
             {refused:?}"
        );
    });
}
