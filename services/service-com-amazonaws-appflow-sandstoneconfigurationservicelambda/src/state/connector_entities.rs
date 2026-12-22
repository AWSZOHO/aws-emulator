// SPDX-License-Identifier: CC0-1.0

//! The ENTITY a connector exposes, and the data model of the fields it carries — what
//! `DescribeConnectorEntity` reports: "details regarding the entity used with the connector,
//! with a description of the data model for each field in that entity"
//! (`smithy_query(query="doc", shape="DescribeConnectorEntity")`).
//!
//! An entity is queried AT the connector, so its fields exist only where its data does. The one
//! connector whose data lives in this process is Amazon S3 — the single object store every
//! service of this emulator writes an object to — and an entity of it is a LOCATION in that
//! store: the bucket, and after the first separator the object key or the prefix under it
//! ([`entity_location`]). Its fields are the fields the records at that location carry, read out
//! of the objects themselves ([`super::fields_of_objects`]), so nothing reported here is
//! invented. Every other connector is an application endpoint this emulator makes no outbound
//! connection to, so no entity of one is described at all.
//!
//! Nothing about an entity depends on the `apiVersion` a request may carry: that is "the version
//! of the API that's used by the connector" (`smithy_query(query="doc",
//! shape="DescribeConnectorEntityRequest", member="apiVersion")`), and the object store connector
//! is reached through no versioned connector API.
//!
//! AppFlow reads a caller's bucket as its OWN service principal
//! ([`super::APPFLOW_SERVICE_PRINCIPAL`]), never as the caller, so what that bucket's policy
//! grants that principal decides whether the read happens: a location the policy does not admit is
//! answered with what the OBJECT STORE answered — its status and its error code — wrapped in the
//! sentence AppFlow words for a connector it could not retrieve data from
//! ([`connector_retrieval_failed`]).
//!
//! A name that addresses no location of the store AT ALL is a different class: the bucket it names
//! is not one this account holds, or nothing is stored under the path within it, so there is
//! nothing for the connector to be asked about and the REQUEST is what names an unusable path.
//! AppFlow reports that as the request failure it is ([`invalid_object_store_path`], carried in
//! the operation's own request-failure envelope, [`super::request_failed_due_to`]) rather than as a
//! connector-endpoint fault: the two have opposite remediation — a connector fault says the
//! endpoint is unhealthy and the call may be retried, an unusable path says the request itself
//! must change.

use crate::ops::types::{
    ConnectorEntityField, DestinationFieldProperties, FieldTypeDetails, SourceFieldProperties,
    SupportedFieldTypeDetails,
};

/// The `ConnectorType` whose entities are locations of this emulator's own object store
/// (`smithy_query(query="shape", shape="ConnectorType")`).
pub const CONNECTOR_TYPE_S3: &str = "S3";

/// What the connector answered an ask AppFlow could not complete: the HTTP status its answer
/// carried and the error code it named, both of which the sentence AppFlow words quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorRefusal {
    pub status: u16,
    pub code: &'static str,
}

/// Why no entity could be described.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityNotRetrieved {
    /// The connector answered the ask with a refusal of its own, which AppFlow reports as the
    /// connector-endpoint failure it is.
    Refused(ConnectorRefusal),
    /// The name addresses no location of the object store at all, so there was nothing to ask
    /// the connector about: the REQUEST names an unusable path.
    NoSuchLocation,
    /// This process holds no object store at all, so the ask was never made: nothing is known
    /// about the entity, and nothing about it is reported.
    StoreUnreachable,
}

/// What the object store answers a read its policy does not admit, as that service states the
/// code and the status for itself.
const ACCESS_DENIED: ConnectorRefusal = ConnectorRefusal {
    status: ::service_com_amazonaws_s3_amazons3::state::ACCESS_DENIED_STATUS,
    code: ::service_com_amazonaws_s3_amazons3::state::ACCESS_DENIED_CODE,
};

/// The reason an entity name that addresses no location of the object store is refused with,
/// as the operation's request-failure envelope carries it ([`super::request_failed_due_to`]).
///
/// Fixed text plus the one variable part: the path the request named, verbatim, which is what a
/// caller has to correct.
#[must_use]
pub fn invalid_object_store_path(entity_name: &str) -> String {
    format!("Invalid S3 bucket path {entity_name}")
}

