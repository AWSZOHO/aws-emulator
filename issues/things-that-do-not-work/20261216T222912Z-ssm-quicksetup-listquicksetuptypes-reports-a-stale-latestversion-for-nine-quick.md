Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-quicksetup-catalog-list-quick-setup-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-quicksetup-catalog-list-quick-setup-types
Issue-Shape-Id: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Key: ssm-quicksetup|ListQuickSetupTypes|2xx->2xx|$.QuickSetupTypeList[*]
Issue-Finder-Service: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Trace-Services: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Commit: b5e7eb6a010a4720c980bc266625acca02bbc348

# ListQuickSetupTypes reports a stale LatestVersion for nine Quick Setup types

> _Note: this issue was identified against the code base at commit `b5e7eb6a010a4720c980bc266625acca02bbc348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQuickSetupTypes

## Description
Cause 1 of 1: the Quick Setup type catalog's per-type version histories stop short of the newest published template version, so ListQuickSetupTypes answers 200 with a QuickSetupTypeOutput$LatestVersion that is behind the real service's for nine of the fifteen published types.

AWS: ListQuickSetupTypes is `@readonly`, `GET /listQuickSetupTypes`, input `smithy.api#Unit`, output `ListQuickSetupTypesOutput$QuickSetupTypeList: list<QuickSetupTypeOutput>`; `QuickSetupTypeOutput` has `Type` (String) and `LatestVersion` (String) — Smithy: `smithy_query(operation="ListQuickSetupTypes")` and `smithy_query(shape="QuickSetupTypeOutput,QuickSetupTypeList")` on services/service-com-amazonaws-ssmquicksetup-quicksetup/smithy-model/com-amazonaws-ssmquicksetup-quicksetup.json. The model documents `LatestVersion` only as "The latest version number of the configuration" and fixes no values, so the expected values are recorded behavior only: the recording shows AWS reporting, per type, the newest version of that type's service-owned template, each type advancing independently. The catalog membership and ordering (fifteen `AWSQuickSetupType-*` entries, ordered by `Type`) and the status (200) match; only the version numbers diverge.

Emulator: the same 200 and the same fifteen `Type` values, but a lower `LatestVersion` on nine of them. Per type, expected vs served: `AWSQuickSetupType-CFGCPacks` 3.1 vs 3.0; `AWSQuickSetupType-CFGRecording` 3.3 vs 3.1; `AWSQuickSetupType-DHMC` 2.2 vs 2.1; `AWSQuickSetupType-Distributor` 4.3 vs 4.1; `AWSQuickSetupType-PatchPolicy` 2.7 vs 2.6; `AWSQuickSetupType-ResourceExplorer` 2.3 vs 2.2; `AWSQuickSetupType-SSMChangeMgr` 2.3 vs 2.2; `AWSQuickSetupType-SSMHostMgmt` 5.3 vs 5.1; `AWSQuickSetupType-Scheduler` 4.2 vs 4.0. The six remaining types (`CWASetup`, `DevOpsGuru`, `JITNA`, `SSM`, `SSMOpsCenter`, and the rest of the list) agree, which is why this is a staleness of the per-type histories and not a wholesale catalog mismatch. The handler itself is faithful — it maps every catalog entry and derives `LatestVersion` from that entry's own history — so the wrong values are in the data the catalog declares, not in the projection.

Why: ListQuickSetupTypes is the discovery call a client makes before authoring a `ConfigurationDefinition`, whose `Type` and `TypeVersion` are chosen from this answer. A client that reads the catalog and pins the reported `LatestVersion` deploys an older template than AWS would give it, and never sees the newest one. Worse, the same per-type `versions` array is the accepted-value set for every member that names a configuration version, so the emulator also REFUSES a `TypeVersion` that the real service both publishes and reports as latest (e.g. `AWSQuickSetupType-SSMHostMgmt` version 5.3): code written against AWS's catalog is rejected at validation here, and code written against this catalog pins a version AWS considers superseded. A client cannot tell either case from a genuine version rollback.

Fix: the service's state — the published type catalog, not the operation's handler, serializer or validation. Each affected entry's version history must carry that type's newest published version as its highest-ordered element, so the derived latest value and the accepted `TypeVersion` set both advance with it; the handler's derivation needs no change.

