Issue-Source: trace-sweep-divergence
Issue-Trace: resource-explorer-2-catalog-list-supported-resource-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-explorer-2-catalog-list-supported-resource-types
Issue-Shape-Id: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Key: resource-explorer-2|ListSupportedResourceTypes|2xx->2xx|$.ResourceTypes[*]
Issue-Finder-Service: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Trace-Services: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: 6c7b2d6cadf009d0ca24feb12d969c3b79a4d143

# Resource Explorer: ListSupportedResourceTypes publishes a supported-type catalogue that does not match the service's

> _Note: this issue was identified against the code base at commit `6c7b2d6cadf009d0ca24feb12d969c3b79a4d143`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSupportedResourceTypes

## Description
ListSupportedResourceTypes answers HTTP 200 but the ResourceTypes list it publishes is not the catalogue Resource Explorer publishes: roughly 340 of the 652+ list positions carry a different row than the recorded response, starting at $.ResourceTypes[23]. Two distinct causes produce that, and BOTH must be closed.

Cause 1 of 2: the published supported-type catalogue is incomplete and its sequence does not match the service's.
AWS: Smithy: ListSupportedResourceTypes -> ListSupportedResourceTypesOutput$ResourceTypes (ResourceTypeList of SupportedResourceType{Service, ResourceType, CFNResourceTypes}), http POST /ListSupportedResourceTypes, success 200, paginated {items: ResourceTypes, inputToken/outputToken: NextToken, pageSize: MaxResults}. The model documents the operation as retrieving "all resource types currently supported by Amazon Web Services Resource Explorer" and SupportedResourceType$ResourceType as "the unique identifier of the resource type", but it does not enumerate the set or fix an order, so the membership and the sequence are recorded behavior only. The recording shows a catalogue that includes, among others, the whole `chime:` namespace (`chime:app-instance` / AWS::Chime::AppInstance, `chime:app-instance/bot` / AWS::Chime::AppInstanceBot, `chime:app-instance/user` / AWS::Chime::AppInstanceUser, `chime:media-insights-pipeline-configuration`), `bedrock:prompt` / AWS::Bedrock::Prompt, `bedrock:prompt-router` / AWS::Bedrock::IntelligentPromptRouter and `budgets:budget/action` / AWS::Budgets::BudgetsAction; and it shows a sequence that is not ascending by ResourceType (position 66 is `bedrock:prompt-router` while position 68 is `budgets:budget/action`).
Emulator: it serves the static table crate::state::supported_types::CATALOGUE, re-sorted ascending by ResourceType and held under an `is_sorted` invariant. That table publishes no `chime:` row at all (it goes straight from `ce:costcategory` to `cleanrooms:collaboration`), no `bedrock:prompt` or `bedrock:prompt-router` (it goes from `bedrock:knowledge-base` to `budgets:budget`), and no `budgets:budget/action`; it also carries a net surplus of ~13 rows ahead of the `batch:`/`bedrock:` block, which is why the two lists are mis-aligned by that much from position 65 onward. Replay reports $.ResourceTypes[65] expected {Service: bedrock, ResourceType: bedrock:prompt, CFNResourceTypes: [AWS::Bedrock::Prompt]} got {Service: batch, ResourceType: batch:compute-environment, CFNResourceTypes: [AWS::Batch::ComputeEnvironment]}; [66] expected bedrock:prompt-router got batch:job-definition; [68] expected budgets:budget/action got batch:scheduling-policy; [71]-[74] expected chime:app-instance, chime:app-instance/bot, chime:app-instance/user, chime:media-insights-pipeline-configuration got bedrock:agent-alias, bedrock:application-inference-profile, bedrock:data-automation-project, bedrock:flow.
Why: this operation is the authoritative enumeration a client uses to decide which resource types it may name — in a Search/CreateView resource-type filter, in a console type picker, or when validating input before calling the service. A client that enumerates it cannot discover whole namespaces the service indexes (nothing under `chime:` is reachable at all), so it rejects or hides resource types that are in fact supported, and a client that pages the result with MaxResults/NextToken gets a different page boundary than the service returns because the underlying sequence differs.
Fix: the operation's state — the static catalogue table the handler reads — plus the handler's decision to re-order it rather than publish it in the service's own sequence. Membership must be the published set, and the sequence the operation emits must be the service's rather than an ascending-ResourceType sort imposed by the emulator.

Cause 2 of 2: CFNResourceTypes is serialized even when the type has no CloudFormation type, where the service omits the member.
AWS: Smithy: SupportedResourceType$CFNResourceTypes (CFNResourceTypeList) is an OPTIONAL member documented as "the CloudFormation resource type identifiers for this resource type, such as AWS::EC2::Instance"; it carries no @default and no @required, so a type CloudFormation does not model simply does not carry the member. The recording bears that out: the expected row for `chime:media-insights-pipeline-configuration` is {ResourceType, Service} with NO CFNResourceTypes key, while every neighbouring row that does have CloudFormation types carries it.
Emulator: the handler maps every catalogue row with cfn_resource_types: Some(...) unconditionally, so a row whose table entry holds an empty list (for example `apprunner:connection`, written as `entry("apprunner:connection", &[])`) is published as "CFNResourceTypes": [] instead of with the member absent.
Why: absent and empty are different answers on the wire. A client that tests for the presence of CFNResourceTypes to decide whether a supported type is CloudFormation-manageable classifies every such type as manageable-with-zero-types, and a client that round-trips or diffs the catalogue against the service's response sees a spurious difference on every CloudFormation-unmodelled type.
Fix: the operation's serializer/handler mapping — emit the member only when the row actually carries CloudFormation type identifiers (None, not Some(empty)), in services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/ops/list_supported_resource_types.rs.

