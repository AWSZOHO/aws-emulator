// SPDX-License-Identifier: CC0-1.0

//! How a failure this service RAISES names its error shape on the wire.
//!
//! # The rule
//!
//! A modelled error this service answers with names its shape in the body's `__type`
//! discriminator by the FULLY QUALIFIED shape id — the shape's name under the namespace this
//! service's own front end declares its shapes in ([`WIRE_NAMESPACE`]), which is not the
//! namespace its published Smithy model carries. Every recorded failure of this API that an
//! operation itself raised shows that form: a lookup of an environment whose identifier the
//! service refuses answers `__type`
//! `com.amazon.truenorthfrontendservice#ValidationException`, and a create that resolves to
//! a framework nothing holds answers
//! `com.amazon.truenorthfrontendservice#ResourceNotFoundException`. The namespace is not part
//! of the shape's NAME — no SDK reads it as one — but it is what this service's wire carries,
//! and a client that reads the whole value sees it.
//!
//! A refusal the framework's own request validation states ahead of any handler keeps the
//! BARE shape name, which is the form the recorded constraint refusals of this API carry: that
//! envelope is written by the validator in front of the service rather than by the service, and
//! it travels a different path through the framework (the pre-dispatch renderer), so nothing
//! here reaches it.
//!
//! # Why a service needs this
//!
//! The framework's shared renderer writes the error code the operation's error channel
//! resolved — the bare shape name — and `vendor/` is read-only, so the qualified form is
//! stated at the seam this crate owns over the answers it writes: [`crate::service`]'s
//! `serialize_error`, which every modelled failure of this service passes through.
//!
//! A shape this service's model does NOT declare — the framework's own synthetic shapes, which
//! no model carries — keeps the name it was rendered with: the namespace states where a shape
//! is DECLARED, so qualifying such a name would name a shape that does not exist.

use aws_smithy_schema::Schema;

/// The namespace this service's own front end declares its shapes under, which the `__type`
/// of a failure it raises names an error shape of its model in. See the module docs for the
/// recorded bodies it comes from.
const WIRE_NAMESPACE: &str = "com.amazon.truenorthfrontendservice";

/// The namespace this service's Smithy model declares its own shapes under
/// (`smithy_query(query="service_info")`: the service shape is
/// `com.amazonaws.assurance#Assurance`).
///
/// It is how an error shape of the MODEL is told apart from one of the framework's synthetic
/// shapes (`smithy.framework#…`, which no model declares): only the former is named in
/// [`WIRE_NAMESPACE`].
const SERVICE_MODEL_NAMESPACE: &str = "com.amazonaws.assurance";

/// The form the BODY of a failure serialized from `error_schema` names its error shape in,
/// given the `error_code` the framework resolved for it (the shape's own name).
///
/// An error shape of this service's model is named by its shape id in [`WIRE_NAMESPACE`]; any
/// other shape keeps the name it was rendered with (see the module docs). IDEMPOTENT: a value
/// that already carries a namespace is read back to its name first, so two layers applying
/// this cannot report two namespaces for one failure.
pub(super) fn error_shape_id(error_schema: &Schema, error_code: &str) -> String {
    let name = ::service_common::error_type_locator::shape_named(error_code);
    if error_schema.shape_id().namespace() == SERVICE_MODEL_NAMESPACE {
        format!("{WIRE_NAMESPACE}#{name}")
    } else {
        error_code.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema::{ShapeId, ShapeType};

    /// An error shape of this service's model.
    static MODELLED: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.assurance#ResourceNotFoundException",
            "com.amazonaws.assurance",
            "ResourceNotFoundException",
        ),
        ShapeType::Structure,
        &[],
    );

    /// A synthetic shape of the framework, which no model declares.
    static SYNTHETIC: Schema = Schema::new_struct(
        ShapeId::from_static(
            "smithy.framework#NotImplemented",
            "smithy.framework",
            "NotImplemented",
        ),
        ShapeType::Structure,
        &[],
    );

    /// RULE: the body names an error shape of this service's MODEL by its shape id in the
    /// namespace this service's wire declares it under, and every other shape by the name it
    /// was rendered with. The rows differ along what the rule generalises over: which shape
    /// declares the error, and whether the rendered value already carries a namespace.
    #[test]
    fn a_modelled_error_shape_is_named_in_the_wire_namespace() {
        // (case, the shape the failure was serialized from, the rendered code, the `__type`)
        let rows: &[(&str, &Schema, &str, &str)] = &[
            (
                "a modelled error shape",
                &MODELLED,
                "ResourceNotFoundException",
                "com.amazon.truenorthfrontendservice#ResourceNotFoundException",
            ),
            (
                "another modelled error shape",
                &MODELLED,
                "ValidationException",
                "com.amazon.truenorthfrontendservice#ValidationException",
            ),
            (
                "a code that already carries a namespace",
                &MODELLED,
                "com.amazon.truenorthfrontendservice#ConflictException",
                "com.amazon.truenorthfrontendservice#ConflictException",
            ),
            (
                "a shape no model declares",
                &SYNTHETIC,
                "NotImplemented",
                "NotImplemented",
            ),
        ];

        for (case, schema, code, expected) in rows {
            let named = error_shape_id(schema, code);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected the body to name {expected:?}, got {named:?}"
            );
        }
    }
}
