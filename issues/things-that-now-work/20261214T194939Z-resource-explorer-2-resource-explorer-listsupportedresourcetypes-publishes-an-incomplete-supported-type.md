Issue-Source: trace-sweep-divergence
Issue-Trace: resource-explorer-2-catalog-list-supported-resource-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-explorer-2-catalog-list-supported-resource-types
Issue-Shape-Id: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Key: resource-explorer-2|ListSupportedResourceTypes|2xx->2xx|$.ResourceTypes[*]
Issue-Finder-Service: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Trace-Services: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: 4ea038e03054d1ad4b60ad4c00837d4404b58163

# Resource Explorer ListSupportedResourceTypes publishes an incomplete supported-type catalogue

> _Note: this issue was identified against the code base at commit `4ea038e03054d1ad4b60ad4c00837d4404b58163`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSupportedResourceTypes

## Description
Cause 1 of 1: the `ResourceTypes` array `ListSupportedResourceTypes` publishes omits a large fraction of the resource-type identifiers Resource Explorer actually supports, so every array position after the first omission names a different type than AWS does.

AWS: `ListSupportedResourceTypes` "retrieves a list of all resource types currently supported by Amazon Web Services Resource Explorer", and its output member `ResourceTypes` is "the list of resource types supported by Resource Explorer" (Smithy: ListSupportedResourceTypes -> ListSupportedResourceTypesOutput.ResourceTypes : ResourceTypeList of SupportedResourceType {Service, ResourceType, CFNResourceTypes}; HTTP POST /ListSupportedResourceTypes, success 200; paginated inputToken=NextToken/outputToken=NextToken/pageSize=MaxResults/items=ResourceTypes). The model constrains the element shape but not the catalogue's membership, so the membership requirement is recorded behavior only: the recorded response is the service-wide set of `<service>:<type>` identifiers Resource Explorer indexes, published in ascending `ResourceType` order. The recording shows it spans at least 650 entries and includes, among others, `bedrock:prompt` (CFNResourceTypes `AWS::Bedrock::Prompt`), `bedrock:prompt-router` (`AWS::Bedrock::IntelligentPromptRouter`), `budgets:budget/action` (`AWS::Budgets::BudgetsAction`), `chime:app-instance` (`AWS::Chime::AppInstance`), `chime:app-instance/bot` (`AWS::Chime::AppInstanceBot`), `chime:app-instance/user` (`AWS::Chime::AppInstanceUser`) and `chime:media-insights-pipeline-configuration` (no CFNResourceTypes member at all). The status is 200 and no error is involved — the divergence is wholly in the response body.

