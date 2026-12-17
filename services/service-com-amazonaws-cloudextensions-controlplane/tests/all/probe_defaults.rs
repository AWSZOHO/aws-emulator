// SPDX-License-Identifier: CC0-1.0

//! The defaults a profile entry runs under: what it INHERITS from its profile, and what
//! the service fills in where the profile states nothing.
//!
//! The rules under test:
//!
//! * an entry reports the defaults in force for it — the profile's own value for each
//!   default the profile sets, and the service's default where it sets none, which for an
//!   http interface is the Cloud Extensions Runtime's credentials;
//! * an option the entry sets for an interface overrides the inherited default for that
//!   option without replacing the inherited defaults a read reports;
//! * the base path an interface is served under is the service's to set, the same for every
//!   entry of one extension whatever the entry is called.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, emulator, id_of, PARAMETERS_EXTENSION, SECRETS_EXTENSION,
};

/// One profile's `extensionDefaults`, and the defaults an entry of it reports inheriting.
struct InheritedCase {
    case: &'static str,
    /// The `extensionDefaults` the profile is created with, `Value::Null` for none.
    defaults: Value,
    /// The `inherited` member the entry is expected to report.
    inherited: Value,
    /// The `executionRole` in force for an entry that sets none of its own.
    execution_role: Value,
}

#[tokio::test]
async fn an_entry_inherits_its_profile_defaults_and_the_service_default_for_the_rest() {
    for (row, InheritedCase {
        case,
        defaults,
        inherited,
        execution_role,
    }) in [
        InheritedCase {
            case: "a profile that states no defaults",
            defaults: Value::Null,
            inherited: json!({
                "interfaceDefaults": {
                    "http": { "authentication": { "runtimeCredentials": {} } },
                },
            }),
            execution_role: Value::Null,
        },
        InheritedCase {
            case: "a profile that states an http authentication default",
            defaults: json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
            inherited: json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
            execution_role: Value::Null,
        },
        InheritedCase {
            case: "a profile that states a role only",
            defaults: json!({ "executionRole": "arn:aws:iam::000000000000:role/profile-wide" }),
            inherited: json!({
                "executionRole": "arn:aws:iam::000000000000:role/profile-wide",
                "interfaceDefaults": {
                    "http": { "authentication": { "runtimeCredentials": {} } },
                },
            }),
            execution_role: json!("arn:aws:iam::000000000000:role/profile-wide"),
        },
        InheritedCase {
            case: "a profile that states both",
            defaults: json!({
                "executionRole": "arn:aws:iam::000000000000:role/both",
                "interfaceDefaults": {
                    "http": {
                        "authentication": {
                            "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" },
                        },
                    },
                },
            }),
            inherited: json!({
                "executionRole": "arn:aws:iam::000000000000:role/both",
                "interfaceDefaults": {
                    "http": {
                        "authentication": {
                            "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" },
                        },
                    },
                },
            }),
            execution_role: json!("arn:aws:iam::000000000000:role/both"),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("inherit-case-{row:02}");
        let mut request = json!({ "name": profile });
        if !defaults.is_null() {
            request["extensionDefaults"] = defaults;
        }
        let (status, created) = call(&router, "POST", "/profiles", Some(&request)).await;
        assert_eq!(status, 201, "case {case:?}: create profile, got {created}");

        let (status, entry) = create_entry(&router, &profile, PARAMETERS_EXTENSION, json!({})).await;
        assert_eq!(status, 201, "case {case:?}: create entry, got {entry}");
        assert_eq!(
            entry["inherited"], inherited,
            "case {case:?}: the defaults in force, got {entry}"
        );
        assert_eq!(
            entry["executionRole"], execution_role,
            "case {case:?}: the role in force, got {entry}"
        );

        let (_, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(
            read, entry,
            "case {case:?}: a read reports the same defaults"
        );
    }
}

/// One entry's own name, and the base path its extension's interface is served under.
struct BasePathCase {
    case: &'static str,
    extension: &'static str,
    /// The entry's `name`, or `Value::Null` to take the default from the extension's id.
    name: Value,
    /// The interface the extension serves, and the prefix the service serves it under.
    interface: &'static str,
    base_path: &'static str,
}

/// `basePath` is "Set by the service", so it is the extension's own name whatever the entry
/// is called, and an entry's own interface options do not displace it.
#[tokio::test]
async fn the_service_sets_the_base_path_an_interface_is_served_under() {
    for (row, BasePathCase {
        case,
        extension,
        name,
        interface,
        base_path,
    }) in [
        BasePathCase {
            case: "the default entry name",
            extension: PARAMETERS_EXTENSION,
            name: Value::Null,
            interface: "serviceSdk",
            base_path: "parameterstore",
        },
        BasePathCase {
            case: "an entry named by the caller",
            extension: PARAMETERS_EXTENSION,
            name: json!("app-parameters"),
            interface: "serviceSdk",
            base_path: "parameterstore",
        },
        BasePathCase {
            case: "another extension, another prefix",
            extension: SECRETS_EXTENSION,
            name: json!("app-secrets"),
            interface: "httpApi",
            base_path: "secretsmanager",
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let profile = format!("base-path-case-{row:02}");
        let (status, created) = call(
            &router,
            "POST",
            "/profiles",
            Some(&json!({ "name": profile })),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: create profile, got {created}");

        let mut request = json!({
            "interfaces": { interface: { "http": { "authentication": { "none": true } } } },
        });
        if !name.is_null() {
            request["name"] = name;
        }
        let (status, entry) = create_entry(&router, &profile, extension, request).await;
        assert_eq!(status, 201, "case {case:?}: create entry, got {entry}");
        assert_eq!(
            entry["interfaces"][interface]["http"]["basePath"],
            json!(base_path),
            "case {case:?}: got {entry}"
        );
        assert_eq!(
            entry["interfaces"][interface]["http"]["authentication"],
            json!({ "none": true }),
            "case {case:?}: the entry's own option is kept beside it, got {entry}"
        );

        let (_, read) = call(
            &router,
            "GET",
            &format!("/profiles/{profile}/entries/{}", id_of(&entry)),
            None,
        )
        .await;
        assert_eq!(
            read["interfaces"], entry["interfaces"],
            "case {case:?}: a read reports the same interfaces, got {read}"
        );
    }
}
