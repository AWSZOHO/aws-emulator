// SPDX-License-Identifier: CC0-1.0

//! WHAT the asset id of a provided managed login image file names, driven
//! through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`), on the harness
//! [`super::managed_login_branding`] already builds for these operations.
//!
//! The rule the rows assert, one level above the recorded case (a style on the
//! Cognito-provided values whose federated button icons read back under ids that
//! had the display mode appended to them):
//!
//! > "The ID of the asset" (`AssetType.ResourceId`) names the RESOURCE an image
//! > file belongs to and nothing else — for the icon of a federated sign-in
//! > button, the provider whose button it sits on — while which display mode the
//! > file is for is the entry's own `ColorMode` and which format it is published
//! > in is its `Extension`. One provider's icon is therefore ONE addressable
//! > asset served in each display mode, and a file a style supplies under that
//! > id for one display mode replaces that provider's file for that mode alone.
//!
//! `AssetType.ResourceId` is "The ID of the asset", `AssetType.ColorMode` "The
//! display-mode target of the asset: light, dark, or browser-adaptive" and
//! `AssetType.Extension` the file type
//! (`smithy_query(query="shape",shape="AssetType")`), so the display mode is a
//! member of its own rather than part of the id.
//!
//! The rows span what the rule generalises over: every federated provider the
//! pages draw a button for, both display modes an image is served for, both
//! readers of a style (by branding id and by app client), and the file a style
//! supplies of its own — for one provider's icon in one display mode, and for
//! the role no id addresses.
//!
//! Each assertion names the case it is about and reports the value it saw.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::managed_login_branding::{
    asset, client, merged_by_client, merged_by_id, ok, pool, router, BUTTON_ICON_CATEGORY,
    EXTENSIONS,
};

/// The federated providers whose sign-in button the managed login pages draw an
/// icon for: the `IdentityProviderTypeType` values naming a social provider
/// (`smithy_query(query="shape",shape="IdentityProviderTypeType")`, whose other
/// two values — `SAML` and `OIDC` — name a provider an operator installs under a
/// name and an icon of their own). The order is not asserted here: it is the
/// catalogue's, which `managed_login_branding_default_catalogue` holds.
const BUTTON_ICON_PROVIDERS: [&str; 4] =
    ["LoginWithAmazon", "SignInWithApple", "Facebook", "Google"];

/// The display modes an image file is served for: the two
/// `ColorSchemeModeType` values naming a FIXED display mode
/// (`smithy_query(query="shape",shape="ColorSchemeModeType")` — its third value,
/// `DYNAMIC`, is the mode that follows the browser rather than a third image).
const SERVED_MODES: [&str; 2] = ["DARK", "LIGHT"];

/// The file type the provided button icons are published in: the vector format
/// the pages scale for a role whose category names no type of its own
/// (`EXTENSIONS[3]` is `SVG`).
const ICON_EXTENSION: &str = EXTENSIONS[3];

/// Create a pool, an app client and a style, and answer
/// `(user pool id, client id, branding id)`. `assets` is the style's own files,
/// and an EMPTY list asks for the Cognito-provided values instead.
async fn style(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    assets: Vec<Value>,
) -> (String, String, String) {
    let user_pool_id = pool(router, name).await;
    let client_id = client(router, &user_pool_id, name).await;
    let mut request = json!({ "UserPoolId": user_pool_id, "ClientId": client_id });
    if assets.is_empty() {
        request["UseCognitoProvidedValues"] = json!(true);
    } else {
        request["Assets"] = Value::Array(assets);
    }
    let created = ok(router, "CreateManagedLoginBranding", &request).await;
    let branding_id = created["ManagedLoginBranding"]["ManagedLoginBrandingId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a minted ManagedLoginBrandingId, got {created}"))
        .to_string();
    (user_pool_id, client_id, branding_id)
}

/// Every provided button icon of `rendered`, as `(resource id, display mode)`
/// pairs in the order they are served.
fn icon_roles(case: &str, rendered: &Value) -> Vec<(String, String)> {
    rendered["Assets"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a rendered style reports Assets, got {rendered}"))
        .iter()
        .filter(|file| file["Category"] == json!(BUTTON_ICON_CATEGORY))
        .filter_map(|file| {
            let resource_id = file.get("ResourceId").and_then(Value::as_str)?;
            let color_mode = file["ColorMode"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a provided file names its display mode, got {file}")
            });
            Some((resource_id.to_string(), color_mode.to_string()))
        })
        .collect()
}

