Issue-Source: trace-sweep-divergence
Issue-Trace: config-compliance-summary-resource-type-names
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-compliance-summary-resource-type-names
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|GetComplianceSummaryByResourceType|2xx->2xx|$.ComplianceSummariesByResourceType[*]
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 8311fed335d0f018aff7905480e6cd65fdf9163f

# config GetComplianceSummaryByResourceType omits a requested resource type that has no tracked resources

> _Note: this issue was identified against the code base at commit `8311fed335d0f018aff7905480e6cd65fdf9163f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetComplianceSummaryByResourceType

## Description
One net-new cause: GetComplianceSummaryByResourceType answers only for the resource types the emulator happens to hold state for, dropping the other types the request named, instead of returning one summary entry per requested type.

Cause 1 of 1: a requested ResourceTypes entry with no tracked resources is omitted from ComplianceSummariesByResourceType rather than reported with zero counts.
  AWS: Smithy GetComplianceSummaryByResourceType input ResourceTypes -> ResourceTypes (list, @length min 0 max 20, member StringWithCharLimit256 @length 1..256); output ComplianceSummariesByResourceType -> list of ComplianceSummaryByResourceType {ResourceType: StringWithCharLimit256, ComplianceSummary: ComplianceSummary {CompliantResourceCount, NonCompliantResourceCount -> ComplianceContributorCount {CappedCount, CapExceeded}, ComplianceSummaryTimestamp}}; the only modelled error is InvalidParameterValueException (client, HTTP 400). The model does not state the cardinality rule in prose, so for that part: recorded behavior only. The recording shows the request naming more than one resource type and the response carrying one ComplianceSummaryByResourceType entry PER requested type, in request order, each with its ResourceType echoed verbatim from the request and, where nothing of that type is tracked, a ComplianceSummary whose CompliantResourceCount and NonCompliantResourceCount are the zero-valued capped counts {CappedCount: 0, CapExceeded: false} plus a ComplianceSummaryTimestamp. Status 200; no error is raised for a type that simply has no resources — an arbitrary, non-existent type name is answered, not refused. The requested type name is a value from the request; the zero counts and the per-type-entry rule are the requirement.
  Emulator: HTTP 200, but ComplianceSummariesByResourceType is short — the entry for the second requested type is absent entirely ($.ComplianceSummariesByResourceType[1] missing, expected an entry whose ResourceType is the requested type and whose ComplianceSummary carries zero capped counts, got None). Only the type the emulator has state for is emitted; the response's list length is driven by internal state rather than by the request.
  Why: a client that asks about N resource types and relies on getting N answers back cannot tell 'zero resources of this type' from 'this type was not reported'. Code that zips the request's ResourceTypes against the response list, or indexes the response by position, reads the wrong type's counts for every entry after the first omission; code that builds a per-type dashboard silently shows no row for a type AWS reports at zero. Because the fault depends on which types the account happens to track, it appears only for the compliant-but-empty types a caller most wants to confirm.
  Fix: the response-assembly step of GetComplianceSummaryByResourceType's handler — when the request carries a ResourceTypes list, iterate the REQUESTED types and emit a summary for each (synthesizing the zero-valued capped counts for a type with no tracked resources) instead of projecting only the types present in state.
  Traces: config-compliance-summary-resource-type-names#task#2.

Relationship to already-open issues: the open issue 20261209T115207Z-config-10-causes-refusals-aws-raises-are-answered.md discusses this fault in prose as its 'Cause 8 of 10', but its replay pointer carries NO Issue-Key for config|GetComplianceSummaryByResourceType, so this step is reported unowned by the replay and its fix would never be gated on re-running this fixture. This issue exists to carry that replay key. The same cluster's ComplianceSummaryTimestamp precision is a separate fault owned by the config timestamp-serialization bundle and is not part of this cause.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up: true, 526 steps, 483 passed, 43 mismatched, score 91.8%).

Divergence cluster (verdict: mismatch, 1 affected step, stub_path empty, owned_by empty):
  service: config
  operation: GetComplianceSummaryByResourceType
  fixture: config-compliance-summary-resource-type-names, step task#2
  expected_status: 200, actual_status: 200
  detail: $.ComplianceSummariesByResourceType[1]: missing (expected {'ComplianceSummary': {'ComplianceSummaryTimestamp': '<shaped-not-asserted>', 'CompliantResourceCount': {'CapExceeded': False, 'CappedCount': 0}, 'NonCompliantResourceCount': {'CapExceeded': False, 'CappedCount': 0}}, 'ResourceType': 'AWS::Example::Widget'}, got None)
  divergence_key: service=config|GetComplianceSummaryByResourceType|status=200->200|keys=$.ComplianceSummariesByResourceType[1]

Expected: one ComplianceSummaryByResourceType entry per requested type, the second entry naming the requested-but-untracked type with CompliantResourceCount = NonCompliantResourceCount = {CappedCount: 0, CapExceeded: false}. Actual: the list stops after the first entry; index 1 is absent. ('AWS::Example::Widget' is the value the fixture's request supplied — the requirement is that the requested type is echoed and counted at zero, not this particular name.)

Model evidence (smithy_query on services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): GetComplianceSummaryByResourceType input {ResourceTypes: list @length 0..20}, output {ComplianceSummariesByResourceType: list}, errors [InvalidParameterValueException 400]; ComplianceSummaryByResourceType = {ResourceType: StringWithCharLimit256 @length 1..256, ComplianceSummary}; ComplianceSummary = {CompliantResourceCount, NonCompliantResourceCount: ComplianceContributorCount, ComplianceSummaryTimestamp: Date}.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus) and look at fixture config-compliance-summary-resource-type-names, step task#2.
3. Equivalently by hand: against the config endpoint, call GetComplianceSummaryByResourceType with a ResourceTypes list naming two types — one the account has evaluated resources for, and one with no tracked resources of that type at all.
4. Observe the response: ComplianceSummariesByResourceType carries only one entry (the tracked type). AWS returns one entry per requested type, in request order, with the untracked type's CompliantResourceCount and NonCompliantResourceCount both {CappedCount: 0, CapExceeded: false} and a ComplianceSummaryTimestamp.
5. After the fix, re-replay config-compliance-summary-resource-type-names#task#2 and confirm $.ComplianceSummariesByResourceType[1] is present and matches the requested type with zero capped counts.
