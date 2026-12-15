// SPDX-License-Identifier: CC0-1.0

//! The MODE a domain's data at rest is encrypted in, as every reader of the domain reports it.
//!
//! RULE: a member of an option container that the service itself sets a value for is part of
//! the STORED domain, so every descriptor of that domain reports a value for it — the value
//! the request named, or the service's own one when the request named none.
//! `EncryptionAtRestOptions$EncryptionMode` is such a member for a domain whose data at rest
//! IS encrypted: "valid values are `DISK` and
//! `NATIVE`. `DISK` is the default and uses volume-level encryption … `NATIVE` uses
//! engine-native, index-level encryption and requires encryption at rest to be enabled and
//! OpenSearch version 3.3 or later"
//! (`smithy_query(query="shape",shape="com.amazonaws.opensearch#EncryptionAtRestOptions")`,
//! whose `EncryptionMode` target enumerates exactly those two values), so a domain that
//! switched encryption on without naming a mode reads back the default one — while a domain
//! whose encryption at rest is OFF has no encryption whose mode to report and reads back none,
//! the mode being a property of the encryption rather than of the container.
//!
//! The table spans the containers the class admits: no container at all, a container that
//! names the toggle alone (encryption off and encryption on), and a container that names each
//! of the two modes itself — so the mode the service fills in is told apart from a mode the
//! caller asked for, including the mode that IS the service's default, and from the absence a
//! domain with no encryption reports.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees.
//! The harness is this crate's one test harness ([`super::domain_lifecycle`]); the whole
//! configuration the service provisions a domain with is held against every reader by
//! [`crate::domain_server_defaults`], and this suite is the mode's own table.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator};

/// The mode the service encrypts a domain's data at rest in when the request named none.
const SERVICE_DEFAULT_MODE: &str = "DISK";

/// The other mode a caller can ask for, and the oldest OpenSearch release that offers it
/// (`EncryptionAtRestOptions$EncryptionMode`: "requires … OpenSearch version 3.3 or later").
const NATIVE_MODE: &str = "NATIVE";
const NATIVE_MODE_ENGINE_VERSION: &str = "OpenSearch_3.3";

/// One container to round-trip: the case it stands for, the domain it is configured on, the
/// `EncryptionAtRestOptions` the create carries (`None` for a create that carries none), the
/// engine release the domain runs, and the mode every reader has to report (`None` where the
/// domain's data at rest is not encrypted, so there is no mode to report).
struct Row {
    case: &'static str,
    domain: &'static str,
    options: Option<Value>,
    engine_version: Option<&'static str>,
    reported_mode: Option<&'static str>,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no EncryptionAtRestOptions at all",
            domain: "mode-absent",
            options: None,
            engine_version: None,
            reported_mode: None,
        },
        Row {
            case: "the container with encryption switched off",
            domain: "mode-off",
            options: Some(json!({ "Enabled": false })),
            engine_version: None,
            reported_mode: None,
        },
        Row {
            case: "the container with encryption switched on and no mode named",
            domain: "mode-on",
            options: Some(json!({ "Enabled": true })),
            engine_version: None,
            reported_mode: Some(SERVICE_DEFAULT_MODE),
        },
        Row {
            case: "a container naming the mode the service would have filled in",
            domain: "mode-disk",
            options: Some(json!({ "Enabled": true, "EncryptionMode": SERVICE_DEFAULT_MODE })),
            engine_version: None,
            reported_mode: Some(SERVICE_DEFAULT_MODE),
        },
        Row {
            case: "a container naming engine-native encryption on a release that offers it",
            domain: "mode-native",
            options: Some(json!({ "Enabled": true, "EncryptionMode": NATIVE_MODE })),
            engine_version: Some(NATIVE_MODE_ENGINE_VERSION),
            reported_mode: Some(NATIVE_MODE),
        },
    ]
}

/// A `CreateDomain` body for `row`.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(options) = row.options.as_ref() {
        body["EncryptionAtRestOptions"] = options.clone();
    }
    if let Some(version) = row.engine_version {
        body["EngineVersion"] = json!(version);
    }
    body
}

