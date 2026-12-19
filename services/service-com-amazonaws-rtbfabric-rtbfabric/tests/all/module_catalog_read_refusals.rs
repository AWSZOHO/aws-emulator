// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHAT the module catalog holds and HOW its reads refuse an
//! address it does not, driven over the wire through the router the production
//! emulator uses.
//!
//! Three rules are under test, none of them about one recorded request:
//!
//! * the catalog's `AWS_BUILT_IN` entries are the modules the service PUBLISHES, so
//!   a client naming a published id — the only id it can know — resolves that module
//!   through every one of the four reads, and the module lists the version the
//!   documentation publishes for it;
//! * a catalog read refuses an address the catalog does not hold by NAMING the
//!   resource it was asked for: the two module-addressed reads name the module, and
//!   the version read names the version and the module it was addressed through, so
//!   a caller can tell which of the two path labels is wrong;
//! * a `SemanticVersion` path label whose component is above the bound the shape's
//!   documentation states ("Each number is at most 2,147,483,647",
//!   `smithy_query(query="shape", shape="SemanticVersion")`) is outside the shape
//!   even though its `@pattern` admits ten digits, so it is refused as INPUT, with
//!   the modelled `ValidationException` at HTTP 400, before any lookup — while the
//!   bound itself is a version like any other and is answered for out of the catalog.
//!
//! The tables span what those rules generalise over: every published built-in rather
//! than one of them, module ids and versions of several forms (a published id, the
//! shortest the patterns admit, one carrying every character class), both kinds of
//! missing address, and each side of the published bound in each of the version's
//! three components.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    module_not_found_message, module_version_not_found_message, MAX_VERSION_COMPONENT,
    SUBSCRIPTION_STATUS_ACTIVE, SUBSCRIPTION_TYPE_AWS_BUILT_IN,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The built-in modules the service's module-discovery documentation publishes, each
/// with the version that documentation gives for it. These ids are the only ones a
/// client can name when it attaches a built-in.
const PUBLISHED_BUILT_INS: &[(&str, &str, &str)] = &[
    ("module-noBid", "NoBidModule", "1.0.0"),
    (
        "module-openrtbAttributeFilter",
        "OpenRtbAttributeModule",
        "2.0.0",
    ),
    ("module-rateLimiter", "RateLimiterModule", "1.0.0"),
];

/// Module ids no catalog entry carries, in the forms the modelled `ModuleId` pattern
/// admits: the shortest, one carrying every character class, and one of the length
/// the pattern bounds at.
const ABSENT_MODULE_IDS: &[&str] = &[
    "module-a",
    "module-aZ9",
    "module-absenta0b4e0b24036abcde",
];

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The entries of a reported list member.
fn entries(body: &Value, member: &str) -> Vec<Value> {
    body[member].as_array().cloned().unwrap_or_default()
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate -> handle
/// -> serialize path.
struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one restJson1 GET and return `(status, the wire error code, body)`.
    async fn get(&self, path: &str) -> (u16, String, Value) {
        let request = ::http::Request::builder()
            .method("GET")
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::new())
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }
}

/// Every published built-in is discoverable under the built-in subscription type and
/// resolves through all four catalog reads, with the version its documentation
/// publishes.
#[tokio::test]
async fn every_published_built_in_is_served_by_all_four_catalog_reads() {
    let fabric = Fabric::new();

    let (status, _, body) = fabric
        .get("/available-modules?subscriptionType=AWS_BUILT_IN")
        .await;
    assert_eq!(
        status, 200,
        "expected ListAvailableModules to answer 200, got {status} {body:?}"
    );
    let discovered: Vec<String> = entries(&body, "modules")
        .iter()
        .map(|module| text(module, "moduleId"))
        .collect();

    for (module_id, module_name, version) in PUBLISHED_BUILT_INS {
        let case = module_id;
        assert!(
            discovered.contains(&(*module_id).to_string()),
            "case {case:?}: expected the built-in listing to report the published module, got \
             {discovered:?}"
        );

        let (status, _, read) = fabric.get(&format!("/available-modules/{module_id}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetAvailableModule to answer 200, got {status} {read:?}"
        );
        assert_eq!(
            text(&read, "moduleName"),
            *module_name,
            "case {case:?}: expected the published name, got {read:?}"
        );
        assert_eq!(
            text(&read, "moduleArn"),
            format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}"),
            "case {case:?}: expected the modelled ModuleArn spelling, got {read:?}"
        );
        assert_eq!(
            text(&read, "subscriptionType"),
            SUBSCRIPTION_TYPE_AWS_BUILT_IN,
            "case {case:?}: expected a built-in, got {read:?}"
        );
        assert_eq!(
            text(&read, "subscriptionStatus"),
            SUBSCRIPTION_STATUS_ACTIVE,
            "case {case:?}: expected the access to be current, got {read:?}"
        );
        assert!(
            !text(&read, "description").is_empty() && read["createdAt"].is_number(),
            "case {case:?}: expected a description and a createdAt, got {read:?}"
        );

        let (status, _, listed) = fabric
            .get(&format!("/available-modules/{module_id}/versions"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListAvailableModuleVersions to answer 200, got {status} \
             {listed:?}"
        );
        assert_eq!(
            text(&listed, "moduleId"),
            *module_id,
            "case {case:?}: expected the listing to report the module it was addressed to, got \
             {listed:?}"
        );
        let versions: Vec<String> = entries(&listed, "versions")
            .iter()
            .map(|entry| text(entry, "version"))
            .collect();
        assert!(
            versions.contains(&(*version).to_string()),
            "case {case:?}: expected the published version {version:?} to be listed, got \
             {versions:?}"
        );

        let path = format!("/available-modules/{module_id}/versions/{version}");
        let (status, _, version_read) = fabric.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetAvailableModuleVersion to answer 200, got {status} \
             {version_read:?}"
        );
        assert_eq!(
            text(&version_read, "status"),
            "ACTIVE",
            "case {case:?}: expected the published version to be attachable, got {version_read:?}"
        );
        assert_eq!(
            text(&version_read, "moduleVersionArn"),
            format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}/versions/{version}"),
            "case {case:?}: expected the modelled ModuleVersionArn spelling, got {version_read:?}"
        );
    }
}

