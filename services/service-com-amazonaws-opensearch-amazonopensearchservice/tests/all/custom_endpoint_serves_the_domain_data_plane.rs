// SPDX-License-Identifier: CC0-1.0

//! The CUSTOM ENDPOINT a domain's endpoint options enable — the name of the caller's OWN that
//! this emulator answers that domain's OpenSearch REST data plane on.
//!
//! RULE, one level above the address the recorded case dials: **every address the control plane
//! publishes for a domain's data plane resolves to THAT domain's REST plane, where the cluster
//! decides — so a signed request to it is answered the cluster's own answer (the master user
//! served out of the domain's record, a principal fine-grained access control binds to no role
//! refused `403` with the security plugin's `security_exception`), never the front door's
//! `404 UnknownService`, which is the answer for an address that names no data plane at all.**
//!
//! `DomainEndpointOptions$CustomEndpoint` is "the fully qualified URL for the custom endpoint",
//! turned on by `CustomEndpointEnabled` ("whether to enable a custom endpoint for the domain")
//! and admitted only together with a certificate of the account that covers it
//! (`CustomEndpointCertificateArn`, asserted by [`super::custom_endpoint_certificate`]). It
//! travels in `DomainStatus$DomainEndpointOptions`, so it is an address a client reads out of
//! the control plane and is configured with — exactly like the `DomainStatus$Endpoint` the
//! sibling suite [`super::front_door_claims_every_published_domain_address`] covers — and a
//! client pointed at it has to reach the same domain, or the service admitted a name, named a
//! certificate for it, and then answered nothing on it.
//!
//! The rows span what the rule generalises over for this address: HOW the certificate covers
//! the host (its own subject name, and a wildcard one label up), HOW the client spells the host
//! it dials (as configured, in another case — a name resolves case-insensitively — and with the
//! HTTPS port named explicitly), WHICH principal signs (the master user, and an assumed IAM
//! role no role mapping binds, before and after the master binds it) and WHAT it asks for (the
//! cluster health a client polls for readiness, and a search). The second test spans the
//! configurations that publish no such name — a host the options name without enabling it, and
//! a host no domain's options carry — and the change that comes to publish one.
//!
//! The certificates come from Certificate Manager's own `ImportCertificate`
//! ([`super::custom_endpoint_certificate::imported`]), the create from the sibling suite's own
//! body, and the session, its IAM grant and the signed request from
//! [`super::domain_rest_data_plane`], so nothing here is a second copy of them. Every wait is
//! for a CONDITION, never for a span.

use serde_json::{json, Value};

use super::custom_endpoint_certificate::imported;
use super::domain_lifecycle::{
    error_code, settled_domain, Answer, Emulator, DEFAULT_ACCESS_KEY_ID, REGION,
};
use super::domain_rest_data_plane::{
    delivery_role_arn, dispatch_rest, error_type, given_data_plane_policy, given_session,
    SESSION_KEY_ID,
};
use super::front_door_claims_every_published_domain_address::fgac_create;

/// The host the certificate whose SUBJECT NAME is that host covers, and the domain that asks
/// for it.
const EXACT_HOST: &str = "search.ce-exact.example.com";

/// The name a WILDCARD certificate covers, and the host one label below it a domain asks for.
const WILDCARD_NAME: &str = "*.ce-wildcard.example.com";
const WILDCARD_HOST: &str = "search.ce-wildcard.example.com";

/// The host the second test's domain names in its options, enabled only by a later change.
const TOGGLED_HOST: &str = "search.ce-toggle.example.com";

/// A host no domain's endpoint options name at all — the control for the second test, which
/// every row of it must be answered the way an address naming no data plane is.
const UNSERVED_HOST: &str = "search.ce-absent.example.com";

/// The index the search rows read, created by the master user through the custom endpoint.
const INDEX: &str = "catalog";

/// The port an HTTPS client names when it names one, which is part of the authority it signs
/// and sends but not of the NAME the domain publishes.
const HTTPS_PORT: u16 = 443;

