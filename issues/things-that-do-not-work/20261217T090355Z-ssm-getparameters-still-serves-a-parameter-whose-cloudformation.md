Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-import-stack-as-provisioned-product
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-import-stack-as-provisioned-product
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: ssm|GetParameters|2xx->2xx|$.InvalidParameters[*]
Issue-Key: ssm|GetParameters|2xx->2xx|$.Parameters[*]
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# ssm GetParameters still serves a parameter whose CloudFormation stack was deleted instead of reporting it in InvalidParameters

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParameters

## Description
Cause 1 of 1: a Parameter Store parameter that was created as an AWS::SSM::Parameter resource of a CloudFormation stack is still readable after that stack has been deleted, so GetParameters reports it as an existing parameter rather than an unknown name.

AWS: Smithy (ssm GetParameters) models the output as two members — Parameters (ParameterList) carrying one Parameter per name that resolves, and InvalidParameters (ParameterNameList, @length min 1 max 10) carrying the requested names that do NOT resolve; the call itself answers 200 either way (its only modeled errors are InternalServerError and InvalidKeyId). The model says nothing about CloudFormation ownership, so for the lifecycle the fixture exercises this is recorded behavior only: the recording deletes the stack that declares the parameter and then calls GetParameters for that parameter's name, and AWS answers 200 with the name echoed in InvalidParameters and an empty Parameters list, because the delete of the stack deleted the parameter.

Emulator: the same GetParameters answers 200 with the name in Parameters[0] — a fully populated Parameter (Type String, a Value, Version, LastModifiedDate, an ssm parameter ARN and DataType text) — and with InvalidParameters absent entirely. The name the recording expects under InvalidParameters[0] is reported missing and the Parameters[0] entry is reported extra.

Why: a client that polls Parameter Store to confirm a stack's (or a Service Catalog provisioned product's) teardown never observes the parameter disappear, so cleanup assertions pass against a resource AWS has already removed, and a subsequent create of the same parameter name is seen as a collision with a resource that should no longer exist. Code that branches on InvalidParameters to detect an absent name never takes that branch.

Fix: the lifecycle that unwinds a deleted stack's resources must delete the parameters it created from the ssm Parameter Store state, and GetParameters' handler must then place a name it cannot resolve into InvalidParameters instead of omitting the member. Hypothesis: the stack delete never propagates to the ssm parameter store, which is consistent with the same fixture's earlier DescribeStacks step reporting CREATE_COMPLETE where the recording expects DELETE_COMPLETE (that cloudformation-side divergence is already owned by the open issues 20261209T145314Z-cloudformation-describestacks-never-reports-delete-complete-after-a.md and 20261212T110751Z-cloudformation-describestacks-keeps-a-deleted-stack-at-create.md); this ssm read divergence is reported by replay under service=ssm and is not covered by either of those, nor by any open ssm issue.

Traces: servicecatalog-import-stack-as-provisioned-product#task#14 (GetParameters after the stack delete).

## Evidence
Fixture servicecatalog-import-stack-as-provisioned-product, step task#14, operation GetParameters, expected status 200 / actual status 200 (body diverges):
  $.InvalidParameters[0]: missing — expected the requested parameter name, got None
  $.Parameters[0]: extra — expected None, got a full Parameter record for that same name ({'Name': <the requested name>, 'Type': 'String', 'Value': <the stored value>, 'Version': 1, 'LastModifiedDate': <timestamp>, 'ARN': 'arn:aws:ssm:<region>:<account>:parameter/<name>', 'DataType': 'text'})

The name, value, version, timestamp, account and region above are this recording's values filling the template; the requirement is the SHAPE: after the owning stack is deleted the requested name appears in InvalidParameters and Parameters is empty.

Smithy cited: ssm GetParameters input Names (ParameterNameList, required, @length 1..10); output Parameters (ParameterList) and InvalidParameters (ParameterNameList, @length 1..10); errors InternalServerError (500), InvalidKeyId (400).

## Steps to Reproduce
1. Replay fixture servicecatalog-import-stack-as-provisioned-product against the emulator (replay_wire_corpus).
2. The fixture imports a CloudFormation stack as a Service Catalog provisioned product; the stack declares an AWS::SSM::Parameter, and the provisioned product is then terminated/the stack deleted.
3. At step task#14 the fixture calls ssm GetParameters with that parameter's name.
4. Observe 200 with the name under Parameters[0] and no InvalidParameters member, where the recording has an empty Parameters list and the name under InvalidParameters[0].
