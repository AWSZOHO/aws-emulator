Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest|run#42|AssertionError|assert (code, masked) == ("ResourceNotFoundException", _NO_SERIES), (
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: 4e5729de3e06e0c3d9b20b322c7b31a93696c61d

# iotsitewise DescribeTimeSeries: alias still on an asset property after DeleteTimeSeries is refused with the generic "dataAlias ... not found" rendering instead of "Provided Alias <alias> didn't contain timeSeries"

> _Note: this issue was identified against the code base at commit `4e5729de3e06e0c3d9b20b322c7b31a93696c61d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTimeSeries

## Description
Cause 1 of 1: DescribeTimeSeries collapses two distinct AWS not-found cases for an alias into a single message, so an alias that is still assigned to an asset property but whose time series was deleted is refused with the message AWS reserves for an alias no asset property holds at all.

AWS: Smithy (services/service-com-amazonaws-iotsitewise-awsiotsitewise) — DescribeTimeSeries GET /timeseries/describe, input member `alias` targets PropertyAlias (@length min 1), modeled error ResourceNotFoundException with @httpError 404. The model does not state the message text, so this is recorded behavior only, and the recording shows TWO distinct refusals that differ by the state of the alias:
  (a) an alias that no asset property carries — 404 ResourceNotFoundException with the message `dataAlias with accountId AwsAccountId{value=<accountId>}, alias PropertyAlias(super=PropertyAlias{value=<alias>}) not found`. Fixed text: `dataAlias with accountId AwsAccountId{value=`, `}, alias PropertyAlias(super=PropertyAlias{value=`, `}) not found`; variable parts: the caller's account id and the `alias` from the request. The emulator already matches this case (the check's earlier assertion on a never-written alias passes).
  (b) an alias that IS still set as an asset property's propertyAlias but has no time series behind it (the series was deleted by DeleteTimeSeries, which does not clear the property's alias) — 404 ResourceNotFoundException with the message template `Provided Alias <alias> didn't contain timeSeries`. Fixed text: `Provided Alias ` and ` didn't contain timeSeries`; the only variable part is the `alias` taken from the request. This is the same template family AWS uses for the (assetId, propertyId) form (`Provided assetId <assetId> propertyId <propertyId> didn't contain timeSeries`).

Emulator: after DeleteTimeSeries(alias=<a>) succeeds and the series stops being described/listed, DescribeTimeSeries(alias=<a>) is refused 404 ResourceNotFoundException but with case (a)'s message — `dataAlias with accountId AwsAccountId{value=<account>}, alias PropertyAlias(super=PropertyAlias{value=<alias>}) not found` — i.e. it resolves the alias only through its time-series index and, finding nothing, reports the alias as entirely unknown. It never emits the `Provided Alias ... didn't contain timeSeries` form.

Why: the two messages are the only thing distinguishing "this alias was never configured on any property" from "the property still carries this alias but its series is gone". A client that reads the first as a configuration error will re-run UpdateAssetProperty to set an alias that is already set, instead of re-ingesting a value to recreate the series; conversely a client matching AWS's `didn't contain timeSeries` sentence does not recognise the refusal at all. The emulator's state also loses the fact that the deleted series' alias is still attached to the property, which is what AWS reports here.

Fix: the DescribeTimeSeries handler's alias-resolution path (and the state it consults) must resolve the alias against the asset properties' propertyAlias values as well as the time-series index: when a property still carries the alias but no time series exists for it, raise ResourceNotFoundException (404) with the `Provided Alias <alias> didn't contain timeSeries` template; keep the existing `dataAlias ... not found` message only for an alias no property carries. DeleteTimeSeries must leave the property's alias in place (it already does, per the check's later ListTimeSeries assertions passing).

Related but not covering this: open issue 20261209T135349Z-iotsitewise-time-series-identity-and-lifecycle-diverge-composite.md, whose Cause 6 asserts the opposite mapping — it claims the `dataAlias ... not found` rendering should be replaced by `Provided Alias ... didn't contain timeSeries` for an alias that names no series. The behavioral recording here shows `dataAlias ... not found` IS AWS's wording for an alias no property holds, so a fix that simply swaps the message for all alias lookups would break the case that currently passes. Both must be distinguished by state.

Traces: iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest.

## Evidence
Check iotsitewise.unwritten-alias-time-series-rejected-beside-asset-property-ingest, after a successful BatchPutAssetPropertyValue through the property alias and a successful DeleteTimeSeries(alias=<written>):

DescribeTimeSeries(alias=<written>) —
  expected: HTTP 404, code ResourceNotFoundException, message "Provided Alias <alias> didn't contain timeSeries"
  actual:   HTTP 404, code ResourceNotFoundException, message 'dataAlias with accountId AwsAccountId{value=<account>}, alias PropertyAlias(super=PropertyAlias{value=<alias>}) not found'

Assertion: `AssertionError: describing the deleted alias answered 'ResourceNotFoundException' 'dataAlias with accountId AwsAccountId{value=<account>}, alias PropertyAlias(super=PropertyAlias{value=<alias>}) not found'` (the check masks the account id and the alias before comparing, so only the fixed text differs).

The same check's earlier step — DescribeTimeSeries(alias=<an alias never set on any property>) — passes against the `dataAlias ... not found` message, which is how the two cases are shown to be distinct. The alias, account id, asset/property/series ids in any one run are per-run values filling the templates; only the 404, the ResourceNotFoundException code and the fixed message text are requirements.

## Steps to Reproduce
1. CreateAssetModel with one DOUBLE measurement property named 'flow'; wait until assetModelStatus.state == ACTIVE and note the property id.
2. CreateAsset from that model; wait until assetStatus.state == ACTIVE.
3. UpdateAssetProperty(assetId, propertyId, propertyAlias='/<name>/flow'); wait for the asset to return to ACTIVE.
4. BatchPutAssetPropertyValue with one entry on propertyAlias='/<name>/flow' (errorEntries must be empty), then DescribeTimeSeries(alias='/<name>/flow') until it answers 200 — the series now exists.
5. DescribeTimeSeries(alias='/<name>/pressure') (an alias no property carries) — 404 'dataAlias with accountId AwsAccountId{value=...}, alias PropertyAlias(super=PropertyAlias{value=/<name>/pressure}) not found'. This matches AWS.
6. DeleteTimeSeries(alias='/<name>/flow'); poll DescribeTimeSeries(alias='/<name>/flow') until it stops answering 200.
7. DescribeTimeSeries(alias='/<name>/flow') — the property still carries this alias, so AWS refuses with "Provided Alias /<name>/flow didn't contain timeSeries"; the emulator instead repeats the step-5 'dataAlias ... not found' rendering.
