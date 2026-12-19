// SPDX-License-Identifier: CC0-1.0

//! What the pure readings of a custom domain name's front door make of a record: where its
//! mutual-TLS truststore is, and which client certificates that truststore trusts.
//!
//! WHICH base path mapping of the record answers a request's path — the reading this socket
//! asks before it relays anything — is the data plane's own, and is pinned beside it in
//! [`crate::service::invoke::custom_domain_arrival`].
//!
//! The wire behaviour — the handshake, the mutual-TLS outcomes and the stage that answers —
//! is driven end to end over a real socket in
//! `tests/all/regional_custom_domain_front_door.rs`.

use super::*;

use crate::state::DomainNameEntry;

/// One row of the truststore table: the `(truststoreUri, truststoreVersion)` the record
/// carries, and the `(bucket, key, version)` it addresses.
type TruststoreRow<'a> = (
    Option<(&'a str, Option<&'a str>)>,
    Option<(&'a str, &'a str, Option<&'a str>)>,
);

/// A record carrying no base path mapping: what the readings below make of a record is about
/// its truststore alone, and which mapping answers a path is pinned where that reading lives
/// ([`crate::service::invoke::custom_domain_arrival`]).
fn record() -> DomainNameEntry {
    DomainNameEntry {
        domain_name: "api.example.com".to_string(),
        ..DomainNameEntry::default()
    }
}

/// RULE: a record's truststore is the object the `s3://bucket/key` of `truststoreUri`
/// addresses, at the version the record names; a value that is not such a URL addresses no
/// object and enforces nothing.
#[test]
fn a_truststore_uri_reads_as_the_object_it_addresses() {
    // The rows span what the reading generalises over: a bucket and key with and without a
    // version, a nested key, a blank version, a URI with no key, another scheme, and a
    // record carrying no mutual-TLS configuration at all.
    let cases: &[TruststoreRow<'_>] = &[
        (
            Some(("s3://bundles/truststore.pem", Some("v7"))),
            Some(("bundles", "truststore.pem", Some("v7"))),
        ),
        (
            Some(("s3://bundles/truststore.pem", None)),
            Some(("bundles", "truststore.pem", None)),
        ),
        (
            Some(("s3://bundles/certs/2024/ca.pem", Some("  "))),
            Some(("bundles", "certs/2024/ca.pem", None)),
        ),
        (Some(("s3://bundles", Some("v1"))), None),
        (Some(("s3://bundles/", Some("v1"))), None),
        (Some(("https://bundles/truststore.pem", None)), None),
        (None, None),
    ];
    for (configured, expected) in cases {
        let mut record = record();
        record.mutual_tls_authentication = configured.map(|(uri, version)| {
            crate::ops::types::MutualTlsAuthentication {
                truststore_uri: Some(uri.to_string()),
                truststore_version: version.map(str::to_string),
                truststore_warnings: None,
            }
        });
        let located = truststore_location(&record)
            .map(|location| (location.bucket, location.key, location.version));
        let rendered = located.as_ref().map(|(bucket, key, version)| {
            (bucket.as_str(), key.as_str(), version.as_deref())
        });
        assert_eq!(
            rendered, *expected,
            "case {configured:?}: expected {expected:?}, got {rendered:?}"
        );
    }
}

