Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__databrew.deploy-databrew-project-name-change-replaces-the-project cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created
Issue-Key: cloudformation__databrew|DescribeProject|ResourceNotFoundException
Issue-Key: cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created|run#21|AssertionError|assert status == "ROLLBACK_COMPLETE", f"over-max stack ended {status!r}"
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# cloudformation__databrew: 2 net-new causes — an AWS::DataBrew::Project added by a stack UPDATE is stub-provisioned (UPDATE_COMPLETE but no project in DataBrew), and Sample.Size above the modeled maximum is accepted instead of failing the resource with InvalidRequest

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Two distinct, net-new root causes in the CloudFormation provisioning of the AWS::DataBrew::Project resource type. Both are grounded in failing behavioral checks of this suite. They are NOT covered by the open issues 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md (AWS::DataBrew::* stub-provisioned on stack CREATE) or 20261209T122558Z-cloudformation-databrew-4-net-new-causes-aws-databrew-d48f83.md (AWS::DataBrew::Job stub-provisioned on UPDATE); the suite did not mark either check as owned by them, and the two causes below concern the Project type on the UPDATE path and the Project type's property validation respectively.

Cause 1 of 2: an AWS::DataBrew::Project created by a stack UPDATE never reaches DataBrew.
AWS: adding an AWS::DataBrew::Project resource to a stack and calling UpdateStack makes the resource's create handler call DataBrew CreateProject; when the update settles at UPDATE_COMPLETE, the project exists and DataBrew's DescribeProject for that name returns it (Name, DatasetName, RecipeName, RoleArn, Sample, and ResourceArn arn:<partition>:databrew:<region>:<account>:project/<name>). Smithy: databrew CreateProject input Name/DatasetName/RecipeName/RoleArn required, Sample optional; databrew DescribeProject answers ResourceNotFoundException (httpError 404) only for a project that does not exist. CloudFormation's own contract is that a resource reported CREATE_COMPLETE inside an UPDATE_COMPLETE stack exists in the underlying service.
Emulator: the stack update settles at UPDATE_COMPLETE (the check's status assertion passes), but the immediately following databrew DescribeProject for the project the template declares is refused with ResourceNotFoundException "The project <name> wasn't found." — the resource was recorded in the stack without any CreateProject ever being performed against DataBrew state. The message wording itself is correct; the defect is that the project does not exist.
Why: a client that deploys a DataBrew project through CloudFormation and then drives it through the DataBrew API (DescribeProject, StartProjectSession, CreateRecipeJob with ProjectName) gets a 404 for a resource CloudFormation reported as successfully created. Stack Outputs that Ref the project return a name nothing resolves, and a rename-driven replacement can never be observed, so drift and replacement semantics are unverifiable.
Fix: the AWS::DataBrew::Project resource provider in the CloudFormation service crate — its create handler must perform a real databrew CreateProject (and its delete handler a real DeleteProject) against DataBrew state on the UPDATE path exactly as on the CREATE path, so a replacement on the create-only Name property creates the new project before deleting the old one.
Traces: cloudformation__databrew.deploy-databrew-project-name-change-replaces-the-project (error: ResourceNotFoundException from DescribeProject on the name the UPDATE_COMPLETE stack declares).

Cause 2 of 2: Sample.Size over the maximum is accepted and the stack reaches CREATE_COMPLETE.
AWS: Smithy: databrew Sample.Size targets SampleSize with @range {min: 1, max: 5000}. A template whose AWS::DataBrew::Project declares Sample {Type: LAST_N, Size: 5001} therefore fails its create handler: the resource gets a CREATE_FAILED event whose ResourceStatusReason carries HandlerErrorCode "InvalidRequest", the stack rolls back to ROLLBACK_COMPLETE, the resource is then DELETE_COMPLETE, and no project exists afterwards (DescribeProject answers ResourceNotFoundException "The project <name> wasn't found."). The same template with Size exactly 5000 deploys to CREATE_COMPLETE and DescribeProject reads back Sample {Type: LAST_N, Size: 5000}. Fixed text of the refusal is the HandlerErrorCode InvalidRequest; the project name in the not-found message is the value from the request.
Emulator: the over-maximum stack settles at CREATE_COMPLETE — the out-of-range Sample.Size is never validated, so no CREATE_FAILED row, no HandlerErrorCode InvalidRequest and no rollback are produced, and the project is left in place.
Why: a client relying on CloudFormation to reject an out-of-range sampling configuration gets a stack that reports success while holding a project AWS would never have created; the range constraint the model states is unenforced, so clients cannot distinguish a valid deployment from one AWS would roll back, and the roll-back cleanup path is never exercised.
Fix: Sample.Size range validation in the databrew CreateProject handler's input validation (shared by the API surface and by the AWS::DataBrew::Project resource provider's create handler), which must raise the modeled ValidationException so the CloudFormation provider maps it to HandlerErrorCode InvalidRequest and rolls the stack back.
Traces: cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created (mismatch: "over-max stack ended 'CREATE_COMPLETE'").

