// SPDX-License-Identifier: CC0-1.0

//! The KMS key a vault create may be given, driven as real HTTP against Backup
//! AND KMS mounted on one engine.
//!
//! The rule under test: a backup vault is encrypted by asking its KMS key for a
//! data key, so a create that NAMES a key is served only when KMS reports that
//! key as a symmetric encryption key (`KeySpec` `SYMMETRIC_DEFAULT`) in a key
//! state that admits cryptographic use. A create naming any other key is refused
//! with the modelled 400 `InvalidParameterValueException`
//! (`smithy_query(query="operation",operation="CreateBackupVault")`) stating what
//! is wrong with the key — the key spec KMS reports for a key of a kind no data
//! key is generated under, and the key's ARN with its state as prose for a key
//! whose state performs nothing — and nothing is written: the name the refused
//! create used names no vault afterwards.
//!
//! The rows differ in the KIND of key (the asymmetric specs, a MAC spec, the
//! symmetric encryption one) and in the STATE the key is in (enabled, disabled,
//! pending deletion), because those are the two facts the rule generalises over;
//! the key ARN a state refusal names is read off KMS's own answer rather than
//! written here, since it is one run's generated key id. The second test carries
//! the same two refusals to the OTHER vault creates, which take the same member.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::vault_and_backup_job::{call_in_region, error_code, string_at, ACCOUNT, REGION};
use super::vault_default_key_in_kms::{kms, member, router_with_kms};

/// The error shape every refusal of a vault's key falls under, and the status it
/// carries (`InvalidParameterValueException`, `httpError` 400).
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";
const INVALID_PARAMETER_VALUE_STATUS: u16 = 400;

/// What a read of a vault this account does not hold in the Region answers: this
/// service decides a vault-scoped read's ACCESS before existence, so a name that
/// names no vault is refused 403 `AccessDeniedException` with that class's fixed
/// sentence rather than reported as missing (`tests/all/vault_read_visibility.rs`
/// pins that decision). It is what proves a refused create wrote nothing.
const ACCESS_DENIED_STATUS: u16 = 403;
const ACCESS_DENIED: &str = "AccessDeniedException";

/// What every refusal of a vault's key opens with — fixed text for the class.
const INVALID_KEY_PREFIX: &str = "Invalid Key provided by the user. ";

/// The one key spec a vault can be encrypted under, named in the refusal of every
/// other spec (the KMS model's `KeySpec` enum).
const SYMMETRIC_DEFAULT: &str = "SYMMETRIC_DEFAULT";

