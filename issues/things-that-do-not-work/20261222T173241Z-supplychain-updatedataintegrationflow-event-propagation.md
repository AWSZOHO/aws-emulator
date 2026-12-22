Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: b7949dec5b0121378cd7c1bc1e0fda9b64d8049d

# The flow writes follow a flow's S3 sources in the Region of the REQUEST, not the Region of the flow's instance

_Filed: 2026-12-22T17:32:41Z_
_Operation: UpdateDataIntegrationFlow | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `b7949dec5b0121378cd7c1bc1e0fda9b64d8049d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both flow writes start/replace the task that follows the flow's S3 sources (the only producer of a flow execution for an S3 source) and hand it `crate::state::request_region(ctx)` — the Region the write was signed for. That Region is what the follower builds its object-store client with on every round for the whole life of the flow.

This contradicts the rule this crate states for every other resource that lives inside an instance: a resource inside an instance belongs to the Region of its INSTANCE, read from `instance_region`, "and not where the call that added it was signed for". `CreateDataLakeNamespace` and `CreateDataLakeDataset` both read the Region that way (and the authorization step both flow writes already ran has established that the store holds the instance, so `instance_region` is equally there to read). A data-integration flow is a resource inside an instance exactly as a namespace or a dataset is.

The observable consequence is that the Region a flow's S3 sources are read in is a property of whichever request last WROTE the flow rather than of the flow or its instance: a flow created by a request signed for one Region is followed under that Region, and an `UpdateDataIntegrationFlow` signed for another Region silently re-registers the follower under the second one — `watch_written_flow` aborts the previous task and registers a new one with the new Region — although nothing about the flow, its sources or its instance changed. One instance's flows can therefore be followed under several Regions while that instance lives in exactly one, which is the state this crate says `instance_region` exists to prevent.

## Evidence

The rule, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:336-348:
```
/// The region the caller addressed, read from the request's SigV4 credential scope. ...
/// This is the Region of the REQUEST, which is the Region an instance comes to live in:
/// `CreateInstance` reads it here and the record keeps it ([`InstanceRecord::region`]). It
/// is NOT how a resource created inside an instance gets the region of its ARN — that one
/// is the instance's own ([`...::instance_region`]),
/// because the resource lives where its instance does and not where the call that added it
/// was signed for.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
```
and state.rs:178-188 (`InstanceRecord::region`): "The Region this instance LIVES in ... every resource inside this instance carries it in its own ARN ([`namespace_arn`], [`dataset_arn`], [`flow_arn`]), so a create addressed to this instance from another Region reads the Region from here ... and one instance never reports its resources under two Regions."

The siblings that follow it, src/ops/create_data_lake_namespace.rs:247-254:
```
        // The Region of this namespace's ARN is the Region its INSTANCE lives in, not the
        // one this call was signed for: the namespace is a resource inside that instance,
        // so it is addressed where the instance is. The authorization step above already
        // established that the store holds the instance, so the Region is there to read.
        let Some(region) = store
            .instance_region(&input.instance_id)
            .map(str::to_string)
```
(the same shape at src/ops/create_data_lake_dataset.rs:311-318).

The break, src/ops/update_data_integration_flow.rs:263-274:
```
        // ... and the write may equally have pointed it at another S3 source, or taken its S3
        // source away: the flow is followed at the source it reads NOW, each object put under
        // that source's prefix beginning its own run, and a flow left reading no S3 source is
        // followed no longer.
        crate::state::watch_written_flow(
            &mut store,
            &self.engine,
            ctx.callback(),
            &crate::state::request_region(ctx),
            &instance_id,
            &name,
        );
```
and the identical line in the create, src/ops/create_data_integration_flow.rs:295-302 (`&crate::state::request_region(ctx),`).

Where that Region is then used for the whole life of the flow, src/state/flow_s3_ingestion.rs:292-303:
```
        for source in &sources {
            let listing = list_source_keys(
                callback,
                region,
                &Source {
                    bucket: source.bucket_name.clone(),
```
— and services/common/src/ingestion_source.rs:119-121: "Built by the shared constructor, so this hop is configured exactly as every other emulated service's hop into the object store is." / `let client = crate::s3_client::s3_client(callback, region);`.

That the update REPLACES the follower rather than leaving the first Region in place, src/state/flow_s3_ingestion.rs:171-176 (`register_flow_watcher`): "A task registered for a flow that already had one REPLACES it, and the handle it replaces is aborted rather than left running".

Test coverage: tests/all/flow_s3_source_ingestion.rs exercises the follower, and tests/all/instance_region_arns.rs pins the instance-Region rule for the ARN-minting resources; no test exercises a flow write signed for a Region other than the instance's.

## Steps to Reproduce

1. POST /api/instance with a request signed for credential scope region `us-east-1`; poll GET /api/instance/{instanceId} until `state` is `Active`. The instance record now holds `us-east-1` (`InstanceRecord::region`).
2. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/orders-flow with one S3 source (bucketName + prefix), signed for credential scope region `eu-west-2`.
3. Observe that `watch_written_flow` was handed `request_region(ctx)` = `eu-west-2` (create_data_integration_flow.rs:299), so the follower lists the source bucket through an object-store client built for `eu-west-2`, while every namespace and dataset of the same instance is addressed under `us-east-1` (create_data_lake_namespace.rs:251).
4. PATCH the same flow (/api/data-integration/instance/{instanceId}/data-integration-flows/orders-flow) with a body that re-states the same `sources`, signed for credential scope region `us-east-1`.
5. Observe that update_data_integration_flow.rs:271 re-registers the follower with `us-east-1`, aborting the `eu-west-2` task: the Region the flow's S3 sources are read in changed because of the Region the PATCH was signed for, not because anything about the flow or its instance changed.
