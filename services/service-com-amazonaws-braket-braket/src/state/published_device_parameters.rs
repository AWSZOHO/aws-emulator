// SPDX-License-Identifier: CC0-1.0

//! The `deviceParameters` SCHEMA a published device-capability document carries.
//!
//! A capability document's `deviceParameters` section is the schema of the
//! device-parameters MODEL a task for that device carries a document of: the model the
//! device's own parameters-schema name designates, whose documents
//! [`super::device_parameters`] builds and the read paths report. A client reads the
//! section BEFORE it submits anything, to decide whether its own `deviceParameters`
//! document is one the device accepts — so what the section states is that model's
//! members, the schema headers a document defaults to and the member every document must
//! carry, not that any document whatsoever will do.
//!
//! Everything in it is derived from that one parameters-schema name
//! ([`super::device_parameters::parameters_schema_for`]), so the schema a device publishes
//! and the document the service builds for a task on that device are the same model: a
//! client that validates against the published section accepts exactly the documents this
//! service reports.
//!
//! The members are therefore the ones [`super::device_parameters`] builds for EVERY device
//! — a task states its program's register in the gate-model paradigm parameters whatever
//! device it names, because that is the document this service builds, reports and runs a
//! task under. A member some provider's own published model carries instead is deliberately
//! not published here: a section describing a document this service neither builds nor
//! accepts would send a client to validate against a contract nothing behind it enforces,
//! which is the defect this section used to have in its widest form.

use super::device_parameters::{
    DISABLE_QUBIT_REWIRING_DEFAULT, GATE_MODEL_PARAMETERS_SCHEMA, SCHEMA_VERSION,
};

/// The JSON Schema dialect a published schema document is written in.
const SCHEMA_DIALECT: &str = "http://json-schema.org/draft-07/schema#";

/// The model of the schema header every Braket device-schema document leads with, and the
/// reference a member of that type is published as.
const SCHEMA_HEADER_MODEL: &str = "BraketSchemaHeader";
/// See [`SCHEMA_HEADER_MODEL`].
const SCHEMA_HEADER_REF: &str = "#/definitions/BraketSchemaHeader";
/// The model of the gate-model paradigm parameters a device-parameters document states the
/// program's register in, and the reference it is published as.
const PARADIGM_MODEL: &str = "GateModelParameters";
/// See [`PARADIGM_MODEL`].
const PARADIGM_REF: &str = "#/definitions/GateModelParameters";
/// The member of a device-parameters document that states the paradigm parameters — the one
/// member a document cannot leave out, because it is what states the program's register.
const PARADIGM_MEMBER: &str = "paradigmParameters";

/// The schema of the device-parameters document published under `parameters_schema`.
///
/// The members are the document's own: the `braketSchemaHeader` that names the model, which
/// defaults to `parameters_schema` itself, and the paradigm parameters a program's register
/// is stated in — the qubit count it declares and whether the device may rewire it. Both
/// models the document is built out of are carried under `definitions` and referenced, as a
/// published Braket schema document carries them.
pub(super) fn published_schema(parameters_schema: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "$schema": SCHEMA_DIALECT,
        "title": model_name(parameters_schema),
        "type": "object",
        "properties": {
            "braketSchemaHeader": {
                "default": schema_header(parameters_schema),
                "allOf": [{ "$ref": SCHEMA_HEADER_REF }],
            },
            PARADIGM_MEMBER: { "$ref": PARADIGM_REF },
        },
        "required": [PARADIGM_MEMBER],
        "definitions": {
            "BraketSchemaHeader": {
                "title": SCHEMA_HEADER_MODEL,
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "version": { "type": "string" },
                },
                "required": ["name", "version"],
            },
            "GateModelParameters": {
                "title": PARADIGM_MODEL,
                "type": "object",
                "properties": {
                    "braketSchemaHeader": {
                        "default": schema_header(GATE_MODEL_PARAMETERS_SCHEMA),
                        "allOf": [{ "$ref": SCHEMA_HEADER_REF }],
                    },
                    "qubitCount": { "type": "integer" },
                    "disableQubitRewiring": {
                        "type": "boolean",
                        "default": DISABLE_QUBIT_REWIRING_DEFAULT,
                    },
                },
                "required": ["qubitCount"],
            },
        },
    })
}

/// The schema header a document of `schema` leads with, as the header the service writes
/// into such a document.
fn schema_header(schema: &str) -> ::serde_json::Value {
    ::serde_json::json!({ "name": schema, "version": SCHEMA_VERSION })
}

