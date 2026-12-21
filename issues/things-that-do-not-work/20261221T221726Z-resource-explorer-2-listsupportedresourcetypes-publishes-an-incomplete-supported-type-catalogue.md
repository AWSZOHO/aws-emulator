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
Issue-Commit: 8c0a7d5055ba539be81a5bcd8ce48565b3e6e259

# ListSupportedResourceTypes publishes an incomplete supported-type catalogue

> _Note: this issue was identified against the code base at commit `8c0a7d5055ba539be81a5bcd8ce48565b3e6e259`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSupportedResourceTypes

## Description
Cause 1 of 1: the static supported-type catalogue the handler publishes is missing several hundred of the rows Resource Explorer actually supports, so every position past the first missing row is occupied by the wrong resource type.

AWS: `ListSupportedResourceTypes` "retrieves a list of all resource types currently supported by Amazon Web Services Resource Explorer" and its output member `ResourceTypes` (ResourceTypeList of `SupportedResourceType`) is "the list of resource types supported by Resource Explorer" (Smithy: ListSupportedResourceTypes -> ListSupportedResourceTypesOutput.ResourceTypes : ResourceTypeList; SupportedResourceType{Service, ResourceType, CFNResourceTypes:CFNResourceTypeList}; http POST /ListSupportedResourceTypes, success 200; paginated items=ResourceTypes, inputToken/outputToken=NextToken, pageSize=MaxResults with MaxResults @range min 1 max 1000). The model constrains the SHAPE of a row but not the membership of the set, so the set itself is recorded behavior only: the recorded response is the service's own published catalogue, held in ascending `ResourceType` order, with `Service` being the identifier's first segment and `CFNResourceTypes` carrying every CloudFormation type registered for that identifier (absent entirely for a type CloudFormation models no resource for). The recording answers HTTP 200 and carries no error.

Emulator: the step answers HTTP 200 as well, but the `ResourceTypes` array it serves is a strict SUBSET of the recorded one. The replay reports a positional mismatch at roughly 350 indices of the recorded array (first at `$.ResourceTypes[88]`, continuing through `$.ResourceTypes[741]`), and every one of them is the same shape of defect: the recorded row is absent from the emulator's list, so the row that follows it slides up into its index. Concretely, at the first diverging positions the recording expects and the emulator does not publish:
  - `cleanrooms:membership/analysistemplate` (CFNResourceTypes `["AWS::CleanRooms::AnalysisTemplate"]`) — index 88, where the emulator instead has `cleanrooms:membership/privacybudgettemplate`
  - `cloudformation:guard-hook` (`["AWS::CloudFormation::GuardHook"]`) — index 91, where the emulator has `cloudformation:stackset`
  - `cloudformation:lambda-hook` (`["AWS::CloudFormation::LambdaHook"]`) — index 92, where the emulator has `cloudfront:cache-policy`
  - `cloudfront:field-level-encryption-config` (`["AWS::CloudFront::FieldLevelEncryptionConfig"]`) — index 98
  - `cloudfront:field-level-encryption-profile` (`["AWS::CloudFront::FieldLevelEncryptionProfile"]`) — index 99
  - `cloudtrail:dashboard` (`["AWS::CloudTrail::Dashboard"]`) — index 107, where the emulator has `cloudwatch:metric-stream`
  - a `codebuild:report-group`-family row (`["AWS::CodeBuild::ReportGr…"]`) — index 117
None of these identifiers appear in `CATALOGUE`, and the drift continues across the whole alphabet (the diverging index set is dense from 88 to 741). The emulator's ordering and row shape are correct — only membership is wrong — and the misses are not confined to one namespace, so this is one incomplete table rather than a per-service omission.

Note also that the catalogue module's own prose asserts the recorded response "carries no `codebuild:report-group` row" and uses that as a rule for excluding rows that CloudFormation models; the recording contradicts that assertion at index 117, so the exclusion reasoning written into the module is itself a source of missing rows and should be re-derived from the recorded answer rather than from what CloudFormation models.

Why: a client that enumerates this catalogue to decide whether a resource-type filter is valid, to build a type picker, or to diff supported types against what it indexes, is told that hundreds of types Resource Explorer supports do not exist — so valid `resource-type:` search filters look unsupported and are rejected client-side before they ever reach the service. Because the list is positional and paginated, a client that pages it also receives a DIFFERENT type at a given offset than AWS returns, so any caller correlating page offsets or caching by index reads the wrong row rather than merely a short list.

