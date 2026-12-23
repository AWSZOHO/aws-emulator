// SPDX-License-Identifier: CC0-1.0

//! The COMPLETENESS of the branding style Amazon Cognito provides for a style
//! created with `UseCognitoProvidedValues`, driven through the router exactly as
//! an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`), on the harness
//! [`super::managed_login_branding`] already builds for these operations.
//!
//! The rule under test: the style the service provides is COMPLETE and
//! internally consistent on every path that renders it —
//!
//! * its `Assets` hold one file for every role the managed login pages draw:
//!   each `AssetCategoryType` category in each display mode an image is served
//!   for, and, because `IDP_BUTTON_ICON` is the one category of the icon a
//!   federated sign-in button wears, one icon per federated provider the pages
//!   can offer a button for, addressed by "the ID of the asset"
//!   (`AssetType.ResourceId`), which names that provider, in each display mode an
//!   image is served for;
//! * its `Settings` define an option for BOTH display modes wherever they define
//!   it for one, so a client that reads an option for `darkMode` finds the same
//!   option under `lightMode`;
//! * both readers of a style — by branding id and by app client — render that
//!   same style, a read never changes it, and a style that fills one role of its
//!   own keeps every other provided file;
//! * each state of a component class is drawn in the colour the provided
//!   document publishes for it, as an RRGGBBAA hex string — one
//!   mode-independent value where the document styles the state with one, and a
//!   colour per display mode where it styles each mode on its own.
//!
//! The rows span what the rule generalises over: every category, both display
//! modes, every provider, and each option group of the settings document; the
//! file a style supplies of its own is one row of the role table rather than a
//! case of its own.
//!
//! Each assertion names the case it is about and reports the value it saw.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::managed_login_branding::{
    asset, client, merged_by_client, merged_by_id, ok, pool, router, BUTTON_ICON_CATEGORY,
    CATEGORIES, EXTENSIONS,
};

/// The display modes an image file is served for: the two
/// `ColorSchemeModeType` values that name a FIXED display mode, dark mode first
/// (`smithy_query(query="shape",shape="ColorSchemeModeType")` — its third value,
/// `DYNAMIC`, is the mode that follows the browser rather than a third image).
const SERVED_MODES: [&str; 2] = ["DARK", "LIGHT"];

/// The federated providers whose sign-in button the managed login pages draw an
/// icon for: the `IdentityProviderTypeType` values naming a social provider
/// (`smithy_query(query="shape",shape="IdentityProviderTypeType")`, whose other
/// two values — `SAML` and `OIDC` — name a provider an operator installs under
/// an icon of their own).
const BUTTON_ICON_PROVIDERS: [&str; 4] =
    ["Facebook", "Google", "LoginWithAmazon", "SignInWithApple"];

/// The modelled length maximum of `AssetListType`
/// (`smithy_query(query="operation",operation="CreateManagedLoginBranding")`).
const MAX_ASSETS: usize = 40;

/// The modelled length bounds of `ResourceIdType`
/// (`smithy_query(query="shape",shape="AssetType",member="ResourceId")`).
const RESOURCE_ID_LENGTH: (usize, usize) = (1, 40);

/// Create a pool, an app client and a style on the Cognito-provided values, and
/// answer `(user pool id, client id, branding id)`.
async fn provided_style(router: &MultiServiceRouter, name: &str) -> (String, String, String) {
    let user_pool_id = pool(router, name).await;
    let client_id = client(router, &user_pool_id, name).await;
    let created = ok(
        router,
        "CreateManagedLoginBranding",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "UseCognitoProvidedValues": true,
        }),
    )
    .await;
    let branding_id = created["ManagedLoginBranding"]["ManagedLoginBrandingId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a minted ManagedLoginBrandingId, got {created}"))
        .to_string();
    (user_pool_id, client_id, branding_id)
}

/// The `Assets` of a rendered style.
fn files<'a>(case: &str, rendered: &'a Value) -> &'a Vec<Value> {
    rendered["Assets"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a rendered style reports Assets, got {rendered}"))
}

/// One role of the provided catalogue: the file the merged view must hold for a
/// category, a display mode and — for the files that share both — an asset id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Role {
    category: &'static str,
    color_mode: &'static str,
    /// Whether the file of this role carries "the ID of the asset", which is
    /// what tells two files of one category and display mode apart.
    identified: bool,
}

