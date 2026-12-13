// SPDX-License-Identifier: CC0-1.0

//! The OCSF EVENT one AWS-vended log record converts to, which is what a transformer's
//! `parseToOCSF` processor produces.
//!
//! `ParseToOCSF` "converts logs into Open Cybersecurity Schema Framework (OCSF) events": the
//! processor names the service that PRODUCED the records (`ParseToOCSF$eventSource`, the model's
//! `EventSource` enum — `CloudTrail | Route53Resolver | VPCFlow | EKSAudit | AWSWAF`) and the
//! schema version to write them under (`ParseToOCSF$ocsfVersion`, `V1.1 | V1.5`), and each
//! record of that source becomes the OCSF event class that source maps onto.
//!
//! The mapping held here is the VPC FLOW LOG record's, whose own layout is published and read
//! in [`super::log_transformer`]: a flow log record states one network connection's endpoints,
//! the traffic over it and whether it was allowed, which is the OCSF **Network Activity** class
//! ([`NETWORK_ACTIVITY_CLASS_UID`]). Every value of the event is taken from the record's own
//! fields — the addresses, ports, protocol, packet and byte counts, the capture window and the
//! action — so a record that states something different converts to an event that says so.
//!
//! The other event sources each map onto a class of their own, from a record layout that is not
//! published beside this model; until one is written down, a processor naming it leaves the
//! event as it found it ([`super::transformer`]) rather than inventing an event nothing derived.

use ::serde_json::{json, Map, Value};

use crate::ops::types::ParseToOCSF;

/// The `EventSource` value naming the VPC flow logs this module converts: "Amazon VPC vended
/// logs" (the model's `EventSource` enum).
const EVENT_SOURCE_VPC_FLOW: &str = "VPCFlow";

/// The OCSF class one VPC flow log record converts to: Network Activity, "activity on the
/// network" — `class_uid` 4001 of the Network Activity category (`category_uid` 4).
const NETWORK_ACTIVITY_CLASS_UID: i64 = 4001;
const NETWORK_ACTIVITY_CLASS_NAME: &str = "Network Activity";
const NETWORK_ACTIVITY_CATEGORY_UID: i64 = 4;

/// The activity one flow log record states: traffic over a connection — `activity_id` 6 of the
/// Network Activity class — and the `type_uid` that class and activity make
/// (`class_uid * 100 + activity_id`).
const TRAFFIC_ACTIVITY_ID: i64 = 6;
const TRAFFIC_ACTIVITY_NAME: &str = "Traffic";
const TRAFFIC_TYPE_UID: i64 = NETWORK_ACTIVITY_CLASS_UID * 100 + TRAFFIC_ACTIVITY_ID;

/// The severity every flow log record carries: a flow log states what a connection did rather
/// than a finding about it, so the event is informational — `severity_id` 1.
const INFORMATIONAL_SEVERITY_ID: i64 = 1;
const INFORMATIONAL_SEVERITY: &str = "Informational";

/// The product the events of this mapping came from: the feature of Amazon VPC that vends flow
/// log records, under the vendor that publishes it.
const PRODUCT_NAME: &str = "Amazon VPC";
const PRODUCT_FEATURE_NAME: &str = "Flowlogs";
const VENDOR_NAME: &str = "AWS";

/// The cloud provider every record of an AWS-vended log type was produced on.
const CLOUD_PROVIDER: &str = "AWS";

/// The OCSF profiles the events of this mapping are written under: they carry the cloud the
/// connection was observed in and the control that observed it.
const PROFILES: [&str; 2] = ["cloud", "security_control"];

/// What a flow log record's `action` says the connection was, as the OCSF `action` /
/// `action_id` pair: "ACCEPT" for traffic the security groups and network ACLs permitted,
/// "REJECT" for traffic they did not (the published flow log record format), and neither for a
/// record that states no action at all.
const ACTION_ACCEPT: &str = "ACCEPT";
const ACTION_REJECT: &str = "REJECT";
const ACTION_ALLOWED: (&str, i64) = ("Allowed", 1);
const ACTION_DENIED: (&str, i64) = ("Denied", 2);
const ACTION_UNKNOWN: (&str, i64) = ("Unknown", 0);

/// The value OCSF carries for a coordinate of the connection a flow log record does not state:
/// the direction it was observed in, the boundary it crossed and the service behind an endpoint
/// are not fields of the record.
const UNKNOWN_VALUE: &str = "Unknown";
const UNKNOWN_ID: i64 = 0;

