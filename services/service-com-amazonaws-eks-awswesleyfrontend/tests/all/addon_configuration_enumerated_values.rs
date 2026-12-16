// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for a configuration key whose published schema ENUMERATES the
//! values it takes, driven over the wire through the same `MultiServiceRouter` the
//! production binary mounts.
//!
//! RULE: "the values that you provide are validated against the schema returned by
//! DescribeAddonConfiguration" (`CreateAddon$configurationValues`), so a key that
//! document declares an `enum` for takes one of those values and nothing else — and
//! the refusal a value outside it earns names THAT violation, the key's JSON path and
//! the values it does take, rather than the violation of a key the document does not
//! declare at all. The two tell a client opposite things ("this setting exists but
//! that value is not allowed" against "this setting does not exist for this add-on"),
//! so the one it is told has to be the one that happened.
//!
//! Each suite asserts the rule over a TABLE whose rows differ along what it
//! generalises over: which value of the enumeration a document sets, how a value
//! misses it (an unknown word, a declared value in the wrong case, one with padding,
//! the empty string), which format the document is written in (JSON and YAML), which
//! call carries it (`CreateAddon` and `UpdateAddon`), and an add-on whose document
//! does NOT declare the key. The permitted values are read out of the published
//! document itself, so the rows follow the schema this service publishes rather than
//! a list pasted here.
//!
//! The wire harness is the crate's one copy in `tests/all/wire.rs`; the add-on calls
//! and the catalog reads are the helpers the add-on suites beside this one expose.

use service_com_amazonaws_eks_awswesleyfrontend::state::ADDON_STATUSES_AN_UPDATE_STARTS_FROM;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_catalog_publication::{configuration_schema, schema_root};
use crate::addon_lifecycle::{
    catalog_builds, create_addon, default_cluster_version, describe_addon,
};
use crate::wire::{call, emulator, encode_label, error_code, read_until, Answer};

const REGION: &str = "us-west-2";

/// The add-on whose published document enumerates a key's values, and the key it
/// enumerates: `kube-proxy`'s proxy `mode`.
const ENUMERATED_ADDON: &str = "kube-proxy";
const ENUMERATED_KEY: &str = "mode";

/// An add-on whose published document declares NO `mode` key, for the other half of
/// the rule: a key the document does not declare is still the undeclared-key
/// violation. Asserted against the document itself rather than assumed.
const ADDON_WITHOUT_THE_KEY: &str = "metrics-server";

/// The sentence Amazon EKS refuses a `configurationValues` document that does not
/// satisfy the published schema with, written out here as a client reads it:
/// `format` is the format the document was read as, and `violation` is what the
/// validator says is wrong.
fn violation_message(format: &str, violation: &str) -> String {
    format!(
        "ConfigurationValue provided in request is not supported: {format} schema validation \
         failed with error: [{violation}]"
    )
}

fn cluster_request(name: &str, kubernetes_version: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "version": kubernetes_version,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
    })
}

/// One cluster, polled until it reports `ACTIVE` so the add-on calls below are past
/// the cluster layer.
async fn active_cluster(router: &MultiServiceRouter, name: &str, kubernetes_version: &str) {
    let created = call(
        router,
        REGION,
        "POST",
        "/clusters",
        &cluster_request(name, kubernetes_version).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup CreateCluster {name:?}: got {created:?}"
    );
    let path = format!("/clusters/{}", encode_label(name));
    read_until(
        name,
        "the cluster reports ACTIVE",
        || call(router, REGION, "GET", &path, ""),
        |answer| answer.cluster()["status"].as_str() == Some("ACTIVE"),
    )
    .await;
}

async fn update_addon(
    router: &MultiServiceRouter,
    cluster: &str,
    addon: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/addons/{}/update",
            encode_label(cluster),
            encode_label(addon)
        ),
        &body.to_string(),
    )
    .await
}