Emulator: the handler answers 200 and serializes a page of the static table `crate::state::supported_types::CATALOGUE`, but that table is a strict subset of the published set. It carries no `bedrock:prompt`, no `bedrock:prompt-router`, no `budgets:budget/action` and no `chime:*` row whatsoever: its bedrock block ends at `bedrock:knowledge-base` and is followed directly by `budgets:budget`, then `cassandra:keyspace`. Because the omissions shift every later element, the replayed response diverges at hundreds of array positions: at `$.ResourceTypes[65]` AWS has `bedrock:prompt` while the emulator has `batch:compute-environment`; at `[66]` AWS has `bedrock:prompt-router` while the emulator has `batch:job-definition`; at `[68]` AWS has `budgets:budget/action` while the emulator has `batch:scheduling-policy`; at `[71]`-`[75]` AWS has the `chime:*` rows while the emulator has `bedrock:agent-alias`, `bedrock:application-inference-profile`, `bedrock:data-automation-project`, `bedrock:flow` and so on. The divergence key lists roughly 370 diverging positions up to `$.ResourceTypes[649]`. The row *shape* is right (Service derived from the identifier's first segment, CFNResourceTypes absent rather than empty when CloudFormation models nothing) — only the catalogue's membership is wrong.

Why: a client that enumerates this catalogue to discover or validate resource types — for example to check a `resource_type` filter before calling `Search`/`ListResources`, to build a type picker, or to page the whole catalogue and compare it against its own inventory — concludes that types AWS does index are unsupported, and rejects or silently drops filters AWS accepts. Because the list is positional and paginated, the misalignment also means a client that remembers an offset or a `NextToken` from a real AWS run resumes at a different type here, so page boundaries and per-page contents do not reproduce.

Fix: the operation's static state — the catalogue table that backs it, not the handler or the serializer, which both behave correctly. The table must be completed to the full published set (and kept in ascending `ResourceType` order, as its own `is_sorted` invariant requires) so that every identifier the service publishes has exactly one row, with its registered CloudFormation types and with the member omitted where there are none.

Note: the only other open Resource Explorer issue (`Resource Explorer: GetIndex answers ResourceNotFoundException after a CloudFormation stack created the region's index`) concerns index state for `GetIndex` and does not cover this catalogue-content defect.

Traces: fixture `resource-explorer-2-catalog-list-supported-resource-types`, step `task#1`.

## Evidence
Fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1 (verdict: mismatch).
Expected status 200, actual status 200 — the body diverges, not the status.

Sample of the reported per-path divergences:
  $.ResourceTypes[65]: expected {"Service": "bedrock", "ResourceType": "bedrock:prompt", "CFNResourceTypes": ["AWS::Bedrock::Prompt"]}
                       actual   {"Service": "batch", "ResourceType": "batch:compute-environment", "CFNResourceTypes": ["AWS::Batch::ComputeEnvironment"]}
  $.ResourceTypes[66]: expected {"Service": "bedrock", "ResourceType": "bedrock:prompt-router", "CFNResourceTypes": ["AWS::Bedrock::IntelligentPromptRouter"]}
                       actual   {"Service": "batch", "ResourceType": "batch:job-definition", "CFNResourceTypes": ["AWS::Batch::JobDefinition"]}
  $.ResourceTypes[68]: expected {"Service": "budgets", "ResourceType": "budgets:budget/action", "CFNResourceTypes": ["AWS::Budgets::BudgetsAction"]}
                       actual   {"Service": "batch", "ResourceType": "batch:scheduling-policy", "CFNResourceTypes": ["AWS::Batch::SchedulingPolicy"]}
  $.ResourceTypes[71]: expected {"Service": "chime", "ResourceType": "chime:app-instance", "CFNResourceTypes": ["AWS::Chime::AppInstance"]}
                       actual   {"Service": "bedrock", "ResourceType": "bedrock:agent-alias", "CFNResourceTypes": ["AWS::Bedrock::AgentAlias"]}
  $.ResourceTypes[72]: expected chime:app-instance/bot (AWS::Chime::AppInstanceBot); actual bedrock:application-inference-profile
  $.ResourceTypes[73]: expected chime:app-instance/user (AWS::Chime::AppInstanceUser); actual bedrock:data-automation-project
  $.ResourceTypes[74]: expected chime:media-insights-pipeline-configuration (no CFNResourceTypes); actual bedrock:flow

The divergence key enumerates ~370 diverging positions, the highest being $.ResourceTypes[649], i.e. the misalignment runs to the end of the recorded list.

Source confirming the omissions (file/line citations):
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/ops/list_supported_resource_types.rs:170 — handler maps crate::state::supported_types::CATALOGUE straight into the output.
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs:113 — CATALOGUE definition.
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs:291-294 — bedrock:guardrail, bedrock:knowledge-base, budgets:budget, cassandra:keyspace appear consecutively: no bedrock:prompt, no bedrock:prompt-router, no budgets:budget/action and no chime:* row exists anywhere in the table.

## Steps to Reproduce
1. Boot the emulator from this checkout and ensure the resource-explorer-2 service is mounted.
2. Replay fixture `resource-explorer-2-catalog-list-supported-resource-types`, step `task#1` — i.e. POST /ListSupportedResourceTypes with an empty body (no MaxResults, no NextToken) to the Resource Explorer endpoint.
3. Compare the returned `ResourceTypes` array element-by-element with the recorded AWS response. The two agree up to index 64 and then diverge: index 65 is `bedrock:prompt` in the recording and `batch:compute-environment` in the emulator.
4. Search the returned array for `bedrock:prompt`, `bedrock:prompt-router`, `budgets:budget/action` and any `chime:*` resource type: all are absent from the emulator's answer and present in the recording.
5. Page the full catalogue (follow NextToken to exhaustion) and compare lengths: the emulator's catalogue is shorter than the recorded one, which runs to at least index 649.
