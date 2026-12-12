// SPDX-License-Identifier: CC0-1.0

//! What API Gateway reports about the certificate authorities of a mutual-TLS truststore.
//!
//! Every certificate here is minted by `rcgen` — something other than the code under test —
//! and read back through the warning reader, so a warning that is not computed from the
//! bundle's own certificates cannot pass. The end-to-end contract, from the object a caller
//! stages through Amazon S3's own `PutObject` to the `mutualTlsAuthentication` a later
//! `GetDomainName` reports, is driven in
//! `tests/all/mutual_tls_truststore_warnings.rs`.

use super::*;

/// A day, as the year/month/day a certificate's validity bound is minted at.
type Day = (i32, u8, u8);

/// One certificate authority of a bundle: the common name it carries and the validity period
/// it was issued for.
struct Authority {
    common_name: &'static str,
    not_before: Day,
    not_after: Day,
}

/// A day the clock is certainly past, so a period ending on it has passed.
const LONG_PAST: Day = (2001, 1, 1);

/// A day the clock is certainly before, so a period beginning on it has not begun.
const FAR_FUTURE: Day = (2100, 1, 1);

/// The day after [`FAR_FUTURE`], for the far end of a period that has not begun.
const BEYOND_THE_FUTURE: Day = (2101, 1, 1);

/// The day before [`LONG_PAST`], for the near end of a period that has passed.
const BEFORE_THE_PAST: Day = (2000, 1, 1);

/// A real CA certificate for `authority`, PEM-encoded as a truststore bundle holds it.
fn authority_pem(authority: &Authority) -> String {
    let key = ::rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, authority.common_name);
    params.distinguished_name = subject;
    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    let (from_year, from_month, from_day) = authority.not_before;
    let (to_year, to_month, to_day) = authority.not_after;
    params.not_before = ::rcgen::date_time_ymd(from_year, from_month, from_day);
    params.not_after = ::rcgen::date_time_ymd(to_year, to_month, to_day);
    params
        .self_signed(&key)
        .expect("a self-signed authority")
        .pem()
}

/// The PEM bundle `authorities` make, concatenated the way a caller stages one truststore
/// object holding several certificate authorities.
fn bundle(authorities: &[Authority]) -> String {
    authorities.iter().map(authority_pem).collect()
}

/// An authority valid across both the past and the future bounds above.
fn valid(common_name: &'static str) -> Authority {
    Authority {
        common_name,
        not_before: BEFORE_THE_PAST,
        not_after: FAR_FUTURE,
    }
}

/// An authority whose validity period has already passed.
fn expired(common_name: &'static str) -> Authority {
    Authority {
        common_name,
        not_before: BEFORE_THE_PAST,
        not_after: LONG_PAST,
    }
}

/// An authority whose validity period has not begun yet.
fn not_yet_valid(common_name: &'static str) -> Authority {
    Authority {
        common_name,
        not_before: FAR_FUTURE,
        not_after: BEYOND_THE_FUTURE,
    }
}

