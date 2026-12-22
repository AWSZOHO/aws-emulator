Issue-Source: trace-sweep-divergence
Issue-Trace: launch-wizard-catalog-list-workload-deployment-patterns
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: launch-wizard-catalog-list-workload-deployment-patterns launch-wizard-catalog-list-workloads
Issue-Shape-Id: com.amazonaws.launchwizard#LaunchWizard
Issue-Key: launch-wizard|ListWorkloadDeploymentPatterns|2xx->2xx|$.workloadDeploymentPatterns[*]
Issue-Key: launch-wizard|ListWorkloads|2xx->2xx|$.workloads[*]
Issue-Key: launch-wizard|ListWorkloads|2xx->2xx|$.workloads[*].documentationUrl
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# Seeded workload catalogue publishes stale versions and a different publication order than the recorded catalogue reads

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkloadDeploymentPatterns

## Description
Launch Wizard's workload catalogue is service-owned: no operation creates a workload, a deployment pattern or a version of one, so whatever the emulator seeds IS what its catalogue reads report. Six divergence clusters show the seeded table disagreeing with the recorded catalogue in two ways: every deployment-pattern row of five catalogue entries publishes a stale newest version, and the ListWorkloads page publishes its entries in a different order with different per-row metadata. Each of the six causes below must be closed; all six are HTTP 200 body mismatches, no status or error code diverges.

