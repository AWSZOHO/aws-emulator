// SPDX-License-Identifier: CC0-1.0

//! Which METHOD one entry of a usage plan's per-stage throttle map names.
//!
//! `ApiStage$throttle` is "a map containing method level throttling information for API
//! stage in a usage plan", and one entry of it throttles ONE method of the API the entry
//! names: the key is that method's own reference, `{resource_path}/{http_method}` — the same
//! method path a stage's `methodSettings` keys a method override by, read apart by
//! [`method_of_settings_key`].
//!
//! A key naming a method the API does NOT have throttles nothing — no request can ever be
//! accounted under it — so it is refused rather than stored: the refusal is the only thing
//! that tells a caller the reference was mistyped. Resolved for every operation that writes
//! such a map, so the create and the update refuse the same reference.
//!
//! Nothing here reads or writes records beyond the APIs the caller handed in.

use super::*;

/// The refusal for a per-method throttle key naming a method the API does not have.
///
/// API Gateway states the unresolvable method as the two halves of the reference, the
/// resource path and the HTTP method, both taken from the key the request sent; the rest of
/// the sentence is fixed text.
pub fn invalid_throttled_method(resource_path: &str, http_method: &str) -> String {
    format!("Invalid method {{resourcePath: {resource_path},method: {http_method}}} specified")
}

/// Refuse a per-method throttle key of an `apiStages` entry that names no method of the API
/// the entry names.
///
/// `rest_apis` is this service's own store, read under its guard. An `apiId` it holds no API
/// under names an API of the account's OTHER API surface, whose routes are the v2 service's
/// records and not this service's: nothing here can resolve a method of one, so nothing here
/// refuses one — the entry's API and stage are resolved on their own
/// ([`resolve_api_stage`]).
///
/// The halves that stand for EVERY resource and every method ([`EVERY_RESOURCE`], the
/// wildcard a method path writes) name no single method, so they are carried over as they
/// stand: a key built from one addresses whatever the API has.
pub fn resolve_throttled_method(
    rest_apis: &BTreeMap<String, RestApiEntry>,
    api_id: &str,
    method_reference: &str,
) -> Result<(), String> {
    let Some(api) = rest_apis.get(api_id) else {
        return Ok(());
    };
    // A key is a method path, `{resource_path}/{http_method}`, so the HTTP method is what
    // follows the last separator; a key carrying none names a method of no resource path at
    // all, which no API has.
    let (resource_path, http_method) = method_of_settings_key(method_reference)
        .unwrap_or_else(|| (String::new(), method_reference.to_string()));
    if resource_path == EVERY_RESOURCE {
        return Ok(());
    }
    let Some(resource) = api
        .resources
        .values()
        .find(|resource| resource.path == resource_path)
    else {
        return Err(invalid_throttled_method(&resource_path, &http_method));
    };
    // A method is stored under its uppercase verb, which is the spelling a method reference
    // carries it in too.
    if http_method != EVERY_RESOURCE
        && !resource
            .methods
            .contains_key(&http_method.to_ascii_uppercase())
    {
        return Err(invalid_throttled_method(&resource_path, &http_method));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One REST API of the account whose resources carry the methods named.
    fn rest_apis() -> BTreeMap<String, RestApiEntry> {
        let mut api = RestApiEntry::default();
        for (id, path, methods) in [
            ("root", "/", vec!["GET"]),
            ("pets", "/pets", vec!["GET", "POST"]),
            ("pet", "/pets/{petId}", vec!["ANY"]),
        ] {
            api.resources.insert(
                id.to_string(),
                ResourceEntry {
                    id: id.to_string(),
                    path: path.to_string(),
                    methods: methods
                        .into_iter()
                        .map(|verb| {
                            (
                                verb.to_string(),
                                MethodEntry {
                                    http_method: verb.to_string(),
                                    ..MethodEntry::default()
                                },
                            )
                        })
                        .collect(),
                    ..ResourceEntry::default()
                },
            );
        }
        [("api-one".to_string(), api)].into_iter().collect()
    }

    /// RULE: a per-method throttle key resolves against the methods the API has, and one
    /// that names no method of it is refused.
    #[test]
    fn a_throttle_key_resolves_against_the_apis_own_methods() {
        let apis = rest_apis();
        // Rows differ along what the key names: a method the API has (at the root, on a
        // child and on a nested resource), a verb the resource does not carry, a resource
        // the API does not have, the wildcard halves, a reference that is no method path,
        // and an api this service holds nothing under.
        let cases: [(&str, &str, &str, bool); 11] = [
            ("a method of a child resource", "api-one", "/pets/GET", true),
            ("the other verb of it", "api-one", "/pets/POST", true),
            ("a method of the root resource", "api-one", "//GET", true),
            (
                "a method of a nested resource",
                "api-one",
                "/pets/{petId}/ANY",
                true,
            ),
            (
                "a verb the resource does not carry",
                "api-one",
                "/pets/DELETE",
                false,
            ),
            (
                "a resource the api does not have",
                "api-one",
                "/missing/GET",
                false,
            ),
            (
                "a nested resource the api does not have",
                "api-one",
                "/pets/{petId}/photos/GET",
                false,
            ),
            ("every method of every resource", "api-one", "/*/*", true),
            ("every verb of one resource", "api-one", "/pets/*", true),
            ("a reference that is no method path", "api-one", "pets", false),
            (
                "an api this service holds nothing under",
                "api-elsewhere",
                "/missing/GET",
                true,
            ),
        ];
        for (case, api_id, reference, accepted) in cases {
            let resolved = resolve_throttled_method(&apis, api_id, reference);
            assert_eq!(
                resolved.is_ok(),
                accepted,
                "case {case:?}: expected accepted={accepted}, got {resolved:?}"
            );
        }
    }

    /// RULE: the refusal states the two halves of the reference the request sent.
    #[test]
    fn the_refusal_states_the_reference_the_request_sent() {
        let apis = rest_apis();
        let refused = resolve_throttled_method(&apis, "api-one", "/missing/GET");
        assert_eq!(
            refused,
            Err("Invalid method {resourcePath: /missing,method: GET} specified".to_string()),
            "case a key naming an absent resource: got {refused:?}"
        );
        let refused = resolve_throttled_method(&apis, "api-one", "/pets/DELETE");
        assert_eq!(
            refused,
            Err("Invalid method {resourcePath: /pets,method: DELETE} specified".to_string()),
            "case a key naming a verb the resource does not carry: got {refused:?}"
        );
    }
}