/// The cluster a domain's own data plane names itself by, so a served answer is read as THAT
/// domain's and not as any 200.
fn cluster_name(domain: &str) -> String {
    format!("{}:{domain}", ::engine::emulator_account_id())
}

/// The `DomainEndpointOptions` container a domain is created or changed with: HTTPS enforced,
/// the custom endpoint `host` asked for, and the certificate it is to be served under.
fn endpoint_options(enabled: bool, host: &str, certificate_arn: &str) -> Value {
    json!({
        "EnforceHTTPS": true,
        "CustomEndpointEnabled": enabled,
        "CustomEndpoint": host,
        "CustomEndpointCertificateArn": certificate_arn,
    })
}

/// Create a fine-grained-access-control domain carrying `options`, wait for the condition a
/// client waits for — the domain reporting itself created with nothing in flight — and answer
/// the `DomainStatus` that read saw.
async fn created(emulator: &Emulator, name: &str, options: Value) -> Value {
    let created = emulator
        .create(fgac_create(name, &json!({ "DomainEndpointOptions": options })))
        .await;
    assert_eq!(
        created.status, 200,
        "case \"CreateDomain({name:?}) with a custom endpoint\": expected 200, got {} with {:?}",
        created.status, created.body
    );
    settled_domain(emulator, name).await
}

/// The custom endpoint `DescribeDomain` REPORTS for the domain that `status` describes — the
/// value a client configures itself from, read back out of the control plane rather than
/// assumed to be the one the create sent.
fn published_custom_endpoint(status: &Value, case: &str) -> String {
    status["DomainEndpointOptions"]["CustomEndpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the control plane to report a CustomEndpoint, got {status:?}")
        })
        .to_string()
}

/// One signed data-plane request dialled at `authority`, the way a client configured with a
/// custom endpoint dials it: the host it sends and signs is that name, and the whole path is
/// the client's own.
async fn dialled(
    emulator: &Emulator,
    access_key_id: &str,
    authority: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Answer {
    dispatch_rest(emulator, access_key_id, authority, method, path, body).await
}

/// What a client asks the cluster for, as `(case, method, path, body)`: the health poll a
/// client opens with — the one this scenario's readiness loop reads — and a search.
fn routes() -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "the cluster health a client polls",
            "GET",
            "/_cluster/health".to_string(),
            None,
        ),
        (
            "a search",
            "POST",
            format!("/{INDEX}/_search"),
            Some(json!({})),
        ),
    ]
}

/// Assert `answer` came from the DOMAIN rather than from the front door: an answer carrying the
/// dispatch envelope's `__type` is one no service claimed the address for, which is the failure
/// a published address must never produce.
fn assert_answered_by_the_domain(answer: &Answer, case: &str) {
    assert_eq!(
        answer.body["__type"],
        Value::Null,
        "case {case:?}: the address the control plane publishes must be answered by the domain \
         itself, got {} with {:?}",
        answer.status,
        answer.body
    );
}

