Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation__lambda.cloudcontrol-update-of-lambda-layer-version-rejected-as-unsupported
Issue-Key: cloudcontrol__cloudformation__lambda.cloudcontrol-update-of-lambda-layer-version-rejected-as-unsupported|run#5|KeyError|handlers = sorted(json.loads(described["Schema"])["handlers"])
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 84ac47bce046c7a13e4529b856e5c9f518b4fd7e

# cloudcontrol__cloudformation__lambda: DescribeType for AWS::Lambda::LayerVersion answers without the Schema member, so its handlers block cannot be read

> _Note: this issue was identified against the code base at commit `84ac47bce046c7a13e4529b856e5c9f518b4fd7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeType

## Description
One net-new root cause, grounded in a failing behavioral check this report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: DescribeType(Type="RESOURCE", TypeName="AWS::Lambda::LayerVersion") answers HTTP 200 but with no `Schema` member, so a caller cannot read the type's provisioning schema — in particular the `handlers` block that says which actions (create/read/delete, and notably NOT update) the type supports.
  AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): DescribeTypeOutput declares `Schema` (target TypeSchema, @length 1..16777216) and models only CFNRegistryException (400) and TypeNotFoundException (404). For a public resource type the registry holds, AWS answers 200 WITH `Schema`, whose `handlers` keys are the type's supported handler set — the same source the emulator's own DescribeType handler doc says `SchemaHandlerPermissions` is read from, so the two "cannot disagree".
  Emulator: the response omits `Schema` entirely; `json.loads(described["Schema"])["handlers"]` raises `KeyError: 'Schema'` before the check can drive Cloud Control.
  Why: a client cannot learn that AWS::Lambda::LayerVersion has no update handler, which is precisely how a Cloud Control caller knows UpdateResource on a layer version is unsupported. Any registry-driven validation or capability discovery for this type has no input and fails with a missing-key error rather than an AWS-shaped response.
  Fix: the DescribeType handler's output assembly and the registry state backing AWS-published public types, so a described public RESOURCE type carries its provisioning schema document.

Adjacent open issue that does not cover this one: 20261217T020047Z-cloudcontrol-lambda-createresource-for-aws-lambda-layerversionpermission-returns.md concerns a Cloud Control Identifier for a different type, not the registry's schema reporting.

Traces: behavioral check cloudcontrol__cloudformation__lambda.cloudcontrol-update-of-lambda-layer-version-rejected-as-unsupported. Handler: services/service-com-amazonaws-cloudformation-cloudformation/src/ops/describe_type.rs (module doc lines 49-57 tie the reported handler permissions to the `Schema` the registry holds).

## Evidence
Behavioral check cloudcontrol__cloudformation__lambda.cloudcontrol-update-of-lambda-layer-version-rejected-as-unsupported [error], replayed against the emulator.

Failing step: DescribeType(Type="RESOURCE", TypeName="AWS::Lambda::LayerVersion").
  Expected (AWS/Smithy): HTTP 200 whose output includes `Schema` — the type's provisioning schema JSON, with a `handlers` object.
  Actual (emulator): HTTP 200 with no `Schema` member.
  Failure text: `File "check_cloudcontrol__cloudformation__lambda_cloudcontrol_update_of_lambda_layer_version_rejected_as_unsupported.py", line 75, in run / handlers = sorted(json.loads(described["Schema"])["handlers"]) / KeyError: 'Schema'`.

Layer names and Region in the run are per-run values; the requirement is the presence of the `Schema` member on a successful DescribeType.

## Steps to Reproduce
1. Boot the emulator and point a CloudFormation client at it.
2. Call DescribeType(Type="RESOURCE", TypeName="AWS::Lambda::LayerVersion"). Observe a 200 whose body carries no `Schema` member; AWS returns the provisioning schema there, including the `handlers` block.
3. Re-replay behavioral check cloudcontrol__cloudformation__lambda.cloudcontrol-update-of-lambda-layer-version-rejected-as-unsupported to confirm the fix (the check then drives Cloud Control UpdateResource on a published layer version and expects it to be refused as unsupported).
