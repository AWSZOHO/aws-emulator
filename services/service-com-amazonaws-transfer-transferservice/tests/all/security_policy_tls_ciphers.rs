// SPDX-License-Identifier: CC0-1.0

//! The `TlsCiphers` list `DescribeSecurityPolicy` publishes, per policy.
//!
//! RULE: a policy that covers FTPS publishes, as `TlsCiphers`, the whole suite list the
//! service publishes for that policy — every ephemeral-ECDHE AES suite in both its ECDSA
//! and its RSA signature variant and in both its GCM and its CBC form, ordered ECDSA
//! before RSA, GCM before CBC within a key size and 128-bit before 256-bit, followed on
//! the 2018-11 generation alone by the two static-RSA AES-CBC-SHA256 suites — and a
//! policy that attaches to an SFTP connector publishes none. The list is not narrowed to a generic
//! subset: a client reads it to decide whether its certificate's signature algorithm and
//! its peer's cipher support can negotiate an FTPS session at all.
//!
//! The rows differ along what the rule generalises over: the policy generation (which
//! decides whether the static-RSA suites are enabled), the FIPS status, the resource
//! type (server vs SFTP connector), the restricted, AS2-restricted, post-quantum and
//! SSH-audit-compliant variants. Every published policy is a row, so
//! neither a generation nor a FIPS variant can be served the list of another.
//!
//! Source for the published sets: the FTPS cipher-suite tables in the AWS Transfer
//! Family User Guide (*Security policies for AWS Transfer Family servers*), whose rows
//! are `DescribedSecurityPolicy`'s `TlsCiphers` member
//! (`smithy_query(query="shape",shape="DescribedSecurityPolicy")`).
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_transfer_transferservice::state::security_policy_names;

use crate::harness::{member_of, Emulator};

/// The suites every FTPS-covering generation publishes, in the published order.
const ECDHE_AES: [&str; 8] = [
    "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256",
    "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256",
    "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256",
    "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256",
    "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384",
    "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384",
    "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384",
    "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384",
];

/// What the 2018-11 generation publishes: the same suites, with the two static-RSA
/// AES-CBC-SHA256 suites after them.
const ECDHE_AES_WITH_STATIC_RSA: [&str; 10] = [
    "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256",
    "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256",
    "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256",
    "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256",
    "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384",
    "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384",
    "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384",
    "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384",
    "TLS_RSA_WITH_AES_128_CBC_SHA256",
    "TLS_RSA_WITH_AES_256_CBC_SHA256",
];

/// The suites a TLS 1.3 handshake negotiates. No published policy enables one through
/// `TlsCiphers`, so none may be reported.
const TLS13_SUITES: [&str; 3] = [
    "TLS_AES_128_GCM_SHA256",
    "TLS_AES_256_GCM_SHA384",
    "TLS_CHACHA20_POLY1305_SHA256",
];

/// Describe one policy over the wire, expecting the published row back.
async fn describe(emulator: &Emulator, name: &str) -> Value {
    let answer = emulator
        .call(
            "DescribeSecurityPolicy",
            json!({"SecurityPolicyName": name}),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: expected DescribeSecurityPolicy 200, got {} with body {}",
        answer.status, answer.body
    );
    answer.get("SecurityPolicy").clone()
}

/// The reported `TlsCiphers`: `None` when the member is absent, else the list in order.
fn tls_ciphers(policy: &Value) -> Option<Vec<String>> {
    let member = member_of(policy, "TlsCiphers");
    member.as_array().map(|items| {
        items
            .iter()
            .map(|item| {
                item.as_str()
                    .unwrap_or_else(|| panic!("expected a list of strings, got {item:?}"))
                    .to_string()
            })
            .collect()
    })
}

/// Every published policy, with the whole `TlsCiphers` list it publishes — `None` where
/// the policy attaches to an SFTP connector, which negotiates no TLS and so reports the
/// member as absent.
const PUBLISHED: [(&str, Option<&[&str]>); 20] = [
    // SFTP connector policies negotiate SSH only.
    ("TransferSFTPConnectorSecurityPolicy-2023-07", None),
    ("TransferSFTPConnectorSecurityPolicy-2024-03", None),
    ("TransferSFTPConnectorSecurityPolicy-FIPS-2024-10", None),
    // The 2018-11 generation: the only one that still enables the static-RSA suites.
    (
        "TransferSecurityPolicy-2018-11",
        Some(&ECDHE_AES_WITH_STATIC_RSA),
    ),
    ("TransferSecurityPolicy-2020-06", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-2022-03", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-2023-05", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-2024-01", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-2025-03", Some(&ECDHE_AES)),
    (
        "TransferSecurityPolicy-AS2Restricted-2025-07",
        Some(&ECDHE_AES),
    ),
    ("TransferSecurityPolicy-FIPS-2020-06", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-FIPS-2023-05", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-FIPS-2024-01", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-FIPS-2024-05", Some(&ECDHE_AES)),
    ("TransferSecurityPolicy-FIPS-2025-03", Some(&ECDHE_AES)),
    // Post-quantum key exchange and SSH-audit compliance constrain the SSH side of a
    // server; its FTPS side stays on the published suites.
    (
        "TransferSecurityPolicy-PQ-SSH-Experimental-2023-04",
        Some(&ECDHE_AES),
    ),
    (
        "TransferSecurityPolicy-PQ-SSH-FIPS-Experimental-2023-04",
        Some(&ECDHE_AES),
    ),
    (
        "TransferSecurityPolicy-Restricted-2018-11",
        Some(&ECDHE_AES_WITH_STATIC_RSA),
    ),
    (
        "TransferSecurityPolicy-Restricted-2020-06",
        Some(&ECDHE_AES),
    ),
    (
        "TransferSecurityPolicy-SshAuditCompliant-2025-02",
        Some(&ECDHE_AES),
    ),
];

/// RULE: each published policy reports its OWN whole `TlsCiphers` list, in the published
/// order — never a generic subset of it, and never another generation's list.
#[tokio::test]
async fn each_policy_reports_its_published_tls_cipher_list() {
    let emulator = Emulator::new();
    for (name, published) in PUBLISHED {
        let policy = describe(&emulator, name).await;
        let reported = tls_ciphers(&policy);
        let expected: Option<Vec<String>> =
            published.map(|list| list.iter().map(ToString::to_string).collect());
        assert_eq!(
            reported, expected,
            "case {name:?}: expected TlsCiphers {expected:?}, got {reported:?}"
        );

        // A read reports: the second read answers the same list.
        let again = tls_ciphers(&describe(&emulator, name).await);
        assert_eq!(
            again, reported,
            "case {name:?}: a second read answered {again:?} after {reported:?}"
        );
    }
}

/// RULE: the table above is the whole catalog — no published policy is left without a
/// row, so a policy the catalog gains cannot go unasserted.
#[tokio::test]
async fn the_tls_cipher_rows_cover_every_published_policy() {
    let catalog: Vec<&str> = security_policy_names().collect();
    let rows: Vec<&str> = PUBLISHED.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        rows, catalog,
        "expected one TlsCiphers row per published policy, in catalog order, got {rows:?}"
    );
}

