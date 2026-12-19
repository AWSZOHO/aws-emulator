Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iotsitewise.average-aggregate-of-a-string-property-rejected iotsitewise.batch-put-into-a-transform-property-rejected-beside-its-input iotsitewise.batch-put-value-of-the-wrong-data-type-is-rejected-per-entry iotsitewise.opcua-source-count-limit-101-rejected iotsitewise.transform-attribute-change-applies-only-to-later-measurements iotsitewise.update-asset-property-alias-held-by-another-asset-rejected
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise.average-aggregate-of-a-string-property-rejected|_refusal#27|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iotsitewise.batch-put-into-a-transform-property-rejected-beside-its-input|run#21|AssertionError|assert [e["entryId"] for e in errors] == ["computed"], (
Issue-Key: iotsitewise.batch-put-value-of-the-wrong-data-type-is-rejected-per-entry|run#18|AssertionError|assert refused == {
Issue-Key: iotsitewise.opcua-source-count-limit-101-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: iotsitewise.transform-attribute-change-applies-only-to-later-measurements|run#27|AssertionError|assert unchanged == before, f"the gain change alone altered the transform history to {unchanged!r}"
Issue-Key: iotsitewise.update-asset-property-alias-held-by-another-asset-rejected|run#22|AssertionError|assert got == want, f"claiming a held alias was refused with {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: b8a141416efd2dfbe5066a53ab27fe0d8c5a13de

# iotsitewise: 6 net-new causes — aggregates/transform/limit rules not enforced, transform history rewritten retroactively, and two refusal messages emulator-authored