/// Every role the provided catalogue has to cover: each category in each served
/// display mode, and one identified icon per federated provider.
fn roles() -> Vec<Role> {
    let mut roles: Vec<Role> = CATEGORIES
        .iter()
        .flat_map(|category| {
            SERVED_MODES.iter().map(move |color_mode| Role {
                category,
                color_mode,
                identified: false,
            })
        })
        .collect();
    for _ in BUTTON_ICON_PROVIDERS {
        for color_mode in SERVED_MODES {
            roles.push(Role {
                category: BUTTON_ICON_CATEGORY,
                color_mode,
                identified: true,
            });
        }
    }
    roles
}

/// The file type the artwork of `category` is published in: the type a category
/// whose NAME states one is fetched as, and the vector format the page scales
/// for every other role.
fn published_extension(category: &str) -> &'static str {
    match category {
        "FAVICON_ICO" => EXTENSIONS[0],
        _ => EXTENSIONS[3],
    }
}

#[tokio::test]
async fn the_provided_style_holds_a_file_for_every_role_the_pages_draw() {
    let router = router();
    let (user_pool_id, client_id, branding_id) = provided_style(&router, "provided-roles").await;
    let merged = merged_by_id(&router, &user_pool_id, &branding_id).await;
    let held = files("the provided style", &merged).clone();

    assert!(
        held.len() <= MAX_ASSETS,
        "the provided files must stay inside the modelled maximum {MAX_ASSETS}, got {} files",
        held.len()
    );

    // Which roles the answer actually holds, and the asset ids of the files that
    // carry one, so each row below is asserted against what was served.
    let mut served: BTreeMap<(String, String, bool), Vec<Option<String>>> = BTreeMap::new();
    for file in &held {
        let category = file["Category"]
            .as_str()
            .unwrap_or_else(|| panic!("a provided file names its category, got {file}"))
            .to_string();
        let color_mode = file["ColorMode"]
            .as_str()
            .unwrap_or_else(|| panic!("a provided file names its display mode, got {file}"))
            .to_string();
        let resource_id = file
            .get("ResourceId")
            .and_then(Value::as_str)
            .map(str::to_string);
        served
            .entry((category, color_mode, resource_id.is_some()))
            .or_default()
            .push(resource_id);
    }

    let rows = roles();
    for row in &rows {
        let key = (
            row.category.to_string(),
            row.color_mode.to_string(),
            row.identified,
        );
        let found = served.get(&key).map(Vec::as_slice).unwrap_or_default();
        let expected = rows.iter().filter(|other| *other == row).count();
        assert_eq!(
            found.len(),
            expected,
            "case {row:?}: the provided files must hold {expected} file(s) of this role, got \
             {found:?} in {merged}"
        );
    }

    // Every file names the role it fills, the file type that role is published
    // in, and carries no uploaded bytes of its own.
    for file in &held {
        let category = file["Category"].as_str().unwrap_or_default();
        let expected_extension = published_extension(category);
        assert_eq!(
            file["Extension"],
            json!(expected_extension),
            "case {category:?}: a provided file carries the file type its role is published in, \
             expected {expected_extension}, got {file}"
        );
        assert!(
            file.get("Bytes").is_none(),
            "case {category:?}: a provided file claims no uploaded bytes, got {file}"
        );
    }

    // The icons of the federated providers share a category, so each one is
    // addressed by the asset id of the provider whose button it sits on, inside
    // the modelled bounds of `ResourceIdType`, and that id addresses one file per
    // display mode an image is served for
    // (`managed_login_provided_icon_ids` holds that rule end to end).
    let mut identifiers: BTreeSet<(String, String)> = BTreeSet::new();
    for file in &held {
        let Some(resource_id) = file.get("ResourceId").and_then(Value::as_str) else {
            continue;
        };
        assert_eq!(
            file["Category"],
            json!(BUTTON_ICON_CATEGORY),
            "case {resource_id:?}: only the icon of a federated provider carries an asset id, \
             got {file}"
        );
        let (least, most) = RESOURCE_ID_LENGTH;
        assert!(
            (least..=most).contains(&resource_id.chars().count())
                && resource_id
                    .chars()
                    .all(|letter| letter.is_alphanumeric() || "_- ".contains(letter)),
            "case {resource_id:?}: an asset id stays inside ResourceIdType's modelled length \
             {least}..{most} and pattern, got {file}"
        );
        let color_mode = file["ColorMode"]
            .as_str()
            .unwrap_or_else(|| panic!("a provided file names its display mode, got {file}"))
            .to_string();
        assert!(
            identifiers.insert((resource_id.to_string(), color_mode.clone())),
            "case {resource_id:?}: an asset id addresses one file per display mode, got \
             {color_mode} twice in {merged}"
        );
    }
    let addressed: BTreeSet<&String> = identifiers.iter().map(|(id, _)| id).collect();
    assert_eq!(
        (addressed.len(), identifiers.len()),
        (
            BUTTON_ICON_PROVIDERS.len(),
            BUTTON_ICON_PROVIDERS.len() * SERVED_MODES.len()
        ),
        "the provided icons cover every federated provider in every served display mode, got \
         {identifiers:?}"
    );

    // Every index of the list addresses the same role on every read, both
    // readers render the same style, and reading it changes nothing.
    let again = merged_by_id(&router, &user_pool_id, &branding_id).await;
    assert_eq!(
        &again, &merged,
        "a second read of the provided style must render it identically, got {again}"
    );
    let by_client = merged_by_client(&router, &user_pool_id, &client_id).await;
    assert_eq!(
        &by_client, &merged,
        "the reader by app client must render the same provided style, got {by_client}"
    );
    let customized = ok(
        &router,
        "DescribeManagedLoginBranding",
        &json!({
            "UserPoolId": user_pool_id,
            "ManagedLoginBrandingId": branding_id,
        }),
    )
    .await;
    assert!(
        customized["ManagedLoginBranding"]["Settings"].is_null()
            && files("the customized view", &customized["ManagedLoginBranding"]).is_empty(),
        "a merged read must leave the stored style customizing nothing, got {customized}"
    );
}