Traces: ssm-quicksetup-catalog-list-quick-setup-types#task#1 (the one recorded step; the nine per-type differences are all reported in that step's body comparison, at $.QuickSetupTypeList[0], [1], [3], [5], [7], [8], [10], [11] and [13]).

## Evidence
Fixture ssm-quicksetup-catalog-list-quick-setup-types, step task#1, verdict mismatch. Expected status 200, actual status 200 — the divergence is entirely in the response body.

Replay detail (per-element, expected vs got):
  $.QuickSetupTypeList[0]  expected {'Type': 'AWSQuickSetupType-CFGCPacks', 'LatestVersion': '3.1'}  got {'Type': 'AWSQuickSetupType-CFGCPacks', 'LatestVersion': '3.0'}
  $.QuickSetupTypeList[1]  expected {'Type': 'AWSQuickSetupType-CFGRecording', 'LatestVersion': '3.3'}  got {... 'LatestVersion': '3.1'}
  $.QuickSetupTypeList[3]  expected {'Type': 'AWSQuickSetupType-DHMC', 'LatestVersion': '2.2'}  got {... '2.1'}
  $.QuickSetupTypeList[5]  expected {'Type': 'AWSQuickSetupType-Distributor', 'LatestVersion': '4.3'}  got {... '4.1'}
  $.QuickSetupTypeList[7]  expected {'Type': 'AWSQuickSetupType-PatchPolicy', 'LatestVersion': '2.7'}  got {... '2.6'}
  $.QuickSetupTypeList[8]  expected {'Type': 'AWSQuickSetupType-ResourceExplorer', 'LatestVersion': '2.3'}  got {... '2.2'}
  $.QuickSetupTypeList[10] expected {'Type': 'AWSQuickSetupType-SSMChangeMgr', 'LatestVersion': '2.3'}  got {... '2.2'}
  $.QuickSetupTypeList[11] expected {'Type': 'AWSQuickSetupType-SSMHostMgmt', 'LatestVersion': '5.3'}  got {... '5.1'}
  $.QuickSetupTypeList[13] expected {'Type': 'AWSQuickSetupType-Scheduler', 'LatestVersion': '4.2'}  got {... '4.0'}

No error code or error message is involved: both sides are a successful 200. Every value above is static service data (a type name and a template version), not a per-run value, so none of it is environment- or clock-dependent.

Source of the served values: services/service-com-amazonaws-ssmquicksetup-quicksetup/src/ops/list_quick_setup_types.rs lines 157-170 project the catalog and call `entry.latest_version()`; src/state.rs lines 401-407 derive it as the highest-ordered element of that entry's `versions`; src/state.rs lines 493-626 declare the per-type histories whose top elements are the stale values above (e.g. line 599 `AWSQuickSetupType-SSMHostMgmt` versions `["1.0", "1.1", "2.0", "5.1"]`, line 619 `AWSQuickSetupType-Scheduler` versions `["1.0", "2.0", "4.0"]`).

No open issue covers this: the four open ssm-quicksetup-related issues concern ListConfigurationManagers filter keys, configuration-manager deployment not creating a stack set, SSM OpsItem/ServiceSetting stack behavior, and the unregistered AWS::SSMQuickSetup::LifecycleAutomation CloudFormation resource type — none touches the type catalog.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture ssm-quicksetup-catalog-list-quick-setup-types, step task#1.
2. Equivalently, by hand: send an unsigned-path-equivalent SigV4 GET to the ssm-quicksetup endpoint at /listQuickSetupTypes with an empty body (the operation's input is smithy.api#Unit).
3. The response is 200 with a QuickSetupTypeList of fifteen entries in Type order.
4. Read the LatestVersion of AWSQuickSetupType-SSMHostMgmt: the emulator reports 5.1 where AWS reports 5.3. The same shortfall appears for CFGCPacks (3.0 vs 3.1), CFGRecording (3.1 vs 3.3), DHMC (2.1 vs 2.2), Distributor (4.1 vs 4.3), PatchPolicy (2.6 vs 2.7), ResourceExplorer (2.2 vs 2.3), SSMChangeMgr (2.2 vs 2.3) and Scheduler (4.0 vs 4.2).
5. To see the second face of the same cause, call CreateConfigurationManager with a ConfigurationDefinition of Type AWSQuickSetupType-SSMHostMgmt and TypeVersion 5.3 (the version AWS reports as latest): the emulator refuses it as an unknown version, because the catalog history that feeds LatestVersion is also the accepted-TypeVersion set.