#[tokio::test]
async fn a_provided_icon_is_addressed_by_its_provider_in_each_display_mode() {
    let router = router();
    let (user_pool_id, client_id, branding_id) =
        style(&router, "provided-icon-ids", Vec::new()).await;

    // Both readers of the style answer the same catalogue, so the rule holds on
    // the path a console reads and on the path an app reads at sign-in.
    for (read_by, rendered) in [
        (
            "DescribeManagedLoginBranding",
            merged_by_id(&router, &user_pool_id, &branding_id).await,
        ),
        (
            "DescribeManagedLoginBrandingByClient",
            merged_by_client(&router, &user_pool_id, &client_id).await,
        ),
    ] {
        let roles = icon_roles(read_by, &rendered);
        // Which display modes each asset id is served in.
        let mut served: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (resource_id, color_mode) in &roles {
            served
                .entry(resource_id.clone())
                .or_default()
                .push(color_mode.clone());
        }

        // One row per federated provider: its icon is addressed by its own name,
        // and by that name in each display mode an image is served for.
        for provider in BUTTON_ICON_PROVIDERS {
            let modes = served.get(provider).cloned().unwrap_or_default();
            let mut expected: Vec<String> = SERVED_MODES.iter().map(|m| m.to_string()).collect();
            let mut found = modes.clone();
            found.sort();
            expected.sort();
            assert_eq!(
                found, expected,
                "case {read_by:?}/{provider:?}: the provider's icon is addressed by its own name \
                 in each served display mode, expected {expected:?}, got {modes:?} in {rendered}"
            );
        }

        // No id names anything but a provider — a display mode appended to the id
        // would be an id no client can address the asset by.
        for (resource_id, color_mode) in &roles {
            assert!(
                BUTTON_ICON_PROVIDERS.contains(&resource_id.as_str()),
                "case {read_by:?}: an asset id names the provider whose button icon it is, got \
                 {resource_id:?} for the {color_mode} file"
            );
        }
        assert_eq!(
            served.len(),
            BUTTON_ICON_PROVIDERS.len(),
            "case {read_by:?}: the provided icons cover every federated provider and no other \
             resource, got {served:?}"
        );
    }
}

#[tokio::test]
async fn a_supplied_icon_replaces_the_role_its_id_and_display_mode_name() {
    let router = router();

    // The rows differ along the role the style's own file fills: one provider's
    // icon in one display mode — every provider, in each mode — and the role of
    // the category that no asset id addresses.
    let mut rows: Vec<(String, Option<&str>, &str)> = Vec::new();
    for provider in BUTTON_ICON_PROVIDERS {
        for color_mode in SERVED_MODES {
            rows.push((
                format!("{provider} in {color_mode}"),
                Some(provider),
                color_mode,
            ));
        }
    }
    rows.push((
        "the icon no asset id addresses".to_string(),
        None,
        SERVED_MODES[0],
    ));

    for (index, (case, own_id, color_mode)) in rows.into_iter().enumerate() {
        let own_bytes = format!("<svg id=\"{index}\"/>").into_bytes();
        let own_file = asset(
            BUTTON_ICON_CATEGORY,
            color_mode,
            ICON_EXTENSION,
            &own_bytes,
            own_id,
        );
        let (user_pool_id, _, branding_id) = style(
            &router,
            &format!("supplied-icon-{index}"),
            vec![own_file.clone()],
        )
        .await;
        let merged = merged_by_id(&router, &user_pool_id, &branding_id).await;

        // The style's own file stands in for the service's file of exactly that
        // role: the same id in the same display mode is held once, and the same
        // id in the OTHER display mode is still the service's own.
        let roles = icon_roles(&case, &merged);
        let filled = roles
            .iter()
            .filter(|(id, mode)| Some(id.as_str()) == own_id && mode == color_mode)
            .count();
        assert_eq!(
            filled,
            usize::from(own_id.is_some()),
            "case {case:?}: the role the own file fills is held once, got {merged}"
        );
        for provider in BUTTON_ICON_PROVIDERS {
            for mode in SERVED_MODES {
                if Some(provider) == own_id && mode == color_mode {
                    continue;
                }
                assert!(
                    roles
                        .iter()
                        .any(|(id, served)| id == provider && served == mode),
                    "case {case:?}: the provided icon of {provider} in {mode} must still stand, \
                     got {roles:?}"
                );
            }
        }
        assert!(
            merged["Assets"]
                .as_array()
                .is_some_and(|files| files.contains(&own_file)),
            "case {case:?}: the merged view must hold the style's own file for the role it \
             filled, got {merged}"
        );
    }
}
