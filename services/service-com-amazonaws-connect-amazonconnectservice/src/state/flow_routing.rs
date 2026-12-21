// SPDX-License-Identifier: CC0-1.0

//! WHERE a contact this service started is waiting: the queue the flow it was started through
//! routes it to.
//!
//! One concern, so one file. Every start of a contact names the flow that runs it
//! (`StartChatContact$ContactFlowId`, `StartTaskContact$ContactFlowId`), and a flow's stored
//! content is "The JSON string that represents the content of the flow"
//! (`smithy_query(query="doc",shape="ContactFlow",member="Content")`) — a document of the Amazon
//! Connect Flow language, whose queue-setting action carries the queue it routes the contact to
//! as that queue's identifier or ARN, the same two forms the modelled `QueueReference` and
//! `Filters$Queues` carry. So the queue a contact waits in is read off the flow it was started
//! through, and a flow that names no queue of its instance leaves the contact in the queue the
//! instance's own sample inbound flow transfers one to — its default queue
//! ([`InstanceRecord::default_queue`]).
//!
//! It is derived from the stored flow and the instance's own queues rather than kept on the
//! contact, so a queue a delete has removed is one no contact is reported in, and reading it
//! changes nothing a later caller sees. Both metric endpoints report their contacts under the
//! queue this resolves ([`super::historical_metrics`], [`super::current_metrics`]).

use serde_json::Value;

use super::{ContactFlowRecord, InstanceRecord, QueueRecord};

impl InstanceRecord {
    /// The queue a contact this instance started through the flow `flow_label` is waiting in, or
    /// `None` for an instance holding no queue it could be waiting in at all.
    ///
    /// The flow's own content is what names it; a flow that names none of this instance's
    /// queues — and a contact recorded with no flow — leaves the contact in this instance's
    /// default queue.
    #[must_use]
    pub fn routing_queue(&self, flow_label: Option<&str>) -> Option<&QueueRecord> {
        flow_label
            .and_then(|label| self.contact_flow_for_label(label))
            .and_then(|flow| self.queue_named_by_flow(flow))
            .or_else(|| self.default_queue())
    }

    /// The queue of this instance that `flow`'s content names, or `None` for a content naming
    /// none of them.
    ///
    /// The content read is the one the flow RUNS ([`ContactFlowRecord::running_content`]) — the
    /// published one — so a draft saved through the `$SAVED` alias routes nothing until it is
    /// published. It is read as the JSON document the member documents it as; a content that is
    /// no such document names no queue. The queue an ACTION routes to travels in that action's
    /// own `Parameters`, so the declared actions are read first, in the order the document
    /// declares them, and the first queue of this instance one of them parameterises is the
    /// queue the flow routes to — a queue named anywhere else in the document (a description, a
    /// transition label, metadata) is then not read as a routing decision. A content that
    /// carries its queue outside any action's parameters falls back to the whole document,
    /// because a string naming a queue of this instance, in either of the two forms a queue is
    /// named by, is the queue the flow names whichever member carries it.
    fn queue_named_by_flow(&self, flow: &ContactFlowRecord) -> Option<&QueueRecord> {
        let document = serde_json::from_str::<Value>(flow.running_content()).ok()?;
        if let Some(actions) = document.get(ACTIONS_MEMBER).and_then(Value::as_array) {
            for action in actions {
                let Some(parameters) = action.get(PARAMETERS_MEMBER) else {
                    continue;
                };
                if let Some(queue) = self.queue_named_in(parameters) {
                    return Some(queue);
                }
            }
        }
        self.queue_named_in(&document)
    }

    /// The first queue of this instance any string under `value` names, in the order the walk
    /// reaches them.
    fn queue_named_in(&self, value: &Value) -> Option<&QueueRecord> {
        let mut named: Vec<&str> = Vec::new();
        collect_strings(value, &mut named);
        named.into_iter().find_map(|named| self.queue_named(named))
    }

    /// This instance's queue `named` names, in either of the two forms a queue is named by — its
    /// identifier or its ARN, which is what `Filters$Queues` admits ("You can include both
    /// resource IDs and resource ARNs in the same request") and what the modelled
    /// `QueueReference` carries.
    #[must_use]
    pub fn queue_named(&self, named: &str) -> Option<&QueueRecord> {
        self.queues
            .values()
            .find(|queue| queue.id == named || queue.arn == named)
    }
}

/// The two members of a flow document this rule reads: the actions the document declares, and the
/// parameters one action carries — the place the flow language puts the queue an action routes to.
/// Both are members [`super::contact_flow_content`] holds the document to.
const ACTIONS_MEMBER: &str = "Actions";
/// See [`ACTIONS_MEMBER`].
const PARAMETERS_MEMBER: &str = "Parameters";

/// Every string `value` carries, appended to `out` in the order this walk reaches them.
///
/// The document was already parsed from the stored content, which is what bounds this walk: the
/// JSON parser refuses a document nested deeper than it admits, so the recursion here cannot
/// outrun that depth, and the number of strings is bounded by the length of the content that was
/// stored rather than by anything this call adds.
fn collect_strings<'document>(value: &'document Value, out: &mut Vec<&'document str>) {
    match value {
        Value::String(text) => out.push(text),
        Value::Array(items) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        Value::Object(members) => {
            for member in members.values() {
                collect_strings(member, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every string of a document is reached, whatever it is nested under, and nothing but a
    /// string is.
    #[test]
    fn the_walk_reaches_every_string_of_a_document() {
        // (case, the document, the strings it carries)
        let rows: Vec<(&str, &str, Vec<&str>)> = vec![
            ("a document carrying none", r#"{"a":1,"b":null,"c":true}"#, vec![]),
            ("a member of its own", r#"{"a":"one"}"#, vec!["one"]),
            (
                "strings under a list of objects",
                r#"{"Actions":[{"Parameters":{"QueueId":"q-1"}},{"Parameters":{"QueueId":"q-2"}}]}"#,
                vec!["q-1", "q-2"],
            ),
            (
                "a string nested under lists of lists",
                r#"{"a":[[["deep"]]]}"#,
                vec!["deep"],
            ),
            ("a bare string", r#""alone""#, vec!["alone"]),
        ];
        for (case, document, expected) in rows {
            let parsed = serde_json::from_str::<Value>(document).expect("a test document parses");
            let mut reached: Vec<&str> = Vec::new();
            collect_strings(&parsed, &mut reached);
            assert_eq!(
                reached, expected,
                "case {case:?}: expected the strings {expected:?}, got {reached:?}"
            );
        }
    }
}
