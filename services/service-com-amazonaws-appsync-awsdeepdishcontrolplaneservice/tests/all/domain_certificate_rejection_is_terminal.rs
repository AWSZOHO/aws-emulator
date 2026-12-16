// SPDX-License-Identifier: CC0-1.0

//! That the custom domain AppSync will not serve is refused ONCE AND FOR GOOD: the refusal is a
//! decision about the pair the create names, not a condition that settles.
//!
//! RULE: `CreateDomainName` answers a certificate that is anchored in no authority a client's
//! own trust store carries with the error its model declares for a request the service will not
//! serve (`BadRequestException`, HTTP 400,
//! `smithy_query(query="operation",operation="CreateDomainName")`) carrying AppSync's fixed
//! sentence for such a certificate — on the FIRST call and identically on every repetition of
//! the identical call, never a throttle, a server fault or any other class a caller is expected
//! to keep retrying — and no attempt of a refused create leaves the account holding the name,
//! so the name is absent from the account's inventory between the attempts as well as after
//! them.
//!
//! A client provisioning a custom domain wraps the create in a retry-until-terminal loop,
//! because certificate propagation and the operation's low request rate do produce transient
//! refusals on AWS; what that loop needs is that a permanent, caller-fixable refusal is
//! answered as one from the start. The rows differ along the FORM of the name the create asks
//! for — an apex of two labels, a three-label name, and a name one label under a wildcard
//! certificate — so the rule is not read off one name shape.
//!
//! The harness is `crate::domain_refusal_leaves_no_association`'s (this service mounted beside
//! the two that hold certificates for an account, over one engine), which also owns what a
//! refused create leaves for the operations that address ONE name by it; WHICH certificates are
//! refused is `crate::domain_certificate_public_trust`,
//! `crate::domain_certificate_provenance`, `crate::domain_certificate_issuing_authority` and
//! `crate::domain_certificate_coverage`; how the listing cuts its pages is
//! `crate::domain_name_list`.

use crate::domain_certificate_provenance::{create_domain, message, CERTIFICATE_INVALID};
use crate::domain_certificate_public_trust::{imported_material, listed_domains, Authority};
use crate::domain_refusal_leaves_no_association::router;

/// How many times a row makes the IDENTICAL create. More than one, so the first answer and the
/// answer the service settles on are told apart.
const REPEATS: usize = 3;

/// The error shape and status `CreateDomainName` models for a certificate it will not serve a
/// custom domain with. Source:
/// `smithy_query(query="operation",operation="CreateDomainName")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The names the rows ask for: an APEX of two labels — the form a client provisioning a bought
/// domain asks for — beside a three-label name and the apex a wildcard certificate covers.
const APEX_NAME: &str = "appsync-terminal-apex.com";
const SUBDOMAIN_NAME: &str = "repeated.appsync-terminal-test.com";
const WILDCARD_APEX: &str = "repeated-wild.appsync-terminal-test.com";

/// RULE: the identical create is refused identically every time, with the modelled class,
/// status and sentence, and the account holds the name at no point in between.
#[tokio::test]
async fn the_identical_create_is_refused_identically_every_time() {
    let router = router();
    let root = Authority::root("appsync-terminal-test local root authority");
    // Each row's certificate is real material Certificate Manager really holds, brought in
    // through that service's own import, under an authority of this suite's own making — which
    // anchors no client's trust store, whatever name it covers.
    let rows = [
        (
            "an apex of two labels",
            APEX_NAME.to_string(),
            imported_material(
                &router,
                "import the apex certificate",
                root.signs(&[APEX_NAME]),
                Some(root.pem()),
            )
            .await,
        ),
        (
            "a three-label name",
            SUBDOMAIN_NAME.to_string(),
            imported_material(
                &router,
                "import the three-label certificate",
                root.signs(&[SUBDOMAIN_NAME]),
                Some(root.pem()),
            )
            .await,
        ),
        (
            "one label under a wildcard certificate",
            format!("api.{WILDCARD_APEX}"),
            imported_material(
                &router,
                "import the wildcard certificate",
                root.signs(&[&format!("*.{WILDCARD_APEX}")]),
                Some(root.pem()),
            )
            .await,
        ),
    ];

    for (label, domain_name, certificate_arn) in rows {
        let mut answers: Vec<(u16, String, String)> = Vec::new();
        for attempt in 1..=REPEATS {
            let answer = create_domain(&router, &domain_name, &certificate_arn).await;
            assert_eq!(
                (answer.status, answer.error_type.as_str(), message(&answer)),
                (BAD_REQUEST_STATUS, BAD_REQUEST_EXCEPTION, CERTIFICATE_INVALID),
                "case {label} (attempt {attempt} of {REPEATS}): expected the modelled \
                 certificate refusal, got {} {:?} with {:?}",
                answer.status,
                answer.error_type,
                answer.body
            );
            answers.push((
                answer.status,
                answer.error_type.clone(),
                message(&answer).to_string(),
            ));

            // No attempt half-creates the domain for the next one: the account's inventory
            // holds the name at no point in the sequence.
            let listed = listed_domains(&router).await;
            assert!(
                !listed.contains(&domain_name),
                "case {label} (attempt {attempt} of {REPEATS}): expected {domain_name:?} to be \
                 absent from the account's listing, got {listed:?}"
            );
        }

        let first = answers
            .first()
            .expect("every row makes at least one create");
        assert!(
            answers.iter().all(|answer| answer == first),
            "case {label}: expected the identical answer on every one of {REPEATS} calls, got \
             {answers:?}"
        );
    }
}