/// The sentence AppFlow words when the connector refused the ask for an entity's data model.
///
/// A refusal the CONNECTOR answered is not a defect in the request, so it opens with the
/// connector-communication opening every such failure of this service opens with
/// ([`super::connector_communication_failure`]) and then states what AppFlow could not do and
/// what the connector answered: the connector it asked, named in lower case as AppFlow names it
/// there, and the status and error code of that answer.
pub fn connector_retrieval_failed(connector_type: &str, refusal: ConnectorRefusal) -> String {
    super::connector_communication_failure(&format!(
        "Failed to retrieve data from {connector}. Status Code: {status}, Error Code: {code}",
        connector = connector_type.to_lowercase(),
        status = refusal.status,
        code = refusal.code,
    ))
}

/// The sentence AppFlow words for an entity of a connector whose endpoint is not in this
/// process: no outbound connection is made to it, so its data model is not known.
///
/// The same account a flow run gives of an endpoint it does not reach
/// ([`super::EXECUTION_NOT_PERFORMED_MESSAGE`]): the emulator reports that nothing was retrieved
/// rather than a data model nothing read.
pub const CONNECTOR_ENDPOINT_NOT_REACHED: &str = "This emulator does not connect to connector endpoints so the data model of this entity was not retrieved.";

/// What a read reports when there is no object store in this process to ask at all — an
/// emulator this service is mounted in alone, which is a fault of this emulator rather than
/// anything about the request.
pub const OBJECT_STORE_NOT_REACHED: &str = "The Amazon S3 object store is not reachable from this emulator so the data model of this entity was not retrieved.";

/// The bucket and the path an entity of the object-store connector names.
///
/// The name is the LOCATION of the data: the object-store URI scheme leads it where it carries
/// one, then the bucket, then after the first separator the object key or the prefix under it —
/// so `s3://b/k`, `/b/k` and `b/k` all name the same object, and a name carrying no separator at
/// all names the bucket alone.
fn entity_location(entity_name: &str) -> (&str, &str) {
    let path = entity_name
        .strip_prefix(OBJECT_STORE_URI_SCHEME)
        .unwrap_or(entity_name)
        .trim_start_matches('/');
    path.split_once('/').unwrap_or((path, ""))
}

/// How an Amazon S3 location is written as a URI, which a caller may name an entity by.
const OBJECT_STORE_URI_SCHEME: &str = "s3://";

/// The data model of the fields the entity `entity_name` carries, read out of this emulator's
/// own object store.
///
/// The objects read are the one the path addresses, or — where it addresses no object — every
/// object under it as a prefix, in key order, so the entity of a folder is the records the files
/// in it carry. The read is bounded by [`super::MAX_SCHEMA_SOURCE_OBJECTS`] and
/// [`super::MAX_SCHEMA_SOURCE_BYTES`], and the store's guard is held only to copy the bodies and
/// the policy document out — every judgement over them is made after it is dropped, exactly as a
/// flow run's is.
pub fn s3_entity_fields<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    entity_name: &str,
) -> Result<Vec<ConnectorEntityField>, EntityNotRetrieved> {
    let (bucket, path) = entity_location(entity_name);
    let Some(object_store) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine)
    else {
        return Err(EntityNotRetrieved::StoreUnreachable);
    };
    let (policy, objects) = {
        let store = object_store.lock();
        let Some(held) = store.bucket(bucket) else {
            return Err(EntityNotRetrieved::NoSuchLocation);
        };
        let mut keyed: Vec<(&str, &::service_com_amazonaws_s3_amazons3::state::StoredBytes)> =
            match held.object(path) {
                // The path addresses ONE object: that object is the entity.
                Some(object) if !path.is_empty() => vec![(path, &object.body)],
                // Otherwise it addresses the objects under it, in key order — so the entity of
                // a location is the same whichever order its files were written in.
                _ => held
                    .objects()
                    .filter(|(key, _)| key.starts_with(path))
                    .map(|(key, object)| (key, &object.body))
                    .collect(),
            };
        keyed.sort_by(|left, right| left.0.cmp(right.0));
        let mut objects: Vec<(String, Vec<u8>)> = Vec::new();
        let mut bytes = 0usize;
        for (key, body) in keyed.into_iter().take(super::MAX_SCHEMA_SOURCE_OBJECTS) {
            bytes += body.len();
            if bytes > super::MAX_SCHEMA_SOURCE_BYTES {
                break;
            }
            if let Some(whole) = body.read_whole() {
                objects.push((key.to_string(), whole));
            }
        }
        (held.policy.clone(), objects)
    };

    // What the bucket policy grants the AppFlow service principal decides whether the read
    // happened at all, and it is asked BEFORE anything the read found is reported — a bucket
    // that grants AppFlow nothing answers the same refusal whether it holds objects or not.
    if !super::read_is_admitted(policy.as_deref(), bucket, path, None) {
        return Err(EntityNotRetrieved::Refused(ACCESS_DENIED));
    }
    if objects.is_empty() {
        return Err(EntityNotRetrieved::NoSuchLocation);
    }
    Ok(super::fields_of_objects(&objects)
        .into_iter()
        .map(|(name, field_type)| connector_entity_field(&name, field_type))
        .collect())
}

