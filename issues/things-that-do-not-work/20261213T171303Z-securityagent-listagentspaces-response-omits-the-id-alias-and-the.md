Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-agent-space-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-agent-space-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ListAgentSpaces|2xx->2xx|$.agentInstances
Issue-Key: securityagent|ListAgentSpaces|2xx->2xx|$.agentInstancesSummaries
Issue-Key: securityagent|ListAgentSpaces|2xx->2xx|$.agentSpaceSummaries[name="sim2real-probe-securityagent-agentspace-f735f2b6"].id
Issue-Key: securityagent|ListAgentSpaces|2xx->2xx|$.agentSpaces
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 88359653e58ab074abb73bb42ac1802c2b7c036e

# ListAgentSpaces response omits the id alias and the agent-space/agent-instance companion lists

> _Note: this issue was identified against the code base at commit `88359653e58ab074abb73bb42ac1802c2b7c036e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAgentSpaces

## Description
TWO causes in the body ListAgentSpaces serializes. Both must be closed.

Cause 1 of 2: each entry of agentSpaceSummaries is missing its `id` member.
AWS: Smithy: ListAgentSpaces -> ListAgentSpacesOutput.agentSpaceSummaries targets AgentSpaceSummaryList of AgentSpaceSummary, whose modeled members are agentSpaceId (required), name (required), createdAt and updatedAt (both @timestampFormat date-time). The model does not declare `id`, so for that member this is recorded behavior only: every summary the service returns carries an `id` member in addition to agentSpaceId, and the two hold the SAME agent-space identifier (the `as-<uuid>` id of that agent space). The requirement is the alias member and its equality with agentSpaceId, not any one recording's id value.
Emulator: returns the summary with agentSpaceId/name/createdAt/updatedAt only; `id` is absent from the JSON object, so a client reads null for it. Status is 200 on both sides, so nothing signals the omission.
Why: a client (or an SDK/console surface) that keys agent spaces off summary.id — the form the recorded service returns — gets null from the emulator and cannot correlate a listed agent space with the one it just created, while the same code works against AWS.
Fix: the ListAgentSpaces output serializer for AgentSpaceSummary (emit `id` alongside agentSpaceId, populated from the same stored agent-space identifier).
Traces: securityagent-agent-space-lifecycle#task#2 ($.agentSpaceSummaries[name="..."].id expected the `as-<uuid>` id, got None).

Cause 2 of 2: the three companion top-level lists are never produced.
AWS: recorded behavior only — ListAgentSpacesOutput models only agentSpaceSummaries and nextToken, but the recorded response additionally always materializes `agentSpaces`, `agentInstances` and `agentInstancesSummaries`, each present as a JSON array, serialized as [] when there is nothing in that category. In the recording agentInstancesSummaries carries one entry per agent space, shaped like a summary (id, agentSpaceId, name, createdAt, updatedAt, with id equal to agentSpaceId), while agentSpaces and agentInstances come back [].
Emulator: emits no agentSpaces, agentInstances or agentInstancesSummaries member at all, so a client reads null for all three where AWS gives an array.
Why: a client that iterates any of those three arrays without a null guard faults against the emulator but succeeds against AWS, and 'no agent instances' becomes indistinguishable from 'field not returned'; a client that enumerates instances via agentInstancesSummaries sees nothing even when agent spaces exist.
Fix: the ListAgentSpaces output serializer / the state it projects from (emit every companion list on every response, defaulting to an empty array, and derive agentInstancesSummaries from stored agent-space/instance state).
Traces: securityagent-agent-space-lifecycle#task#2 ($.agentSpaces and $.agentInstances expected [], $.agentInstancesSummaries expected a one-entry summary list, all three got None).

Related but NOT covering this: open issue 20261210T082209Z-securityagent-createagentspace-awsresources-response-omits-the-name-and-arn.md records the same family of fault (omitted empty lists and missing alias/companion members) for CreateAgentSpace's awsResources structure; it carries no replay key for ListAgentSpaces and does not close this one.

## Evidence
Fixture securityagent-agent-space-lifecycle, step task#2, operation ListAgentSpaces, status 200 expected and 200 actual (no status divergence; the whole divergence is in the body):
  $.agentSpaceSummaries[name="<agent-space-name>"].id: missing — expected the agent space's `as-<uuid>` identifier (the same value the sibling agentSpaceId carries), got None.
  $.agentSpaces: missing — expected [], got None.
  $.agentInstances: missing — expected [], got None.
  $.agentInstancesSummaries: missing — expected a one-element list whose element carries id, agentSpaceId (both the same `as-<uuid>`), name, createdAt and updatedAt, got None.
The agent-space ids, names and timestamps in the recording are per-run values; the requirement is the presence and shape of the members (the `id` alias equal to agentSpaceId, and each companion list present, empty rather than absent when it has no members).

## Steps to Reproduce
1. Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator.
2. Fixture securityagent-agent-space-lifecycle, step task#2: create an agent space, then call ListAgentSpaces.
3. Cause 1: inspect each element of agentSpaceSummaries — an `id` member must be present and equal to that element's agentSpaceId.
4. Cause 2: inspect the top level of the response — agentSpaces, agentInstances and agentInstancesSummaries must all be present as arrays ([] when empty), with agentInstancesSummaries carrying a summary (id, agentSpaceId, name, createdAt, updatedAt) for the created agent space.
