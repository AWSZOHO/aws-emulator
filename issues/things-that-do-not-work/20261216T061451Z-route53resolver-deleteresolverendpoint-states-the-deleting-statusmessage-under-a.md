Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-outbound-endpoint-create-read-delete
Issue-Step: task#8
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-outbound-endpoint-create-read-delete
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|DeleteResolverEndpoint|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 6c4e02c2bfb568c582768561b4b2e91189966a15

# route53resolver DeleteResolverEndpoint states the DELETING StatusMessage under a trace clause

> _Note: this issue was identified against the code base at commit `6c4e02c2bfb568c582768561b4b2e91189966a15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteResolverEndpoint

## Description
Cause 1 of 1: the ResolverEndpoint.StatusMessage that DeleteResolverEndpoint reports for the DELETING lifecycle step is built in the wrong form.

AWS: recorded behavior only. The model says nothing about the text of this field — ResolverEndpoint$StatusMessage is documented only as "A detailed description of the status of the Resolver endpoint" (Smithy: smithy_query doc shape=ResolverEndpoint member=StatusMessage, services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json), and DeleteResolverEndpoint's output member is just ResolverEndpoint. The recording is what fixes the shape: the fixture records this field as a shaped-but-not-asserted value, i.e. the replay compares the FORM of the sentence and not its volatile parts, and the recorded delete response's sentence does not have the same form as the emulator's. Within one Resolver endpoint lifecycle, the recorded responses split the sentence into two forms: the step whose provisioning is in flight from the CREATE is stated under this request's trace clause ("[Trace id: <trace-root>] " followed by the step's fixed text) — those steps of this same fixture replay clean — while the steps that merely change or have settled state fixed text alone, with no trace clause. The DELETE step belongs with the latter in the recording: HTTP 200, ResolverEndpoint.Status DELETING, and a StatusMessage whose fixed text is the deleting sentence with no "[Trace id: ...]" clause in front of it. The only variable part of such a message is nothing at all (fixed text); the trace id the emulator injects is a per-request value, and it is the PRESENCE of that clause on this step — not the id's value — that diverges, which is why the replay reports a mismatch even though the field's value itself is not asserted.

Emulator: for this step it serves HTTP 200 with $.ResolverEndpoint.StatusMessage = "[Trace id: 1-6b222ba6-8d97416e9b12054862c258dc] Deleting the Resolver Endpoint" — the fixed text "Deleting the Resolver Endpoint" prefixed with a trace clause carrying this request's trace root. The replay reports: $.ResolverEndpoint.StatusMessage: value_mismatch (expected '<shaped-not-asserted>', got '[Trace id: 1-6b222ba6-8d97416e9b12054862c258dc] Deleting the Resolver Endpoint'). Status, every other member of the returned endpoint, and the create/read steps of the same fixture all match; only the delete step's sentence form diverges.

Why: a client that reads StatusMessage to report or match on what Resolver is doing to the endpoint it just deleted gets a sentence in a different form than AWS serves. Any consumer that compares the delete-step message against the fixed text, or parses the field expecting the trace clause only on the in-flight creation step, mis-reads the emulator's answer; a trace clause on a step AWS states as fixed text also implies a trace correlation that the real delete response does not publish.

Fix: the DELETING branch of the endpoint lifecycle status-message projection in the route53resolver service state — the same one-projection helper every endpoint operation reports through (endpoint_status_message), where DELETING is currently routed through the trace-clause form while UPDATING and OPERATIONAL already state fixed text. The DeleteResolverEndpoint handler itself only selects the DELETING status and does not compose the sentence, so the fix belongs in that projection, not in the handler.

Traces: route53resolver-outbound-endpoint-create-read-delete#task#8 (DeleteResolverEndpoint). No open issue owns this step — the replay reports no owner for it. The related open issues for this service cover other faults and do not cover this one: 20261210T031544Z-route53resolver-endpoint-and-rule-update-refusals-are-missing.md (UpdateResolverEndpoint/UpdateResolverRule refusals and RSLVR codes) and 20261215T031726Z-route53resolver-listfirewallruletypes-omits-the-partnerthreatprotection-rule-type-family.md (ListFirewallRuleTypes catalog).

## Evidence
Fixture route53resolver-outbound-endpoint-create-read-delete, step task#8 (DeleteResolverEndpoint), verdict mismatch, expected_status 200, actual_status 200.

Expected (recorded AWS): $.ResolverEndpoint.StatusMessage — a shaped, non-asserted value whose form is the deleting sentence as fixed text, with no trace clause (the form the recorded UPDATING and settled steps use).
Actual (emulator): $.ResolverEndpoint.StatusMessage = "[Trace id: 1-6b222ba6-8d97416e9b12054862c258dc] Deleting the Resolver Endpoint" — fixed text "Deleting the Resolver Endpoint" preceded by a "[Trace id: <trace-root>] " clause taken from this request's headers. The trace id itself is a per-run value; the divergence is the clause being emitted for this step at all.

Code path: services/service-com-amazonaws-route53resolver-route53resolver/src/ops/delete_resolver_endpoint.rs:181-190 sets record.trace_root from the request headers and projects the endpoint in ENDPOINT_STATUS_DELETING; services/service-com-amazonaws-route53resolver-route53resolver/src/state/endpoint_lifecycle.rs:59-85 routes ENDPOINT_STATUS_DELETING through the trace-clause form (rule_status_message) while ENDPOINT_STATUS_UPDATING and ENDPOINT_STATUS_OPERATIONAL return their fixed text directly.

Model evidence: ResolverEndpoint$StatusMessage documented as "<p>A detailed description of the status of the Resolver endpoint.</p>"; DeleteResolverEndpoint output = { ResolverEndpoint: ResolverEndpoint }, success status 200 — the model constrains neither the wording nor the trace clause, so the recording is the authority.

## Steps to Reproduce
1. Replay fixture route53resolver-outbound-endpoint-create-read-delete against the emulator (replay_wire_corpus).
2. Steps task#1..task#7 (CreateResolverEndpoint, GetResolverEndpoint, ListResolverEndpoints, address updates) pass, including their trace-clause CREATING StatusMessage.
3. At step task#8 call DeleteResolverEndpoint with the ResolverEndpointId created earlier.
4. Observe the 200 body: $.ResolverEndpoint.Status is DELETING and $.ResolverEndpoint.StatusMessage is "[Trace id: <this request's trace root>] Deleting the Resolver Endpoint", where the recorded AWS response states the deleting sentence as fixed text with no "[Trace id: ...]" clause. The replay flags $.ResolverEndpoint.StatusMessage as value_mismatch for this step only.