/// One discovered field as the modelled `ConnectorEntityField`.
///
/// The IDENTIFIER is the name the records carry the field under, which is what a flow's tasks
/// name it by, and the LABEL is that same name: a file names its fields and nothing else about
/// them, so there is no second, human-facing name to report. Everything the records do not
/// establish is reported for no field: nothing in a file marks a column as a primary key, as
/// deprecated, as having a default value, or describes it, and `customProperties` is the
/// connector's own extra properties, of which this one has none.
fn connector_entity_field(name: &str, field_type: Option<&'static str>) -> ConnectorEntityField {
    let connector = super::vended_connector(CONNECTOR_TYPE_S3);
    ConnectorEntityField {
        identifier: name.to_string(),
        parent_identifier: None,
        label: Some(name.to_string()),
        is_primary_key: false,
        default_value: None,
        is_deprecated: false,
        supported_field_type_details: field_type.map(field_type_details),
        description: None,
        // What a field can be used for at each end is what the CONNECTOR can be used as: a
        // connector no flow may read from has no source properties, and one no flow may write
        // to has no destination properties (`super::VENDED_CONNECTORS`).
        source_properties: connector
            .filter(|connector| connector.can_use_as_source)
            .map(|_| SourceFieldProperties {
                // Every field a file carries is returned in a read of it, and a location is read
                // whole: the connector answers no query of its own, and so has no field a query
                // for new or updated records is bounded by either.
                is_retrievable: true,
                is_queryable: false,
                is_timestamp_field_for_incremental_queries: false,
            }),
        destination_properties: connector
            .filter(|connector| connector.can_use_as_destination)
            .map(|_| DestinationFieldProperties {
                // A write to this connector writes a FILE, so every field can be written and may
                // be absent from a record — and no record already there is addressed, which is
                // what an update, an upsert or a default on create would address. For the same
                // reason no write operation is listed: `supportedWriteOperations` is what a
                // field may be named in `idFieldNames` for, and a file destination names none.
                is_creatable: true,
                is_nullable: true,
                is_upsertable: false,
                is_updatable: false,
                is_defaulted_on_create: false,
                supported_write_operations: None,
            }),
        custom_properties: None,
    }
}

/// The supported field type of one field: the kind of value it holds, and the operators a flow
/// task may apply to it.
///
/// The OPERATORS are the ones the model declares for this connector
/// (`smithy_query(query="shape", shape="S3ConnectorOperator")`, the operators a task's
/// `connectorOperator` may name for it), in the order it declares them — so what a field reports
/// as applicable is what a flow may actually state for it.
///
/// A file establishes the kind of a field's values and nothing more about them, so the range of
/// values it may hold, the length of them, the values it may take, the pattern they match and
/// the date format they are written in are reported for no field: none of them is anything the
/// records carry.
fn field_type_details(field_type: &'static str) -> SupportedFieldTypeDetails {
    SupportedFieldTypeDetails {
        v1: FieldTypeDetails {
            field_type: field_type.to_string(),
            filter_operators: crate::ops::types::S3_CONNECTOR_OPERATOR_VALUES
                .iter()
                .map(|operator| (*operator).to_string())
                .collect(),
            supported_values: None,
            value_regex_pattern: None,
            supported_date_format: None,
            field_value_range: None,
            field_length_range: None,
        },
    }
}
