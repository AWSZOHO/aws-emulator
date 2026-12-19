// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the base image a container recipe builds from, when that image
//! is served by a registry whose images say nothing about the platform they were built for.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, this service's front door, the modelled-constraint walk and the handler — so
//! what is asserted is what a signed AWS SDK request observes.
//!
//! The rule under test: a container recipe builds for ONE platform, and `platformOverride`
//! "specifies the operating system platform when you use a custom base image". An image of the
//! Amazon ECR Public registry — the one registry all of its repositories are addressed under,
//! as `public.ecr.aws/<registry alias>/<repository>` — carries nothing Image Builder can derive
//! a platform from, so a `CreateContainerRecipe` naming such a base image and NO
//! `platformOverride` states the recipe's platform nowhere. No single value is wrong, so it is
//! refused as the parameter COMBINATION it carries: HTTP 400 with the wire code
//! `InvalidParameterCombinationException`
//! (`smithy_query(query="shape",shape="InvalidParameterCombinationException")`: a client
//! error, `@httpError` 400, "You have specified a combination of parameters that isn't valid"),
//! the sentence naming the member the base image arrived in, and nothing is stored. Naming the
//! override is the accepted request, and so is every base image a platform IS derived from.
//!
//! The rows span what the rule generalises over: the form of the public image reference (a
//! tag, no tag, a digest, the host's case, a port on the host), the registry the base image
//! names (the public one, the account's own private one, the default registry, an Image
//! Builder image ARN), and which platform an accepted create ends up carrying.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::image_pipeline_schedule::{assert_ok, call, emulator, error_code, error_message, text};

/// The Region every case signs for; the ARNs it creates carry it.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The class a request carrying a combination of parameters that cannot hold together is
/// refused with.
const COMBINATION: &str = "InvalidParameterCombinationException";

/// The class a read of an ARN this Region holds no recipe under answers.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// A Dockerfile template a container recipe can carry inline, with the contextual variable
/// Image Builder replaces at build time.
const INLINE_TEMPLATE: &str = "FROM {{{ imagebuilder:parentImage }}}\n";

/// The version every recipe below is created at.
const VERSION: &str = "1.0.0";

/// The sentence a create naming a base image whose platform cannot be derived, with no
/// override that states it, is refused with.
///
/// The template is the one every parameter refusal of this service states — the parameter the
/// value arrived in, then the requirement it broke — and the requirement clause here is fixed
/// text, so nothing of the request appears in the sentence beyond the member's own name.
const PLATFORM_OVERRIDE_REQUIRED: &str =
    "The value supplied for parameter 'parentImage' is not valid. You must specify a platform \
     override when using ECR Public Repositories as your parent image.";

/// A `CreateContainerRecipe` body: the members a create cannot omit, the inline template, and
/// whatever else `extra` names.
fn recipe_body(name: &str, parent_image: &str, extra: Value) -> Value {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(name));
    body.insert("semanticVersion".to_string(), json!(VERSION));
    body.insert("containerType".to_string(), json!("DOCKER"));
    body.insert("parentImage".to_string(), json!(parent_image));
    body.insert("clientToken".to_string(), json!(name));
    body.insert(
        "dockerfileTemplateData".to_string(),
        json!(INLINE_TEMPLATE),
    );
    body.insert(
        "targetRepository".to_string(),
        json!({ "service": "ECR", "repositoryName": "team-a/my-repo" }),
    );
    if let Value::Object(extra) = extra {
        for (member, value) in extra {
            body.insert(member, value);
        }
    }
    Value::Object(body)
}

/// The ARN a recipe created under `name` at [`VERSION`] in [`REGION`] carries.
fn recipe_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:container-recipe/{name}/{VERSION}")
}

/// `CreateContainerRecipe` with `body`.
async fn create_recipe(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "PUT", "/CreateContainerRecipe", Some(body)).await
}

/// `GetContainerRecipe` for `reference`.
async fn get_recipe(router: &MultiServiceRouter, reference: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/GetContainerRecipe?containerRecipeArn={reference}"),
        None,
    )
    .await
}

/// `ListContainerRecipes` over the caller's own recipes, filtered on `name`.
async fn list_recipes_named(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(
        router,
        "POST",
        "/ListContainerRecipes",
        Some(&json!({
            "owner": "Self",
            "filters": [{ "name": "name", "values": [name] }],
        })),
    )
    .await
}

/// The ARNs one listing page reports, in the order it reports them.
fn listed_arns(case: &str, answer: &Value) -> Vec<String> {
    answer
        .get("containerRecipeSummaryList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a containerRecipeSummaryList in {answer}")
        })
        .iter()
        .map(|entry| text(case, entry, "arn"))
        .collect()
}

