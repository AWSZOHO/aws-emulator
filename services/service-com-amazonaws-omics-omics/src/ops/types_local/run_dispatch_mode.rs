// SPDX-License-Identifier: CC0-1.0

//! The success a run read answers with: the modelled projection of the run, plus the
//! dispatch the run was started in.
//!
//! WHY THIS SHAPE IS WRITTEN HERE. The API answers a run read with `runMode` — the dispatch
//! the run was started in — and this service's on-disk model declares NO member for it on
//! `GetRunResponse` (`smithy_query(query="operation",operation="GetRun")`), so the member
//! cannot come from the derive: `#[smithy_macros::smithy(shape = ...)]` admits exactly the
//! model's member list, and a Rust field with no member behind it is a compile error.
//!
//! The answer is therefore written as a PAIR — the derived projection, which keeps the
//! model's own member schemas byte for byte, and the one member that stands outside the
//! model, appended by the serializer below. It lives in `types_local` rather than beside the
//! rendered `GetRunOutput` because every file under `src/ops/types/` carries `@generated`: a
//! declaration put there is rewritten by the next model refresh and lost, which is exactly
//! what happened to the previous one.
//!
//! Nothing about the modelled half of the body is restated here: the member names, the shape
//! ids, the member order and the constraints all keep coming from the model, through
//! `GetRunOutput`'s own derive, so a refresh that adds, drops or renames a member of the run
//! is carried by that derive alone.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};

use crate::ops::types::*;

/// `runMode` as a member of a run read's success.
///
/// Its shape id sits in a namespace of its OWN, so it can neither claim to be modelled nor
/// collide with a member the model may declare later, and its type is the string every
/// `RunMode` value is ([`crate::state::RUN_MODE_STANDARD`],
/// [`crate::state::RUN_MODE_BATCH`]). Its index is the one after the model's own members,
/// which keep the indices and the order the model gives them; the test below re-derives it
/// from the rendered shape, so a refresh that changes that member list is reported there
/// rather than leaving a stale index behind.
const M_RUN_MODE: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.omics.recorded#GetRunResponse$runMode",
        "com.amazonaws.omics.recorded",
        "runMode",
    ),
    ShapeType::String,
    "runMode",
    47,
);

/// The whole success `GetRun` answers with: every member the model declares on
/// `GetRunResponse`, plus the `runMode` the API reports beside them.
#[derive(Debug, Clone, Default)]
pub struct GetRunAnswer {
    /// The modelled projection of the run, as the model declares it.
    pub run: GetRunOutput,
    /// The dispatch the run was started in: standard for a run started on its own, batch for
    /// one a run batch submitted ([`crate::state::Run::run_mode`]).
    pub run_mode: String,
}

impl SerializableStruct for GetRunAnswer {
    /// The modelled members exactly as the derive writes them, then the one beside them.
    ///
    /// Each member's wire name is taken from the member schema handed to the serializer,
    /// which is why delegating writes the model's own names and this writes `runMode`.
    fn serialize_members(&self, serializer: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        self.run.serialize_members(serializer)?;
        serializer.write_string(&M_RUN_MODE, &self.run_mode)
    }
}

#[cfg(test)]
mod tests {
    use super::{GetRunAnswer, M_RUN_MODE};
    use crate::ops::types::GetRunOutput;
    use ::aws_smithy_schema::serde::SerializableStruct;

    /// RULE: the member beside the model's own is named `runMode`, is a string, and takes the
    /// index after the last member the model declares — so it stands outside the model's
    /// member list without displacing any of it. Re-derived from the RENDERED shape rather
    /// than from a copied number, so a refresh that adds or drops a member of the run is
    /// reported here.
    #[test]
    fn the_member_beside_the_model_follows_the_models_own_members() {
        let modelled = GetRunOutput::SCHEMA.members().len();
        assert_eq!(
            M_RUN_MODE.member_index(),
            Some(modelled),
            "case {:?}: expected the index after the model's {modelled} members, got {:?}",
            "runMode's index",
            M_RUN_MODE.member_index()
        );
        assert_eq!(
            M_RUN_MODE.member_name(),
            Some("runMode"),
            "case {:?}: expected the member the API answers, got {:?}",
            "runMode's name",
            M_RUN_MODE.member_name()
        );
    }

    /// RULE: the answer writes the modelled projection and then the one member beside it —
    /// the members the derive writes, in the model's order, with `runMode` last. Counted off
    /// a serializer that records what it was handed, so what is asserted is what the wire
    /// gets.
    #[test]
    fn the_answer_writes_the_modelled_members_and_then_the_one_beside_them() {
        let answer = GetRunAnswer {
            run: GetRunOutput {
                id: Some("1234567".to_string()),
                arn: Some("arn:aws:omics:us-east-1:000000000000:run/1234567".to_string()),
                ..GetRunOutput::default()
            },
            run_mode: crate::state::RUN_MODE_BATCH.to_string(),
        };
        let mut written = Written::default();
        answer
            .serialize_members(&mut written)
            .expect("the answer serializes");
        assert_eq!(
            written.members,
            vec![
                "arn".to_string(),
                "id".to_string(),
                "runMode".to_string()
            ],
            "case {:?}: expected the modelled members then runMode, got {:?}",
            "a batch run's answer",
            written.members
        );
    }

    /// A serializer that records the name of every member written through it and descends
    /// into nothing.
    #[derive(Default)]
    struct Written {
        members: Vec<String>,
    }

    impl Written {
        fn note(&mut self, schema: &::aws_smithy_schema::Schema) {
            self.members.push(
                schema
                    .member_name()
                    .unwrap_or("<not a member>")
                    .to_string(),
            );
        }
    }

    impl ::aws_smithy_schema::serde::ShapeSerializer for Written {
        fn write_struct(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &dyn SerializableStruct,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_list(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _write_elements: &dyn Fn(
                &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
            ) -> Result<(), ::aws_smithy_schema::serde::SerdeError>,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_map(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _write_entries: &dyn Fn(
                &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
            ) -> Result<(), ::aws_smithy_schema::serde::SerdeError>,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_boolean(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: bool,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_byte(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: i8,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_short(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: i16,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_integer(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: i32,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_long(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: i64,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_float(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: f32,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_double(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: f64,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_big_integer(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &::aws_smithy_types::BigInteger,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_big_decimal(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &::aws_smithy_types::BigDecimal,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_string(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &str,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_blob(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &[u8],
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_timestamp(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &::aws_smithy_types::DateTime,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_document(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
            _value: &::aws_smithy_types::Document,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }

        fn write_null(
            &mut self,
            schema: &::aws_smithy_schema::Schema,
        ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
            self.note(schema);
            Ok(())
        }
    }
}