Cause 1 of 6 - SQL entry publishes version 1.0.30 where the catalogue publishes 1.0.37 (fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#1; same cluster also covers task#3).
  AWS: recorded behavior only - the Smithy model constrains the two version members but never states a value (ListWorkloadDeploymentPatterns -> WorkloadDeploymentPatternDataSummary.workloadVersionName / .deploymentPatternVersionName, WorkloadVersionName/DeploymentPatternVersionName @length 5..30, @pattern ^((([A-Za-z0-9][a-zA-Z0-9-]*)|(\d+\.\d+\.\d+))$). The recording shows every workloadDeploymentPatterns row of workloadName SQL carrying workloadVersionName and deploymentPatternVersionName equal to the entry's currently published version; in the recording that is 1.0.37 for all eight rows (SQLHAAlwaysOn, SQLHAFCIONTAP and the six siblings), with every other member (deploymentPatternName, displayName, description, status ACTIVE, accountConstraints []) matching.
  Emulator: the same eight rows come back with workloadVersionName = deploymentPatternVersionName = 1.0.30, the first entry of the SQL entry's seeded version line.
  Why: a client discovers patterns through this listing and then passes workloadVersionName/deploymentPatternVersionName straight to GetWorkloadDeploymentPattern, CreateDeployment or GetWorkloadDeploymentPatternVersion. A listing that reports a version the published catalogue does not carry makes every such follow-up name a version that does not exist, and a client pinning the published version gets a 'not found' it would never see against AWS.
  Fix: the seeded catalogue data for this entry - the SQL entry's version line in the service's state catalogue table; the newest entry of that line is what every pattern row of the entry publishes.
  Traces: launch-wizard-catalog-list-workload-deployment-patterns#task#1 (cluster also covers #task#3).

Cause 2 of 6 - SO0062 (distributed load testing) entry publishes 4.3.0 where the catalogue publishes 4.3.8 (fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#2).
  AWS: recorded behavior only (same model members as Cause 1). The recording reports all three rows of workloadName SO0062 (ALB-ECS, Default and sibling) with workloadVersionName and deploymentPatternVersionName 4.3.8; displayName, description, status and accountConstraints match.
  Emulator: the three rows carry 4.3.0 in both version members.
  Why: same as Cause 1 - the reported version is not resolvable by any follow-up catalogue or deployment call.
  Fix: the seeded catalogue data for the load-testing entry's version line.
  Traces: launch-wizard-catalog-list-workload-deployment-patterns#task#2.

Cause 3 of 6 - MicrosoftActiveDirectory entry publishes 1.0.0 where the catalogue publishes 1.0.2 (fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#4).
  AWS: recorded behavior only (same model members as Cause 1). The recording reports all six rows of workloadName MicrosoftActiveDirectory (adAwsManagedExistingVpc, adAwsManagedNewVpc, adOnPremiseExistingVpc and siblings) with both version members 1.0.2.
  Emulator: the six rows carry 1.0.0 in both version members.
  Why: same as Cause 1.
  Fix: the seeded catalogue data for the Active Directory entry's version line.
  Traces: launch-wizard-catalog-list-workload-deployment-patterns#task#4.

Cause 4 of 6 - SO0023 (image transformation) entry publishes 8.1.1 where the catalogue publishes 8.1.2 (fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#5).
  AWS: recorded behavior only (same model members as Cause 1). The recording reports both rows of workloadName SO0023 (ecs-deployment, lambda-deployment) with both version members 8.1.2.
  Emulator: both rows carry 8.1.1.
  Why: same as Cause 1.
  Fix: the seeded catalogue data for the image-transformation entry's version line.
  Traces: launch-wizard-catalog-list-workload-deployment-patterns#task#5.

Cause 5 of 6 - SO0310 (DeepRacer) entry publishes 1.3.1 where the catalogue publishes 1.4.5 (fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#7).
  AWS: recorded behavior only (same model members as Cause 1). The recording reports the single Default row of workloadName SO0310 with both version members 1.4.5.
  Emulator: that row carries 1.3.1.
  Why: same as Cause 1.
  Fix: the seeded catalogue data for the DeepRacer entry's version line.
  Traces: launch-wizard-catalog-list-workload-deployment-patterns#task#7.

Cause 6 of 6 - ListWorkloads reports the catalogue in a different publication order and with different per-row metadata (fixture launch-wizard-catalog-list-workloads, step task#1).
  AWS: recorded behavior only - the model declares ListWorkloads -> workloads: WorkloadDataSummaryList and says nothing about order or about the documentation address of a row. The recording shows the page leading with the SAP entry (workloadName SAP, displayName SAP, status ACTIVE, accountConstraints [], no workloadOwnerDisplayName member at all) and carrying the Remote Desktop Gateway entry (workloadName RDGW, workloadOwnerDisplayName 'AWS Launch Wizard') at the third position; the SAP entry's documentationUrl in the recording is the SAP-specific guide address (docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html), not a page under the generic launchwizard user guide.
  Emulator: the same page leads with the MicrosoftActiveDirectory entry and places SAP third, so the ordering the catalogue is published in differs from position 0 onwards; and the emulator's SAP row carries documentationUrl docs.aws.amazon.com/launchwizard/latest/userguide/launch-wizard-sap.html, which is not the address the recorded SAP row publishes. The step is reported as diverging at $.workloads[0], $.workloads[2] and $.workloads[2].documentationUrl.
  Why: the listing is a client's index into the catalogue. A client that takes the first entry, or that pages with maxResults and resumes with nextToken, walks a different catalogue than it would against AWS - so the row it selects, and the page a token resumes on, are both wrong - and a client that follows documentationUrl for the SAP entry is sent to an address other than the one the service publishes. The order a catalogue read reports is the only order statement the service makes, so it is part of the response contract here.
  Fix: the seeded catalogue table's publication order and the SAP row's documentation metadata, read by the ListWorkloads handler through the state's workloads_in_publication_order projection.
  Traces: launch-wizard-catalog-list-workloads#task#1.

Not covered by any open issue: the open launch-wizard issue 20261214T174807Z-launch-wizard-listworkloads-pagination.md concerns nextToken forgeability on this same operation, not the content or order of the page, and the other open launch-wizard issues all concern tagging/error responses. None of the six causes above is owned by them.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 78.8%, 7 of 33 steps mismatched, all seven on launch-wizard catalogue reads; emulator up, no step blocked or errored).

Cause 1 - launch-wizard-catalog-list-workload-deployment-patterns#task#1, ListWorkloadDeploymentPatterns, expected 200 / actual 200, eight diverging rows $.workloadDeploymentPatterns[0]..[7]:
  expected {'workloadName': 'SQL', 'deploymentPatternName': 'SQLHAAlwaysOn', 'workloadVersionName': '1.0.37', 'deploymentPatternVersionName': '1.0.37', 'displayName': 'SQL Server - Always On (AG) - Windows', ... 'status': 'ACTIVE', 'accountConstraints': []}
  actual   {... 'workloadVersionName': '1.0.30', 'deploymentPatternVersionName': '1.0.30' ...}
  Identical shape for SQLHAFCIONTAP and the remaining six rows: the ONLY diverging members are the two version strings.

Cause 2 - #task#2, rows $.workloadDeploymentPatterns[0]..[2]: expected workloadVersionName/deploymentPatternVersionName '4.3.8' for workloadName SO0062 (ALB-ECS, Default, ...), actual '4.3.0'.

Cause 3 - #task#4, rows [0]..[5]: expected '1.0.2' for workloadName MicrosoftActiveDirectory (adAwsManagedExistingVpc, adAwsManagedNewVpc, adOnPremiseExistingVpc, ...), actual '1.0.0'.

Cause 4 - #task#5, rows [0]..[1]: expected '8.1.2' for workloadName SO0023 (ecs-deployment, lambda-deployment), actual '8.1.1'.

Cause 5 - #task#7, row [0]: expected '1.4.5' for workloadName SO0310 (Default), actual '1.3.1'.

Cause 6 - launch-wizard-catalog-list-workloads#task#1, ListWorkloads, expected 200 / actual 200:
  $.workloads[0]: expected {'workloadName': 'SAP', 'displayName': 'SAP', 'status': 'ACTIVE', 'accountConstraints': [], 'documentationUrl': 'https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html', ...} but got the MicrosoftActiveDirectory entry.
  $.workloads[2]: expected the RDGW entry {'workloadName': 'RDGW', 'displayName': 'Remote Desktop Gateway', 'workloadOwnerDisplayName': 'AWS Launch Wizard', ...} but got the SAP entry.
  $.workloads[2].documentationUrl diverges accordingly.

No divergence in this bundle carries a stub_path or an owned_by, so none of them is already filed. Version strings, display text and documentation addresses quoted here are the catalogue values the recording publishes, not per-run values.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST /listWorkloadDeploymentPatterns with {"workloadName":"SQL"} (fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#1). Compare every row's workloadVersionName/deploymentPatternVersionName against the recorded 1.0.37; the emulator answers 1.0.30.
3. Cause 2: same operation with workloadName SO0062 (step task#2) - expect 4.3.8, emulator answers 4.3.0.
4. Cause 3: same operation with workloadName MicrosoftActiveDirectory (step task#4) - expect 1.0.2, emulator answers 1.0.0.
5. Cause 4: same operation with workloadName SO0023 (step task#5) - expect 8.1.2, emulator answers 8.1.1.
6. Cause 5: same operation with workloadName SO0310 (step task#7) - expect 1.4.5, emulator answers 1.3.1.
7. Cause 6: POST /listWorkloads (fixture launch-wizard-catalog-list-workloads, step task#1) and compare the page element by element: position 0 must be the SAP entry and position 2 the RDGW entry, and the SAP entry's documentationUrl must be the launchwizard-sap guide address; the emulator leads with MicrosoftActiveDirectory, places SAP at position 2 and publishes a launchwizard-guide address for SAP.
8. Re-replay all six bindings (the five launch-wizard-catalog-list-workload-deployment-patterns steps above plus launch-wizard-catalog-list-workloads#task#1) to confirm a fix; task#3 of the deployment-pattern fixture rides on Cause 1's cluster and must pass too.