Fix: the operation's static state — the `CATALOGUE` table in the Resource Explorer service crate's supported-type state module, which the `ListSupportedResourceTypes` handler maps and paginates verbatim. The handler, ordering invariant and pagination are correct; the row set is what is short. Membership must be taken from the recorded `ListSupportedResourceTypes` answer in both directions (add every identifier it carries, drop every row it does not), not inferred from which CloudFormation resource types exist.

Traces: resource-explorer-2-catalog-list-supported-resource-types#task#1.

## Evidence
Fixture `resource-explorer-2-catalog-list-supported-resource-types`, step `task#1`, operation ListSupportedResourceTypes, verdict `mismatch`.

Expected status 200, actual status 200 — the body diverges, not the status, and no error code is involved.

Replay detail (positional diff against the recorded `ResourceTypes` array), first entries:
- `$.ResourceTypes[88]`: expected `{"Service":"cleanrooms","ResourceType":"cleanrooms:membership/analysistemplate","CFNResourceTypes":["AWS::CleanRooms::AnalysisTemplate"]}`, got `{"Service":"cleanrooms","ResourceType":"cleanrooms:membership/privacybudgettemplate","CFNResourceTypes":["AWS::CleanRooms::PrivacyBudgetTemplate"]}`
- `$.ResourceTypes[91]`: expected `cloudformation:guard-hook` / `["AWS::CloudFormation::GuardHook"]`, got `cloudformation:stackset` / `["AWS::CloudFormation::StackSet"]`
- `$.ResourceTypes[92]`: expected `cloudformation:lambda-hook` / `["AWS::CloudFormation::LambdaHook"]`, got `cloudfront:cache-policy` / `["AWS::CloudFront::CachePolicy"]`
- `$.ResourceTypes[98]`: expected `cloudfront:field-level-encryption-config` / `["AWS::CloudFront::FieldLevelEncryptionConfig"]`, got `cloudfront:origin-request-policy`
- `$.ResourceTypes[99]`: expected `cloudfront:field-level-encryption-profile` / `["AWS::CloudFront::FieldLevelEncryptionProfile"]`, got `cloudfront:realtime-log-config`
- `$.ResourceTypes[107]`: expected `cloudtrail:dashboard` / `["AWS::CloudTrail::Dashboard"]`, got `cloudwatch:metric-stream`
- `$.ResourceTypes[117]`: expected a `AWS::CodeBuild::ReportGr…` row

The divergence key enumerates ~350 diverging indices spanning `$.ResourceTypes[88]` through `$.ResourceTypes[741]`, all of the same kind: a recorded row absent from the emulator's list, shifting its successors up by one.

Corroborating source state: the emulator's `CATALOGUE` jumps from `cleanrooms:configuredtable` straight to `cleanrooms:membership/privacybudgettemplate` (no `cleanrooms:membership/analysistemplate`), from `cloudformation:stack` to `cloudformation:stackset` (no `guard-hook`, no `lambda-hook`), lists no `cloudfront:field-level-encryption-*`, goes `cloudtrail:channel`→`cloudtrail:eventdatastore`→`cloudtrail:trail` (no `cloudtrail:dashboard`), and goes `codebuild:project`→`codecommit:repository` (no report-group row).

Not covered by the one open Resource Explorer issue, "Resource Explorer: GetIndex answers ResourceNotFoundException after a CloudFormation stack created the region's index": that is a behavioral-corpus finding about per-region index state visibility to GetIndex, and carries no replay key for this fixture step.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `resource-explorer-2-catalog-list-supported-resource-types`, step `task#1`.
2. Call `POST /ListSupportedResourceTypes` against the Resource Explorer endpoint with an empty body (no MaxResults, no NextToken), paging with the returned NextToken until it is absent, and concatenate the `ResourceTypes` arrays.
3. Compare the concatenated array element-by-element with the recorded response: it answers 200 but the array is a strict subset, first diverging at index 88.
4. Confirm by looking for the recorded identifiers `cleanrooms:membership/analysistemplate`, `cloudformation:guard-hook`, `cloudformation:lambda-hook`, `cloudfront:field-level-encryption-config`, `cloudfront:field-level-encryption-profile` and `cloudtrail:dashboard` in the emulator's answer — none of them are present, and each absence shifts every following row up one index.
