// SPDX-License-Identifier: CC0-1.0

//! What `UpdateProfile` changes about the persisted profile, and what it leaves alone.
//!
//! The rule every case asserts: an update applies exactly the members the request carries
//! to the one stored record — a member it omits keeps the stored value, a member whose
//! modelled type admits the empty string removes it when carried empty, and a structure
//! member applies member by member over the stored one — after which every read of the
//! profile, under its id or under the name the update set, reports what was applied.
//!
//! Each case drives its own emulator, so no case depends on another's writes.

use serde_json::{json, Value};

use crate::harness::{call, duplicate_value, emulator, error_code, id_of};

/// The profile every case starts from: a description and both halves of
/// `extensionDefaults`, so a row can show each of them changed, cleared or kept.
fn created_profile() -> Value {
    json!({
        "name": "base-profile",
        "description": "created description",
        "extensionDefaults": {
            "executionRole": "arn:aws:iam::000000000000:role/created",
            "interfaceDefaults": { "http": { "authentication": { "none": true } } },
        },
    })
}

/// The `extensionDefaults` [`created_profile`] stores.
fn created_defaults() -> Value {
    created_profile()["extensionDefaults"].clone()
}

/// One row of the update table: the request `patch` applied to [`created_profile`], and the
/// three mutable members the profile must report afterwards.
struct UpdateCase {
    case: &'static str,
    patch: Value,
    name: &'static str,
    description: Value,
    extension_defaults: Value,
}