/// The IP version the endpoints of one connection are addressed by, as OCSF's `protocol_ver` /
/// `protocol_ver_id` pair: an address carrying a colon is IPv6, and anything else IPv4.
const IP_VERSION_4: (&str, i64) = ("IPv4", 4);
const IP_VERSION_6: (&str, i64) = ("IPv6", 6);

/// How many milliseconds one second of a flow log record's capture window is: the record states
/// `start` and `end` in epoch SECONDS, while OCSF states every instant in epoch milliseconds.
const MILLIS_PER_SECOND: i64 = 1_000;

/// The OCSF event one record of `processor`'s event source converts to, as the members of the
/// JSON object the transformed event becomes — or `None` for a record this mapping cannot read
/// as one of that source, and for an event source whose record layout is not published beside
/// this model (see the module docs), which leaves the event as the pipeline found it.
#[must_use]
pub fn event(processor: &ParseToOCSF, record: &str) -> Option<Map<String, Value>> {
    if processor.event_source != EVENT_SOURCE_VPC_FLOW {
        return None;
    }
    vpc_flow_network_activity(record, &schema_version(&processor.ocsf_version))
}

/// The OCSF SCHEMA version an event is written under, as the schema itself names a release:
/// `ParseToOCSF$ocsfVersion` is "which version of the OCSF schema to use for the transformed
/// log events", one of the model's `OCSFVersion` values (`V1.1`, `V1.5`), which name the
/// schema's own `major.minor.patch` releases.
fn schema_version(ocsf_version: &str) -> String {
    let named = ocsf_version
        .trim()
        .trim_start_matches(['V', 'v'])
        .to_string();
    if named.is_empty() {
        return String::new();
    }
    // A version naming a `major.minor` release names its first patch release of the schema.
    if named.split('.').count() == 2 {
        return format!("{named}.0");
    }
    named
}