## Evidence
Cause 1 — cloudformation__databrew.deploy-databrew-project-name-change-replaces-the-project
  Expected: after UpdateStack adding the Workbench AWS::DataBrew::Project settles UPDATE_COMPLETE, databrew DescribeProject(Name=<first>) returns the project (Name=<first>, RecipeName=<recipe_first>, ResourceArn=arn:<partition>:databrew:<region>:<account>:project/<first>).
  Actual: botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DescribeProject operation: The project sim2real-xsvc-brewren-p1-<suffix> wasn't found.  (the stack update itself reported UPDATE_COMPLETE)

Cause 2 — cloudformation__databrew.deploy-databrew-project-sample-size-over-5000-rejected-then-created
  Expected: stack whose project declares Sample {Type: LAST_N, Size: 5001} ends ROLLBACK_COMPLETE; Sampler rows == [("Sampler", "CREATE_FAILED"), ("Sampler", "DELETE_COMPLETE")]; HandlerErrorCode == "InvalidRequest"; DescribeProject(Name=<over_max>) -> ("ResourceNotFoundException", "The project <over_max> wasn't found.").
  Actual: AssertionError: over-max stack ended 'CREATE_COMPLETE'  (Smithy: Sample.Size @range max 5000)

## Steps to Reproduce
Cause 1:
1. CreateStack with a template holding an S3 bucket, a DataBrew-trusted IAM role, an AWS::DataBrew::Dataset over an object in that bucket and two AWS::DataBrew::Recipe resources; wait for CREATE_COMPLETE.
2. PutObject the dataset's source CSV into the bucket.
3. UpdateStack with the same template plus a logical resource "Workbench" of type AWS::DataBrew::Project (Name=<p1>, DatasetName, RecipeName=<first recipe>, RoleArn from the stack output, Sample {Type: FIRST_N, Size: 25}); wait for UPDATE_COMPLETE.
4. Call databrew DescribeProject(Name=<p1>). Observed: ResourceNotFoundException "The project <p1> wasn't found." Expected: the project as declared.

Cause 2:
1. Deploy the base stack (bucket, role, dataset, two recipes) to CREATE_COMPLETE and put the dataset's source object.
2. CreateStack with a template whose AWS::DataBrew::Project "Sampler" declares Sample {Type: LAST_N, Size: 5001}.
3. Poll DescribeStacks for a terminal status. Observed: CREATE_COMPLETE. Expected: ROLLBACK_COMPLETE with a Sampler CREATE_FAILED event carrying HandlerErrorCode InvalidRequest, followed by Sampler DELETE_COMPLETE, and DescribeProject(Name=<Sampler name>) refused ResourceNotFoundException.
4. For the control, deploy the same template with Size 5000: expected CREATE_COMPLETE and DescribeProject reading Sample {Type: LAST_N, Size: 5000}.