/// RULE: an ENABLED custom endpoint reaches the domain whose options name it, whichever way the
/// certificate covers the host and however the client spells it, and what the client is
/// answered there is the cluster's own verdict for the principal that signed.
#[tokio::test]
async fn an_enabled_custom_endpoint_reaches_the_domains_own_cluster() {
    let emulator = Emulator::with_certificates();
    let exact_certificate = imported(&emulator, REGION, &[EXACT_HOST]).await;
    let wildcard_certificate = imported(&emulator, REGION, &[WILDCARD_NAME]).await;

    // (the domain, the host its options enable, the certificate that host is served under)
    let domains = [
        ("ce-plane-exact", EXACT_HOST, exact_certificate),
        ("ce-plane-wildcard", WILDCARD_HOST, wildcard_certificate),
    ];
    let mut published = Vec::new();
    for (domain, host, certificate) in &domains {
        let status = created(
            &emulator,
            domain,
            endpoint_options(true, host, certificate),
        )
        .await;
        let reported = published_custom_endpoint(&status, domain);
        assert_eq!(
            reported, *host,
            "case {domain:?}: expected the control plane to publish the custom endpoint it was \
             created with, got {reported:?}"
        );
        published.push((*domain, reported));
    }

    // The session a client reaches the domain with, and the IAM grant of this service's
    // data-plane actions it carries, so what is left to decide is the cluster's part alone.
    given_session(&emulator);
    given_data_plane_policy(&emulator);

    // The MASTER user creates the index the search rows read — through the CUSTOM endpoint, so
    // the write travels the address under test — and it is read back at the address
    // `DomainStatus$Endpoint` publishes: one domain, reached by two of its published names.
    for (domain, host) in &published {
        let created_index = dialled(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            host,
            "PUT",
            &format!("/{INDEX}"),
            Some(json!({ "mappings": { "properties": { "title": { "type": "keyword" } } } })),
        )
        .await;
        assert_eq!(
            created_index.status, 200,
            "case \"the master user creating an index at {host:?}\": expected 200, got {} with \
             {:?}",
            created_index.status, created_index.body
        );
        let endpoint = {
            let store = emulator.store();
            let guard = store.lock();
            guard
                .domains
                .get(*domain)
                .unwrap_or_else(|| panic!("expected the store to hold domain {domain}"))
                .published_endpoint()
        };
        let read_back = dialled(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            &endpoint,
            "GET",
            &format!("/{INDEX}"),
            None,
        )
        .await;
        assert!(
            read_back.status == 200 && !read_back.body[INDEX].is_null(),
            "case \"the index created at {host:?}, read back at the published endpoint\": \
             expected the same domain to hold it, got {} with {:?}",
            read_back.status,
            read_back.body
        );
    }

    // (the case, the domain, the authority the client dials)
    let mut addressings: Vec<(String, &str, String)> = Vec::new();
    for (domain, host) in &published {
        addressings.push((
            format!("the custom endpoint {host:?} as the control plane publishes it"),
            domain,
            host.clone(),
        ));
        addressings.push((
            format!("the custom endpoint {host:?} spelled in another case"),
            domain,
            host.to_ascii_uppercase(),
        ));
        addressings.push((
            format!("the custom endpoint {host:?} with the HTTPS port named"),
            domain,
            format!("{host}:{HTTPS_PORT}"),
        ));
    }

    for (case, domain, authority) in &addressings {
        for (route, method, path, body) in routes() {
            let case = format!("{route} at {case}");
            let master = dialled(
                &emulator,
                DEFAULT_ACCESS_KEY_ID,
                authority,
                method,
                &path,
                body.clone(),
            )
            .await;
            assert_answered_by_the_domain(&master, &case);
            assert!(
                (200..300).contains(&master.status),
                "case {case:?}: expected the master user to be served, got {} with {:?}",
                master.status,
                master.body
            );
            let refused = dialled(&emulator, SESSION_KEY_ID, authority, method, &path, body).await;
            assert_answered_by_the_domain(&refused, &case);
            assert_eq!(
                (refused.status, error_type(&refused)),
                (403, "security_exception".to_string()),
                "case {case:?} for a principal no mapping binds: expected the CLUSTER's own \
                 refusal, got {} with {:?}",
                refused.status,
                refused.body
            );
        }
        // And what the health answers is this domain's own cluster, read out of its record: the
        // custom endpoint resolved the domain that names it rather than any domain.
        let health = dialled(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            authority,
            "GET",
            "/_cluster/health",
            None,
        )
        .await;
        assert_eq!(
            health.body["cluster_name"].as_str(),
            Some(cluster_name(domain).as_str()),
            "case {case:?}: expected the cluster of the domain whose options name this host, \
             got {:?}",
            health.body
        );
    }

    // Binding the role is the one change that makes the refused request serve, at the custom
    // endpoint too: the name reaches the same security plugin, not a path of its own.
    let (_, _, first) = &addressings[0];
    let mapped = dialled(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        first,
        "PUT",
        "/_plugins/_security/api/rolesmapping/all_access",
        Some(json!({ "backend_roles": [delivery_role_arn()] })),
    )
    .await;
    assert_eq!(
        mapped.status, 201,
        "case \"the master user binding the role at the custom endpoint\": expected 201, got {} \
         with {:?}",
        mapped.status, mapped.body
    );
    let served = dialled(
        &emulator,
        SESSION_KEY_ID,
        first,
        "GET",
        "/_cluster/health",
        None,
    )
    .await;
    assert!(
        (200..300).contains(&served.status),
        "case \"the mapped principal at the custom endpoint\": expected it to be served, got {} \
         with {:?}",
        served.status,
        served.body
    );
}