/// One VPC flow log record as an OCSF Network Activity event.
///
/// The record's fields are read through the published layout ([`super::log_transformer`]), and
/// every member below is derived from them: the endpoints and their ports, the protocol the
/// connection ran, the packets and bytes it carried, the window it was captured over, the
/// action taken on it, the account it was observed in and the network interface it crossed. A
/// record stating none of those fields is no flow log record, and converts to nothing.
fn vpc_flow_network_activity(record: &str, schema_version: &str) -> Option<Map<String, Value>> {
    let fields: Map<String, Value> = super::log_transformer::vpc_flow_log_fields(record)
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect();
    if fields.is_empty() {
        return None;
    }
    // A field the record did not state carries no text: the record "displays a '-' symbol"
    // for one it could not compute, and the reading above leaves such a field OUT, so a member
    // of the event that would state it is left out too rather than asserting a placeholder.
    let text = |name: &str| -> Option<String> {
        fields.get(name).and_then(|value| match value {
            Value::String(held) => Some(held.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        })
    };
    let number = |name: &str| -> Option<i64> { fields.get(name).and_then(Value::as_i64) };

    let interface = text("interfaceId");
    let source_address = text("srcAddr");
    let destination_address = text("dstAddr");
    // The IP version is read off the addresses the record STATES — either end of the
    // connection, since both are addressed the same way — and a record that states neither
    // places the connection on no version at all rather than on a version nothing says.
    let ip_version = source_address
        .as_deref()
        .or(destination_address.as_deref())
        .map(|address| {
            if address.contains(':') {
                IP_VERSION_6
            } else {
                IP_VERSION_4
            }
        });
    let (action, action_id) = match text("action").as_deref() {
        Some(ACTION_ACCEPT) => ACTION_ALLOWED,
        Some(ACTION_REJECT) => ACTION_DENIED,
        _ => ACTION_UNKNOWN,
    };
    // The record's window is in epoch seconds; an OCSF instant is in epoch milliseconds, and
    // the event's own `time` is when the capture window CLOSED.
    let start_time = number("start").map(|seconds| seconds.saturating_mul(MILLIS_PER_SECOND));
    let end_time = number("end").map(|seconds| seconds.saturating_mul(MILLIS_PER_SECOND));
    let time = end_time.or(start_time);

    // Written in the order the schema's members sort in, so one record always converts to the
    // same document (`serde_json` keeps the order the members are written in here).
    let mut event = Map::new();
    event.insert("action".to_string(), json!(action));
    event.insert("action_id".to_string(), json!(action_id));
    event.insert("activity_id".to_string(), json!(TRAFFIC_ACTIVITY_ID));
    event.insert("activity_name".to_string(), json!(TRAFFIC_ACTIVITY_NAME));
    event.insert(
        "category_name".to_string(),
        json!(NETWORK_ACTIVITY_CLASS_NAME),
    );
    event.insert(
        "category_uid".to_string(),
        json!(NETWORK_ACTIVITY_CATEGORY_UID),
    );
    event.insert("class_name".to_string(), json!(NETWORK_ACTIVITY_CLASS_NAME));
    event.insert("class_uid".to_string(), json!(NETWORK_ACTIVITY_CLASS_UID));
    event.insert("cloud".to_string(), cloud(text("accountId")));
    event.insert(
        "connection_info".to_string(),
        connection_info(number("protocol"), ip_version),
    );
    if let Some(endpoint) = endpoint(destination_address.clone(), number("dstPort"), &interface) {
        event.insert("dst_endpoint".to_string(), endpoint);
    }
    if let (Some(start), Some(end)) = (start_time, end_time) {
        event.insert(
            "duration".to_string(),
            json!(end.saturating_sub(start).max(0)),
        );
    }
    insert_instant(&mut event, "end_time", end_time);
    event.insert(
        "metadata".to_string(),
        metadata(text("version"), schema_version),
    );
    let observed = observables(source_address.as_deref(), destination_address.as_deref());
    if !observed.is_empty() {
        event.insert("observables".to_string(), Value::Array(observed));
    }
    event.insert("severity".to_string(), json!(INFORMATIONAL_SEVERITY));
    event.insert(
        "severity_id".to_string(),
        json!(INFORMATIONAL_SEVERITY_ID),
    );
    if let Some(endpoint) = endpoint(source_address.clone(), number("srcPort"), &interface) {
        event.insert("src_endpoint".to_string(), endpoint);
    }
    insert_instant(&mut event, "start_time", start_time);
    if let Some(status_code) = text("logStatus") {
        event.insert("status_code".to_string(), json!(status_code));
    }
    insert_instant(&mut event, "time", time);
    event.insert(
        "traffic".to_string(),
        traffic(number("packets"), number("bytes")),
    );
    event.insert(
        "type_name".to_string(),
        json!(format!("{NETWORK_ACTIVITY_CLASS_NAME}: {TRAFFIC_ACTIVITY_NAME}")),
    );
    event.insert("type_uid".to_string(), json!(TRAFFIC_TYPE_UID));
    Some(event)
}

/// The cloud the connection was observed in: the provider, and the account the flow log record
/// names as the owner of the interface it crossed.
fn cloud(account_id: Option<String>) -> Value {
    let mut cloud = Map::new();
    if let Some(account_id) = account_id {
        cloud.insert("account".to_string(), json!({"uid": account_id}));
    }
    cloud.insert("provider".to_string(), json!(CLOUD_PROVIDER));
    Value::Object(cloud)
}

/// What the record states about the CONNECTION itself: the protocol number it ran over and the
/// IP version its endpoints are addressed by, where the record states addresses to read it off.
/// The direction it was observed in and the boundary it crossed are no fields of a flow log
/// record, so neither is stated as known.
fn connection_info(protocol: Option<i64>, ip_version: Option<(&str, i64)>) -> Value {
    let mut info = Map::new();
    info.insert("boundary_id".to_string(), json!(UNKNOWN_ID));
    info.insert("direction".to_string(), json!(UNKNOWN_VALUE));
    info.insert("direction_id".to_string(), json!(UNKNOWN_ID));
    if let Some(protocol) = protocol {
        info.insert("protocol_num".to_string(), json!(protocol));
    }
    if let Some((version, version_id)) = ip_version {
        info.insert("protocol_ver".to_string(), json!(version));
        info.insert("protocol_ver_id".to_string(), json!(version_id));
    }
    Value::Object(info)
}

/// One end of the connection: the address and port the record states for it, and the network
/// interface the traffic crossed. `None` for an end the record states no address for, which is
/// no endpoint at all.
fn endpoint(address: Option<String>, port: Option<i64>, interface: &Option<String>) -> Option<Value> {
    let address = address?;
    let mut endpoint = Map::new();
    if let Some(interface) = interface {
        endpoint.insert("interface_uid".to_string(), json!(interface));
    }
    endpoint.insert("ip".to_string(), json!(address));
    if let Some(port) = port {
        endpoint.insert("port".to_string(), json!(port));
    }
    endpoint.insert("svc_name".to_string(), json!(UNKNOWN_VALUE));
    Some(Value::Object(endpoint))
}

/// Where the event came from: the product that vended the record, the version of the record
/// format it was vended in, the profiles the event is written under and the OCSF schema release
/// it is written to.
fn metadata(record_version: Option<String>, schema_version: &str) -> Value {
    let mut product = Map::new();
    product.insert("feature".to_string(), json!({"name": PRODUCT_FEATURE_NAME}));
    product.insert("name".to_string(), json!(PRODUCT_NAME));
    product.insert("vendor_name".to_string(), json!(VENDOR_NAME));
    if let Some(record_version) = record_version {
        product.insert("version".to_string(), json!(record_version));
    }
    json!({
        "product": Value::Object(product),
        "profiles": PROFILES.iter().map(|profile| json!(profile)).collect::<Vec<Value>>(),
        "version": schema_version,
    })
}

/// The OCSF type of an observable that is an IP address, as the schema's observable type
/// vocabulary names it.
const OBSERVABLE_IP_ADDRESS: (&str, i64) = ("IP Address", 2);

/// The values of the event worth observing on their own: the two addresses the connection ran
/// between, each named by the member of the event that carries it.
fn observables(source_address: Option<&str>, destination_address: Option<&str>) -> Vec<Value> {
    let (type_name, type_id) = OBSERVABLE_IP_ADDRESS;
    [
        ("src_endpoint.ip", source_address),
        ("dst_endpoint.ip", destination_address),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        value.map(|value| {
            json!({
                "name": name,
                "type": type_name,
                "type_id": type_id,
                "value": value,
            })
        })
    })
    .collect()
}

