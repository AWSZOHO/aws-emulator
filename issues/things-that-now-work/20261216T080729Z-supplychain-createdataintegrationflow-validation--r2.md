Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 585a457c7116dc06a5726fbd79855c214b4e9c74

# The flow writes never ask the type-to-configuration question of `dedupeStrategy`, so a FIELD_PRIORITY strategy with no `fieldPriority` is stored and read back

_Filed: 2026-12-16T08:07:29Z_
_Operation: CreateDataIntegrationFlow | Class: validation_

> _Note: this issue was identified against the code base at commit `585a457c7116dc06a5726fbd79855c214b4e9c74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the type-to-configuration dependency ONCE, in a generic helper (`crate::state::typed_configuration_problem`), and its own documentation claims that helper is "Shared by every write of this service that carries such a dependency". The enumeration beneath that claim lists four parts: a flow source's `sourceType`, a flow target's `targetType`, a flow transformation's `transformationType`, and the event send's `eventType`/`datasetTarget`.

The model carries a FIFTH part of exactly that shape, inside the very request `CreateDataIntegrationFlow`/`UpdateDataIntegrationFlow` accept: `DataIntegrationFlowDedupeStrategy`, whose `type` member is `@required` with a single enum value (`FIELD_PRIORITY`) and whose `fieldPriority` member is the optional sibling that configures that value. The reasoning the crate already uses for the other four applies here word for word — the crate's own justification is that "each `…Type` member is documented as the discriminator for the sibling that configures it (`s3Source` is \"The S3 DataIntegrationFlow source\" …)", and `DataIntegrationFlowDedupeStrategy$fieldPriority` is documented as "The field priority deduplication strategy." beside `$type` "The type of the deduplication strategy." The crate even generates the exact `declared_values` list that helper takes for it (`DATA_INTEGRATION_FLOW_DEDUPE_STRATEGY_TYPE_VALUES`) and never passes it anywhere.

Consequence: `PUT …/data-integration-flows/{name}` carrying `options.dedupeStrategy = {"type":"FIELD_PRIORITY"}` with no `fieldPriority` is accepted with 200, persisted whole, and echoed verbatim by `GetDataIntegrationFlow`, `ListDataIntegrationFlows` and `UpdateDataIntegrationFlow` — a stored dedupe strategy that declares a type and configures nothing, which is precisely the state the crate refuses with 400 for the flow's three other typed parts and for the event send's target. `UpdateDataIntegrationFlow` shares the same helper call, so the same request is accepted there; both are one defect in the shared rule.

This is NOT the gap of the already-FIXED issue `20261207T215523Z-supplychain-createdataintegrationflow-validation`: that one was about the missing *second direction* (a configuration carried for a type that does not configure it) on `sourceType`/`targetType`/`transformationType`, which the crate now asks in both directions (see `expected_unsupported_configuration_sentence` rows in the flow tests). The dedupe strategy is a part the rule is not applied to at all.

## Evidence

The crate's claim that the rule is shared by EVERY write carrying such a dependency, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:1193-1197:
```
/// Shared by every write of this service that carries such a dependency: the flow writes'
/// source, target and transformation types ([`flow_configuration_problem`]) and the event
/// send's `datasetTarget`, which belongs to one `eventType`
/// ([`event_dataset_target_problem`]) — so one defect is reported in one sentence form
/// wherever it occurs.
```
The generic helper it is stated in, src/state.rs:1213-1219 (doc) and :1225-1230 (signature):
```
/// `configurations` names that part's configuration members in the model's member order,
/// each beside the single type value it configures and whether the request carried it;
/// `declared_values` is the part's modelled enum. Each `…Type` member is the discriminator
/// of the siblings that configure it, so the dependency runs BOTH ways …
fn typed_configuration_problem(
    discriminator: &str,
    declared: &str,
    declared_values: &[&str],
    configurations: &[(&str, &str, bool)],
) -> Option<String> {
```
The only four parts it is asked about — src/state.rs:1255-1304 (`flow_configuration_problem`: `"sourceType"` :1262, `"targetType"` :1279, `"transformationType"` :1295) and src/state.rs:1004-1023 (`event_dataset_target_problem`, `"eventType"`). Nothing names `dedupeStrategy`.

The fifth part, declared in this crate's own types — src/ops/types/shared_types.rs:156-169:
```
pub struct DataIntegrationFlowDatasetOptions {
    pub load_type: Option<String>,
    pub dedupe_records: Option<bool>,
    pub dedupe_strategy: Option<DataIntegrationFlowDedupeStrategy>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.supplychain#DataIntegrationFlowDedupeStrategy")]
#[derive(Debug, Clone, Default)]
pub struct DataIntegrationFlowDedupeStrategy {
    pub r#type: String,
    pub field_priority: Option<DataIntegrationFlowFieldPriorityDedupeStrategyConfiguration>,
}
```
and the `declared_values` list the helper would take for it, generated and never used — src/ops/types/shared_types.rs:335-336:
```
/// The values `DataIntegrationFlowDedupeStrategyType` accepts on the wire.
pub const DATA_INTEGRATION_FLOW_DEDUPE_STRATEGY_TYPE_VALUES: &[&str] = &["FIELD_PRIORITY"];
```
(a repo-wide grep for `dedupe|DedupeStrategy|field_priority|FIELD_PRIORITY` under `src/` matches ONLY shared_types.rs:160,161,164,166,168,171,173,336,344 — no handler and no state helper ever reads the strategy.)

The model side, `smithy_query(query="shape", shape="DataIntegrationFlowDedupeStrategy")`:
```
"type": {"target": "DataIntegrationFlowDedupeStrategyType", "required": true, "type": "enum",
         "doc": "<p>The type of the deduplication strategy.</p> … <b>FIELD_PRIORITY</b> - Field priority configuration for the deduplication strategy specifies an ordered list of fields used to tie-break the data records sharing the same primary key values."},
"fieldPriority": {"target": "DataIntegrationFlowFieldPriorityDedupeStrategyConfiguration",
         "doc": "<p>The field priority deduplication strategy.</p>"}
```
`fieldPriority` is optional, so the framework's boundary walk cannot refuse the pair — the same reason the crate gives for judging the other four in a handler (`src/state.rs:1189-1191`: "The model cannot express the dependency, so it is refused here with the modelled 400").

The handler that calls the one-sided rule, src/ops/create_data_integration_flow.rs:216-227:
```
        if let Some(problem) = crate::state::flow_configuration_problem(
            &input.sources,
            &input.transformation,
            &input.target,
        ) {
            return Err(CreateDataIntegrationFlowErrorModeled::ValidationException(
```
and the sibling that shares it, src/ops/update_data_integration_flow.rs:235-246.

The malformed value is echoed back untouched — src/state.rs:2288-2296 and :2303-2311 (`flow_to_wire`) copy `options: configuration.options.clone()` for both the dataset source and the dataset target, so a `GetDataIntegrationFlow` reports the strategy exactly as sent.

Test coverage: the flow suite exercises `dedupeStrategy` only in its WELL-FORMED form — tests/all/data_integration_flows.rs:576-585:
```
                        "dedupeStrategy": {
                            "type": "FIELD_PRIORITY",
                            "fieldPriority": {
                                "fields": [{ "name": "updated_at", "sortOrder": "DESC" }],
                            },
                        },
```
The type-to-configuration rule is pinned only for the other parts — tests/all/data_integration_flows.rs:897 `a_declared_type_without_its_configuration_is_refused`, :2444 `an_update_declaring_a_type_without_its_configuration_is_refused`, with both sentence forms at :77 `expected_missing_configuration_sentence` and :88 `expected_unsupported_configuration_sentence`. No test asserts that a flow write ACCEPTS a `FIELD_PRIORITY` strategy with no `fieldPriority`, so nothing pins the current behaviour.

## Steps to Reproduce

1. POST /api/instance, note the instanceId, and poll GET /api/instance/{instanceId} until state is Active.
2. PUT /api/datalake/instance/{instanceId}/namespaces/default/datasets/orders with a schema, so the flow has a dataset end to name.
3. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/dedupe-no-config with body {"sources":[{"sourceType":"S3","sourceName":"raw","s3Source":{"bucketName":"supply-landing","prefix":"raw/"}}],"transformation":{"transformationType":"NONE"},"target":{"targetType":"DATASET","datasetTarget":{"datasetIdentifier":"arn:aws:scn:us-east-1:<account>:instance/{instanceId}/namespaces/default/datasets/orders","options":{"dedupeRecords":true,"dedupeStrategy":{"type":"FIELD_PRIORITY"}}}}}
4. Observe 200: the flow is stored although `fieldPriority` — the only member `FIELD_PRIORITY` is configured by — is absent.
5. GET /api/data-integration/instance/{instanceId}/data-integration-flows/dedupe-no-config and observe `target.datasetTarget.options.dedupeStrategy` reported back as {"type":"FIELD_PRIORITY"} with no configuration.
6. Compare with the same defect on a sibling typed part: PUT the same flow with "transformation":{"transformationType":"SQL"} and no `sqlTransformation`, which is refused 400 "sqlTransformation is required when transformationType is SQL".
