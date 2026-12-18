// SPDX-License-Identifier: CC0-1.0

//! The types a READ of a COMPOSITE alarm and of a LOG alarm report an alarm through: the
//! modelled `CompositeAlarm` / `LogAlarm` and the `CreationId` beside it.
//!
//! HAND-WRITTEN, not rendered from the model, for the reason
//! [`super::reported_metric_alarm_types`] states for a metric alarm: the member these types add
//! is in no shape of the model, so a model refresh must not be able to drop it, and
//! `#[smithy_macros::smithy(shape = …)]` admits only the member list the model declares. Every
//! KIND of alarm this service holds therefore reports its creation identity through a wrapper of
//! this form, so no reader of one kind answers with a member set the other kinds' readers do not.
//!
//! RECORDED behaviour, not modelled: neither `CompositeAlarm` nor `LogAlarm` as this model
//! declares them carries a `CreationId` member
//! (`smithy_query(query="shape",shape="CompositeAlarm",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`),
//! while CloudWatch reports one on every read of an alarm. The model's own members keep the
//! indices the derive gives them, so a later model refresh that declares `CreationId` only has to
//! move the member onto the modelled shape and these wrappers disappear.

use super::*;

/// The `CreationId` member of a composite alarm, appended AFTER the member list the model
/// declares for `CompositeAlarm` (which occupies indices 0..=19).
const M_COMPOSITE_CREATION_ID: ::aws_smithy_schema::Schema =
    ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.cloudwatch#CompositeAlarm$CreationId",
            "com.amazonaws.cloudwatch",
            "CreationId",
        ),
        ::aws_smithy_schema::ShapeType::String,
        "CreationId",
        20,
    );

/// The `CreationId` member of a log alarm, appended AFTER the member list the model declares for
/// `LogAlarm` (which occupies indices 0..=23).
const M_LOG_CREATION_ID: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_member(
    ::aws_smithy_schema::ShapeId::from_static(
        "com.amazonaws.cloudwatch#LogAlarm$CreationId",
        "com.amazonaws.cloudwatch",
        "CreationId",
    ),
    ::aws_smithy_schema::ShapeType::String,
    "CreationId",
    24,
);

/// One composite alarm as a READ of it reports it: the modelled [`CompositeAlarm`] and the
/// `CreationId` beside it ([`M_COMPOSITE_CREATION_ID`]).
#[derive(Debug, Clone, Default)]
pub struct ReportedCompositeAlarm {
    /// The alarm, as the model declares it.
    pub alarm: CompositeAlarm,
    /// The `CreationId` of the write that created the alarm, absent on a read that reports
    /// less than the full alarm.
    pub creation_id: Option<String>,
}

impl ReportedCompositeAlarm {
    /// The schema of the alarm this type reports, which is the MODEL's own `CompositeAlarm`
    /// schema: the member beside it is written through [`M_COMPOSITE_CREATION_ID`], so the shape
    /// identity, and with it the name every protocol gives the element, stays the modelled one.
    pub const SCHEMA: ::aws_smithy_schema::Schema = CompositeAlarm::SCHEMA;
}

impl ::aws_smithy_schema::serde::SerializableStruct for ReportedCompositeAlarm {
    fn serialize_members(
        &self,
        serializer: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        ::aws_smithy_schema::serde::SerializableStruct::serialize_members(&self.alarm, serializer)?;
        if let Some(creation_id) = self.creation_id.as_deref() {
            serializer.write_string(&M_COMPOSITE_CREATION_ID, creation_id)?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for ReportedCompositeAlarm {
    /// Reads the modelled alarm and nothing else: `CreationId` is a member only a RESPONSE
    /// carries, so a value read off the wire has none to report.
    fn deserialize(
        deserializer: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        Ok(Self {
            alarm:
                <CompositeAlarm as ::aws_smithy_schema_server::DeserializableStruct>::deserialize(
                    deserializer,
                )?,
            creation_id: None,
        })
    }
}

/// One log alarm as a READ of it reports it: the modelled [`LogAlarm`] and the `CreationId`
/// beside it ([`M_LOG_CREATION_ID`]).
#[derive(Debug, Clone, Default)]
pub struct ReportedLogAlarm {
    /// The alarm, as the model declares it.
    pub alarm: LogAlarm,
    /// The `CreationId` of the write that created the alarm, absent on a read that reports
    /// less than the full alarm.
    pub creation_id: Option<String>,
}

impl ReportedLogAlarm {
    /// The schema of the alarm this type reports, which is the MODEL's own `LogAlarm` schema,
    /// for the reason [`ReportedCompositeAlarm::SCHEMA`] states.
    pub const SCHEMA: ::aws_smithy_schema::Schema = LogAlarm::SCHEMA;
}

impl ::aws_smithy_schema::serde::SerializableStruct for ReportedLogAlarm {
    fn serialize_members(
        &self,
        serializer: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        ::aws_smithy_schema::serde::SerializableStruct::serialize_members(&self.alarm, serializer)?;
        if let Some(creation_id) = self.creation_id.as_deref() {
            serializer.write_string(&M_LOG_CREATION_ID, creation_id)?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for ReportedLogAlarm {
    /// Reads the modelled alarm and nothing else, as [`ReportedCompositeAlarm`] does.
    fn deserialize(
        deserializer: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        Ok(Self {
            alarm: <LogAlarm as ::aws_smithy_schema_server::DeserializableStruct>::deserialize(
                deserializer,
            )?,
            creation_id: None,
        })
    }
}