/// What a case expects of the create it drives.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The create is served and the vault reports the key it was given.
    Served,
    /// Refused for the KIND of key, naming the key spec KMS reports.
    UnsupportedSpec(&'static str),
    /// Refused for the key's STATE, naming the key's ARN and that state as prose.
    UnusableState(&'static str),
}

impl Expected {
    /// The sentence this expectation calls for, for the key KMS holds under
    /// `key_arn` — `None` for a create that is served.
    fn message(self, key_arn: &str) -> Option<String> {
        match self {
            Self::Served => None,
            Self::UnsupportedSpec(spec) => Some(format!(
                "{INVALID_KEY_PREFIX}CustomerMasterKeySpec of type {spec} is not supported. \
                 Please use type of {SYMMETRIC_DEFAULT}."
            )),
            Self::UnusableState(prose) => {
                Some(format!("{INVALID_KEY_PREFIX}{key_arn} is {prose}."))
            }
        }
    }
}

/// One key the account holds, as the case that uses it describes it.
#[derive(Debug, Clone)]
struct KeyCase {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The `kms:CreateKey` body that mints the key.
    created_with: Value,
    /// A `kms:<operation>` call made on the key afterwards, which is what puts it
    /// in a state other than `Enabled` (`DisableKey`, `ScheduleKeyDeletion`).
    then: Option<(&'static str, Value)>,
    /// What a vault create naming that key must answer.
    expected: Expected,
}

/// Mint the key a case describes and answer its ARN, as KMS reports it.
async fn given_key(router: &MultiServiceRouter, key: &KeyCase) -> String {
    let (status, created) = kms(router, REGION, "CreateKey", &key.created_with).await;
    assert_eq!(
        status, 200,
        "case {:?}: setup: kms:CreateKey({}) expected 200, got {status} {created:?}",
        key.case, key.created_with
    );
    let arn = member(&created["KeyMetadata"], "Arn");
    if let Some((operation, extra)) = key.then.clone() {
        let mut body = extra;
        body["KeyId"] = json!(arn);
        let (status, answered) = kms(router, REGION, operation, &body).await;
        assert_eq!(
            status, 200,
            "case {:?}: setup: kms:{operation}({arn}) expected 200, got {status} {answered:?}",
            key.case
        );
    }
    arn
}

/// `PUT` one vault create at `path` naming `key`, answered as its status, the
/// error shape it names and its body.
async fn create_vault_with_key(
    router: &MultiServiceRouter,
    path: &str,
    name: &str,
    key: &str,
    extra: &Value,
) -> (u16, String, Value) {
    let mut body = extra.clone();
    body["EncryptionKeyArn"] = json!(key);
    let (status, _errortype, answered) = super::vault_and_backup_job::call_reported_in_region(
        router,
        REGION,
        "PUT",
        &format!("{path}/{name}"),
        Some(&body.to_string()),
    )
    .await;
    let code = error_code(&answered);
    let shape = code.rsplit(['#', ':']).next().unwrap_or(&code).to_string();
    (status, shape, answered)
}

/// Assert the account holds NO vault named `name`: the read of it is refused and
/// the account's page of vaults does not carry it.
async fn assert_no_vault(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, described) =
        call_in_region(router, REGION, "GET", &format!("/backup-vaults/{name}"), None).await;
    let code = error_code(&described);
    let shape = code.rsplit(['#', ':']).next().unwrap_or(&code).to_string();
    assert_eq!(
        (status, shape.as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}: expected DescribeBackupVault({name}) to answer for no such vault, got \
         {status} {described:?}"
    );

    let (status, listed) = call_in_region(router, REGION, "GET", "/backup-vaults", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListBackupVaults expected 200, got {status} {listed:?}"
    );
    let names: Vec<String> = listed["BackupVaultList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| string_at(entry, "BackupVaultName"))
        .collect();
    assert!(
        !names.contains(&name.to_string()),
        "case {case:?}: expected ListBackupVaults to show no vault named {name}, got {names:?}"
    );
}

/// The keys a create may and may not be given: one row per kind of key and per
/// state a key can be in.
///
/// The specs are the KMS model's own `KeySpec` values
/// (`smithy_query(query="shape",shape="KeySpec")` of that service's model) — an
/// RSA and an elliptic-curve key pair, a MAC key, which is symmetric but
/// encrypts nothing, and the one symmetric encryption spec — and the states are
/// reached through the KMS calls that put a key in them.
fn key_cases() -> Vec<KeyCase> {
    vec![
        KeyCase {
            case: "a symmetric encryption key",
            created_with: json!({}),
            then: None,
            expected: Expected::Served,
        },
        KeyCase {
            case: "an RSA key pair for encryption",
            created_with: json!({"KeySpec": "RSA_2048", "KeyUsage": "ENCRYPT_DECRYPT"}),
            then: None,
            expected: Expected::UnsupportedSpec("RSA_2048"),
        },
        KeyCase {
            case: "a larger RSA key pair",
            created_with: json!({"KeySpec": "RSA_4096", "KeyUsage": "ENCRYPT_DECRYPT"}),
            then: None,
            expected: Expected::UnsupportedSpec("RSA_4096"),
        },
        KeyCase {
            case: "an elliptic-curve key pair",
            created_with: json!({"KeySpec": "ECC_NIST_P384", "KeyUsage": "SIGN_VERIFY"}),
            then: None,
            expected: Expected::UnsupportedSpec("ECC_NIST_P384"),
        },
        KeyCase {
            case: "a MAC key",
            created_with: json!({"KeySpec": "HMAC_384", "KeyUsage": "GENERATE_VERIFY_MAC"}),
            then: None,
            expected: Expected::UnsupportedSpec("HMAC_384"),
        },
        KeyCase {
            case: "a disabled symmetric key",
            created_with: json!({}),
            then: Some(("DisableKey", json!({}))),
            expected: Expected::UnusableState("disabled"),
        },
        KeyCase {
            case: "a symmetric key whose deletion is scheduled",
            created_with: json!({}),
            then: Some(("ScheduleKeyDeletion", json!({"PendingWindowInDays": 7}))),
            expected: Expected::UnusableState("pending deletion"),
        },
    ]
}

/// `CreateBackupVault` serves only a key KMS reports as a usable symmetric
/// encryption key, and writes nothing for any other key.
#[tokio::test]
async fn create_backup_vault_only_accepts_a_usable_symmetric_key() {
    let router = router_with_kms();

    for (index, key) in key_cases().into_iter().enumerate() {
        let key_arn = given_key(&router, &key).await;
        let name = format!("vault-{index}");
        let (status, shape, answered) =
            create_vault_with_key(&router, "/backup-vaults", &name, &key_arn, &json!({})).await;

        match key.expected.message(&key_arn) {
            Some(message) => {
                assert_eq!(
                    (status, shape.as_str(), string_at(&answered, "Message")),
                    (
                        INVALID_PARAMETER_VALUE_STATUS,
                        INVALID_PARAMETER_VALUE,
                        message.clone()
                    ),
                    "case {:?}: expected {INVALID_PARAMETER_VALUE_STATUS} \
                     {INVALID_PARAMETER_VALUE} {message:?}, got {status} {answered:?}",
                    key.case
                );
                assert_no_vault(&router, key.case, &name).await;
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected the create to be served, got {status} {answered:?}",
                    key.case
                );
                // Read back through `DescribeBackupVault`: the vault the create
                // made is encrypted under the very key it was given.
                let (status, described) = call_in_region(
                    &router,
                    REGION,
                    "GET",
                    &format!("/backup-vaults/{name}"),
                    None,
                )
                .await;
                assert_eq!(
                    (status, string_at(&described, "EncryptionKeyArn")),
                    (200, key_arn.clone()),
                    "case {:?}: expected the vault to report the key it was created with, got \
                     {status} {described:?}",
                    key.case
                );
            }
        }
    }
}

/// The same rule holds for the other vault creates that take an
/// `EncryptionKeyArn`: the member is the same member, so the keys it admits are
/// the same keys.
#[tokio::test]
async fn every_vault_create_refuses_a_key_no_vault_can_use() {
    let router = router_with_kms();

    // (case, the path the vault is created under, the create's other required
    // members — `MinRetentionDays`/`MaxRetentionDays` for a logically air-gapped
    // vault, `ApplianceArn` for a local one)
    let creates = [
        (
            "a logically air-gapped vault",
            "/logically-air-gapped-backup-vaults",
            json!({"MinRetentionDays": 7, "MaxRetentionDays": 365}),
        ),
        (
            "a local vault",
            "/local-backup-vaults",
            json!({
                "ApplianceArn":
                    format!("arn:aws:backup-gateway:{REGION}:{ACCOUNT}:appliance/one")
            }),
        ),
    ];

    for (index, key) in key_cases().into_iter().enumerate() {
        let key_arn = given_key(&router, &key).await;
        for (vault_kind, path, extra) in &creates {
            let case = format!("{} created on {}", vault_kind, key.case);
            let name = format!("vault-{index}-{}", path.len());
            let (status, shape, answered) =
                create_vault_with_key(&router, path, &name, &key_arn, extra).await;
            match key.expected.message(&key_arn) {
                Some(message) => {
                    assert_eq!(
                        (status, shape.as_str(), string_at(&answered, "Message")),
                        (
                            INVALID_PARAMETER_VALUE_STATUS,
                            INVALID_PARAMETER_VALUE,
                            message.clone()
                        ),
                        "case {case:?}: expected {INVALID_PARAMETER_VALUE_STATUS} \
                         {INVALID_PARAMETER_VALUE} {message:?}, got {status} {answered:?}"
                    );
                    assert_no_vault(&router, &case, &name).await;
                }
                None => assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be served, got {status} {answered:?}"
                ),
            }
        }
    }
}