/// Wait until the add-on has SETTLED, so the next `UpdateAddon` is not refused for an
/// update already running: the wait looks again rather than waiting out a span.
async fn settled_addon(router: &MultiServiceRouter, cluster: &str, addon: &str) -> Answer {
    read_until(
        addon,
        "the add-on has settled",
        || describe_addon(router, cluster, addon),
        |answer| {
            answer.addon()["status"]
                .as_str()
                .is_some_and(|status| ADDON_STATUSES_AN_UPDATE_STARTS_FROM.contains(&status))
        },
    )
    .await
}

/// The values the published document for `(addon, build)` enumerates for its
/// `property`, in the order it declares them — the service's own published schema,
/// which is what a client validates its document against.
async fn enumerated_values(
    router: &MultiServiceRouter,
    addon_name: &str,
    addon_version: &str,
    property: &str,
) -> Vec<String> {
    let schema = configuration_schema(router, addon_name, addon_version).await;
    schema_root(&schema)["properties"][property]["enum"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "({addon_name}, {addon_version}): the published document must enumerate \
                 {property}, got {:?}",
                schema_root(&schema)["properties"][property]
            )
        })
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("an enumerated value is a string, got {value:?}"))
                .to_owned()
        })
        .collect()
}

/// Every build the catalog publishes of `addon_name` for one cluster version,
/// newest first.
async fn published_builds(
    router: &MultiServiceRouter,
    addon_name: &str,
    kubernetes_version: &str,
) -> Vec<String> {
    catalog_builds(router, addon_name, kubernetes_version)
        .await
        .iter()
        .filter_map(|build| build["addonVersion"].as_str().map(str::to_owned))
        .collect()
}

// ---------------------------------------------------------------------------
// RULE, the publication half: every build's document declares the key with the
// values it takes, so a client reading the schema learns the enumeration.
// ---------------------------------------------------------------------------