/// The model a Braket device-schema name designates: the schemas are named after the model
/// they describe, with the model's words separated by underscores in the name's last
/// segment — so `...simulators.gate_model_simulator_device_parameters` is the model
/// `GateModelSimulatorDeviceParameters` and `...dwave.dwave_device_parameters` is
/// `DwaveDeviceParameters`.
fn model_name(schema: &str) -> String {
    schema
        .split('.')
        .next_back()
        .unwrap_or(schema)
        .split('_')
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::Value;
    use std::time::Duration;

    use super::super::quantum_simulation::TaskMeasurements;
    use super::super::{device_parameters, seeded_devices};

    /// The members a published schema describes, in the order it describes them.
    fn described(schema: &Value, case: &str) -> Vec<String> {
        schema["properties"]
            .as_object()
            .unwrap_or_else(|| {
                panic!("case {case}: a published schema describes its members: {schema}")
            })
            .keys()
            .cloned()
            .collect()
    }

    /// The members a document carries.
    fn carried(document: &Value, case: &str) -> Vec<String> {
        document
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: expected a document, got {document}"))
            .keys()
            .cloned()
            .collect()
    }

    /// The members of `document` the published `schema` says nothing about — what a client
    /// validating against the published section could not place.
    fn undescribed(schema: &Value, document: &Value, case: &str) -> Vec<String> {
        let described = described(schema, case);
        carried(document, case)
            .into_iter()
            .filter(|member| !described.contains(member))
            .collect()
    }

    fn run_of(qubit_count: usize) -> TaskMeasurements {
        TaskMeasurements {
            qubit_count,
            measured_qubits: (0..qubit_count).collect(),
            rows: vec![vec![0; qubit_count]],
            duration: Duration::from_millis(1),
        }
    }

    /// RULE: the `deviceParameters` section of a published capability document is the schema
    /// of the device-parameters model that device's documents are instances of — it names
    /// that model, defaults its schema header to the device's own parameters-schema name,
    /// describes the members such a document carries and requires the one it cannot leave
    /// out — so the document the service reports for a task on that device satisfies it.
    ///
    /// The table is the whole published inventory, whose rows differ in device type,
    /// provider (the segment the schema name is built from, a separator in it included),
    /// action family and qubit count, and the program's register is varied per row so the
    /// document checked is not one fixed document.
    #[test]
    fn a_published_section_is_the_schema_of_the_device_s_own_parameters_document() {
        let mut models: Vec<String> = Vec::new();
        for (index, (arn, device)) in seeded_devices().iter().enumerate() {
            let case = format!("device {arn}");
            let document: Value = ::serde_json::from_str(&device.device_capabilities)
                .unwrap_or_else(|error| panic!("case {case}: not JSON ({error})"));
            let section = document
                .get("deviceParameters")
                .unwrap_or_else(|| panic!("case {case}: no deviceParameters: {document}"));
            let schema_name = device_parameters::parameters_schema(device);

            // The section names the device's own parameters model and defaults the
            // document's schema header to that device's parameters-schema name.
            assert_eq!(
                section["title"].as_str(),
                Some(model_name(&schema_name).as_str()),
                "case {case}: expected the model of {schema_name}, got {section}"
            );
            assert_eq!(
                section["properties"]["braketSchemaHeader"]["default"],
                ::serde_json::json!({ "name": schema_name, "version": SCHEMA_VERSION }),
                "case {case}: expected the device's own schema header, got {section}"
            );
            models.push(model_name(&schema_name));

            // The one member such a document cannot leave out is the paradigm parameters:
            // they are what states the program's register.
            assert_eq!(
                section["required"],
                ::serde_json::json!([PARADIGM_MEMBER]),
                "case {case}: expected the paradigm parameters to be required, got {section}"
            );

            // The document the service reports for a task on this device — the default
            // document, for a program whose register differs per row — is one the published
            // section describes: every member it carries is a member of the published
            // schema, the required one included, and so is every member of the paradigm
            // parameters it nests, which the section describes under its own definition.
            let reported = device_parameters::resolved(device, None, Some(&run_of(index + 1)));
            let reported: Value = ::serde_json::from_str(&reported)
                .unwrap_or_else(|error| panic!("case {case}: {reported} is not JSON: {error}"));
            assert!(
                undescribed(section, &reported, &case).is_empty(),
                "case {case}: expected the published schema {section} to describe every \
                 member of the reported document {reported}, got {:?}",
                undescribed(section, &reported, &case)
            );
            let paradigm = reported
                .get(PARADIGM_MEMBER)
                .unwrap_or_else(|| panic!("case {case}: no {PARADIGM_MEMBER}: {reported}"));
            let paradigm_schema = &section["definitions"][PARADIGM_MODEL];
            assert!(
                undescribed(paradigm_schema, paradigm, &case).is_empty(),
                "case {case}: expected the published {PARADIGM_MODEL} {paradigm_schema} to \
                 describe every member of {paradigm}, got {:?}",
                undescribed(paradigm_schema, paradigm, &case)
            );

            // The register the program declares is published as the integer it is, and the
            // rewiring switch as the boolean whose published default is the one the service
            // applies — so a client reads the same document the service builds.
            assert_eq!(
                paradigm_schema["properties"]["qubitCount"]["type"].as_str(),
                Some("integer"),
                "case {case}: expected the register to be an integer, got {paradigm_schema}"
            );
            assert_eq!(
                paradigm["qubitCount"].as_u64(),
                Some(index as u64 + 1),
                "case {case}: expected the program's register, got {paradigm}"
            );
            assert_eq!(
                paradigm_schema["properties"]["disableQubitRewiring"]["default"].as_bool(),
                paradigm["disableQubitRewiring"].as_bool(),
                "case {case}: expected the published default to be the one the service \
                 applies, got {paradigm_schema} and {paradigm}"
            );
        }

        // The table spans the families: a device-parameters model per provider, and the
        // simulators' own, rather than one model for the whole inventory.
        models.sort_unstable();
        models.dedup();
        assert!(
            models.len() > 1 && models.iter().any(|model| model == "DwaveDeviceParameters"),
            "case the published catalog: expected a parameters model per device family, \
             including the provider whose ARN segment carries a separator, got {models:?}"
        );
    }
}
