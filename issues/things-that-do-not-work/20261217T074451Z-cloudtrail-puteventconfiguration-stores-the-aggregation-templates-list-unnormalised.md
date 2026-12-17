Issue-Source: trace-sweep-divergence
Issue-Trace: put-event-configuration-aggregation-templates-count-bounds
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: put-event-configuration-aggregation-templates-count-bounds
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|PutEventConfiguration|2xx->2xx|$.AggregationConfigurations[*].Templates[*]
Issue-Key: cloudtrail|GetEventConfiguration|2xx->2xx|$.AggregationConfigurations[*].Templates[*]
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2

# CloudTrail PutEventConfiguration stores the aggregation Templates list unnormalised, so both it and GetEventConfiguration echo repeated entries

> _Note: this issue was identified against the code base at commit `9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventConfiguration

## Description
Two net-new root causes with one shared fault: an AggregationConfiguration whose Templates list repeats the same values is stored verbatim instead of being reduced to the distinct set AWS keeps, so both the write path's response and the subsequent read path return a Templates list far longer than AWS's. Both causes must be closed before submitting.

Cause 1 of 2: PutEventConfiguration's response echoes the request's repeated Templates entries.
AWS: Smithy: AggregationConfiguration.Templates is a required list with @length min 1 max 50 of the aggregation-template enum. A request whose Templates list repeats the enum values is accepted (HTTP 200) and the response's AggregationConfigurations[0].Templates carries only the distinct templates named — the list AWS returns is the set of configured templates, not the caller's sequence. Recorded behavior only for the de-duplication itself: the recorded 200 response carries exactly three Templates entries where the request carried fifty repetitions of those same three.
Emulator: HTTP 200, but AggregationConfigurations[0].Templates is returned with every submitted element — indices 3..49 are present as extras, cycling the same values the first three entries already carry.
Why: a client reading back what it just configured sees a list whose length and contents it never agreed to; de-duplicating client-side is not possible if the emulator is treated as the source of truth, and any assertion on the configured template set fails.
Fix: PutEventConfiguration's handler/state — normalise the Templates list to its distinct members when storing the aggregation configuration, and serialise the stored set.
Traces: put-event-configuration-aggregation-templates-count-bounds#task#9.

Cause 2 of 2: GetEventConfiguration reads the same unnormalised list back.
AWS: GetEventConfiguration returns the stored aggregation configuration; its AggregationConfigurations[0].Templates carries the same distinct template set the write path returned (three entries for the request above).
Emulator: the read path returns the identical over-long list, extras at indices 3..49 — confirming the defect is in what was stored, not only in the write response's serialiser.
Why: the wrong configuration is durable, so every later read of the event configuration is wrong too.
Fix: the event-configuration state that PutEventConfiguration writes and GetEventConfiguration reads (normalise on write; a read-side filter alone would leave stored state wrong).
Traces: put-event-configuration-aggregation-templates-count-bounds#task#11.

## Evidence
Both are 200->200 body mismatches on AggregationConfigurations[0].Templates.
Cause 1 (put-event-configuration-aggregation-templates-count-bounds#task#9, PutEventConfiguration) — expected Templates to end at index 2; actual carries extras from index 3 to index 49: $.AggregationConfigurations[0].Templates[3]: extra (expected None, got 'API_ACTIVITY'), [4]: 'RESOURCE_ACCESS', [5]: 'USER_ACTIONS', [6]: 'API_ACTIVITY', ... repeating that 3-cycle through [49].
Cause 2 (put-event-configuration-aggregation-templates-count-bounds#task#11, GetEventConfiguration) — the identical extra-index set is returned on the read path, expected None at [3]..[49], got the same 'API_ACTIVITY'/'RESOURCE_ACCESS'/'USER_ACTIONS' cycle.

## Steps to Reproduce
Replay put-event-configuration-aggregation-templates-count-bounds against the emulator.
Cause 1: PutEventConfiguration on a trail with one AggregationConfigurations entry whose Templates list repeats the same aggregation templates up to the modelled maximum of 50; compare the response's AggregationConfigurations[0].Templates against the distinct set submitted.
Cause 2: then call GetEventConfiguration for the same trail and compare AggregationConfigurations[0].Templates the same way.
