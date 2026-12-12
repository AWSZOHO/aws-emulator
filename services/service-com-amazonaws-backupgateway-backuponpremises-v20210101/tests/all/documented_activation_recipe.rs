// SPDX-License-Identifier: CC0-1.0

//! The crate README's documented create recipe, driven exactly as it is written.
//!
//! The rule under test: a documented recipe made of several requests has to NAME, in every
//! request, each value the later request is validated against — here the region, because an
//! activation key is issued for one region and is redeemable only against that region's
//! endpoint, and the gateway type, because the handshake activates the type the create then
//! mints. A request that leaves such a value unnamed is addressed to whatever the caller's
//! environment happens to supply, so following the recipe verbatim would be refused for
//! reasons the recipe itself describes as a client mistake.
//!
//! So the recipe is not read and paraphrased here: the README's own shell block is parsed,
//! its variables resolved the way a shell resolves them, and the two requests it prescribes
//! are driven through the `MultiServiceRouter` harness of `gateway_lifecycle` — the same
//! path a socket-served request takes. A recipe whose two halves drift apart again fails
//! here rather than in a reader's terminal.
//!
//! The table spans what the rule generalises over: the region the reader substitutes into
//! the recipe. Every row — the region the README ships with, the region the store falls
//! back to for a request that names none, a region differing only in its suffix, and
//! regions in other region groups — runs the whole recipe end to end and reads the created
//! gateway back.

use serde_json::json;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::DEFAULT_REGION;

use crate::gateway_lifecycle::{
    activation_handshake, build_engine, build_router, call_in_region, gateway_count,
};

/// This crate's own README: the document under test.
const README: &str = include_str!("../../README.md");

/// The query parameter the handshake names the region with, and the create's region flag:
/// the two places one region has to be spelled.
const ACTIVATION_REGION_PARAM: &str = "activationRegion";
const REGION_FLAG: &str = "--region";

/// The parameter and the flag naming the type of gateway being activated.
const GATEWAY_TYPE_PARAM: &str = "gatewayType";
const GATEWAY_TYPE_FLAG: &str = "--gateway-type";

/// The create's display-name flag.
const DISPLAY_NAME_FLAG: &str = "--gateway-display-name";

/// The refusal a key that names no activation of the region it is presented to carries,
/// spelled out here rather than read off the crate, so the assertion is independent of the
/// code under test.
const NOT_FOUND_CODE: &str = "ActivationKeyNotFound";
const NOT_FOUND_MESSAGE: &str = "The specified activation key was not found.";

/// The README's create recipe: the fenced shell block that documents the activation
/// handshake, with its shell variables resolved.
fn recipe() -> String {
    let block = README
        .split("```")
        .find(|block| block.contains(ACTIVATION_REGION_PARAM))
        .unwrap_or_else(|| {
            panic!("the README must document a shell block naming {ACTIVATION_REGION_PARAM}")
        });
    resolve_variables(block)
}

/// `block` with every plain `name=value` assignment it makes substituted into every `$name`
/// and `"$name"` reference the block carries — what a reader's shell does with it.
///
/// Only assignments of a literal value are resolved: a line whose value is a command
/// substitution (`key=$(curl …)`) names no value a later request is validated against.
fn resolve_variables(block: &str) -> String {
    let mut resolved = block.to_string();
    for line in block.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let names_a_variable = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        let is_a_literal = !value.is_empty() && !value.contains('$') && !value.contains('(');
        if !names_a_variable || !is_a_literal {
            continue;
        }
        resolved = resolved
            .replace(&format!("\"${name}\""), value)
            .replace(&format!("${name}"), value);
    }
    resolved
}