/// What the connection carried over the capture window: the packets and the bytes the record
/// counted.
fn traffic(packets: Option<i64>, bytes: Option<i64>) -> Value {
    let mut traffic = Map::new();
    if let Some(bytes) = bytes {
        traffic.insert("bytes".to_string(), json!(bytes));
    }
    if let Some(packets) = packets {
        traffic.insert("packets".to_string(), json!(packets));
    }
    Value::Object(traffic)
}

/// Write one instant of the event: the epoch milliseconds under `member`, and the same instant
/// as a date-time under `<member>_dt`, which is the pair OCSF states every instant as. An
/// instant the record does not state is written as neither.
fn insert_instant(event: &mut Map<String, Value>, member: &str, millis: Option<i64>) {
    let Some(millis) = millis else {
        return;
    };
    event.insert(member.to_string(), json!(millis));
    if let Some(rendered) = date_time(millis) {
        event.insert(format!("{member}_dt"), json!(rendered));
    }
}

/// One instant as an OCSF date-time: the UTC calendar instant in RFC 3339, to the millisecond.
fn date_time(millis: i64) -> Option<String> {
    ::chrono::DateTime::<::chrono::Utc>::from_timestamp_millis(millis)
        .map(|instant| instant.to_rfc3339_opts(::chrono::SecondsFormat::Millis, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `parseToOCSF` processor over one event source, at one schema version.
    fn processor(event_source: &str, ocsf_version: &str) -> ParseToOCSF {
        ParseToOCSF {
            source: None,
            event_source: event_source.to_string(),
            ocsf_version: ocsf_version.to_string(),
            mapping_version: None,
        }
    }

    /// The OCSF event one record converts to, as a document.
    fn converted(record: &str) -> Value {
        let members = event(&processor(EVENT_SOURCE_VPC_FLOW, "V1.1"), record)
            .unwrap_or_else(|| panic!("case {record:?}: a flow log record converts to an event"));
        Value::Object(members)
    }

    /// One row of the table below: the case, the record it converts, the `action`/`action_id`
    /// pair the record's own action states, and the IP version pair its addresses state.
    type Row = (
        &'static str,
        &'static str,
        (&'static str, i64),
        Option<(&'static str, i64)>,
    );

    /// RULE: a VPC flow log record converts to the OCSF Network Activity event the record
    /// states — its endpoints, protocol, traffic counts, capture window and action — rather
    /// than being carried through unchanged.
    ///
    /// The table spans what the rule generalises over: the action taken on the connection
    /// (accepted, rejected, and a record that states none), both IP versions, a record that
    /// states no address to read a version off at all, and records whose counts and ports
    /// differ from one another's.
    #[test]
    fn a_flow_log_record_converts_to_the_network_activity_event_it_states() {
        let rows: [Row; 4] = [
            (
                "accepted IPv4 traffic",
                "2 000000000000 eni-0a1b2c3d4e5f60718 192.0.2.10 198.51.100.20 49152 443 6 10 \
                 840 1795470000 1795470060 ACCEPT OK",
                ACTION_ALLOWED,
                Some(IP_VERSION_4),
            ),
            (
                "rejected IPv4 traffic",
                "2 000000000000 eni-1 203.0.113.5 192.0.2.77 1024 22 6 1 40 1700000000 \
                 1700000060 REJECT OK",
                ACTION_DENIED,
                Some(IP_VERSION_4),
            ),
            (
                "accepted IPv6 traffic",
                "2 000000000000 eni-2 2001:db8::1 2001:db8::2 51000 80 17 7 512 1700000100 \
                 1700000160 ACCEPT OK",
                ACTION_ALLOWED,
                Some(IP_VERSION_6),
            ),
            (
                "a record that computed no action",
                "2 000000000000 eni-3 - - - - - - - 1700000200 1700000260 - NODATA",
                ACTION_UNKNOWN,
                None,
            ),
        ];
        for (case, record, (action, action_id), ip_version) in rows {
            let event = converted(record);
            let carried = super::super::log_transformer::vpc_flow_log_fields(record);
            let field = |name: &str| -> Option<Value> {
                carried
                    .iter()
                    .find(|(held, _)| *held == name)
                    .map(|(_, value)| value.clone())
            };
            // The class, the activity and the category the conversion lands in.
            for (member, expected) in [
                ("class_uid", json!(NETWORK_ACTIVITY_CLASS_UID)),
                ("class_name", json!(NETWORK_ACTIVITY_CLASS_NAME)),
                ("category_uid", json!(NETWORK_ACTIVITY_CATEGORY_UID)),
                ("activity_id", json!(TRAFFIC_ACTIVITY_ID)),
                ("activity_name", json!(TRAFFIC_ACTIVITY_NAME)),
                ("type_uid", json!(TRAFFIC_TYPE_UID)),
                ("severity_id", json!(INFORMATIONAL_SEVERITY_ID)),
                ("action", json!(action)),
                ("action_id", json!(action_id)),
            ] {
                assert_eq!(
                    event.get(member),
                    Some(&expected),
                    "case {case}: {member} is {expected}, got {event}"
                );
            }
            // The product the record was vended by, and the schema release it is written to.
            assert_eq!(
                event.pointer("/metadata/product/name"),
                Some(&json!(PRODUCT_NAME)),
                "case {case}: the product is {PRODUCT_NAME}, got {event}"
            );
            assert_eq!(
                event.pointer("/metadata/product/feature/name"),
                Some(&json!(PRODUCT_FEATURE_NAME)),
                "case {case}: the feature is {PRODUCT_FEATURE_NAME}, got {event}"
            );
            assert_eq!(
                event.pointer("/metadata/product/vendor_name"),
                Some(&json!(VENDOR_NAME)),
                "case {case}: the vendor is {VENDOR_NAME}, got {event}"
            );
            assert_eq!(
                event.pointer("/metadata/version"),
                Some(&json!("1.1.0")),
                "case {case}: the schema release is the one asked for, got {event}"
            );
            assert_eq!(
                event.pointer("/cloud/provider"),
                Some(&json!(CLOUD_PROVIDER)),
                "case {case}: the provider is {CLOUD_PROVIDER}, got {event}"
            );
            assert_eq!(
                event.pointer("/cloud/account/uid").cloned(),
                field("accountId"),
                "case {case}: the account is the record's own, got {event}"
            );
            assert_eq!(
                event.pointer("/connection_info/protocol_num").cloned(),
                field("protocol"),
                "case {case}: the protocol number is the record's own, got {event}"
            );
            assert_eq!(
                event.pointer("/connection_info/protocol_ver").cloned(),
                ip_version.map(|(version, _)| json!(version)),
                "case {case}: the endpoints are addressed by {ip_version:?}, got {event}"
            );
            assert_eq!(
                event.pointer("/connection_info/protocol_ver_id").cloned(),
                ip_version.map(|(_, version_id)| json!(version_id)),
                "case {case}: the IP version id is {ip_version:?}, got {event}"
            );
            // The endpoints, the traffic and the window, each the record's own.
            for (member, held) in [
                ("/src_endpoint/ip", "srcAddr"),
                ("/dst_endpoint/ip", "dstAddr"),
                ("/src_endpoint/port", "srcPort"),
                ("/dst_endpoint/port", "dstPort"),
                ("/traffic/packets", "packets"),
                ("/traffic/bytes", "bytes"),
            ] {
                assert_eq!(
                    event.pointer(member).cloned(),
                    field(held),
                    "case {case}: {member} is the record's {held}, got {event}"
                );
            }
            let seconds = |name: &str| -> Option<Value> {
                field(name)
                    .and_then(|value| value.as_i64())
                    .map(|value| json!(value * MILLIS_PER_SECOND))
            };
            for (member, held) in [("start_time", "start"), ("end_time", "end"), ("time", "end")] {
                assert_eq!(
                    event.get(member).cloned(),
                    seconds(held),
                    "case {case}: {member} is the record's {held} in epoch milliseconds, got \
                     {event}"
                );
                // Every instant is stated twice: in milliseconds and as a date-time.
                assert!(
                    event
                        .get(format!("{member}_dt"))
                        .and_then(Value::as_str)
                        .is_some_and(|rendered| rendered.ends_with('Z')),
                    "case {case}: {member}_dt is the same instant as a date-time, got {event}"
                );
            }
            assert_eq!(
                event.get("status_code").cloned(),
                field("logStatus"),
                "case {case}: the status code is the record's log status, got {event}"
            );
            // The addresses the connection ran between are observables of the event.
            let observed: Vec<Value> = event
                .get("observables")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for (name, held) in [("src_endpoint.ip", "srcAddr"), ("dst_endpoint.ip", "dstAddr")] {
                let expected = field(held);
                let found = observed
                    .iter()
                    .find(|observable| observable.get("name") == Some(&json!(name)))
                    .and_then(|observable| observable.get("value"))
                    .cloned();
                assert_eq!(
                    found, expected,
                    "case {case}: {name} is observed as the record's {held}, got {event}"
                );
            }
            // And the event is no echo of the record it converted.
            assert!(
                !event.to_string().contains(record.trim()),
                "case {case}: the event is the conversion and not the input line, got {event}"
            );
        }
    }

    /// RULE: the event is written to the OCSF schema release the processor asks for, and an
    /// event source whose record layout is not published converts to nothing at all.
    #[test]
    fn the_processor_decides_the_schema_release_and_the_source_it_reads() {
        const RECORD: &str = "2 000000000000 eni-4 192.0.2.1 192.0.2.2 1 2 6 3 4 1700000000 \
                              1700000060 ACCEPT OK";
        // Both values of the model's `OCSFVersion` enum, and the schema release each names.
        for (asked, expected) in [("V1.1", "1.1.0"), ("V1.5", "1.5.0")] {
            let members = event(&processor(EVENT_SOURCE_VPC_FLOW, asked), RECORD)
                .unwrap_or_else(|| panic!("case {asked}: the record converts to an event"));
            let event = Value::Object(members);
            assert_eq!(
                event.pointer("/metadata/version"),
                Some(&json!(expected)),
                "case {asked}: the event is written to {expected}, got {event}"
            );
        }
        // Every other value of the model's `EventSource` enum reads a record layout that is
        // not published beside this model, so nothing is converted for one.
        for source in ["CloudTrail", "Route53Resolver", "EKSAudit", "AWSWAF"] {
            let converted = event(&processor(source, "V1.1"), RECORD);
            assert!(
                converted.is_none(),
                "case {source}: no event is derived for an unpublished layout, got {converted:?}"
            );
        }
        // A message that is no record of the source converts to nothing either.
        for record in ["", "   "] {
            let converted = event(&processor(EVENT_SOURCE_VPC_FLOW, "V1.1"), record);
            assert!(
                converted.is_none(),
                "case {record:?}: no event is derived from a message that states no field, got \
                 {converted:?}"
            );
        }
    }
}