/// Every leaf path of `value`, as dotted names, so two option subtrees can be
/// compared by the options they define rather than by the values they hold.
fn option_paths(value: &Value) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    let mut pending = vec![(String::new(), value)];
    while let Some((prefix, here)) = pending.pop() {
        match here {
            Value::Object(members) if !members.is_empty() => {
                for (name, member) in members {
                    let path = if prefix.is_empty() {
                        name.clone()
                    } else {
                        format!("{prefix}.{name}")
                    };
                    pending.push((path, member));
                }
            }
            _ => {
                paths.insert(prefix);
            }
        }
    }
    paths
}

/// Every `(path, dark, light)` of `value` that defines options for both display
/// modes, found by walking the whole settings document.
fn mode_pairs(value: &Value) -> Vec<(String, Value, Value)> {
    let mut pairs = Vec::new();
    let mut pending = vec![(String::new(), value)];
    while let Some((prefix, here)) = pending.pop() {
        let Value::Object(members) = here else {
            continue;
        };
        if let (Some(dark), Some(light)) = (members.get("darkMode"), members.get("lightMode")) {
            pairs.push((prefix.clone(), dark.clone(), light.clone()));
        }
        for (name, member) in members {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            pending.push((path, member));
        }
    }
    pairs
}

#[tokio::test]
async fn the_provided_styles_options_are_defined_for_both_display_modes() {
    let router = router();
    let (user_pool_id, client_id, branding_id) = provided_style(&router, "provided-options").await;
    let merged = merged_by_id(&router, &user_pool_id, &branding_id).await;
    let settings = merged["Settings"].clone();

    // The option groups the branding editor manages, each carrying options.
    for group in ["categories", "componentClasses", "components"] {
        assert!(
            settings
                .get(group)
                .and_then(Value::as_object)
                .is_some_and(|options| !options.is_empty()),
            "case {group:?}: the provided settings must carry the option group, got {merged}"
        );
    }

    // One row per component or component class that styles both display modes:
    // the options it defines for one it defines for the other.
    let pairs = mode_pairs(&settings);
    assert!(
        pairs.len() >= 10,
        "the provided settings style both display modes across the document, got {} place(s): \
         {pairs:?}",
        pairs.len()
    );
    for (path, dark, light) in pairs {
        let dark_options = option_paths(&dark);
        let light_options = option_paths(&light);
        assert_eq!(
            dark_options, light_options,
            "case {path:?}: every option defined for one display mode is defined for the other, \
             dark has {dark_options:?} and light has {light_options:?}"
        );
    }

    // The state a disabled primary button is drawn in is styled like every other
    // state of that button: a background, a border around it and its text.
    for mode in ["darkMode", "lightMode"] {
        for option in ["backgroundColor", "borderColor", "textColor"] {
            let value = &settings["components"]["primaryButton"][mode]["disabled"][option];
            assert!(
                value.as_str().is_some_and(|colour| !colour.is_empty()),
                "case {mode:?}/{option:?}: the disabled primary button must carry the option, \
                 got {value}"
            );
        }
    }

    // The reader by app client serves the same settings document.
    let by_client = merged_by_client(&router, &user_pool_id, &client_id).await;
    assert_eq!(
        by_client["Settings"], settings,
        "the reader by app client must serve the same provided settings, got {by_client}"
    );
}

