// SPDX-License-Identifier: CC0-1.0

//! Which protocols a published security policy covers, and the TLS ciphers that
//! follow from them.
//!
//! RULE: a security policy for a SERVER configures the whole server, whichever
//! protocols that server is enabled for, so it covers both protocols
//! `SecurityPolicyProtocol` models (`SFTP` and `FTPS`) and publishes the TLS ciphers
//! its FTPS listener negotiates; a policy for an SFTP CONNECTOR configures this
//! service as an SSH client of a remote SFTP server, so it covers `SFTP` alone,
//! publishes no `TlsCiphers` at all and is the only kind that publishes
//! `SshHostKeyAlgorithms`. A generation that narrows the SSH side alone
//! (post-quantum key exchange, SSH audit compliance) is still a server policy and so
//! still covers FTPS.
//!
//! The rows differ along what the rule generalises over: the resource type a policy
//! attaches to, its FIPS status, its generation, and whether the generation
//! constrains the SSH side or extends the published TLS suites — the whole published
//! catalog is walked, so a policy the catalog gains is covered without touching this
//! suite.
//!
//! `TlsCiphers` "only applies to security policies for servers" and
//! `SshHostKeyAlgorithms` "only applies to security policies for connectors"
//! (`smithy_query(query="shape",shape="DescribedSecurityPolicy")`); the protocol
//! values are `SecurityPolicyProtocol`'s
//! (`smithy_query(query="shape",shape="SecurityPolicyProtocol")`).
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_transfer_transferservice::state::security_policy_names;

use crate::harness::{member_of, Emulator};

/// The protocol a policy covers when it covers one, and the one a server policy adds.
const PROTOCOL_SFTP: &str = "SFTP";
const PROTOCOL_FTPS: &str = "FTPS";

/// How the published naming marks a connector policy: a server policy is
/// `TransferSecurityPolicy-*`, a connector policy
/// `TransferSFTPConnectorSecurityPolicy-*`.
const CONNECTOR_NAME_MARK: &str = "ConnectorSecurityPolicy";

/// The `SecurityPolicyResourceType` values.
const TYPE_SERVER: &str = "SERVER";
const TYPE_CONNECTOR: &str = "CONNECTOR";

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

