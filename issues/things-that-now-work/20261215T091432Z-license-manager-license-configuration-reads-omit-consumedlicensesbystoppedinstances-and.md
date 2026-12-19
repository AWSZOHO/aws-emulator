Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-configuration-create-read-delete
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-configuration-create-read-delete license-manager-license-configuration-update-changes-count-and-status license-manager-unknown-license-arn-refusals
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|GetLicenseConfiguration|2xx->2xx|$.ConsumedLicensesByStoppedInstances
Issue-Key: license-manager|ListLicenseConfigurations|2xx->2xx|$.LicenseConfigurations[*].ConsumedLicensesByStoppedInstances
Issue-Key: license-manager|DeleteLicense|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 3450cc345cbb12fac5701ff1131d25dce9315547

# license-manager license-configuration reads omit ConsumedLicensesByStoppedInstances and DeleteLicense refusal text is emulator-authored (3 causes)

> _Note: this issue was identified against the code base at commit `3450cc345cbb12fac5701ff1131d25dce9315547`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicenseConfiguration

## Description
Three net-new wire divergences in the license-manager emulator, all on the license-configuration read path and the license refusal path. They are NOT covered by any open issue: the replay marks all three with an empty owned_by. The two open bundles '20261210T052016Z-license-manager-refusals-carry-the-wrong-error-class.md' and '20261210T052016Z-license-manager-mutation-gates-diverge-three-refusals-aws.md' cover neighbouring steps of the same fixtures but not these causes, and the fixer must close all three of the causes below before submitting.

Cause 1 of 3: GetLicenseConfiguration omits the ConsumedLicensesByStoppedInstances counter from a successful read.
AWS: recorded behavior only - the Smithy model (GetLicenseConfigurationResponse in com-amazonaws-licensemanager-awslicensemanager.json) does not declare this member, but the recording shows AWS answering 200 with ConsumedLicensesByStoppedInstances present and set to the number of licenses held by stopped instances, i.e. 0 for a configuration no resource has consumed. The counter is a plain integer alongside the modelled ConsumedLicenses, and AWS emits it on every GetLicenseConfiguration success, not only when non-zero.
Emulator: answers 200 with a body that has no ConsumedLicensesByStoppedInstances key at all (replay: '$.ConsumedLicensesByStoppedInstances: missing (expected 0, got None)'). The same omission recurs on reads of a configuration whose count and status were just updated, so it is unconditional rather than a freshly-created-resource case.
Why: a client that reads the stopped-instance consumption to decide whether a configuration is over-subscribed gets a missing key where AWS always supplies a number. In a typed SDK the field deserializes as null/absent, so arithmetic or comparison against it either throws or silently treats "unknown" as zero-equivalent, and a console/dashboard panel built on it renders blank against real AWS-shaped data.
Fix: the GetLicenseConfiguration response serializer, plus whatever license-configuration state record backs it - the counter has to exist in state (defaulting to 0 at create time) before the serializer can emit it.
Traces: license-manager-license-configuration-create-read-delete#task#2 (representative); the same cluster also covers license-manager-license-configuration-update-changes-count-and-status#task#3 and #task#6.

Cause 2 of 3: ListLicenseConfigurations omits the same counter from each LicenseConfiguration summary it returns.
AWS: recorded behavior only - the LicenseConfiguration shape in the model likewise does not declare the member, but the recording shows AWS listing configurations with ConsumedLicensesByStoppedInstances populated on every element of LicenseConfigurations, consistent with the single-resource read in Cause 1.
Emulator: answers 200 with the element present but the key absent ('$.LicenseConfigurations[0].ConsumedLicensesByStoppedInstances: missing (expected 0, got None)').
Why: the list and get views disagree with AWS in the same way, so a client that enumerates configurations and sums stopped-instance consumption across them gets nothing to sum; a client that uses List as a cheaper substitute for Get sees a strictly narrower record than AWS returns.
Fix: the ListLicenseConfigurations response serializer / the shared license-configuration summary projection, fed from the same state field added for Cause 1.
Traces: license-manager-license-configuration-create-read-delete#task#3.