/// RULE, the other half: a name is answered because the domain's STORED configuration enables a
/// custom endpoint on it — so a host the options merely carry without enabling it, and a host no
/// domain's options carry at all, are claimed by nothing and answered the front door's
/// `404 UnknownService`, and the same host comes to serve once a change enables it.
#[tokio::test]
async fn a_custom_endpoint_is_answered_only_while_the_configuration_enables_it() {
    let emulator = Emulator::with_certificates();
    let certificate = imported(&emulator, REGION, &[TOGGLED_HOST]).await;
    let domain = "ce-plane-toggled";
    let status = created(
        &emulator,
        domain,
        endpoint_options(false, TOGGLED_HOST, &certificate),
    )
    .await;
    // The control plane reports the host the options carry, and reports it as NOT enabled: the
    // name is configured, and nothing undertook to answer on it.
    assert_eq!(
        (
            published_custom_endpoint(&status, domain),
            status["DomainEndpointOptions"]["CustomEndpointEnabled"].as_bool()
        ),
        (TOGGLED_HOST.to_string(), Some(false)),
        "case \"a custom endpoint named but not enabled\": expected the container to be reported \
         back, got {:?}",
        status["DomainEndpointOptions"]
    );

    for (case, host) in [
        ("a host the options name without enabling it", TOGGLED_HOST),
        ("a host no domain's options name at all", UNSERVED_HOST),
    ] {
        let answer = dialled(
            &emulator,
            DEFAULT_ACCESS_KEY_ID,
            host,
            "GET",
            "/_cluster/health",
            None,
        )
        .await;
        assert_eq!(
            (answer.status, error_code(&answer)),
            (404, "UnknownService".to_string()),
            "case {case:?}: expected the front door's refusal for an address nothing publishes, \
             got {} with {:?}",
            answer.status,
            answer.body
        );
        assert!(
            answer.body["error"].is_null(),
            "case {case:?}: expected no cluster answer at all, got {:?}",
            answer.body
        );
    }

    // The change that comes to publish the name: the same container with the endpoint ENABLED.
    let changed = emulator
        .update_config(
            domain,
            json!({
                "DomainEndpointOptions": endpoint_options(true, TOGGLED_HOST, &certificate)
            }),
        )
        .await;
    assert_eq!(
        changed.status, 200,
        "case \"UpdateDomainConfig enabling the custom endpoint\": expected 200, got {} with {:?}",
        changed.status, changed.body
    );
    settled_domain(&emulator, domain).await;

    let served = dialled(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        TOGGLED_HOST,
        "GET",
        "/_cluster/health",
        None,
    )
    .await;
    assert_eq!(
        (served.status, served.body["cluster_name"].as_str()),
        (200, Some(cluster_name(domain).as_str())),
        "case \"the custom endpoint once a change enables it\": expected this domain's own \
         cluster health, got {} with {:?}",
        served.status,
        served.body
    );
    // …while the host nothing enables is still answered by nothing, so the row above is about
    // the configuration and not about the request.
    let absent = dialled(
        &emulator,
        DEFAULT_ACCESS_KEY_ID,
        UNSERVED_HOST,
        "GET",
        "/_cluster/health",
        None,
    )
    .await;
    assert_eq!(
        (absent.status, error_code(&absent)),
        (404, "UnknownService".to_string()),
        "case \"a host no domain's options name at all\": expected the front door's refusal, got \
         {} with {:?}",
        absent.status,
        absent.body
    );
}