/// RULE (the same one, as an invariant over the whole catalog): wherever a policy
/// publishes TLS ciphers, each suite's ECDSA variant precedes its RSA variant, the
/// GCM form of a key size precedes the CBC form of that size, the 128-bit suites
/// precede the 256-bit ones, any static-RSA suite comes last, and no entry is a suite
/// TLS 1.3 negotiates.
#[tokio::test]
async fn the_published_tls_cipher_order_holds_for_every_policy() {
    let emulator = Emulator::new();
    for name in security_policy_names() {
        let Some(suites) = tls_ciphers(&describe(&emulator, name).await) else {
            continue;
        };
        assert!(
            !suites.is_empty(),
            "case {name:?}: a reported TlsCiphers list carries at least one suite"
        );

        let index = |suite: &str| suites.iter().position(|entry| entry == suite);
        for size in ["128", "256"] {
            let gcm_hash = if size == "128" { "SHA256" } else { "SHA384" };
            for form in [format!("GCM_{gcm_hash}"), format!("CBC_{gcm_hash}")] {
                let ecdsa = index(&format!("TLS_ECDHE_ECDSA_WITH_AES_{size}_{form}"));
                let rsa = index(&format!("TLS_ECDHE_RSA_WITH_AES_{size}_{form}"));
                assert_eq!(
                    ecdsa.is_some(),
                    rsa.is_some(),
                    "case {name:?}: AES_{size}_{form} must be enabled in both its ECDSA \
                     and its RSA variant or in neither, got {suites:?}"
                );
                if let (Some(ecdsa), Some(rsa)) = (ecdsa, rsa) {
                    assert!(
                        ecdsa < rsa,
                        "case {name:?}: expected the ECDSA variant of AES_{size}_{form} \
                         ahead of the RSA one, got {suites:?}"
                    );
                }
            }
        }

        // Within a key size, the AEAD form is preferred over the CBC one.
        for size in ["128", "256"] {
            let hash = if size == "128" { "SHA256" } else { "SHA384" };
            let gcm = index(&format!("TLS_ECDHE_ECDSA_WITH_AES_{size}_GCM_{hash}"));
            let cbc = index(&format!("TLS_ECDHE_ECDSA_WITH_AES_{size}_CBC_{hash}"));
            if let (Some(gcm), Some(cbc)) = (gcm, cbc) {
                assert!(
                    gcm < cbc,
                    "case {name:?}: expected the AES_{size} GCM pair ahead of that size's \
                     CBC pair, got {suites:?}"
                );
            }
        }

        // Across sizes, the 128-bit ephemeral suites precede the 256-bit ones.
        let ecdhe = |suite: &&String| suite.starts_with("TLS_ECDHE");
        let last_128 = suites
            .iter()
            .rposition(|suite| ecdhe(&suite) && suite.contains("_AES_128_"));
        let first_256 = suites
            .iter()
            .position(|suite| ecdhe(&suite) && suite.contains("_AES_256_"));
        if let (Some(last_128), Some(first_256)) = (last_128, first_256) {
            assert!(
                last_128 < first_256,
                "case {name:?}: expected the 128-bit ephemeral suites ahead of the \
                 256-bit ones, got {suites:?}"
            );
        }

        // A static-RSA suite carries no forward secrecy, so where a generation still
        // enables one it is the least preferred: every ECDHE suite precedes it.
        if let Some(first_static) = suites
            .iter()
            .position(|suite| suite.starts_with("TLS_RSA_"))
        {
            assert!(
                suites[first_static..]
                    .iter()
                    .all(|suite| suite.starts_with("TLS_RSA_")),
                "case {name:?}: expected every static-RSA suite last, got {suites:?}"
            );
            assert!(
                name.contains("2018-11"),
                "case {name:?}: expected only the 2018-11 generation to enable a \
                 static-RSA suite, got {suites:?}"
            );
        }

        for suite in TLS13_SUITES {
            assert!(
                !suites.iter().any(|entry| entry == suite),
                "case {name:?}: expected no TLS 1.3 suite among the policy-selectable \
                 ciphers, got {suite:?} in {suites:?}"
            );
        }
    }
}
