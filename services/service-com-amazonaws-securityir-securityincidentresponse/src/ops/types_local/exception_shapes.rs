// SPDX-License-Identifier: CC0-1.0

//! The error shapes this service's handlers answer with that no generated `types/`
//! module carries, declared from the crate's own Smithy model.
//!
//! WHY THEY LIVE HERE. The model binds all of this service's errors to the SERVICE
//! shape, so no operation declares any of them, and the scaffold's type generator
//! renders only the shapes it reaches from an operation's input, output and own error
//! list. The two declared below are therefore shapes no `types/<...>_types.rs`
//! carries. They are modelled shapes all the same, so they are declared the way every
//! other modelled shape in this crate is: `#[smithy_macros::smithy(shape = …)]`
//! against the model file, which is what gives each one its shape id, its member
//! names, its error class and the HTTP status the model states for it. Nothing about
//! the wire is written out by hand.
//!
//! The module is reached through [`crate::service::types_local`] rather than through
//! `types/mod.rs`, because that file carries `@generated`: a model update rewrites it
//! listing exactly the modules the generator rendered, so a `mod` line added to it
//! does not survive one. An operation picks these names up with
//! `use crate::service::types_local::*;` beside its `use super::types::*;`.
//!
//! What each refusal CARRIES is not decided here: each operation words its own, and
//! each operation's error enum says which of its variants a verdict travels in.
#![allow(unused_imports)]

use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-securityir-securityincidentresponse.json");

/// The service's common server error. SERVER error, HTTP 500, retryable, with a
/// `@required` message and an OPTIONAL `retryAfterSeconds` bound to the `Retry-After`
/// response header.
#[smithy_macros::smithy(shape = "com.amazonaws.securityir#InternalServerException")]
#[derive(Debug, Clone, Default)]
pub struct InternalServerException {
    pub message: String,
    pub retry_after_seconds: Option<i32>,
}

/// The refusal for a request that would take the caller past a quota. Client error,
/// HTTP 402, with a `@required` message and the `@required` identity of the resource
/// and the quota that was reached.
#[smithy_macros::smithy(shape = "com.amazonaws.securityir#ServiceQuotaExceededException")]
#[derive(Debug, Clone, Default)]
pub struct ServiceQuotaExceededException {
    pub message: String,
    pub resource_id: String,
    pub resource_type: String,
    pub service_code: String,
    pub quota_code: String,
}