/// RULE (the create half): the mode a create asked for, or the service's own when it asked
/// for none and switched encryption on, is what `CreateDomain`, `DescribeDomain` and
/// `DescribeDomainConfig` each report — and none of them reports a mode for a domain whose
/// data at rest is not encrypted.
#[tokio::test]
async fn every_reader_reports_the_encryption_mode_the_domain_holds() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let created = emulator.create(create_body(&row)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateDomain, got {} with {:?}",
            created.status, created.body
        );
        let described = emulator.describe(row.domain).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeDomain, got {} with {:?}",
            described.status, described.body
        );
        let config = emulator.describe_config(row.domain).await;
        assert_eq!(
            config.status, 200,
            "case {case:?}: expected 200 from DescribeDomainConfig, got {} with {:?}",
            config.status, config.body
        );

        for (reader, container) in [
            (
                "CreateDomain",
                created.body["DomainStatus"]["EncryptionAtRestOptions"].clone(),
            ),
            (
                "DescribeDomain",
                described.body["DomainStatus"]["EncryptionAtRestOptions"].clone(),
            ),
            (
                "DescribeDomainConfig",
                config.body["DomainConfig"]["EncryptionAtRestOptions"]["Options"].clone(),
            ),
        ] {
            let reported = container["EncryptionMode"].as_str();
            assert_eq!(
                reported, row.reported_mode,
                "case {case:?} ({reader}): expected the mode the domain's data at rest is \
                 encrypted in ({:?}), got {reported:?} in {container:?}",
                row.reported_mode
            );
            // The toggle the request named stands as it came, so the mode is reported beside
            // the encryption it describes rather than in place of it.
            let asked = row
                .options
                .as_ref()
                .and_then(|options| options["Enabled"].as_bool())
                .unwrap_or(false);
            assert_eq!(
                container["Enabled"].as_bool(),
                Some(asked),
                "case {case:?} ({reader}): expected the encryption the request asked for \
                 ({asked}), got {container:?}"
            );
        }
    }
}

/// RULE (the update half): an `UpdateDomainConfig` that names the container replaces the
/// stored one, and an update that switches encryption at rest OFF leaves the domain reporting
/// no mode — the mode describes encryption that is in force.
#[tokio::test]
async fn an_update_that_switches_encryption_off_leaves_the_domain_reporting_no_mode() {
    let emulator = Emulator::new();
    let name = "mode-updated";

    let created = emulator
        .create(json!({
            "DomainName": name,
            "EncryptionAtRestOptions": { "Enabled": true, "EncryptionMode": SERVICE_DEFAULT_MODE },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case the domain under update: expected 200 from CreateDomain, got {} with {:?}",
        created.status, created.body
    );
    // The service applies one change of a domain at a time, so the update starts from a
    // settled domain — the condition a client polls for, never a fixed wait.
    settled_domain(&emulator, name).await;

    let updated = emulator
        .update_config(name, json!({ "EncryptionAtRestOptions": { "Enabled": false } }))
        .await;
    assert_eq!(
        updated.status, 200,
        "case an update that names no mode: expected 200 from UpdateDomainConfig, got {} with \
         {:?}",
        updated.status, updated.body
    );
    let described = emulator.describe(name).await;
    let config = emulator.describe_config(name).await;

    for (reader, container) in [
        (
            "UpdateDomainConfig",
            updated.body["DomainConfig"]["EncryptionAtRestOptions"]["Options"].clone(),
        ),
        (
            "DescribeDomain",
            described.body["DomainStatus"]["EncryptionAtRestOptions"].clone(),
        ),
        (
            "DescribeDomainConfig",
            config.body["DomainConfig"]["EncryptionAtRestOptions"]["Options"].clone(),
        ),
    ] {
        assert_eq!(
            container["EncryptionMode"].as_str(),
            None,
            "case an update that switches encryption off ({reader}): expected no mode, got \
             {container:?}"
        );
    }
}
