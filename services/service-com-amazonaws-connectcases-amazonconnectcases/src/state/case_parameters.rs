// SPDX-License-Identifier: CC0-1.0

//! The case parameters a request may set BESIDE its `fields` list.
//!
//! `CreateCase` and `UpdateCase` each take `title`, `status` and `customerId`
//! as parameters of their own as well as through `fields`: "You can set the
//! title here or as the `title` field in `fields`, but not both"
//! (`smithy_query(query="shape", shape="CreateCaseRequest")`, member `title`),
//! and the same sentence is written for `status` and for `customerId`.
//!
//! A case holds ONE set of field values, keyed by field id, so a parameter is a
//! second way of writing the system field of that name: it is folded into the
//! request's resolved field values here, and every rule the write paths apply
//! next — the mandatory fields of a create, a template's `requiredFields`, the
//! declared type of each field — is then applied to the whole set, whichever
//! way each value was written.

use super::*;

/// The reserved system field each top-level case parameter writes a value for,
/// as `(parameter, fieldId)`. Each id is one of [`RESERVED_SYSTEM_FIELDS`], so
/// the value is type-checked against that field's declared type exactly as a
/// value written through `fields` is.
pub const CASE_PARAMETER_FIELDS: &[(&str, &str)] = &[
    ("title", "title"),
    ("status", "status"),
    ("customerId", "customer_id"),
];

/// `values` with the request's top-level case parameters folded in, in the
/// order [`CASE_PARAMETER_FIELDS`] declares them, or the modelled 400 for a
/// request that sets one of them BOTH ways.
///
/// `member` is the request member the field values arrived in, so the refusal
/// names what a client has to fix. A parameter the request leaves out writes
/// nothing: an update that names only a title changes only the title, and the
/// values the case already holds for the other fields stay as they are.
pub fn with_case_parameters(
    member: &str,
    mut values: Vec<ResolvedFieldValue>,
    parameters: [Option<String>; 3],
) -> Result<Vec<ResolvedFieldValue>, ValidationException> {
    for ((parameter, field_id), written) in CASE_PARAMETER_FIELDS.iter().zip(parameters) {
        let Some(written) = written else {
            continue;
        };
        if values.iter().any(|value| value.id == *field_id) {
            return Err(ValidationException {
                message: format!(
                    "{parameter} is set both as a request parameter and as the {field_id} field \
                     of {member}; set it in one of them, not both."
                ),
            });
        }
        values.push(ResolvedFieldValue {
            id: (*field_id).to_string(),
            value: FieldValueUnion::stringValue(written),
        });
    }
    Ok(values)
}