Note: the one open Resource Explorer issue (Resource Explorer: GetIndex answers ResourceNotFoundException after a CloudFormation stack created the region's index) is about GetIndex and the index state a CloudFormation provider writes; it does not cover this operation or this catalogue, so neither cause above is owned by it.

Traces: resource-explorer-2-catalog-list-supported-resource-types#task#1 (both causes are observable in this one recorded step: the mis-aligned/missing rows and the expected chime:media-insights-pipeline-configuration row that omits CFNResourceTypes).

## Evidence
Fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1, operation ListSupportedResourceTypes, verdict mismatch. Status agrees (expected 200, actual 200); the response BODY diverges.

Replay reports ~340 diverging positions in $.ResourceTypes out of 652+ (first at $.ResourceTypes[23]; keys run to $.ResourceTypes[651]). Verbatim examples from the divergence detail:
  $.ResourceTypes[65]: expected {'Service': 'bedrock', 'ResourceType': 'bedrock:prompt', 'CFNResourceTypes': ['AWS::Bedrock::Prompt']}, got {'Service': 'batch', 'ResourceType': 'batch:compute-environment', 'CFNResourceTypes': ['AWS::Batch::ComputeEnvironment']}
  $.ResourceTypes[66]: expected {'Service': 'bedrock', 'ResourceType': 'bedrock:prompt-router', 'CFNResourceTypes': ['AWS::Bedrock::IntelligentPromptRouter']}, got {'Service': 'batch', 'ResourceType': 'batch:job-definition', 'CFNResourceTypes': ['AWS::Batch::JobDefinition']}
  $.ResourceTypes[68]: expected {'Service': 'budgets', 'ResourceType': 'budgets:budget/action', 'CFNResourceTypes': ['AWS::Budgets::BudgetsAction']}, got {'Service': 'batch', 'ResourceType': 'batch:scheduling-policy', 'CFNResourceTypes': ['AWS::Batch::SchedulingPolicy']}
  $.ResourceTypes[71]: expected {'Service': 'chime', 'ResourceType': 'chime:app-instance', 'CFNResourceTypes': ['AWS::Chime::AppInstance']}, got {'Service': 'bedrock', 'ResourceType': 'bedrock:agent-alias', 'CFNResourceTypes': ['AWS::Bedrock::AgentAlias']}
  $.ResourceTypes[72]: expected chime:app-instance/bot (AWS::Chime::AppInstanceBot), got bedrock:application-inference-profile
  $.ResourceTypes[73]: expected chime:app-instance/user (AWS::Chime::AppInstanceUser), got bedrock:data-automation-project
  $.ResourceTypes[74]: expected {'ResourceType': 'chime:media-insights-pipeline-configuration', 'Service': 'chime'} -- NO CFNResourceTypes member -- got {'Service': 'bedrock', 'ResourceType': 'bedrock:flow', 'CFNResourceTypes': ['AWS::Bedrock::Flow']}

Corroborating source evidence for cause 1 (catalogue membership): services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs is asserted sorted ascending by ResourceType (is_sorted, line 84), and it contains NO `chime:` row -- line 287 `ce:costcategory` is immediately followed by line 288 `cleanrooms:collaboration` -- no `bedrock:prompt` or `bedrock:prompt-router` -- line 281 `bedrock:knowledge-base` is immediately followed by line 282 `budgets:budget` -- and no `budgets:budget/action` -- line 282 `budgets:budget` is immediately followed by line 283 `cassandra:keyspace`. Because the table is sorted, these identifiers cannot appear elsewhere in it.

Corroborating source evidence for cause 2 (always-present member): src/ops/list_supported_resource_types.rs lines 177-183 build `cfn_resource_types: Some(published.cfn_resource_types.iter().map(...).collect())` unconditionally, so a row declared with an empty slice (e.g. supported_types.rs line 188, `entry("apprunner:connection", &[])`) serializes as "CFNResourceTypes": [] rather than omitting the member as the recorded chime:media-insights-pipeline-configuration row does.

No error code or error message is involved: both sides answer 200.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1 (POST /ListSupportedResourceTypes with no MaxResults/NextToken).
3. Compare the response's ResourceTypes list element-by-element with the recorded one: ~340 of 652+ positions differ, first at index 23.
4. For cause 1, grep the served list for ResourceType values `chime:app-instance`, `chime:app-instance/bot`, `chime:app-instance/user`, `chime:media-insights-pipeline-configuration`, `bedrock:prompt`, `bedrock:prompt-router` and `budgets:budget/action`: none are present, though the recorded response carries all of them. Note also that the recorded sequence is not ascending by ResourceType (index 66 is bedrock:prompt-router, index 68 is budgets:budget/action) while the served one is.
5. For cause 2, find the served row whose ResourceType is `apprunner:connection` (a type with no CloudFormation type): it carries "CFNResourceTypes": [], whereas the recorded row for the equivalent case (`chime:media-insights-pipeline-configuration`) omits the CFNResourceTypes member entirely.