/// RULE: trust is a property of the chain the client presented — a leaf that chains to a CA
/// of the truststore is trusted, and one signed by any other CA, or presented against a
/// truststore holding no CA at all, is not.
#[test]
fn a_client_certificate_is_trusted_only_where_it_chains_to_the_truststore() {
    let authority = certificate_authority("trusted-ca.example.com");
    let other = certificate_authority("other-ca.example.net");
    let trusted = leaf_signed_by(&authority, "client.example.com");
    let untrusted = leaf_signed_by(&other, "client.example.com");
    let anchors = certificates_in(authority.pem.as_bytes());
    assert_eq!(
        anchors.len(),
        1,
        "case the truststore bundle: expected one CA certificate, got {}",
        anchors.len()
    );
    // The rows span what the verdict generalises over: a chain to the truststore's CA, a
    // chain to another CA, a chain presented against an empty truststore, and no chain at
    // all.
    let cases: &[(&str, bool, bool, ClientVerdict)] = &[
        ("a leaf the truststore's CA signed", true, true, ClientVerdict::Trusted),
        ("a leaf another CA signed", true, false, ClientVerdict::Untrusted),
        ("a trusted leaf against an empty truststore", false, true, ClientVerdict::Untrusted),
        ("no certificate at all", true, false, ClientVerdict::Untrusted),
    ];
    for (case, with_anchors, trusted_leaf, expected) in cases {
        let store = if *with_anchors { anchors.clone() } else { Vec::new() };
        let presented = match (*case, *trusted_leaf) {
            ("no certificate at all", _) => Vec::new(),
            (_, true) => certificates_in(trusted.as_bytes()),
            (_, false) => certificates_in(untrusted.as_bytes()),
        };
        let verdict = trust_verdict(&store, &presented);
        assert_eq!(
            verdict, *expected,
            "case {case}: expected {expected:?}, got {verdict:?}"
        );
    }
}

/// RULE: the trust decision is the CHAIN's — a leaf that chains to a certificate authority of
/// the truststore is trusted whether or not it declares the client-authentication usage,
/// because what `mutualTlsAuthentication` states is the authority a client's certificate must
/// come from ("clients must present a trusted certificate to access your API", and the
/// truststore is "the truststore for mutual TLS authentication").
///
/// The rows span the two forms a real client certificate's extended key usage takes: the
/// client authentication such a certificate is usually minted with, and NO extension at all,
/// which RFC 5280 leaves unrestricted.
#[test]
fn a_leaf_that_chains_to_the_truststore_is_trusted_whatever_usage_it_declares() {
    let authority = certificate_authority("trusted-ca.example.com");
    let anchors = certificates_in(authority.pem.as_bytes());
    let cases: &[(&str, &[::rcgen::ExtendedKeyUsagePurpose])] = &[
        (
            "a leaf minted for client authentication",
            &[::rcgen::ExtendedKeyUsagePurpose::ClientAuth],
        ),
        ("a leaf declaring no extended key usage at all", &[]),
    ];
    for (case, usages) in cases {
        let presented = certificates_in(
            leaf_with_usages(&authority, "client.example.com", usages).as_bytes(),
        );
        let verdict = trust_verdict(&anchors, &presented);
        assert_eq!(
            verdict,
            ClientVerdict::Trusted,
            "case {case}: expected {:?}, got {verdict:?}",
            ClientVerdict::Trusted
        );
    }
}