/// The colour the provided style draws the status indicator's PENDING state in,
/// under BOTH display modes: an RRGGBBAA hex string of the service's published
/// default branding document. `Settings` is a `Document` shape, so the model
/// types none of the document's contents
/// (`smithy_query(query="operation",operation="DescribeManagedLoginBranding")`)
/// and the published document is what names this value.
const PENDING_INDICATOR_COLOR: &str = "AAAAAAAA";

/// One state the status indicator component class is styled for, and how the
/// provided style colours it: `Some(colour)` where the state is styled with one
/// mode-independent colour, `None` where each display mode carries a colour of
/// its own.
struct IndicatorState {
    state: &'static str,
    shared: Option<&'static str>,
}

/// Every state the provided style draws the status indicator in: the states the
/// published default document styles that component class for. The rows differ
/// along what the rule generalises over — whether the state's colour is one
/// mode-independent value or a colour per display mode.
const INDICATOR_STATES: [IndicatorState; 4] = [
    // The step is still running, so there is no outcome to signal: one neutral
    // colour under both display modes.
    IndicatorState {
        state: "pending",
        shared: Some(PENDING_INDICATOR_COLOR),
    },
    // The states that signal an outcome carry the colour of their meaning,
    // which each display mode renders in its own tone.
    IndicatorState {
        state: "error",
        shared: None,
    },
    IndicatorState {
        state: "success",
        shared: None,
    },
    IndicatorState {
        state: "warning",
        shared: None,
    },
];

/// Whether `name` names a COLOUR option of the settings document.
fn names_a_colour(name: &str) -> bool {
    name.ends_with("Color") || name == "color"
}

/// Every `(path, value)` leaf of `value` held under a name that names a colour,
/// so the document's colours can be checked wherever in it they sit.
fn colour_options(value: &Value) -> BTreeMap<String, Value> {
    let mut found = BTreeMap::new();
    let mut pending = vec![(String::new(), value)];
    while let Some((prefix, here)) = pending.pop() {
        if let Value::Object(members) = here {
            for (name, member) in members {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}.{name}")
                };
                pending.push((path, member));
            }
        } else if prefix.rsplit('.').next().is_some_and(names_a_colour) {
            found.insert(prefix, here.clone());
        }
    }
    found
}