/// The query string the recipe's handshake URL carries.
fn handshake_query(recipe: &str) -> String {
    let line = recipe
        .lines()
        .find(|line| line.contains("curl"))
        .expect("the recipe must make the handshake with curl");
    let (_, query) = line
        .split_once('?')
        .expect("the recipe's handshake URL must carry a query");
    query
        .split(['"', '\'', ')', ' '])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The recipe's `aws backup-gateway create-gateway` command, joined across the shell
/// continuations it is written over.
fn create_command(recipe: &str) -> String {
    let mut command = String::new();
    for line in recipe
        .lines()
        .skip_while(|line| !line.contains("create-gateway"))
    {
        let line = line.trim();
        let continued = line.ends_with('\\');
        command.push_str(line.trim_end_matches('\\').trim());
        command.push(' ');
        if !continued {
            break;
        }
    }
    assert!(
        command.contains("create-gateway"),
        "the recipe must call create-gateway, got {recipe:?}"
    );
    command
}

/// The value `flag` is given in a command, with any quoting removed.
fn flag_value(command: &str, flag: &str) -> Option<String> {
    let mut tokens = command.split_whitespace();
    while let Some(token) = tokens.next() {
        if token == flag {
            return tokens.next().map(|value| value.trim_matches('"').to_string());
        }
    }
    None
}

/// The value `name` is given in a URL query string.
fn query_value(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
        .map(str::to_string)
}

/// Everything the recipe's two requests have to agree about, read off the README.
#[derive(Debug)]
struct Recipe {
    query: String,
    handshake_region: String,
    create_region: String,
    handshake_gateway_type: Option<String>,
    create_gateway_type: String,
    display_name: String,
}

impl Recipe {
    /// The recipe as the README ships it.
    fn documented() -> Self {
        Self::of(&recipe())
    }

    /// The recipe with `region` substituted for the one the README ships: what a reader who
    /// changes the recipe's one region variable runs.
    fn in_region(region: &str) -> Self {
        let documented = Self::documented();
        Self::of(&recipe().replace(&documented.handshake_region, region))
    }

    fn of(recipe: &str) -> Self {
        let query = handshake_query(recipe);
        let command = create_command(recipe);
        Self {
            handshake_region: query_value(&query, ACTIVATION_REGION_PARAM).unwrap_or_else(|| {
                panic!("the recipe's handshake must name {ACTIVATION_REGION_PARAM}, got {query:?}")
            }),
            create_region: flag_value(&command, REGION_FLAG).unwrap_or_else(|| {
                panic!("the recipe's create must name {REGION_FLAG}, got {command:?}")
            }),
            handshake_gateway_type: query_value(&query, GATEWAY_TYPE_PARAM),
            create_gateway_type: flag_value(&command, GATEWAY_TYPE_FLAG).unwrap_or_else(|| {
                panic!("the recipe's create must name {GATEWAY_TYPE_FLAG}, got {command:?}")
            }),
            display_name: flag_value(&command, DISPLAY_NAME_FLAG).unwrap_or_else(|| {
                panic!("the recipe's create must name {DISPLAY_NAME_FLAG}, got {command:?}")
            }),
            query,
        }
    }
}

/// Both halves of the documented recipe name the same region, and the same gateway type.
#[tokio::test]
async fn the_documented_recipe_names_one_region_and_one_gateway_type() {
    let recipe = Recipe::documented();

    assert_eq!(
        recipe.handshake_region, recipe.create_region,
        "the handshake asks for a key in {:?} while the create is addressed to {:?}: a key \
         is redeemable only in the region it was issued for, so the recipe has to name one \
         region in both requests",
        recipe.handshake_region, recipe.create_region
    );
    assert_eq!(
        recipe.handshake_gateway_type.as_deref(),
        Some(recipe.create_gateway_type.as_str()),
        "the handshake activates gateway type {:?} while the create mints {:?}: the recipe \
         has to name one gateway type in both requests",
        recipe.handshake_gateway_type,
        recipe.create_gateway_type
    );
}

/// The documented recipe, run as written, creates a gateway — for the region it ships with
/// and for every region a reader substitutes into it.
#[tokio::test]
async fn the_documented_recipe_creates_a_gateway_in_the_region_it_names() {
    let engine = build_engine();
    let router = build_router(&engine);

    let documented = Recipe::documented();

    // (case, the region the recipe is written for). The first row is the recipe exactly as
    // the README ships it; the rest are the regions a reader may substitute for it,
    // differing in region group, in suffix, and — the row the recipe used to be refused
    // under — the region a request that names none is judged by.
    let rows: [(&str, &str); 5] = [
        ("the region the README ships", documented.handshake_region.as_str()),
        ("the region a request naming none falls back to", DEFAULT_REGION),
        ("a region differing only in its suffix", "us-west-1"),
        ("a region in another region group", "eu-central-1"),
        ("a region in a third region group", "ap-southeast-2"),
    ];

    for (index, (case, region)) in rows.iter().enumerate() {
        let recipe = Recipe::in_region(region);
        assert_eq!(
            (recipe.handshake_region.as_str(), recipe.create_region.as_str()),
            (*region, *region),
            "case {case:?}: substituting the recipe's region must reach both requests, got \
             {recipe:?}"
        );

        // Request 1: the handshake, driven with the query the README prints.
        let (status, key) = activation_handshake(&router, &recipe.query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the recipe's handshake {:?} must issue a key, got {status} {key:?}",
            recipe.query
        );

        // Request 2: the create the README prints, addressed to the region it names.
        let created = call_in_region(
            &router,
            &recipe.create_region,
            "CreateGateway",
            &json!({
                "ActivationKey": key,
                "GatewayDisplayName": recipe.display_name,
                "GatewayType": recipe.create_gateway_type,
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the recipe's create must be served, got {} {:?}",
            created.status, created.body
        );
        let arn = created.gateway_arn().to_string();
        assert!(
            arn.starts_with(&format!("arn:aws:backup-gateway:{region}:")),
            "case {case:?}: the minted ARN must carry the region the recipe names, got {arn:?}"
        );

        // The round trip: the gateway the recipe created is the record a read reports.
        let fetched = call_in_region(
            &router,
            &recipe.create_region,
            "GetGateway",
            &json!({ "GatewayArn": arn }),
        )
        .await;
        assert_eq!(
            (
                fetched.status,
                fetched.str_at("/Gateway/GatewayArn"),
                fetched.str_at("/Gateway/GatewayDisplayName"),
                fetched.str_at("/Gateway/GatewayType"),
            ),
            (
                200,
                Some(arn.as_str()),
                Some(recipe.display_name.as_str()),
                Some(recipe.create_gateway_type.as_str()),
            ),
            "case {case:?}: the gateway the recipe created must read back, got {} {:?}",
            fetched.status,
            fetched.body
        );
        assert_eq!(
            gateway_count(&engine),
            index + 1,
            "case {case:?}: each run of the recipe must create exactly one gateway, got {}",
            gateway_count(&engine)
        );
    }
}

/// Why the recipe has to name the region on both requests: the very same handshake, redeemed
/// by a create addressed anywhere else, is refused — which is what a reader following a
/// recipe whose create named no region would hit.
#[tokio::test]
async fn the_documented_handshake_is_not_redeemable_in_another_region() {
    let engine = build_engine();
    let router = build_router(&engine);

    let documented = Recipe::documented();

    // (case, the region the create is addressed to) — every region but the one the recipe's
    // handshake asked the key for.
    let elsewhere: [(&str, &str); 3] = [
        ("the region a request naming none falls back to", DEFAULT_REGION),
        ("a region differing only in its suffix", "us-west-1"),
        ("a region in another region group", "eu-central-1"),
    ];

    for (case, region) in &elsewhere {
        assert_ne!(
            *region, documented.handshake_region,
            "case {case:?}: this row must differ from the region the recipe names"
        );
        let (status, key) = activation_handshake(&router, &documented.query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the recipe's handshake must issue a key, got {status} {key:?}"
        );

        let refused = call_in_region(
            &router,
            region,
            "CreateGateway",
            &json!({
                "ActivationKey": key,
                "GatewayDisplayName": documented.display_name,
                "GatewayType": documented.create_gateway_type,
            }),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_deref(),
                refused.str_at("/ErrorCode"),
                refused.str_at("/Message"),
            ),
            (
                400,
                Some("ValidationException"),
                Some(NOT_FOUND_CODE),
                Some(NOT_FOUND_MESSAGE),
            ),
            "case {case:?}: a key issued for {:?} must not be redeemable in {region:?}, got \
             {} {:?}",
            documented.handshake_region,
            refused.status,
            refused.body
        );
        assert_eq!(
            gateway_count(&engine),
            0,
            "case {case:?}: a refused create must leave the store empty, got {}",
            gateway_count(&engine)
        );
    }
}