/// RULE: the work that stands between an accepted connection and the handshake that settles it
/// is BOUNDED, so the connection always reaches one of the two outcomes a mutual-TLS address
/// has: a truststore that did not answer inside the bound yields no trust anchor, and a client
/// is then refused rather than left waiting.
///
/// The rows span what the bound generalises over: a read that never answers at all, and one
/// that answers inside it — the only deadline this case makes tight is the one it tests, and
/// the read that must be served is given the address's own, generous bound.
#[tokio::test]
async fn a_truststore_that_does_not_answer_is_a_verdict_rather_than_a_wait() {
    /// How long the case that tests the BOUND waits for a read that never answers: tight,
    /// because the bound is what is under test here.
    const TIGHT: Duration = Duration::from_millis(1);

    /// How long this case waits before calling the bound ABSENT. Generous — far above the
    /// bound under test — so a loaded host spends none of it, and a `read` left unbounded
    /// reports a failure here instead of blocking the run.
    const UNBOUNDED_WOULD_HANG: Duration = Duration::from_secs(60);

    let authority = certificate_authority("trusted-ca.example.com");
    let served = certificates_in(authority.pem.as_bytes());
    let presented = certificates_in(leaf_signed_by(&authority, "client.example.com").as_bytes());

    // A read that never answers: the anchors are none, and the verdict that follows is a
    // refusal — the connection reached an outcome. Driven under a budget far above the bound
    // under test, so a bound that was removed reports a FAILURE here rather than a stuck run.
    let unanswered = ::tokio::time::timeout(
        UNBOUNDED_WOULD_HANG,
        anchors_within(
            ::tokio::time::Instant::now() + TIGHT,
            ::std::future::pending(),
        ),
    )
    .await
    .unwrap_or_else(|_| {
        panic!(
            "case a truststore that never answers: the read was not bounded at all — it was \
             still waiting after {UNBOUNDED_WOULD_HANG:?}"
        )
    });
    assert!(
        unanswered.is_empty(),
        "case a truststore that never answers: expected no trust anchor, got {}",
        unanswered.len()
    );
    let verdict = trust_verdict(&unanswered, &presented);
    assert_eq!(
        verdict,
        ClientVerdict::Untrusted,
        "case a truststore that never answers: expected {:?}, got {verdict:?}",
        ClientVerdict::Untrusted
    );

    // A read that ANSWERS inside the address's own deadline yields the anchors it read, and
    // the client that chains to them is trusted.
    let answered = anchors_within(::tokio::time::Instant::now() + HANDSHAKE_DEADLINE, async {
        served.clone()
    })
    .await;
    assert_eq!(
        answered,
        served,
        "case a truststore the store served: expected the bundle's own certificates, got {} of \
         them",
        answered.len()
    );
    let verdict = trust_verdict(&answered, &presented);
    assert_eq!(
        verdict,
        ClientVerdict::Trusted,
        "case a truststore the store served: expected {:?}, got {verdict:?}",
        ClientVerdict::Trusted
    );
}

/// RULE: a record's `securityPolicy` names the TLS versions a handshake on its address may
/// complete under, and the lowest version the policy's own name states is the floor: this
/// address negotiates every version it implements at or above that floor and refuses the
/// rest.
#[test]
fn a_security_policy_names_the_tls_versions_its_address_negotiates() {
    /// The version tokens the assertions below compare, read off the library's own
    /// descriptions so the rows name versions rather than pointers.
    fn negotiated(policy: Option<&str>) -> Vec<&'static str> {
        negotiated_versions(policy)
            .into_iter()
            .map(|version| match version.version {
                ::rustls::ProtocolVersion::TLSv1_3 => "TLSv1.3",
                ::rustls::ProtocolVersion::TLSv1_2 => "TLSv1.2",
                _other => "other",
            })
            .collect()
    }

    // Source: the `SecurityPolicy` enum's own values
    // (`crate::ops::types::SECURITY_POLICY_VALUES`, from
    // `smithy_query(query="shape", shape="SecurityPolicy")`). The rows span the three
    // families it declares — the legacy `TLS_1_x`, the `TLS12_…` and `TLS13_1_2_…` values
    // that admit TLS 1.2, and the `TLS13_1_3_…`/`TLS13_…` values that admit TLS 1.3 alone —
    // and a record that carries no policy at all.
    let cases: [(&str, Option<&str>, Vec<&'static str>); 10] = [
        ("no policy at all", None, vec![]),
        ("the legacy floor of TLS 1.0", Some("TLS_1_0"), vec!["TLSv1.2", "TLSv1.3"]),
        ("the legacy floor of TLS 1.2", Some("TLS_1_2"), vec!["TLSv1.2", "TLSv1.3"]),
        (
            "an edge policy naming TLS 1.2",
            Some("SecurityPolicy_TLS12_2018_EDGE"),
            vec!["TLSv1.2", "TLSv1.3"],
        ),
        (
            "a policy naming TLS 1.3 and TLS 1.2",
            Some("SecurityPolicy_TLS13_1_2_2021_06"),
            vec!["TLSv1.2", "TLSv1.3"],
        ),
        (
            "a post-quantum policy naming TLS 1.3 and TLS 1.2",
            Some("SecurityPolicy_TLS13_1_2_Ext2_FIPS_PQ_2025_09"),
            vec!["TLSv1.2", "TLSv1.3"],
        ),
        (
            "a policy naming TLS 1.3 alone",
            Some("SecurityPolicy_TLS13_1_3_2025_09"),
            vec!["TLSv1.3"],
        ),
        (
            "a FIPS policy naming TLS 1.3 alone",
            Some("SecurityPolicy_TLS13_1_3_FIPS_2025_09"),
            vec!["TLSv1.3"],
        ),
        (
            "an edge policy naming TLS 1.3",
            Some("SecurityPolicy_TLS13_2025_EDGE"),
            vec!["TLSv1.3"],
        ),
        ("a value naming no version", Some("STRICT"), vec![]),
    ];
    for (case, policy, expected) in cases {
        let actual = negotiated(policy);
        assert_eq!(
            actual, expected,
            "case {case:?} ({policy:?}): expected {expected:?}, got {actual:?}"
        );
        // A policy that refuses a version the library would otherwise negotiate is one this
        // socket has to terminate itself, whatever material is held for the record.
        let bounds = bounds_the_tls_version(&negotiated_versions(policy));
        assert_eq!(
            bounds,
            expected.len() == 1,
            "case {case:?} ({policy:?}): expected the policy to bound the handshake = {}, got \
             {bounds}",
            expected.len() == 1
        );
    }
}