#[cfg(test)]
mod tests {
    //! Every error shape this service's handlers answer with, checked against the model
    //! the crate ships.
    //!
    //! RULE under test: each one is declared EXACTLY ONCE, from that model, and the one
    //! declaration carries the shape's whole member set as the model states it — whether
    //! the generator renders it (`types/shared_types.rs`) or this module declares it
    //! because the generator reaches it from no operation. The rows span the class:
    //! both declaring modules, both error kinds, the five statuses this service answers,
    //! member counts from one to five, an optional member, a header-bound member and a
    //! list-valued one.
    //!
    //! What a row asserts the declaration against is the model, never a second
    //! hand-written copy of it: a refresh that drops a shape, renames a member or makes
    //! one optional fails here instead of silently answering a member AWS does not state.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is JSON no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-securityir-securityincidentresponse.json"
    );

    /// One error shape a handler of this service answers with.
    #[derive(Debug)]
    struct ErrorShape {
        /// The shape id the one declaration names.
        shape_id: &'static str,
        /// `std::any::type_name` of the declaration the handlers' imports resolve the
        /// name to.
        resolved: &'static str,
        /// The tail of the module path that declaration is written in.
        declared_in: &'static str,
        /// `smithy.api#error`: which side the model blames.
        error_kind: &'static str,
        /// `smithy.api#httpError`: the status the model states.
        http_error: u64,
        /// Every member the declaration states, as the MODEL spells it, paired with
        /// whether the model marks it `@required`.
        members: &'static [(&'static str, bool)],
    }

    /// Every error shape the handlers answer with, each row built by naming the
    /// declaration's fields exhaustively, so a field added to or dropped from a
    /// declaration stops compiling here rather than drifting from the row's member list.
    fn error_shapes() -> Vec<ErrorShape> {
        // Declared in THIS module: the model binds them to the service shape and the
        // generator reaches them from no operation's input, output or own error list.
        let internal_server = InternalServerException {
            message: String::new(),
            retry_after_seconds: None,
        };
        let service_quota_exceeded = ServiceQuotaExceededException {
            message: String::new(),
            resource_id: String::new(),
            resource_type: String::new(),
            service_code: String::new(),
            quota_code: String::new(),
        };
        // Rendered by the generator, so NOT restated here: the one declaration of each
        // is the generated one, and a row that resolved into this module instead would
        // mean the same shape was declared twice.
        let access_denied = AccessDeniedException {
            message: String::new(),
        };
        let resource_not_found = ResourceNotFoundException {
            message: String::new(),
        };
        let validation = ValidationException {
            message: String::new(),
            reason: String::new(),
            field_list: None,
        };
        let _ = (
            &internal_server,
            &service_quota_exceeded,
            &access_denied,
            &resource_not_found,
            &validation,
        );

        vec![
            ErrorShape {
                shape_id: "com.amazonaws.securityir#InternalServerException",
                resolved: std::any::type_name::<InternalServerException>(),
                declared_in: "::types_local::exception_shapes::InternalServerException",
                error_kind: "server",
                http_error: 500,
                members: &[("message", true), ("retryAfterSeconds", false)],
            },
            ErrorShape {
                shape_id: "com.amazonaws.securityir#ServiceQuotaExceededException",
                resolved: std::any::type_name::<ServiceQuotaExceededException>(),
                declared_in: "::types_local::exception_shapes::ServiceQuotaExceededException",
                error_kind: "client",
                http_error: 402,
                members: &[
                    ("message", true),
                    ("resourceId", true),
                    ("resourceType", true),
                    ("serviceCode", true),
                    ("quotaCode", true),
                ],
            },
            ErrorShape {
                shape_id: "com.amazonaws.securityir#AccessDeniedException",
                resolved: std::any::type_name::<AccessDeniedException>(),
                declared_in: "::types::shared_types::AccessDeniedException",
                error_kind: "client",
                http_error: 403,
                members: &[("message", true)],
            },
            ErrorShape {
                shape_id: "com.amazonaws.securityir#ResourceNotFoundException",
                resolved: std::any::type_name::<ResourceNotFoundException>(),
                declared_in: "::types::shared_types::ResourceNotFoundException",
                error_kind: "client",
                http_error: 404,
                members: &[("message", true)],
            },
            ErrorShape {
                shape_id: "com.amazonaws.securityir#ValidationException",
                resolved: std::any::type_name::<ValidationException>(),
                declared_in: "::types::shared_types::ValidationException",
                error_kind: "client",
                http_error: 400,
                members: &[("message", true), ("reason", true), ("fieldList", false)],
            },
        ]
    }

    /// The shapes the model declares, by shape id.
    fn model_shapes() -> serde_json::Map<String, serde_json::Value> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        model["shapes"]
            .as_object()
            .cloned()
            .expect("a Smithy model declares shapes")
    }

    /// RULE: every error shape the handlers answer with is a shape of the model, with the
    /// error kind and HTTP status the model states.
    #[test]
    fn every_error_shape_is_declared_by_the_model_with_its_stated_status() {
        let shapes = model_shapes();
        let rows = error_shapes();
        assert!(
            !rows.is_empty(),
            "case this service's error surface: expected error shapes to hold to, got none"
        );

        for row in &rows {
            let shape = shapes.get(row.shape_id).unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the model to declare the shape this crate declares, \
                     got no such shape",
                    row.shape_id
                )
            });
            let traits = shape["traits"]
                .as_object()
                .unwrap_or_else(|| panic!("case {:?}: expected traits on it", row.shape_id));
            let error_kind = traits.get("smithy.api#error").and_then(|t| t.as_str());
            assert_eq!(
                error_kind,
                Some(row.error_kind),
                "case {:?}: expected the model to blame {:?}, got {error_kind:?}",
                row.shape_id,
                row.error_kind
            );
            let http_error = traits.get("smithy.api#httpError").and_then(|t| t.as_u64());
            assert_eq!(
                http_error,
                Some(row.http_error),
                "case {:?}: expected the model's status {}, got {http_error:?}",
                row.shape_id,
                row.http_error
            );
        }
    }

    /// RULE: the one declaration carries the shape's WHOLE member set as the model
    /// states it — the same names, and the same ones `@required`.
    #[test]
    fn every_error_shape_declares_the_members_the_model_states() {
        let shapes = model_shapes();
        for row in &error_shapes() {
            let members = shapes[row.shape_id]["members"]
                .as_object()
                .unwrap_or_else(|| panic!("case {:?}: expected modelled members", row.shape_id));

            let mut modelled: Vec<(String, bool)> = members
                .iter()
                .map(|(name, member)| {
                    let required = member["traits"]
                        .as_object()
                        .is_some_and(|traits| traits.contains_key("smithy.api#required"));
                    (name.clone(), required)
                })
                .collect();
            modelled.sort();
            let mut declared: Vec<(String, bool)> = row
                .members
                .iter()
                .map(|(name, required)| ((*name).to_string(), *required))
                .collect();
            declared.sort();

            assert_eq!(
                declared, modelled,
                "case {:?}: expected the declaration to carry the model's members (name, \
                 required), got {declared:?} against {modelled:?}",
                row.shape_id
            );
        }
    }

    /// RULE: each error shape is declared EXACTLY ONCE — the name the handlers' imports
    /// resolve is the module that owns the shape, and no other module declares it too.
    ///
    /// This is the one thing no wire test can see: two declarations of a shape reachable
    /// through two glob imports is an AMBIGUITY in Rust, so a shape this module restates
    /// after the generator starts rendering it stops the crate compiling, and a shape the
    /// generator stops rendering that this module does NOT declare does the same.
    #[test]
    fn every_error_shape_resolves_to_its_one_declaring_module() {
        for row in &error_shapes() {
            assert!(
                row.resolved.ends_with(row.declared_in),
                "case {:?}: expected the name to resolve to the declaration in {:?}, got {:?}",
                row.shape_id,
                row.declared_in,
                row.resolved
            );
        }
    }
}