#[tokio::test]
async fn the_provided_style_draws_each_status_indicator_state_in_its_published_colour() {
    let router = router();
    let (user_pool_id, client_id, branding_id) = provided_style(&router, "provided-status").await;
    let merged = merged_by_id(&router, &user_pool_id, &branding_id).await;
    // The reader by app client resolves the same style, so it must serve the
    // same colours for it.
    let by_client = merged_by_client(&router, &user_pool_id, &client_id).await;

    for row in INDICATOR_STATES {
        let case = row.state;
        for (path, document) in [("by branding id", &merged), ("by app client", &by_client)] {
            let indicator = &document["Settings"]["componentClasses"]["statusIndicator"];
            let dark = indicator["darkMode"][case]["indicatorColor"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let light = indicator["lightMode"][case]["indicatorColor"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            for (mode, colour) in [("darkMode", &dark), ("lightMode", &light)] {
                assert!(
                    colour.len() == 8 && colour.chars().all(|digit| digit.is_ascii_hexdigit()),
                    "case {case:?}/{mode:?} read {path}: the state's indicator colour must be an \
                     RRGGBBAA hex string, got {colour:?} in {indicator}"
                );
            }
            match row.shared {
                // A state the published document styles mode-independently
                // reads back that one value under both display modes.
                Some(published) => assert_eq!(
                    (dark.as_str(), light.as_str()),
                    (published, published),
                    "case {case:?} read {path}: the state is styled with the one published \
                     colour {published} under both display modes, got {indicator}"
                ),
                // A state styled per display mode carries a colour of its own in
                // each of them.
                None => assert_ne!(
                    dark, light,
                    "case {case:?} read {path}: the state carries a colour of its own per \
                     display mode, got {indicator}"
                ),
            }
        }
    }

    // Both readers serve one document for the style, and every colour option in
    // it — wherever it sits — is an RRGGBBAA hex string.
    let colours = colour_options(&merged["Settings"]);
    assert_eq!(
        colours,
        colour_options(&by_client["Settings"]),
        "both readers of the style must serve the same colours, got {by_client}"
    );
    assert!(
        colours.len() >= 10,
        "the provided settings colour the pages across the document, got {colours:?}"
    );
    for (path, colour) in &colours {
        let held = colour.as_str().unwrap_or_default();
        assert!(
            held.len() == 8 && held.chars().all(|digit| digit.is_ascii_hexdigit()),
            "case {path:?}: every colour option carries an RRGGBBAA hex string, got {colour}"
        );
    }
}

#[tokio::test]
async fn a_style_that_fills_one_role_keeps_every_other_provided_file() {
    let router = router();
    // Which asset id the service's own icons are addressed by, read over the
    // wire from a style on the provided values, so this suite names no id of its
    // own and the row below fills a role the service really holds.
    let (baseline_pool, _, baseline_branding) = provided_style(&router, "provided-baseline").await;
    let baseline = merged_by_id(&router, &baseline_pool, &baseline_branding).await;
    let provider_icon_id = files("the provided style", &baseline)
        .iter()
        .find_map(|file| {
            (file["Category"] == json!(BUTTON_ICON_CATEGORY)
                && file["ColorMode"] == json!(SERVED_MODES[0]))
            .then(|| file.get("ResourceId").and_then(Value::as_str))
            .flatten()
            .map(str::to_string)
        })
        .unwrap_or_else(|| panic!("a provided icon addressed by an asset id, got {baseline}"));

    // The rows differ along the role the style's own file fills: the role the
    // icon of a federated button fills generally, which carries no asset id, and
    // the role of ONE provider's icon, which is addressed by that id.
    for (index, (case, own_id)) in [
        ("a file for the role no asset id addresses", None),
        (
            "a file for the role one provider's icon fills",
            Some(provider_icon_id.as_str()),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let user_pool_id = pool(&router, &format!("override-{index}")).await;
        let client_id = client(&router, &user_pool_id, "provided-override").await;
        let own_file = asset(
            BUTTON_ICON_CATEGORY,
            SERVED_MODES[0],
            EXTENSIONS[3],
            b"<svg/>",
            own_id,
        );
        let created = ok(
            &router,
            "CreateManagedLoginBranding",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "Assets": [own_file.clone()],
            }),
        )
        .await;
        let branding_id = created["ManagedLoginBranding"]["ManagedLoginBrandingId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted ManagedLoginBrandingId, got {created}"))
            .to_string();

        let merged = merged_by_id(&router, &user_pool_id, &branding_id).await;
        let held = files(case, &merged).clone();
        assert!(
            held.contains(&own_file),
            "case {case:?}: the merged view must hold the style's own file for the role it \
             filled, got {merged}"
        );
        // The file the style supplied stands in for the service's file of
        // exactly that role — its category, its display mode and its asset id —
        // so the icon of every other provider of the same category and display
        // mode is a file of its own and is still there, and the role the own
        // file fills is held once.
        let same_slot: Vec<&Value> = held
            .iter()
            .filter(|file| {
                file["Category"] == json!(BUTTON_ICON_CATEGORY)
                    && file["ColorMode"] == json!(SERVED_MODES[0])
            })
            .collect();
        assert_eq!(
            same_slot.len(),
            BUTTON_ICON_PROVIDERS.len() + 1,
            "case {case:?}: the style's own file stands in for one provided file and leaves the \
             rest of that category and display mode standing, got {same_slot:?}"
        );
        let filled = held
            .iter()
            .filter(|file| {
                file["Category"] == json!(BUTTON_ICON_CATEGORY)
                    && file["ColorMode"] == json!(SERVED_MODES[0])
                    && file.get("ResourceId").and_then(Value::as_str) == own_id
            })
            .count();
        assert_eq!(
            filled, 1,
            "case {case:?}: the role the own file fills is held once, got {merged}"
        );
    }
}
