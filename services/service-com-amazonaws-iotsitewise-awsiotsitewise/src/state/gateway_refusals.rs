// SPDX-License-Identifier: CC0-1.0

//! The sentences a call that addressed a gateway no account holds is refused
//! with, and the quota a gateway's capability document is held to.
//!
//! The service states that one absence in a wording of its own per operation
//! family — the read, the update, and the two capability operations — so they live
//! together here rather than each inside the handler that raises one. The
//! capability document's own quota lives beside them, because it is the other
//! thing a capability write is refused for.

/// The message a READ of an absent gateway is refused with: the id that resolved
/// to nothing, and the service's guidance to check it.
///
/// A gateway's `gatewayId` is modelled as a plain `ID`, so the only identifier a
/// refusal can name is the id the request path carried.
pub fn gateway_not_found_message(gateway_id: &str) -> String {
    format!(
        "No gateway with ID {gateway_id} was found. Please verify that you supplied the correct \
         gateway ID and try again."
    )
}

/// The message an UPDATE of an absent gateway is refused with. The service words
/// this one differently from the read above ([`gateway_not_found_message`]), so
/// the two are kept as the two sentences they are rather than collapsed into one.
pub fn gateway_not_found_for_update_message(gateway_id: &str) -> String {
    format!(
        "A gateway with ID {gateway_id} could not be found. Please verify you supplied the \
         correct gateway ID and try again."
    )
}

/// The message a call addressing one CAPABILITY of a gateway is refused with when
/// no gateway holds the id it named.
///
/// The capability operations resolve the gateway by looking it up among the
/// gateways the ACCOUNT holds, and state the absence of that account-qualified
/// gateway: the account the lookup ran in and the id the request path carried,
/// joined by `_`, which is how this family of the service names one gateway.
///
/// The account is the one every ARN this emulator mints carries, so a refusal and
/// the gateways a caller can see agree about which account is being addressed. One
/// place, so the read of a capability and the write of one cannot word the same
/// absence two ways.
pub fn gateway_not_found_for_capability_message(gateway_id: &str) -> String {
    let account = ::engine::EMULATOR_ACCOUNT_ID;
    format!("The given Gateway {account}_{gateway_id} doesn't exist during list")
}

/// The `capability` segment of the namespace of the OPC UA data source collector
/// capability, which is the capability whose document lists data SOURCES.
///
/// "The namespace follows the format service:capability:version, where: service -
/// The service providing the capability, or iotsitewise. capability - The
/// specific capability type. Options include: opcuacollector for the OPC UA data
/// source collector, or publisher for data publisher capability. version - The
/// version number of the capability" (the operation's own model doc), so the
/// collector is recognised by its middle segment and every version of it — 2 for
/// Classic streams and 3 for MQTT-enabled gateways alike — carries the same quota.
const OPC_UA_COLLECTOR_CAPABILITY: &str = "opcuacollector";

/// The member of an OPC UA collector's configuration document that lists its data
/// sources — the array the source quota below counts.
const SOURCES_MEMBER: &str = "sources";

/// How many data sources one OPC UA collector capability accepts.
///
/// The service quota for OPC UA data sources per gateway. The modelled
/// `capabilityConfiguration` carries only `@length 1..10000000`, which says
/// nothing about what the document may contain, so the cap lives here.
pub const MAX_OPC_UA_SOURCES: usize = 100;

/// The message a write of a capability document over a quota is refused with:
/// fixed text and the quota it broke, and nothing of the document that broke it.
pub fn capability_quota_message(limit: usize) -> String {
    format!("Limit has been reached. Maximum allowed limit is : {limit}.")
}

/// The message a write of the capability `namespace` is refused with when its
/// `configuration` document breaks a quota on what it may contain, or `None` when
/// the document is within quota.
///
/// The only such quota this service knows is the OPC UA collector's source count:
/// the collector capability's document lists the data sources the gateway
/// collects from, and a gateway collects from at most [`MAX_OPC_UA_SOURCES`] of
/// them, so a document listing more is refused and the gateway keeps the document
/// it already holds. A capability of any other kind, and a document that lists no
/// `sources` array at all, has no source count to judge.
///
/// `configuration` has already been checked to BE a JSON document
/// ([`super::check_json_document`]), so a body this cannot parse is one no caller
/// can reach.
pub fn capability_document_over_quota(namespace: &str, configuration: &str) -> Option<String> {
    if namespace.split(':').nth(1) != Some(OPC_UA_COLLECTOR_CAPABILITY) {
        return None;
    }
    let document = ::serde_json::from_str::<::serde_json::Value>(configuration).ok()?;
    let sources = document.get(SOURCES_MEMBER)?.as_array()?;
    (sources.len() > MAX_OPC_UA_SOURCES).then(|| capability_quota_message(MAX_OPC_UA_SOURCES))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an OPC UA collector capability accepts at most
    /// [`MAX_OPC_UA_SOURCES`] sources, whatever version of the capability the
    /// namespace names; no other capability has a source count to judge.
    ///
    /// The rows span the published bound, the count one past it, a count well
    /// under it, both capability versions the model doc names, a capability of
    /// another kind and a document carrying no `sources` array.
    #[test]
    fn the_source_quota_binds_every_version_of_the_collector_capability() {
        let document = |sources: usize| {
            let listed: Vec<::serde_json::Value> = (0..sources)
                .map(|at| ::serde_json::json!({"name": format!("source-{at}")}))
                .collect();
            ::serde_json::json!({ "sources": listed }).to_string()
        };
        // (case, the namespace, the document, whether it is refused)
        let rows: [(&str, &str, String, bool); 8] = [
            ("no source at all", "iotsitewise:opcuacollector:2", document(0), false),
            ("one source", "iotsitewise:opcuacollector:2", document(1), false),
            (
                "the published bound",
                "iotsitewise:opcuacollector:2",
                document(MAX_OPC_UA_SOURCES),
                false,
            ),
            (
                "one past the bound",
                "iotsitewise:opcuacollector:2",
                document(MAX_OPC_UA_SOURCES + 1),
                true,
            ),
            (
                "one past the bound on the V3 capability",
                "iotsitewise:opcuacollector:3",
                document(MAX_OPC_UA_SOURCES + 1),
                true,
            ),
            (
                "far past the bound",
                "iotsitewise:opcuacollector:2",
                document(MAX_OPC_UA_SOURCES * 3),
                true,
            ),
            (
                "another capability listing as many",
                "iotsitewise:publisher:2",
                document(MAX_OPC_UA_SOURCES + 1),
                false,
            ),
            (
                "a collector document that lists no sources",
                "iotsitewise:opcuacollector:2",
                "{\"sources\":{}}".to_string(),
                false,
            ),
        ];
        for (case, namespace, configuration, refused) in rows {
            let actual = capability_document_over_quota(namespace, &configuration);
            assert_eq!(
                actual.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {actual:?}"
            );
            if let Some(message) = actual {
                assert_eq!(
                    message, "Limit has been reached. Maximum allowed limit is : 100.",
                    "case {case:?}: expected the quota sentence, got {message:?}"
                );
            }
        }
    }
}
