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
Issue-Commit: f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1

# Resource Explorer ListSupportedResourceTypes publishes an incomplete supported-type catalogue

> _Note: this issue was identified against the code base at commit `f5b2b13e2ee51cd66d3e5b80b367ed1e0dfc83c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSupportedResourceTypes

## Description
Cause 1 of 1: ListSupportedResourceTypes omits a large set of supported resource types from the catalogue it publishes, so the ResourceTypes list is short and every entry after the first omission is shifted to a lower index than the recorded answer has it at.

AWS: Smithy: ListSupportedResourceTypes (POST /ListSupportedResourceTypes, success 200), output ListSupportedResourceTypesOutput.ResourceTypes -> ResourceTypeList of SupportedResourceType {Service, ResourceType, CFNResourceTypes}, paginated (inputToken NextToken / outputToken NextToken / pageSize MaxResults / items ResourceTypes); MaxResults @range min 1 max 1000. The modeled documentation states the operation "Retrieves a list of all resource types currently supported by Amazon Web Services Resource Explorer" and that ResourceTypes is "The list of resource types supported by Resource Explorer" — i.e. service-wide metadata, the complete published set, not a subset chosen per deployment. The exact membership of that set is recorded behavior only: the model names no individual identifier, so the recorded response is the requirement, and it carries rows the emulator does not publish at all. Examples visible in the replay detail, each identified by its <service>:<type> identifier and the CloudFormation identifiers recorded with it:
  - app-integrations:data-integration (CFNResourceTypes ['AWS::AppIntegrations::DataIntegration'])
  - appconfig:application/configurationprofile (['AWS::AppConfig::ConfigurationProfile'])
  - application-signals:slo (['AWS::ApplicationSignals::ServiceLevelObjective'])
  - appsync:apis/channelNamespace (['AWS::AppSync::ChannelNamespace'])
  - arc-zonal-shift:autoshift-observer-notification-status (['AWS::ARCZonalShift::AutoshiftObserverNotificationStatus'])
  - bcm-data-exports:export (['AWS::BCMDataExports::Export'])
and a further run of entries in the cassandra/* namespace onward that the replay detail truncates. Whole namespaces are absent rather than only individual rows: at the position where the recording has application-signals:slo the emulator has already moved on to appmesh:*, so no application-signals, arc-zonal-shift or bcm-data-exports identifier is published at all.

Emulator: the request is accepted and answered 200 — the status, the envelope and the SupportedResourceType member shapes are all correct — but the body is the wrong set of rows. Replay reports index-by-index content divergences across roughly four hundred positions of $.ResourceTypes, each of the form "$.ResourceTypes[N]: missing (expected {...}, got {...})": at $.ResourceTypes[19] the recording has app-integrations:data-integration and the emulator has app-integrations:event-integration; at [22] the recording has appconfig:application/configurationprofile and the emulator has appconfig:deploymentstrategy; at [28] the recording has application-signals:slo and the emulator has appmesh:mesh/virtualGateway; at [40] the recording has appsync:apis/channelNamespace and the emulator has appstream:app-block-builder; at [43] the recording has arc-zonal-shift:autoshift-observer-notification-status and the emulator has appstream:image-builder; at [59] the recording has bcm-data-exports:export and the emulator has backup:backup-plan. Both lists are in ascending ResourceType order and the emulator's rows are individually well-formed, so these are not reordering or formatting faults: each one is an absent row pulling the tail of the list up by one, and the divergence count grows with every omission because a single missing identifier misaligns every index after it.

Why: ListSupportedResourceTypes is the discovery call a client makes to learn which resource types it may name. A client that enumerates the catalogue to validate a resource-type filter before calling Search or to populate a type picker concludes that Resource Explorer cannot index AWS::AppIntegrations::DataIntegration, AWS::AppConfig::ConfigurationProfile, AWS::ApplicationSignals::ServiceLevelObjective, AWS::AppSync::ChannelNamespace, AWS::ARCZonalShift::AutoshiftObserverNotificationStatus or AWS::BCMDataExports::Export, and rejects a filter on any of them locally — against AWS that filter is valid. A client that pages the catalogue and keys results by position, or that diffs the published set against its own list to detect newly supported types, reads wrong values for most of the list, because a single early omission shifts every later index. Nothing surfaces the gap: the call succeeds with 200 and a plausible, correctly ordered list.

Fix: the operation's state — the static service metadata the handler reads, crate::state::supported_types::CATALOGUE. The handler itself is faithful: it maps every CATALOGUE row to a SupportedResourceType, derives Service from the identifier's first segment, omits CFNResourceTypes when the row registers none rather than publishing an empty list, and pages with crate::state::paginate. Only the table it reads is short. The rows missing from the recorded answer must be added, keeping the ascending-ResourceType invariant the module asserts (supported_types::is_sorted), each with the CloudFormation identifiers the recording carries for it. The module's own membership prose must be corrected with it: it asserts that AWS::AppConfig::ConfigurationProfile is deliberately NOT published, and names the recorded ListSupportedResourceTypes response as what settles such a disagreement — the recording publishes appconfig:application/configurationprofile, so that row is in the set and the stated exclusion is the defect. Membership is per identifier and per namespace alike: a namespace present in the recording must be published whole, not represented by whichever of its rows is already written down.

Note: the one other open Resource Explorer issue, "Resource Explorer: GetIndex answers ResourceNotFoundException after a CloudFormation stack created the region's index", is a different operation and a different component (index state, not the static type catalogue) and does not cover this.

Traces: resource-explorer-2-catalog-list-supported-resource-types#task#1.

## Evidence
Fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1, operation ListSupportedResourceTypes, verdict mismatch.

Expected status 200; actual status 200 — the divergence is wholly in the response body.

Replay detail (content divergences in $.ResourceTypes, first six of ~400 reported positions):
  $.ResourceTypes[19]: missing (expected {'CFNResourceTypes': ['AWS::AppIntegrations::DataIntegration'], 'ResourceType': 'app-integrations:data-integration', 'Service': 'app-integrations'}, got {'Service': 'app-integrations', 'ResourceType': 'app-integrations:event-integration', 'CFNResourceTypes': ['AWS::AppIntegrations::EventIntegration']})
  $.ResourceTypes[22]: missing (expected {'CFNResourceTypes': ['AWS::AppConfig::ConfigurationProfile'], 'ResourceType': 'appconfig:application/configurationprofile', 'Service': 'appconfig'}, got {'Service': 'appconfig', 'ResourceType': 'appconfig:deploymentstrategy', 'CFNResourceTypes': ['AWS::AppConfig::DeploymentStrategy']})
  $.ResourceTypes[28]: missing (expected {'CFNResourceTypes': ['AWS::ApplicationSignals::ServiceLevelObjective'], 'ResourceType': 'application-signals:slo', 'Service': 'application-signals'}, got {'Service': 'appmesh', 'ResourceType': 'appmesh:mesh/virtualGateway', 'CFNResourceTypes': ['AWS::AppMesh::VirtualGateway']})
  $.ResourceTypes[40]: missing (expected {'CFNResourceTypes': ['AWS::AppSync::ChannelNamespace'], 'ResourceType': 'appsync:apis/channelNamespace', 'Service': 'appsync'}, got {'Service': 'appstream', 'ResourceType': 'appstream:app-block-builder', 'CFNResourceTypes': ['AWS::AppStream::AppBlockBuilder']})
  $.ResourceTypes[43]: missing (expected {'CFNResourceTypes': ['AWS::ARCZonalShift::AutoshiftObserverNotificationStatus'], 'ResourceType': 'arc-zonal-shift:autoshift-observer-notification-status', 'Service': 'arc-zonal-shift'}, got {'Service': 'appstream', 'ResourceType': 'appstream:image-builder', 'CFNResourceTypes': ['AWS::AppStream::ImageBuilder']})
  $.ResourceTypes[59]: missing (expected {'CFNResourceTypes': ['AWS::BCMDataExports::Export'], 'ResourceType': 'bcm-data-exports:export', 'Service': 'bcm-data-exports'}, got {'Service': 'backup', 'ResourceType': 'backup:backup-plan', 'CFNResourceTypes': ['AWS::Backup::BackupPlan']})

The cluster's divergence_key enumerates the diverging positions; they run from $.ResourceTypes[19] to $.ResourceTypes[741], i.e. almost the entire tail of the list, consistent with repeated omissions each shifting all later indices.

Source corroboration (positions, not requirements): services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/ops/list_supported_resource_types.rs:170-190 maps the whole of CATALOGUE into the response and is faithful; services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs:121 onward is the table, whose rows run ...apigateway:vpclinks, app-integrations:application, app-integrations:event-integration... with no app-integrations:data-integration row between the last two — exactly the omission reported at $.ResourceTypes[19]. The module doc at lines 34-62 states the exclusion of AWS::AppConfig::ConfigurationProfile that $.ResourceTypes[22] contradicts, and the only membership test in the file (supported_types.rs:1488-1504) checks that the catalogue is a superset of this emulator's own indexed types — nothing checks it against the published set, which is why the omissions are not caught.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or call the operation directly.
2. POST /ListSupportedResourceTypes to the resource-explorer-2 endpoint with an empty body (no MaxResults, no NextToken), signed as usual.
3. Observe HTTP 200 with a ResourceTypes list in ascending ResourceType order.
4. Compare the list element-by-element with fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1. From $.ResourceTypes[19] onward the two lists are offset: the recorded app-integrations:data-integration is absent from the emulator's answer, and each further omission (appconfig:application/configurationprofile at [22], application-signals:slo at [28], appsync:apis/channelNamespace at [40], arc-zonal-shift:autoshift-observer-notification-status at [43], bcm-data-exports:export at [59]) shifts the remaining entries up again.
5. Equivalently, collect the ResourceType values from the emulator's answer into a set and subtract them from the recorded answer's set: the difference is non-empty and includes whole namespaces (application-signals, arc-zonal-shift, bcm-data-exports), each of which AWS publishes.
6. Paginating with MaxResults does not change the outcome: the missing rows are absent from the underlying table, so every page is drawn from a short catalogue.