/// RULE: one warning per certificate of the truststore the clock is outside the validity
/// period of, naming that certificate's own subject distinguished name and why it is not
/// valid, in the order the bundle holds them — and no warning at all for a bundle whose every
/// certificate is valid.
#[test]
fn every_invalid_authority_of_a_truststore_is_named_in_one_warning() {
    let expired_reason = CERTIFICATE_HAS_EXPIRED;
    let not_yet_reason = CERTIFICATE_IS_NOT_YET_VALID;
    // The rows span what the rule generalises over: how many certificates a bundle holds,
    // which of them is invalid, which way its period excludes the clock, where in the bundle
    // it sits, and a bundle carrying no certificate at all.
    let cases: Vec<(&str, String, Vec<String>)> = vec![
        (
            "one valid authority",
            bundle(&[valid("fresh-ca")]),
            Vec::new(),
        ),
        (
            "one authority whose period has passed",
            bundle(&[expired("stale-ca")]),
            vec![format!("CN=stale-ca->{expired_reason}")],
        ),
        (
            "one authority whose period has not begun",
            bundle(&[not_yet_valid("early-ca")]),
            vec![format!("CN=early-ca->{not_yet_reason}")],
        ),
        (
            "a valid authority beside an expired one",
            bundle(&[valid("fresh-ca"), expired("stale-ca")]),
            vec![format!("CN=stale-ca->{expired_reason}")],
        ),
        (
            "an expired authority before the valid one",
            bundle(&[expired("stale-ca"), valid("fresh-ca")]),
            vec![format!("CN=stale-ca->{expired_reason}")],
        ),
        (
            "two invalid authorities among valid ones",
            bundle(&[
                valid("fresh-ca"),
                expired("stale-ca"),
                not_yet_valid("early-ca"),
                valid("other-fresh-ca"),
            ]),
            vec![
                format!("CN=stale-ca->{expired_reason}"),
                format!("CN=early-ca->{not_yet_reason}"),
            ],
        ),
        (
            "every authority of the bundle valid",
            bundle(&[valid("fresh-ca"), valid("other-fresh-ca")]),
            Vec::new(),
        ),
        ("an empty bundle", String::new(), Vec::new()),
        (
            "a bundle holding no certificate block",
            "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n".to_string(),
            Vec::new(),
        ),
        (
            "a certificate block that is not a certificate",
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n".to_string(),
            Vec::new(),
        ),
    ];
    for (case, bundle, expected) in cases {
        let reported = warnings_in(bundle.as_bytes(), SystemTime::now());
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// RULE: whether a certificate of the truststore is warned about is decided against the
/// CLOCK, so one bundle reads as clean while its authority's period holds and as expired once
/// that period has passed.
#[test]
fn the_same_authority_is_warned_about_only_once_its_period_has_passed() {
    let bundle = bundle(&[Authority {
        common_name: "windowed-ca",
        not_before: BEFORE_THE_PAST,
        not_after: LONG_PAST,
    }]);
    let day = |(year, month, day): Day| {
        let seconds = ::rcgen::date_time_ymd(year, month, day).unix_timestamp();
        let seconds = u64::try_from(seconds).expect("a day after the epoch");
        SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(seconds)
    };
    // The rows span the clock's position relative to the one period: before it, inside it,
    // and after it.
    let cases: Vec<(&str, SystemTime, Vec<String>)> = vec![
        (
            "before the period begins",
            day((1999, 1, 1)),
            vec![format!("CN=windowed-ca->{CERTIFICATE_IS_NOT_YET_VALID}")],
        ),
        ("inside the period", day((2000, 6, 1)), Vec::new()),
        (
            "after the period ends",
            day((2002, 1, 1)),
            vec![format!("CN=windowed-ca->{CERTIFICATE_HAS_EXPIRED}")],
        ),
    ];
    for (case, at, expected) in cases {
        let reported = warnings_in(bundle.as_bytes(), at);
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// RULE: the certificate a warning names is named by its OWN subject, whatever that subject
/// is made of — so an authority carrying more than a common name is reported with every
/// attribute of its distinguished name.
#[test]
fn a_warning_names_the_whole_subject_of_the_certificate_it_is_about() {
    let key = ::rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, "multi-attribute-ca");
    subject.push(::rcgen::DnType::OrganizationName, "Example Authority");
    params.distinguished_name = subject;
    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    params.not_before = ::rcgen::date_time_ymd(2000, 1, 1);
    params.not_after = ::rcgen::date_time_ymd(2001, 1, 1);
    let pem = params
        .self_signed(&key)
        .expect("a self-signed authority")
        .pem();

    let reported = warnings_in(pem.as_bytes(), SystemTime::now());
    let [warning] = reported.as_slice() else {
        panic!("case a two-attribute subject: expected one warning, got {reported:?}");
    };
    assert!(
        warning.ends_with(&format!("->{CERTIFICATE_HAS_EXPIRED}")),
        "case a two-attribute subject: expected the expiry reason, got {warning:?}"
    );
    assert!(
        warning.contains("CN=multi-attribute-ca"),
        "case a two-attribute subject: expected the common name, got {warning:?}"
    );
    assert!(
        warning.contains("O=Example Authority"),
        "case a two-attribute subject: expected the organization, got {warning:?}"
    );
}