/// One list member of a description, in the order reported.
fn listed(policy: &Value, member: &str) -> Vec<String> {
    member_of(policy, member)
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .unwrap_or_else(|| panic!("expected a list of strings, got {item:?}"))
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE, over the whole catalog: a server policy covers SFTP and FTPS and publishes
/// TLS ciphers; a connector policy covers SFTP alone and publishes none.
#[tokio::test]
async fn every_server_policy_covers_ftps_and_publishes_tls_ciphers() {
    let emulator = Emulator::new();
    let mut servers = 0usize;
    let mut connectors = 0usize;

    for name in security_policy_names() {
        let policy = describe(&emulator, name).await;
        let reported_type = member_of(&policy, "Type").as_str().unwrap_or_default();
        let protocols = listed(&policy, "Protocols");
        let tls_ciphers = member_of(&policy, "TlsCiphers");
        let host_keys = member_of(&policy, "SshHostKeyAlgorithms");

        // The naming and the reported type agree on which kind of policy this is, so
        // neither half of the rule is read off a guess.
        let expected_type = if name.contains(CONNECTOR_NAME_MARK) {
            TYPE_CONNECTOR
        } else {
            TYPE_SERVER
        };
        assert_eq!(
            reported_type, expected_type,
            "case {name:?}: expected Type {expected_type:?}, got {reported_type:?}"
        );

        if reported_type == TYPE_SERVER {
            servers += 1;
            assert_eq!(
                protocols,
                vec![PROTOCOL_SFTP.to_string(), PROTOCOL_FTPS.to_string()],
                "case {name:?}: expected a server policy to cover SFTP and FTPS, got \
                 {protocols:?}"
            );
            assert!(
                !listed(&policy, "TlsCiphers").is_empty(),
                "case {name:?}: expected a server policy to publish TLS ciphers, got \
                 {tls_ciphers:?}"
            );
            assert!(
                host_keys.is_null(),
                "case {name:?}: expected a server policy to publish no host key \
                 algorithms, got {host_keys:?}"
            );
        } else {
            connectors += 1;
            assert_eq!(
                protocols,
                vec![PROTOCOL_SFTP.to_string()],
                "case {name:?}: expected a connector policy to cover SFTP alone, got \
                 {protocols:?}"
            );
            assert!(
                tls_ciphers.is_null(),
                "case {name:?}: expected a connector policy to publish no TLS ciphers, \
                 got {tls_ciphers:?}"
            );
            assert!(
                !listed(&policy, "SshHostKeyAlgorithms").is_empty(),
                "case {name:?}: expected a connector policy to publish host key \
                 algorithms, got {host_keys:?}"
            );
        }

        // Every suite in the TLS cipher list is a TLS suite, whatever the generation.
        for suite in listed(&policy, "TlsCiphers") {
            assert!(
                suite.starts_with("TLS_"),
                "case {name:?}: expected a TLS cipher suite name, got {suite:?}"
            );
        }
    }

    assert!(
        servers > 0 && connectors > 0,
        "the catalog must publish policies of both resource types, got {servers} server \
         and {connectors} connector policies"
    );
}

/// RULE, by generation: a generation that narrows the SSH side alone is still a
/// server policy, so it covers FTPS and publishes the TLS suites its generation
/// enables, while a connector generation publishes none.
///
/// The rows name one generation of each kind the rule generalises over: the two
/// experimental post-quantum ones (non-FIPS and FIPS), the SSH-audit-compliant one,
/// the AS2-restricted one, a plain current generation and a connector one.
#[tokio::test]
async fn an_ssh_constrained_generation_still_covers_ftps() {
    // (policy, covers FTPS)
    let rows: [(&str, bool); 6] = [
        ("TransferSecurityPolicy-PQ-SSH-Experimental-2023-04", true),
        (
            "TransferSecurityPolicy-PQ-SSH-FIPS-Experimental-2023-04",
            true,
        ),
        ("TransferSecurityPolicy-SshAuditCompliant-2025-02", true),
        ("TransferSecurityPolicy-AS2Restricted-2025-07", true),
        ("TransferSecurityPolicy-2025-03", true),
        ("TransferSFTPConnectorSecurityPolicy-FIPS-2024-10", false),
    ];

    let emulator = Emulator::new();
    for (name, covers_ftps) in rows {
        let policy = describe(&emulator, name).await;
        let protocols = listed(&policy, "Protocols");
        assert_eq!(
            protocols.iter().any(|protocol| protocol == PROTOCOL_FTPS),
            covers_ftps,
            "case {name:?}: expected covers FTPS {covers_ftps}, got {protocols:?}"
        );

        // The TLS ciphers follow the protocols: listed exactly when FTPS is covered.
        let tls_ciphers = listed(&policy, "TlsCiphers");
        assert_eq!(
            !tls_ciphers.is_empty(),
            covers_ftps,
            "case {name:?}: expected TLS ciphers to be published with FTPS coverage \
             {covers_ftps}, got {tls_ciphers:?}"
        );

        // A read reports: the second read answers the same thing.
        let again = describe(&emulator, name).await;
        assert_eq!(
            again, policy,
            "case {name:?}: a second read answered differently, got {again}"
        );
    }
}

/// RULE: a generation that narrows what a server accepts narrows the SSH side, not
/// the published FTPS suites — the post-quantum, SSH-audit-compliant and
/// AS2-restricted generations all publish the TLS suites their generation enables —
/// while the 2018-11 generation, the one that still enables the static-RSA suites,
/// publishes that list EXTENDED, never a narrowed one.
#[tokio::test]
async fn an_ssh_constrained_generation_publishes_its_generations_tls_suites() {
    let emulator = Emulator::new();

    // The non-FIPS generation these derive from, read off the wire rather than copied
    // in, so this row cannot drift from the catalog it compares against.
    let baseline = listed(
        &describe(&emulator, "TransferSecurityPolicy-2025-03").await,
        "TlsCiphers",
    );
    assert!(
        !baseline.is_empty(),
        "expected the baseline generation to publish TLS ciphers"
    );

    for name in [
        "TransferSecurityPolicy-PQ-SSH-Experimental-2023-04",
        "TransferSecurityPolicy-PQ-SSH-FIPS-Experimental-2023-04",
        "TransferSecurityPolicy-SshAuditCompliant-2025-02",
        "TransferSecurityPolicy-AS2Restricted-2025-07",
    ] {
        let reported = listed(&describe(&emulator, name).await, "TlsCiphers");
        assert_eq!(
            reported, baseline,
            "case {name:?}: expected the generation's published TLS suites \
             {baseline:?}, got {reported:?}"
        );
    }

    // The 2018-11 generation is the counter-row: the one generation whose published
    // list is not the baseline extends it with the static-RSA suites rather than
    // dropping any of it.
    let legacy = listed(
        &describe(&emulator, "TransferSecurityPolicy-2018-11").await,
        "TlsCiphers",
    );
    assert!(
        legacy.len() > baseline.len() && legacy.starts_with(&baseline),
        "case \"2018-11\": expected the baseline suites and more, got {legacy:?}"
    );
    assert!(
        legacy[baseline.len()..]
            .iter()
            .all(|suite| suite.starts_with("TLS_RSA_")),
        "case \"2018-11\": expected only static-RSA suites past the baseline, got \
         {legacy:?}"
    );
}