#[tokio::test]
async fn an_update_applies_the_members_it_carries_and_keeps_the_rest() {
    for UpdateCase {
        case,
        patch,
        name,
        description,
        extension_defaults,
    } in [
        UpdateCase {
            case: "a new description, nothing else",
            patch: json!({ "description": "edited description" }),
            name: "base-profile",
            description: json!("edited description"),
            extension_defaults: created_defaults(),
        },
        UpdateCase {
            // `description` is a ClearableDescription_256 (pattern ^$|...): "An empty
            // string removes the description."
            case: "an empty description removes it",
            patch: json!({ "description": "" }),
            name: "base-profile",
            description: Value::Null,
            extension_defaults: created_defaults(),
        },
        UpdateCase {
            case: "a new name, nothing else",
            patch: json!({ "name": "renamed-profile" }),
            name: "renamed-profile",
            description: json!("created description"),
            extension_defaults: created_defaults(),
        },
        UpdateCase {
            // The authentication the request carries replaces the stored one — a union,
            // "Exactly one member must be set" — and the default role it omits stays.
            case: "nested interface defaults apply over the stored ones",
            patch: json!({
                "extensionDefaults": {
                    "interfaceDefaults": {
                        "http": { "authentication": { "runtimeCredentials": {} } },
                    },
                },
            }),
            name: "base-profile",
            description: json!("created description"),
            extension_defaults: json!({
                "executionRole": "arn:aws:iam::000000000000:role/created",
                "interfaceDefaults": {
                    "http": { "authentication": { "runtimeCredentials": {} } },
                },
            }),
        },
        UpdateCase {
            // `executionRole` is a ClearableRoleArn: "On update, an empty string removes
            // the default role."
            case: "an empty default role removes it and keeps the interface defaults",
            patch: json!({ "extensionDefaults": { "executionRole": "" } }),
            name: "base-profile",
            description: json!("created description"),
            extension_defaults: json!({
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
        },
        UpdateCase {
            case: "every mutable member at once",
            patch: json!({
                "name": "fully-updated",
                "description": "edited description",
                "extensionDefaults": {
                    "executionRole": "arn:aws:iam::000000000000:role/edited",
                },
            }),
            name: "fully-updated",
            description: json!("edited description"),
            extension_defaults: json!({
                "executionRole": "arn:aws:iam::000000000000:role/edited",
                "interfaceDefaults": { "http": { "authentication": { "none": true } } },
            }),
        },
        UpdateCase {
            case: "an update that carries nothing changes nothing",
            patch: json!({}),
            name: "base-profile",
            description: json!("created description"),
            extension_defaults: created_defaults(),
        },
    ] {
        let router = emulator();
        let (status, created) = call(
            &router,
            "POST",
            "/profiles",
            Some(&created_profile()),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: create answered {created}");
        let id = id_of(&created);

        let (status, updated) = call(
            &router,
            "PATCH",
            &format!("/profiles/{id}"),
            Some(&patch),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: update answered {updated}");

        // The update's own answer, and the read that follows it, report the SAME record.
        let (status, read) = call(&router, "GET", &format!("/profiles/{id}"), None).await;
        assert_eq!(status, 200, "case {case:?}: read answered {read}");

        for (source, body) in [("update", &updated), ("read", &read)] {
            assert_eq!(
                body["name"],
                json!(name),
                "case {case:?}: {source} must report name {name:?}, got {body}"
            );
            assert_eq!(
                body["description"], description,
                "case {case:?}: {source} must report description {description}, got {body}"
            );
            assert_eq!(
                body["extensionDefaults"], extension_defaults,
                "case {case:?}: {source} must report extensionDefaults \
                 {extension_defaults}, got {body}"
            );
            assert_eq!(
                body["id"],
                json!(id),
                "case {case:?}: {source} must report the addressed profile, got {body}"
            );
            assert_eq!(
                body["createdAt"], created["createdAt"],
                "case {case:?}: {source} must keep createdAt, got {body}"
            );
            assert_eq!(
                body["entryCount"],
                json!(0),
                "case {case:?}: {source} must keep the entry count, got {body}"
            );
        }
    }
}

/// A profile is addressed by id or by name, so a rename moves which name addresses it: the
/// name the update set resolves to the profile and the one it replaced resolves to nothing.
#[tokio::test]
async fn a_rename_moves_which_name_addresses_the_profile() {
    let router = emulator();
    let (_, created) = call(&router, "POST", "/profiles", Some(&created_profile())).await;
    let id = id_of(&created);

    let (status, updated) = call(
        &router,
        "PATCH",
        "/profiles/base-profile",
        Some(&json!({ "name": "renamed-profile" })),
    )
    .await;
    assert_eq!(status, 200, "rename answered {updated}");

    // The name the update set addresses the profile, with its whole body.
    let (status, read) = call(&router, "GET", "/profiles/renamed-profile", None).await;
    assert_eq!(status, 200, "read under the new name answered {read}");
    assert_eq!(read["id"], json!(id), "read under the new name: got {read}");
    assert_eq!(
        read["arn"], created["arn"],
        "a rename keeps the profile's ARN, got {read}"
    );
    assert_eq!(
        read["name"],
        json!("renamed-profile"),
        "read under the new name: got {read}"
    );

    // The name it replaced addresses nothing.
    let (status, refused) = call(&router, "GET", "/profiles/base-profile", None).await;
    assert_eq!(
        status, 404,
        "the replaced name must name no profile, got {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "the replaced name: got {refused}"
    );
    assert_eq!(
        refused["resourceType"],
        json!("Profile"),
        "the replaced name: got {refused}"
    );
    assert_eq!(
        refused["identifier"],
        json!("base-profile"),
        "the refusal echoes the identifier that was looked up, got {refused}"
    );

    // And the freed name is a name another profile can now take.
    let (status, second) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({ "name": "base-profile" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "the freed name must be available again, got {second}"
    );
    assert_ne!(
        second["id"], created["id"],
        "the freed name names the NEW profile, got {second}"
    );
}

/// "The new name of the profile. Must be unique within the account." A name another
/// profile holds is the modelled conflict, and a refused update changes nothing — not even
/// the members it carried beside the name.
#[tokio::test]
async fn a_name_another_profile_holds_is_refused_and_applies_nothing() {
    let router = emulator();
    let (_, created) = call(&router, "POST", "/profiles", Some(&created_profile())).await;
    let id = id_of(&created);
    let (status, other) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({ "name": "other-profile" })),
    )
    .await;
    assert_eq!(status, 201, "create the second profile: got {other}");

    let (status, refused) = call(
        &router,
        "PATCH",
        &format!("/profiles/{id}"),
        Some(&json!({ "name": "other-profile", "description": "edited description" })),
    )
    .await;
    assert_eq!(status, 409, "a taken name must conflict, got {refused}");
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "a taken name: got {refused}"
    );
    assert_eq!(
        duplicate_value(&refused),
        Some((
            "name".to_string(),
            "other-profile".to_string(),
            id_of(&other)
        )),
        "the conflict names the field, the value and the profile that holds it, got {refused}"
    );

    let (status, read) = call(&router, "GET", &format!("/profiles/{id}"), None).await;
    assert_eq!(status, 200, "read after the refusal: got {read}");
    assert_eq!(
        read["name"],
        json!("base-profile"),
        "a refused update keeps the stored name, got {read}"
    );
    assert_eq!(
        read["description"],
        json!("created description"),
        "a refused update applies none of its members, got {read}"
    );
    assert_eq!(
        instant(&read, "updatedAt"),
        instant(&created, "updatedAt"),
        "a refused update is not an update, got {read}"
    );

    // Setting the name the profile already holds is not a conflict with itself.
    let (status, same) = call(
        &router,
        "PATCH",
        &format!("/profiles/{id}"),
        Some(&json!({ "name": "base-profile" })),
    )
    .await;
    assert_eq!(
        status, 200,
        "a profile's own name is not a conflict, got {same}"
    );
    assert_eq!(
        same["name"],
        json!("base-profile"),
        "a profile's own name: got {same}"
    );
}

/// An identifier that names no profile of the region has nothing to update, which is the
/// modelled 404 — never an empty success.
#[tokio::test]
async fn an_identifier_that_names_no_profile_is_the_modelled_not_found() {
    let router = emulator();
    for (case, identifier) in [
        ("a name nothing holds", "absent-profile"),
        ("an id nothing holds", "0123456789abcdef0123"),
    ] {
        let (status, refused) = call(
            &router,
            "PATCH",
            &format!("/profiles/{identifier}"),
            Some(&json!({ "description": "edited description" })),
        )
        .await;
        assert_eq!(status, 404, "case {case:?}: got {refused}");
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            refused["identifier"],
            json!(identifier),
            "case {case:?}: the refusal echoes the identifier looked up, got {refused}"
        );
    }
}

/// "When the profile was last updated. Equal to createdAt until the first update." An
/// update that changes something moves it; one that carries nothing leaves it where it was.
#[tokio::test]
async fn updated_at_moves_with_an_update_that_changes_something() {
    let router = emulator();
    let (_, created) = call(&router, "POST", "/profiles", Some(&created_profile())).await;
    let id = id_of(&created);
    assert_eq!(
        instant(&created, "createdAt"),
        instant(&created, "updatedAt"),
        "a created profile has not been updated yet, got {created}"
    );

    let (status, untouched) = call(
        &router,
        "PATCH",
        &format!("/profiles/{id}"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(status, 200, "an empty update answered {untouched}");
    assert_eq!(
        instant(&untouched, "updatedAt"),
        instant(&created, "updatedAt"),
        "an update that changes nothing is not an update, got {untouched}"
    );

    let (status, updated) = call(
        &router,
        "PATCH",
        &format!("/profiles/{id}"),
        Some(&json!({ "description": "edited description" })),
    )
    .await;
    assert_eq!(status, 200, "the update answered {updated}");
    assert_eq!(
        updated["createdAt"], created["createdAt"],
        "an update does not move createdAt, got {updated}"
    );
    let created_at = instant(&updated, "createdAt");
    let updated_at = instant(&updated, "updatedAt");
    assert!(
        updated_at >= created_at,
        "updatedAt must not precede createdAt, got {updated_at:?} against {created_at:?}"
    );
}

/// The instant the timestamp member `member` of `body` names, as the pair that orders
/// chronologically.
///
/// Parsed rather than compared as text, because an RFC 3339 rendering leaves the
/// fractional-second component out of an instant that falls on the second: two such strings
/// order chronologically as the instants they name, which their bytes do not. A member that
/// is absent or is not a date-time string fails here rather than comparing as nothing.
fn instant(body: &Value, member: &str) -> (i64, u32) {
    let text = match &body[member] {
        Value::String(text) => text.clone(),
        other => panic!("{member} must be a date-time string, got {other} in {body}"),
    };
    let parsed = ::aws_smithy_types::DateTime::from_str(
        &text,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| panic!("{member} must be an RFC 3339 date-time: {error}"));
    (parsed.secs(), parsed.subsec_nanos())
}