/// A catalog read's not-found refusal names the resource it was asked for, whichever
/// module id and version the request carried.
#[tokio::test]
async fn a_catalog_refusal_names_the_module_and_the_version_it_was_asked_for() {
    let fabric = Fabric::new();
    let (held, _, held_version) = PUBLISHED_BUILT_INS[0];

    for absent in ABSENT_MODULE_IDS {
        // The two reads addressed to a MODULE name the module.
        for path in [
            format!("/available-modules/{absent}"),
            format!("/available-modules/{absent}/versions"),
        ] {
            let (status, code, body) = fabric.get(&path).await;
            assert_eq!(
                status, 404,
                "case {path:?}: expected HTTP 404, got {status} {body:?}"
            );
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {path:?}: expected the modelled not-found code, got {code:?}"
            );
            assert_eq!(
                text(&body, "message"),
                module_not_found_message(absent),
                "case {path:?}: expected the refusal to name the module, got {body:?}"
            );
        }
    }

    // The read addressed to a VERSION names the version and its module, whether the
    // module is absent or the version is one the module does not list — and the
    // largest value the published bound admits is a lookup like any other.
    // (case, the module addressed, the version addressed)
    let version_rows: Vec<(&str, &str, String)> = vec![
        (
            "a version of a module nothing published",
            ABSENT_MODULE_IDS[0],
            "1.0.0".to_string(),
        ),
        (
            "a version a published module does not list",
            held,
            "99.99.99".to_string(),
        ),
        (
            "the largest version the published bound admits",
            held,
            format!("{MAX_VERSION_COMPONENT}.0.0"),
        ),
    ];
    for (case, module_id, version) in version_rows {
        let path = format!("/available-modules/{module_id}/versions/{version}");
        let (status, code, body) = fabric.get(&path).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} {body:?}"
        );
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found code, got {code:?}"
        );
        assert_eq!(
            text(&body, "message"),
            module_version_not_found_message(module_id, &version),
            "case {case:?}: expected the refusal to name the version and its module, got {body:?}"
        );
    }

    // The counterpart of the rule: a version the catalog DOES list is served rather
    // than refused.
    let (status, _, served) = fabric
        .get(&format!("/available-modules/{held}/versions/{held_version}"))
        .await;
    assert_eq!(
        status, 200,
        "expected the published version to be served, got {status} {served:?}"
    );
}

/// A version component above the bound the shape documents is refused as input, with
/// the modelled client error; the bound itself is admitted and reaches the lookup.
#[tokio::test]
async fn a_version_component_above_the_published_bound_is_a_bad_request() {
    let fabric = Fabric::new();
    let (held, _, _) = PUBLISHED_BUILT_INS[0];
    let max = MAX_VERSION_COMPONENT;
    let past = max + 1;

    // The rows put the offending component in each of the version's three places,
    // and sit on each side of the bound; the largest value the `@pattern` admits is
    // the far end of the same class.
    let rows: Vec<(&str, String, bool)> = vec![
        ("the bound itself, in the major", format!("{max}.0.0"), false),
        (
            "the bound itself, in every component",
            format!("{max}.{max}.{max}"),
            false,
        ),
        ("one past the bound, in the major", format!("{past}.0.0"), true),
        ("one past the bound, in the minor", format!("0.{past}.0"), true),
        ("one past the bound, in the patch", format!("0.0.{past}"), true),
        (
            "the largest the pattern admits",
            "9999999999.9999999999.9999999999".to_string(),
            true,
        ),
    ];

    for (case, version, refused) in rows {
        let path = format!("/available-modules/{held}/versions/{version}");
        let (status, code, body) = fabric.get(&path).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled ValidationException status, got {status} \
                 {body:?}"
            );
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected the modelled client-input code, got {code:?}"
            );
            assert_eq!(
                text(&body, "message"),
                format!("Invalid version: {version}. Each number is at most {max}."),
                "case {case:?}: expected the refusal to name the version and the bound, got \
                 {body:?}"
            );
        } else {
            assert_eq!(
                status, 404,
                "case {case:?}: expected a version inside the bound to reach the lookup, got \
                 {status} {body:?}"
            );
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {case:?}: expected the modelled not-found code, got {code:?}"
            );
            assert_eq!(
                text(&body, "message"),
                module_version_not_found_message(held, &version),
                "case {case:?}: expected the not-found refusal to name the version, got {body:?}"
            );
        }
    }
}
