// SPDX-License-Identifier: CC0-1.0

//! The `extensionDefaults` a profile REPORTS, and the description it round-trips.
//!
//! The rules under test:
//!
//! * every profile-shaped answer (`CreateProfile`, `GetProfile`, `UpdateProfile`) reports
//!   the extension defaults in FORCE for the profile — the profile's own value for each
//!   default it sets, and the service's own default where it sets none — so the member is
//!   present whatever the create submitted, and a structure with no set member inside it is
//!   serialized as `{}` rather than dropped;
//! * those are the same defaults an entry of that profile reports inheriting;
//! * the description a create submits is read back verbatim, over the whole published
//!   length of `Description_256` (len 1..256), and one character past it is refused;
//! * `entryCount` is the number of entries the profile actually holds.
//!
//! Each case drives its own emulator, so no case depends on another's writes.

use serde_json::{json, Value};

use crate::harness::{call, create_entry, emulator, error_code, id_of, PARAMETERS_EXTENSION};

/// A role ARN the model's `ClearableRoleArn` admits
/// (`^$|^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$`).
const ROLE: &str = "arn:aws:iam::000000000000:role/profile-default";

/// The HTTP authentication the service itself puts in force where a profile names none:
/// the `runtimeCredentials` member of the `Authentication` union, whose `RuntimeCredentials`
/// target declares no member at all, so it carries `{}`.
fn service_default_http_authentication() -> Value {
    json!({ "runtimeCredentials": {} })
}

/// The defaults in force for a profile that set none of its own.
fn service_defaults() -> Value {
    json!({
        "interfaceDefaults": { "http": { "authentication": service_default_http_authentication() } },
    })
}

/// One row: the `extensionDefaults` a create submits (`Value::Null` for a create that omits
/// the member), and the defaults every read of the profile must report afterwards.
struct DefaultsCase {
    case: &'static str,
    submitted: Value,
    reported: Value,
}

#[tokio::test]
async fn every_profile_answer_reports_the_defaults_in_force_for_the_profile() {
    for (row, DefaultsCase {
        case,
        submitted,
        reported,
    }) in [
        DefaultsCase {
            case: "a create that submits no defaults at all",
            submitted: Value::Null,
            reported: service_defaults(),
        },
        DefaultsCase {
            case: "an empty defaults structure",
            submitted: json!({}),
            reported: service_defaults(),
        },
        DefaultsCase {
            case: "an empty interfaceDefaults structure",
            submitted: json!({ "interfaceDefaults": {} }),
            reported: service_defaults(),
        },
        DefaultsCase {
            case: "an empty http structure",
            submitted: json!({ "interfaceDefaults": { "http": {} } }),
            reported: service_defaults(),
        },
        DefaultsCase {
            // "On update, an empty string removes the default role": a role carried empty
            // sets nothing, so the profile holds none.
            case: "a default role carried empty",
            submitted: json!({ "executionRole": "" }),
            reported: service_defaults(),
        },
        DefaultsCase {
            case: "a default role only",
            submitted: json!({ "executionRole": ROLE }),
            reported: json!({
                "executionRole": ROLE,
                "interfaceDefaults": {
                    "http": { "authentication": service_default_http_authentication() },
                },
            }),
        },
        DefaultsCase {
            case: "an http authentication of none only",
            submitted: json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
            reported: json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
        },
        DefaultsCase {
            case: "the service's own http authentication, stated by the caller",
            submitted: json!({
                "interfaceDefaults": {
                    "http": { "authentication": { "runtimeCredentials": {} } },
                },
            }),
            reported: service_defaults(),
        },
        DefaultsCase {
            case: "a default role and an issued extension key",
            submitted: json!({
                "executionRole": ROLE,
                "interfaceDefaults": {
                    "http": {
                        "authentication": {
                            "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" },
                        },
                    },
                },
            }),
            reported: json!({
                "executionRole": ROLE,
                "interfaceDefaults": {
                    "http": {
                        "authentication": {
                            "extensionKey": { "accessKeyId": "CXEKABCDEFGHIJKLMNOP" },
                        },
                    },
                },
            }),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let router = emulator();
        let name = format!("defaults-case-{row:02}");
        let mut request = json!({ "name": name, "description": "defaults under test" });
        if !submitted.is_null() {
            request["extensionDefaults"] = submitted;
        }

        let (status, created) = call(&router, "POST", "/profiles", Some(&request)).await;
        assert_eq!(status, 201, "case {case:?}: create answered {created}");
        assert_eq!(
            created["extensionDefaults"], reported,
            "case {case:?}: create must report {reported}, got {created}"
        );
        let id = id_of(&created);

        // The profile is addressed by id or by name, and reports the same defaults either
        // way.
        for identifier in [id.as_str(), name.as_str()] {
            let (status, read) =
                call(&router, "GET", &format!("/profiles/{identifier}"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: read of {identifier} answered {read}"
            );
            assert_eq!(
                read["extensionDefaults"], reported,
                "case {case:?}: a read of {identifier} must report {reported}, got {read}"
            );
            assert_eq!(
                read["description"],
                json!("defaults under test"),
                "case {case:?}: a read of {identifier} must report the description, got {read}"
            );
        }

        // An update that carries no defaults leaves them in force, and reports them.
        let (status, updated) = call(
            &router,
            "PATCH",
            &format!("/profiles/{id}"),
            Some(&json!({ "description": "still under test" })),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: update answered {updated}");
        assert_eq!(
            updated["extensionDefaults"], reported,
            "case {case:?}: update must report {reported}, got {updated}"
        );

        // The defaults the profile reports are the ones its entries inherit: one tree, read
        // through two members.
        let (status, entry) = create_entry(&router, &name, PARAMETERS_EXTENSION, json!({})).await;
        assert_eq!(status, 201, "case {case:?}: create entry answered {entry}");
        assert_eq!(
            entry["inherited"], reported,
            "case {case:?}: an entry must inherit {reported}, got {entry}"
        );

        // "The number of entries in this profile": the profile now holds the one entry.
        let (status, read) = call(&router, "GET", &format!("/profiles/{id}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read answered {read}");
        assert_eq!(
            read["entryCount"],
            json!(1),
            "case {case:?}: a profile holding one entry must report entryCount 1, got {read}"
        );
    }
}

/// `Description_256` is "len 1..256" (`CreateProfileInput$description`), so a description of
/// any length inside that range round-trips and one character past it is refused.
#[tokio::test]
async fn a_description_round_trips_over_the_whole_published_length() {
    let router = emulator();
    for (row, length) in [1usize, 2, 128, 255, 256].into_iter().enumerate() {
        let description = "d".repeat(length);
        let name = format!("described-profile-{row:02}");
        let (status, created) = call(
            &router,
            "POST",
            "/profiles",
            Some(&json!({ "name": name, "description": description })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {length} characters: create answered {created}"
        );
        assert_eq!(
            created["description"],
            json!(description),
            "case {length} characters: create must report the description, got {created}"
        );

        let (status, read) = call(
            &router,
            "GET",
            &format!("/profiles/{}", id_of(&created)),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {length} characters: read answered {read}");
        assert_eq!(
            read["description"],
            json!(description),
            "case {length} characters: a read must report the description, got {read}"
        );
    }

    // One past the published maximum.
    let (status, refused) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({ "name": "too-long-description", "description": "d".repeat(257) })),
    )
    .await;
    assert_eq!(
        status, 400,
        "case 257 characters: a description past the bound must be refused, got {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case 257 characters: got {refused}"
    );
}