#[tokio::test]
async fn a_public_registry_base_image_without_a_platform_override_is_refused() {
    let router = emulator();

    // (case, the name the create submits, the parentImage it names)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a public gallery image with a tag",
            "public-parent-tagged",
            "public.ecr.aws/amazonlinux/amazonlinux:2023",
        ),
        (
            "a public gallery image with no tag",
            "public-parent-untagged",
            "public.ecr.aws/docker/library/busybox",
        ),
        (
            "a public gallery image addressed by digest",
            "public-parent-digest",
            "public.ecr.aws/docker/library/nginx@sha256:0123456789abcdef",
        ),
        (
            // A registry is a HOST, which is read without regard to case.
            "the public registry host in upper case",
            "public-parent-upper-host",
            "PUBLIC.ECR.AWS/docker/library/nginx:1.27",
        ),
        (
            "the public registry host carrying a port",
            "public-parent-host-port",
            "public.ecr.aws:443/docker/library/nginx:1.27",
        ),
        (
            // The platform cannot be derived whatever the repository is named, so a public
            // image whose path happens to mention an operating system is refused too: the
            // request still states the platform nowhere.
            "a public gallery image whose repository names an operating system",
            "public-parent-windows-path",
            "public.ecr.aws/windows/servercore:ltsc2019",
        ),
    ];

    for (case, name, parent_image) in rows {
        let (status, refused) = create_recipe(&router, &recipe_body(name, parent_image, json!({})))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused}"
        );
        let code = error_code(case, &refused);
        assert_eq!(
            code, COMBINATION,
            "case {case:?}: expected {COMBINATION}, got {code:?} with {refused}"
        );
        let message = error_message(case, &refused);
        assert_eq!(
            message, PLATFORM_OVERRIDE_REQUIRED,
            "case {case:?}: expected the message {PLATFORM_OVERRIDE_REQUIRED:?}, got {message:?}"
        );

        // Nothing was stored: the ARN the create would have minted resolves to no recipe, and
        // the caller's own listing, filtered on the name the create submitted, reports none.
        let arn = recipe_arn(name);
        let (status, answer) = get_recipe(&router, &arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused create to store nothing, got {status} with \
             {answer}"
        );
        let code = error_code(case, &answer);
        assert_eq!(
            code, NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND} for {arn:?}, got {code:?} with {answer}"
        );

        let (status, answer) = list_recipes_named(&router, name).await;
        let answer = assert_ok(case, status, answer);
        let listed = listed_arns(case, &answer);
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the listing to report no recipe named {name:?}, got \
             {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_base_image_a_platform_is_settled_for_is_created_and_reads_back_with_it() {
    let router = emulator();

    // (case, the name, the parentImage, the platformOverride the request names, the platform
    // the stored recipe reports)
    let rows: &[(&str, &str, &str, Option<&str>, &str)] = &[
        (
            "a public gallery image with the override that states its platform",
            "public-parent-override-linux",
            "public.ecr.aws/amazonlinux/amazonlinux:2023",
            Some("Linux"),
            "Linux",
        ),
        (
            "a public gallery image overridden to the other supported platform",
            "public-parent-override-windows",
            "public.ecr.aws/docker/library/nginx:1.27",
            Some("Windows"),
            "Windows",
        ),
        (
            // Only the PUBLIC registry's images carry no derivable platform; a library image
            // of the default registry is accepted with no override, as it always was.
            "a library image of the default registry",
            "default-registry-parent",
            "amazonlinux:latest",
            None,
            "Linux",
        ),
        (
            "an image of the account's own private registry",
            "private-registry-parent",
            "000000000000.dkr.ecr.us-west-2.amazonaws.com/team-a/my-repo:latest",
            None,
            "Linux",
        ),
        (
            "a base image whose own name states Windows",
            "windows-registry-parent",
            "mcr.microsoft.com/windows/servercore:ltsc2019",
            None,
            "Windows",
        ),
        (
            "an Image Builder image ARN",
            "image-arn-parent",
            "arn:aws:imagebuilder:us-west-2:aws:image/amazon-linux-2-x86/x.x.x",
            None,
            "Linux",
        ),
    ];

    for (case, name, parent_image, platform_override, expected) in rows {
        let extra = match platform_override {
            Some(platform) => json!({ "platformOverride": platform }),
            None => json!({}),
        };
        let (status, answer) = create_recipe(&router, &recipe_body(name, parent_image, extra)).await;
        let answer = assert_ok(case, status, answer);
        let arn = text(case, &answer, "containerRecipeArn");
        assert_eq!(
            arn,
            recipe_arn(name),
            "case {case:?}: expected the recipe ARN {:?}, got {arn:?}",
            recipe_arn(name)
        );

        let (status, answer) = get_recipe(&router, &arn).await;
        let answer = assert_ok(case, status, answer);
        let recipe = answer
            .get("containerRecipe")
            .unwrap_or_else(|| panic!("case {case:?}: expected a containerRecipe in {answer}"));
        let stored = text(case, recipe, "platform");
        assert_eq!(
            stored, *expected,
            "case {case:?}: expected the stored platform {expected:?}, got {stored:?}"
        );
        let base = text(case, recipe, "parentImage");
        assert_eq!(
            base, *parent_image,
            "case {case:?}: expected the stored parentImage {parent_image:?}, got {base:?}"
        );

        // And the caller's own listing, filtered on the name, reports exactly that recipe —
        // the same record the read answered.
        let (status, answer) = list_recipes_named(&router, name).await;
        let answer = assert_ok(case, status, answer);
        let listed = listed_arns(case, &answer);
        assert_eq!(
            listed,
            vec![arn.clone()],
            "case {case:?}: expected the listing to report exactly {arn:?}, got {listed:?}"
        );
    }
}