> _Note: this issue was identified against the code base at commit `b8a141416efd2dfbe5066a53ab27fe0d8c5a13de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetPropertyAggregates

## Description
This issue bundles 6 distinct root causes in the IoT SiteWise crate. A fixer must close ALL SIX before submitting; each cause names its own failing checks. None of these is covered by the open issues 20261024T100802Z-iotsitewise-describedefaultencryptionconfiguration-stub.md, 20261029T194801Z-iotsitewise-asset-hierarchy-refusals-answer-the-wrong-error-class.md or 20261109T115126Z-iotsitewise-deleteassetmodel-accepts-a-delete-on-a-model-still.md, and the resolved 20261128T073738Z-iotsitewise-batch-entry-handling-diverges-alias-not-found-text.md covers other per-entry strings (alias not-found, window, identification, count limits, timestamp window) but NOT the data-type mismatch string of Cause 3.

Cause 1 of 6: GetAssetPropertyAggregates serves an AVERAGE over a STRING property instead of refusing it.
AWS: only COUNT is defined for a property whose dataType is STRING. A request whose aggregateTypes names AVERAGE for such a property is refused with HTTP 400 InvalidRequestException and the message "Aggregate type AVERAGE is not implemented for property data type STRING. The following aggregate types are allowed: [COUNT]" — fixed text with three variable parts taken from the request and the property's model: the requested aggregate type, the property's dataType, and the bracketed list of the types that ARE allowed for that dataType (Smithy: GetAssetPropertyAggregates.aggregateTypes required, member AggregateType enum [AVERAGE, COUNT, MAXIMUM, MINIMUM, SUM, STANDARD_DEVIATION]; error InvalidRequestException, client, httpError 400; the message text is recorded behavior).
Emulator: answers HTTP 200 with aggregatedValues = [] — the call succeeds and the client is left to read "no buckets" as "no data in the window".
Why: a client cannot tell an unsupported aggregate selection from an empty window; a dashboard that asks for AVERAGE over a STRING property silently charts nothing instead of surfacing a request error, and the allowed-type list AWS hands back (the documented way to discover that COUNT is the only option) never arrives.
Fix: the aggregate-type/dataType compatibility validation in the GetAssetPropertyAggregates handler, before any bucket is computed.
Traces: iotsitewise.average-aggregate-of-a-string-property-rejected.

Cause 2 of 6: BatchPutAssetPropertyValue stores a value written into a transform property instead of refusing that entry.
AWS: only attribute and measurement properties are writable. An entry whose propertyId names a transform property is refused per-entry inside errorEntries with errorCode "InvalidRequestException" and errorMessage "Property type 'transform' cannot be updated. The following property types can be updated: [attribute, measurement]" — fixed text whose one variable part is the offending property's type name, with the entry's timestamps member listing every timestamp of the refused entry; sibling entries of the same request (here the measurement feeding that transform) are still stored (Smithy: BatchPutAssetPropertyValue output errorEntries required; InvalidRequestException client 400; message text is recorded behavior).
Emulator: answers errorEntries = [] — the planted value is accepted into the transform property.
Why: a transform property's series is defined by its expression; accepting a direct write lets a client plant arbitrary points there, and the whole point of the refusal (telling the caller which property types are writable) is lost. Downstream readers of the transform see values the expression never produced.
Fix: the per-entry property-type gate in the BatchPutAssetPropertyValue handler's entry validation (writable types = attribute, measurement).
Traces: iotsitewise.batch-put-into-a-transform-property-rejected-beside-its-input.

Cause 3 of 6: the per-entry data-type-mismatch errorMessage is emulator-authored.
AWS: an entry whose variant does not match the property's dataType is refused per-entry with errorCode InvalidRequestException and errorMessage "Property value does not match data type <DATATYPE>" — fixed text "Property value does not match data type " followed by the property's declared data type from the model (DOUBLE, STRING, INTEGER, BOOLEAN, STRUCT); the entry's timestamps list the refused timestamps and nothing from the entry is stored (recorded behavior; InvalidRequestException is the modeled 400 error).
Emulator: answers "The property has data type DOUBLE, so its value must be a doubleValue, not a stringValue." and "The property has data type STRING, so its value must be a stringValue, not a doubleValue." — a different sentence that also names the sent variant, which AWS's message does not.
Why: the batch write surface reports entry failures only through this string; a client that classifies entry failures by message sees no AWS form. Everything else about these two entries (errorCode, timestamps, the fact that neither value was stored) already matches, so the wording is the whole divergence.
Fix: the data-type check in BatchPutAssetPropertyValue's per-entry validation (message template only).
Traces: iotsitewise.batch-put-value-of-the-wrong-data-type-is-rejected-per-entry.

Cause 4 of 6: UpdateGatewayCapabilityConfiguration accepts an OPC UA collector configuration above the 100-source quota.
AWS: the OPC UA collector capability (namespace iotsitewise:opcuacollector:<n>) accepts at most 100 sources. A capabilityConfiguration document listing 101 sources is refused with LimitExceededException and the message "Limit has been reached. Maximum allowed limit is : 100." — fixed text whose one variable part is the quota, and the gateway keeps the 100-source document it already stored (Smithy: UpdateGatewayCapabilityConfiguration errors include LimitExceededException, client, httpError 410; capabilityConfiguration @length 1-10000000 only, so the 100-source cap and the text are documented/recorded behavior).
Emulator: answers HTTP 201 with capabilityNamespace iotsitewise:opcuacollector:2 and capabilitySyncStatus OUT_OF_SYNC — the over-quota document is accepted.
Why: a client that sizes its source list against the service quota is told the oversized configuration is fine; the gateway is then left holding (or syncing) a configuration AWS would never have stored, and the quota is undiscoverable from the API.
Fix: the source-count quota check in the UpdateGatewayCapabilityConfiguration handler's capability-document validation, before the document is stored.
Traces: iotsitewise.opcua-source-count-limit-101-rejected.

Cause 5 of 6: changing a transform's attribute variable retroactively rewrites already-served transform points.
AWS: a transform is evaluated when each input measurement arrives, with the variable values in force at that moment. Writing a new value to an attribute a transform references affects only measurements that arrive AFTER the change: the points already computed from earlier measurements keep the values they were served with, and no point is rewritten or added by the attribute write alone (recorded behavior; the model states only the transform/variable structure).
Emulator: re-evaluates the whole stored history against the current attribute value. With a transform "signal * k", a first measurement computed under the default gain, and a later write to the gain attribute, the point at the first measurement's timestamp changed from (reading x default gain) to (reading x new gain) with no new measurement sent — the history the check had already read back was altered in place.
Why: a transform series is not reproducible. Any consumer that has already read, exported or alarmed on a computed point sees it silently change value when an unrelated attribute is edited, and a historical series mixes the current gain with the gains that were actually in force.
Fix: the transform evaluation in the state layer must bind each computed point to the variable values resolved at the input measurement's timestamp and must not re-derive stored points when an attribute value is written.
Traces: iotsitewise.transform-attribute-change-applies-only-to-later-measurements.

Cause 6 of 6: the alias-already-in-use refusal of UpdateAssetProperty is emulator-authored.
AWS: claiming a propertyAlias already held by another property or data stream is refused with ConflictingOperationException and the message "Given alias <alias> for property <propertyName> with ID <propertyId> already in use by another property or data stream" — fixed text "Given alias ", " for property ", " with ID ", " already in use by another property or data stream", with the alias taken from the request and the name and id of the property the request is updating taken from the emulator's own state (Smithy: UpdateAssetProperty errors include ConflictingOperationException, client, httpError 409; propertyAlias PropertyAlias @length min 1; message text is recorded behavior).
Emulator: answers the right error class but the sentence "The property alias <alias> is already associated with property <otherPropertyId> of asset <otherAssetId>." — a different template that names the HOLDING property and asset instead of the property being updated and its name, and which AWS does not publish.
Why: a client that parses this refusal to recover which of its own properties was refused (AWS names the requested property and its name) gets the holder's ids instead; operators keying on the AWS sentence do not match at all.
Fix: the alias-uniqueness refusal in the UpdateAssetProperty handler (message template; the error class is already right).
Traces: iotsitewise.update-asset-property-alias-held-by-another-asset-rejected.

## Evidence
Cause 1 — GetAssetPropertyAggregates(aggregateTypes=['AVERAGE'], resolution='1m', qualities=['GOOD']) on the STRING 'Mode' property returned HTTP 200 with aggregatedValues []; expected ('InvalidRequestException', 'Aggregate type AVERAGE is not implemented for property data type STRING. The following aggregate types are allowed: [COUNT]'). The AVERAGE over the sibling DOUBLE property and the COUNT over the STRING property in the same window both answered correctly, so only the refusal is missing.
Cause 2 — BatchPutAssetPropertyValue with entries ['input' -> measurement 'Pressure', 'computed' -> transform 'PressureDoubled'] answered errorEntries []; expected exactly one error entry, entryId 'computed', errors [{errorCode 'InvalidRequestException', errorMessage "Property type 'transform' cannot be updated. The following property types can be updated: [attribute, measurement]", timestamps: the entry's one timestamp}].
Cause 3 — errorEntries by entryId were {'opening-as-text': [('InvalidRequestException', 'The property has data type DOUBLE, so its value must be a doubleValue, not a stringValue.', [{timestamp}])], 'mode-as-number': [('InvalidRequestException', 'The property has data type STRING, so its value must be a stringValue, not a doubleValue.', [{timestamp}])]}; expected the same two keys with messages 'Property value does not match data type DOUBLE' and 'Property value does not match data type STRING' (timestamps shown are per-run values; the template is the requirement).
Cause 4 — UpdateGatewayCapabilityConfiguration with 101 sources answered HTTP 201 {'capabilityNamespace': 'iotsitewise:opcuacollector:2', 'capabilitySyncStatus': 'OUT_OF_SYNC'}; expected ('LimitExceededException', 'Limit has been reached. Maximum allowed limit is : 100.'). The 100-source document was accepted and read back correctly beforehand.
Cause 5 — with gain default 2.5 and first reading 4.0 the transform served [(t1, 10.0)]; after writing gain 4.0 at a LATER timestamp and before sending any new measurement, the same window read [(t1, 16.0)] — i.e. 4.0 x 4.0. Expected the history to be unchanged at [(t1, 10.0)] (t1 is a per-run epoch second; the rewrite is the defect).
Cause 6 — claiming a held alias was refused with ('ConflictingOperationException', 'The property alias /sim2real/tank-<id>/level is already associated with property <uuid> of asset <uuid>.'); expected ('ConflictingOperationException', 'Given alias /sim2real/tank-<id>/level for property Level with ID <uuid> already in use by another property or data stream'). The alias string, property name and ids are per-run values filling the template.

## Steps to Reproduce
1. Cause 1: CreateAssetModel with a DOUBLE measurement 'Speed' and a STRING measurement 'Mode'; CreateAsset; wait ACTIVE; BatchPutAssetPropertyValue two GOOD points into each inside one closed minute; call GetAssetPropertyAggregates(resolution='1m', aggregateTypes=['AVERAGE']) for the STRING property.
2. Cause 2: CreateAssetModel with a DOUBLE measurement 'Pressure' and a DOUBLE transform 'PressureDoubled' = Pressure * 2; CreateAsset; wait ACTIVE; BatchPutAssetPropertyValue with one entry for 'Pressure' and one entry writing a value into 'PressureDoubled' at the same timestamp; inspect errorEntries.
3. Cause 3: CreateAssetModel with a DOUBLE 'Opening' and a STRING 'Mode'; BatchPutAssetPropertyValue with a stringValue for 'Opening' and a doubleValue for 'Mode' beside one matching entry; inspect errorEntries[].errors[].errorMessage.
4. Cause 4: CreateGateway with a greengrassV2 platform; UpdateGatewayCapabilityConfiguration for namespace iotsitewise:opcuacollector:2 with 100 sources (accepted), then with 101 sources.
5. Cause 5: CreateAssetModel with measurement 'raw_signal', attribute 'gain' (default 2.5) and transform 'scaled_signal' = signal * k; CreateAsset; write raw_signal=4.0 at t1; read the transform history; write gain=4.0 at a later timestamp; once GetAssetPropertyValue shows the new gain, re-read the SAME history window.
6. Cause 6: create two assets with an aliasable property; UpdateAssetProperty to bind an alias on the first; UpdateAssetProperty on the second property claiming the same alias; read the error code and message.