/// The table is every build the catalog publishes of the add-on for the default
/// cluster version — not only the one a recorded request named.
#[tokio::test]
async fn the_published_document_enumerates_the_values_the_key_takes() {
    let router = emulator();
    let kubernetes_version = default_cluster_version(&router).await;
    let builds = published_builds(&router, ENUMERATED_ADDON, &kubernetes_version).await;
    assert!(
        !builds.is_empty(),
        "setup: the catalog must publish a build of {ENUMERATED_ADDON} for \
         {kubernetes_version}"
    );

    for build in &builds {
        let values = enumerated_values(&router, ENUMERATED_ADDON, build, ENUMERATED_KEY).await;
        assert!(
            !values.is_empty(),
            "case {build}: the enumeration must name the values the key takes, got {values:?}"
        );
        let schema = configuration_schema(&router, ENUMERATED_ADDON, build).await;
        assert_eq!(
            schema_root(&schema)["properties"][ENUMERATED_KEY]["type"].as_str(),
            Some("string"),
            "case {build}: the enumerated key is declared with its JSON type too, got {:?}",
            schema_root(&schema)["properties"][ENUMERATED_KEY]
        );
    }

    // The other half of the rule's reach: an add-on whose document declares no such
    // key, which is what makes a document that sets it an UNDECLARED key rather than
    // a value outside an enumeration.
    let other_builds = published_builds(&router, ADDON_WITHOUT_THE_KEY, &kubernetes_version).await;
    for build in &other_builds {
        let schema = configuration_schema(&router, ADDON_WITHOUT_THE_KEY, build).await;
        assert!(
            schema_root(&schema)["properties"][ENUMERATED_KEY].is_null(),
            "case {ADDON_WITHOUT_THE_KEY}/{build}: this add-on's document must not declare \
             {ENUMERATED_KEY}, got {:?}",
            schema_root(&schema)["properties"][ENUMERATED_KEY]
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: a document setting the key to a value the enumeration names satisfies the
// schema, on the install and on the update, and the value is what the add-on then
// reports.
// ---------------------------------------------------------------------------

/// The table is every value the published enumeration names: the install takes the
/// first, and the update moves the add-on through each of the rest.
#[tokio::test]
async fn every_value_the_enumeration_names_is_accepted() {
    let router = emulator();
    let kubernetes_version = default_cluster_version(&router).await;
    let build = published_builds(&router, ENUMERATED_ADDON, &kubernetes_version)
        .await
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("setup: expected a published build of {ENUMERATED_ADDON}"));
    let values = enumerated_values(&router, ENUMERATED_ADDON, &build, ENUMERATED_KEY).await;
    assert!(
        values.len() > 1,
        "setup: the enumeration must span more than one value, got {values:?}"
    );

    let cluster = "enumerated-values";
    active_cluster(&router, cluster, &kubernetes_version).await;

    let mut values = values.into_iter();
    let installed = values.next().expect("a first enumerated value");
    let document = serde_json::json!({ ENUMERATED_KEY: installed }).to_string();
    let created = create_addon(
        &router,
        cluster,
        &serde_json::json!({
            "addonName": ENUMERATED_ADDON,
            "addonVersion": build,
            "configurationValues": document,
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {installed:?}: an enumerated value must be accepted, got {created:?}"
    );
    assert_eq!(
        created.addon()["configurationValues"].as_str(),
        Some(document.as_str()),
        "case {installed:?}: the install reports the document it was given, got {created:?}"
    );
    let described = settled_addon(&router, cluster, ENUMERATED_ADDON).await;
    assert_eq!(
        described.addon()["configurationValues"].as_str(),
        Some(document.as_str()),
        "case {installed:?}: the installed add-on reads back with that document, got \
         {described:?}"
    );

    for value in values {
        let document = serde_json::json!({ ENUMERATED_KEY: value }).to_string();
        let updated = update_addon(
            &router,
            cluster,
            ENUMERATED_ADDON,
            &serde_json::json!({ "configurationValues": document }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {value:?}: an enumerated value must be accepted on the update, got \
             {updated:?}"
        );
        let settled = settled_addon(&router, cluster, ENUMERATED_ADDON).await;
        assert_eq!(
            settled.addon()["configurationValues"].as_str(),
            Some(document.as_str()),
            "case {value:?}: the updated add-on reads back with that document, got {settled:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: a value the enumeration does not name is refused 400
// `InvalidParameterException`, in the sentence that reports an ENUMERATION
// violation at the key's own path and lists the values it takes.
// ---------------------------------------------------------------------------

/// The table crosses how the value misses the enumeration (an unknown word, a
/// declared value in the wrong case, one with padding, the empty string, a declared
/// value with a suffix) with the two calls that carry a document and both formats a
/// document is written in.
#[tokio::test]
async fn a_value_outside_the_enumeration_is_refused_as_an_enumeration_violation() {
    let router = emulator();
    let kubernetes_version = default_cluster_version(&router).await;
    let build = published_builds(&router, ENUMERATED_ADDON, &kubernetes_version)
        .await
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("setup: expected a published build of {ENUMERATED_ADDON}"));
    let values = enumerated_values(&router, ENUMERATED_ADDON, &build, ENUMERATED_KEY).await;
    let permitted = values.join(", ");
    let expected_violation =
        format!("$.{ENUMERATED_KEY}: does not have a value in the enumeration [{permitted}]");

    let declared = values.first().cloned().expect("an enumerated value");
    let rejected: Vec<(String, String)> = vec![
        ("a word the enumeration does not name".to_string(), "banana".to_string()),
        (
            "an enumerated value in the wrong case".to_string(),
            declared.to_uppercase(),
        ),
        (
            "an enumerated value with padding".to_string(),
            format!(" {declared}"),
        ),
        (
            "an enumerated value with a suffix".to_string(),
            format!("{declared}-mode"),
        ),
        ("the empty string".to_string(), String::new()),
    ];

    // The cluster the refusals are sent to, carrying one installed add-on so the
    // update path reaches the document too, and a SECOND cluster that holds none of
    // the add-on, so every refused install is judged on a cluster the add-on could
    // have been installed on. A refused install stores nothing, so one such cluster
    // serves every row.
    let cluster = "outside-the-enumeration";
    active_cluster(&router, cluster, &kubernetes_version).await;
    let install_cluster = "install-outside-the-enumeration";
    active_cluster(&router, install_cluster, &kubernetes_version).await;
    let created = create_addon(
        &router,
        cluster,
        &serde_json::json!({
            "addonName": ENUMERATED_ADDON,
            "addonVersion": build,
            "configurationValues":
                serde_json::json!({ ENUMERATED_KEY: declared }).to_string(),
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: installing {ENUMERATED_ADDON} must succeed, got {created:?}"
    );
    settled_addon(&router, cluster, ENUMERATED_ADDON).await;
    let installed_document = created.addon()["configurationValues"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    for (case, value) in &rejected {
        // The same document in both formats a `configurationValues` is written in,
        // each refused in the sentence that names the format it was read as.
        let documents: Vec<(&str, String)> = vec![
            (
                "Json",
                serde_json::json!({ ENUMERATED_KEY: value }).to_string(),
            ),
            ("Yaml", format!("{ENUMERATED_KEY}: \"{value}\"\n")),
        ];
        for (format, document) in &documents {
            let expected = violation_message(format, &expected_violation);

            // The install of the add-on onto a cluster that holds none of it.
            let refused = create_addon(
                &router,
                install_cluster,
                &serde_json::json!({
                    "addonName": ENUMERATED_ADDON,
                    "addonVersion": build,
                    "configurationValues": document,
                }),
            )
            .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} as {format} on CreateAddon: expected 400, got {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "InvalidParameterException",
                "case {case:?} as {format} on CreateAddon: expected InvalidParameterException, \
                 got {refused:?}"
            );
            assert_eq!(
                refused.message(),
                expected,
                "case {case:?} as {format} on CreateAddon: expected the enumeration violation, \
                 got {refused:?}"
            );
            let described = describe_addon(&router, install_cluster, ENUMERATED_ADDON).await;
            assert_eq!(
                described.status, 404,
                "case {case:?} as {format}: a refused install stores nothing, got {described:?}"
            );

            // And the update of the add-on that is already installed.
            let refused = update_addon(
                &router,
                cluster,
                ENUMERATED_ADDON,
                &serde_json::json!({ "configurationValues": document }),
            )
            .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} as {format} on UpdateAddon: expected 400, got {refused:?}"
            );
            assert_eq!(
                refused.message(),
                expected,
                "case {case:?} as {format} on UpdateAddon: expected the enumeration violation, \
                 got {refused:?}"
            );
            let described = describe_addon(&router, cluster, ENUMERATED_ADDON).await;
            assert_eq!(
                described.addon()["configurationValues"].as_str(),
                Some(installed_document.as_str()),
                "case {case:?} as {format}: a refused update changes nothing, got {described:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE, the other side: a key the published document does NOT declare is refused
// as an undeclared key, which is a different statement from a value outside an
// enumeration — so a client is told which of the two happened.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_key_the_document_does_not_declare_is_refused_as_an_undeclared_key() {
    let router = emulator();
    let kubernetes_version = default_cluster_version(&router).await;
    let build = published_builds(&router, ADDON_WITHOUT_THE_KEY, &kubernetes_version)
        .await
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("setup: expected a published build of {ADDON_WITHOUT_THE_KEY}"));

    let cluster = "undeclared-key";
    active_cluster(&router, cluster, &kubernetes_version).await;

    // The rows: the enumerated add-on's key on an add-on whose document does not
    // declare it, and a key no add-on's document declares — both refused the same
    // way, naming the key that is not there.
    for key in [ENUMERATED_KEY, "notAKeyAnyChartTakes"] {
        let document = serde_json::json!({ key: "iptables" }).to_string();
        let refused = create_addon(
            &router,
            cluster,
            &serde_json::json!({
                "addonName": ADDON_WITHOUT_THE_KEY,
                "addonVersion": build,
                "configurationValues": document,
            }),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {key:?}: expected 400, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            violation_message(
                "Json",
                &format!(
                    "$.{key}: is not defined in the schema and the schema does not allow \
                     additional properties"
                )
            ),
            "case {key:?}: expected the undeclared-key violation, got {refused:?}"
        );
    }
}
