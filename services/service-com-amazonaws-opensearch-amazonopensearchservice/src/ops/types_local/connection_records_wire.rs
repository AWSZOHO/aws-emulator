// SPDX-License-Identifier: CC0-1.0

//! The cross-cluster connection records this service ANSWERS with on the DESTINATION
//! owner's side — `InboundConnection` — and the answers that carry them.
//!
//! WHY THIS MODULE EXISTS. `InboundConnectionStatus$Message` is "information about the
//! connection" (`smithy_query(query="shape",shape="InboundConnectionStatus")`), and this
//! service reports that member WHATEVER the connection holds: the information it has about
//! a connection it put in place ([`crate::state::inbound_status_information`]), and an
//! explicit null where it has none. A client reads the member to decide whether a status
//! carries information, so a connection there is none about is reported with the member
//! null rather than without it.
//!
//! `#[smithy_macros::smithy(shape = ...)]` writes an optional member only where it holds a
//! value, so "present and null" cannot be expressed through the derive, and the records below
//! carry their own serializer instead — the same reason
//! [`super::package_records_wire`] exists, and written the same way.
//!
//! Nothing else about these answers is restated here. Each answer WRAPS the generated output
//! shape, and every member is written against the member schema the generated `*_SCHEMA`
//! static already carries, looked up by the member name the model gives it
//! ([`super::member_schema`]) — so no wire name, no shape id and no member order lives in this
//! crate a second time, and a model refresh keeps being the one place they come from.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`], for the reason that module's header gives.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::Schema;

use super::member_schema::{member, write_record, write_text, write_text_or_null};
use crate::ops::types::*;

/// `InboundConnectionStatus$Message` — the one member of a connection's inbound status
/// written whatever the status holds, as a null where a record has nothing to report.
const MESSAGE: &str = "Message";

/// One connection's inbound status as this service reports it: the code, and the
/// information about the connection written whatever the status holds.
pub struct InboundConnectionStatusRecord<'a>(pub &'a InboundConnectionStatus);

impl SerializableStruct for InboundConnectionStatusRecord<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let record = self.0;
        let m = |name: &str| {
            member(
                INBOUND_CONNECTION_STATUS_SCHEMA,
                "InboundConnectionStatus",
                name,
            )
        };
        // The model's own member order, so this answer is the derived one plus the member
        // the derive cannot write.
        write_text(s, m("StatusCode")?, &record.status_code)?;
        write_text_or_null(s, m(MESSAGE)?, &record.message)
    }
}

/// One connection as the destination owner's side reports it: every member
/// `InboundConnection` declares, with its status written through the record above.
pub struct InboundConnectionRecord<'a>(pub &'a InboundConnection);

impl SerializableStruct for InboundConnectionRecord<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let record = self.0;
        let m = |name: &str| member(INBOUND_CONNECTION_SCHEMA, "InboundConnection", name);
        write_record(s, m("LocalDomainInfo")?, &record.local_domain_info)?;
        write_record(s, m("RemoteDomainInfo")?, &record.remote_domain_info)?;
        write_text(s, m("ConnectionId")?, &record.connection_id)?;
        write_connection_status(s, m("ConnectionStatus")?, &record.connection_status)?;
        write_text(s, m("ConnectionMode")?, &record.connection_mode)
    }
}

/// Write the status a connection record carries, where it carries one.
fn write_connection_status(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<InboundConnectionStatus>,
) -> Result<(), SerdeError> {
    if let Some(record) = held {
        s.write_struct(member, &InboundConnectionStatusRecord(record))?;
    }
    Ok(())
}

/// Write the one connection record an answer carries, where it carries one.
fn write_connection(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<InboundConnection>,
) -> Result<(), SerdeError> {
    if let Some(record) = held {
        s.write_struct(member, &InboundConnectionRecord(record))?;
    }
    Ok(())
}

/// Write one page of connection records.
fn write_connection_list(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    page: &[InboundConnection],
) -> Result<(), SerdeError> {
    s.write_list(member, &|items| {
        for record in page {
            items.write_struct(INBOUND_CONNECTION_SCHEMA, &InboundConnectionRecord(record))?;
        }
        Ok(())
    })
}

/// `DescribeInboundConnections`'s answer: one page of the connections the destination
/// owner can see, and the token the next page is asked for with.
pub struct DescribeInboundConnectionsAnswer(pub DescribeInboundConnectionsOutput);

impl SerializableStruct for DescribeInboundConnectionsAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = |name: &str| {
            member(
                DESCRIBE_INBOUND_CONNECTIONS_OUTPUT_SCHEMA,
                "DescribeInboundConnectionsResponse",
                name,
            )
        };
        if let Some(page) = self.0.connections.as_deref() {
            write_connection_list(s, m("Connections")?, page)?;
        }
        write_text(s, m("NextToken")?, &self.0.next_token)
    }
}

/// `AcceptInboundConnection`'s answer: the accepted connection's record.
pub struct AcceptInboundConnectionAnswer(pub AcceptInboundConnectionOutput);

impl SerializableStruct for AcceptInboundConnectionAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            ACCEPT_INBOUND_CONNECTION_OUTPUT_SCHEMA,
            "AcceptInboundConnectionResponse",
            "Connection",
        )?;
        write_connection(s, m, &self.0.connection)
    }
}

/// `RejectInboundConnection`'s answer: the rejected connection's record.
pub struct RejectInboundConnectionAnswer(pub RejectInboundConnectionOutput);

impl SerializableStruct for RejectInboundConnectionAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            REJECT_INBOUND_CONNECTION_OUTPUT_SCHEMA,
            "RejectInboundConnectionResponse",
            "Connection",
        )?;
        write_connection(s, m, &self.0.connection)
    }
}

/// `DeleteInboundConnection`'s answer: the released connection's record.
pub struct DeleteInboundConnectionAnswer(pub DeleteInboundConnectionOutput);

impl SerializableStruct for DeleteInboundConnectionAnswer {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        let m = member(
            DELETE_INBOUND_CONNECTION_OUTPUT_SCHEMA,
            "DeleteInboundConnectionResponse",
            "Connection",
        )?;
        write_connection(s, m, &self.0.connection)
    }
}