Cause 3 of 3: DeleteLicense refuses an unknown license ARN with an emulator-authored message instead of AWS's wording.
AWS: the modelled refusal class and the 400 status are already right (DeleteLicense declares ValidationException and InvalidParameterValueException, both httpError 400, with a single Message member of shape Message; LicenseArn is @required with the Arn pattern). The recorded response is a 400 whose Message is 'Invalid license ARN <LicenseArn>.' - fixed text 'Invalid license ARN ' and a trailing '.', with the variable part taken verbatim from the request's LicenseArn member. (In the recording that value is the l-... license ARN the step asked to delete; that literal is an example filling the template, not part of it.)
Emulator: answers 400 with the matching error class but the message 'Invalid value of licenseArn.' - a generic sentence that names the wire member in lowerCamel and drops the offending ARN entirely (replay: "$.Message: value_mismatch (expected 'Invalid license ARN arn:aws:license-manager::000000000000:license:l-1191e111c1acb65622398c801511852e.', got 'Invalid value of licenseArn.')").
Why: the message is a requirement, not decoration. A client or test that matches on AWS's refusal text, or that parses the ARN back out of the message to report which license could not be deleted, sees neither the expected wording nor the identifier, so error handling that is correct against AWS fails against the emulator. This is the same family of defect as the open issue '20261210T052016Z-license-manager-refusals-carry-the-wrong-error-class.md', which covers other operations' refusal text but not DeleteLicense.
Fix: the DeleteLicense handler's not-found/validation refusal path - the message template must interpolate the request's LicenseArn, and the shared 'Invalid value of <member>.' fallback must not be used for this refusal.
Traces: license-manager-unknown-license-arn-refusals#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 248 steps, 133 passed, score 53.6%).

Cause 1 - GetLicenseConfiguration, fixture license-manager-license-configuration-create-read-delete step task#2: expected 200, got 200; '$.ConsumedLicensesByStoppedInstances: missing (expected 0, got None)'. Cluster also covers license-manager-license-configuration-update-changes-count-and-status#task#3 and #task#6 (affected_count 3).

Cause 2 - ListLicenseConfigurations, fixture license-manager-license-configuration-create-read-delete step task#3: expected 200, got 200; '$.LicenseConfigurations[0].ConsumedLicensesByStoppedInstances: missing (expected 0, got None)'.

Cause 3 - DeleteLicense, fixture license-manager-unknown-license-arn-refusals step task#1: expected 400, got 400, error class matched; "$.Message: value_mismatch (expected 'Invalid license ARN arn:aws:license-manager::000000000000:license:l-1191e111c1acb65622398c801511852e.', got 'Invalid value of licenseArn.')". Expected message = fixed text 'Invalid license ARN ' + the request's LicenseArn + '.'; actual message contains neither the ARN nor that wording.

Model evidence (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): GetLicenseConfigurationResponse and LicenseConfiguration declare ConsumedLicenses but no ConsumedLicensesByStoppedInstances, so Causes 1-2 rest on recorded behavior; DeleteLicense declares LicenseArn as @required Arn (length 0-2048, arn pattern) with ValidationException and InvalidParameterValueException both at httpError 400, each carrying a single Message member.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture license-manager-license-configuration-create-read-delete and inspect step task#2 - CreateLicenseConfiguration, then GetLicenseConfiguration on the minted LicenseConfigurationArn. The 200 body has no ConsumedLicensesByStoppedInstances key where the recording has 0.
4. Cause 2: in the same fixture, step task#3 - ListLicenseConfigurations. Each LicenseConfigurations element likewise lacks ConsumedLicensesByStoppedInstances.
5. Cause 3: replay fixture license-manager-unknown-license-arn-refusals step task#1 - DeleteLicense with a well-formed but non-existent license ARN. The emulator returns 400 with Message 'Invalid value of licenseArn.' instead of 'Invalid license ARN <the LicenseArn sent>.'.
6. Also re-replay license-manager-license-configuration-update-changes-count-and-status (steps task#3 and task#6) to confirm Cause 1 is fixed on the post-update read path too.