/// RULE: every value the model declares for `SecurityPolicy` names a floor this address can
/// hold a handshake to — none of them is left to the library's defaults.
#[test]
fn every_modelled_security_policy_places_a_tls_floor() {
    for policy in crate::ops::types::SECURITY_POLICY_VALUES {
        let versions = negotiated_versions(Some(policy));
        assert!(
            !versions.is_empty(),
            "case {policy:?}: expected the policy to name at least one version this emulator \
             negotiates, got {} of them",
            versions.len()
        );
    }
}

/// A certificate authority a case signs client certificates with: its PEM and the key pair
/// that signs.
struct Authority {
    pem: String,
    certificate: ::rcgen::Certificate,
    key: ::rcgen::KeyPair,
}

/// A real CA certificate, generated by `rcgen` — something other than the code under test.
fn certificate_authority(name: &str) -> Authority {
    let key = ::rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        ::rcgen::CertificateParams::new(vec![name.to_string()]).expect("certificate parameters");
    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    params.key_usages = vec![
        ::rcgen::KeyUsagePurpose::KeyCertSign,
        ::rcgen::KeyUsagePurpose::CrlSign,
        ::rcgen::KeyUsagePurpose::DigitalSignature,
    ];
    let certificate = params.self_signed(&key).expect("a self-signed CA");
    Authority {
        pem: certificate.pem(),
        certificate,
        key,
    }
}

/// A real client certificate for `name`, signed by `authority`, as the PEM a client
/// presents.
fn leaf_signed_by(authority: &Authority, name: &str) -> String {
    leaf_with_usages(
        authority,
        name,
        &[::rcgen::ExtendedKeyUsagePurpose::ClientAuth],
    )
}

/// The same leaf declaring `usages` as its extended key usages — none at all for an empty
/// list, which is a certificate RFC 5280 leaves unrestricted.
fn leaf_with_usages(
    authority: &Authority,
    name: &str,
    usages: &[::rcgen::ExtendedKeyUsagePurpose],
) -> String {
    let key = ::rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        ::rcgen::CertificateParams::new(vec![name.to_string()]).expect("certificate parameters");
    params.is_ca = ::rcgen::IsCa::ExplicitNoCa;
    params.extended_key_usages = usages.to_vec();
    params
        .signed_by(&key, &authority.certificate, &authority.key)
        .expect("a signed client certificate")
        .pem()
}
