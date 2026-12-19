Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete
Issue-Key: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete|until#19|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 381de4c0bdd09fb0ca0c57df4026c7576759aab6

# cloudformation__databrew: an AWS::DataBrew::Project added by a stack UPDATE never reaches DataBrew, so ListProjects/DescribeProject never see it and the deploy check hangs to its deadline

> _Note: this issue was identified against the code base at commit `381de4c0bdd09fb0ca0c57df4026c7576759aab6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Cause 1 of 1: an AWS::DataBrew::Project that a stack UPDATE adds is stub-provisioned — CloudFormation settles the update at UPDATE_COMPLETE, but no project is ever created in DataBrew state, so every subsequent DataBrew read for that name comes back empty/not-found and a client that polls for the declared project waits until its own deadline.

AWS: adding an AWS::DataBrew::Project resource to an existing stack and calling UpdateStack makes that resource type's create handler perform a real DataBrew CreateProject; once the stack reports UPDATE_COMPLETE the project exists in DataBrew. Smithy (com.amazonaws.databrew#AWSGlueDataBrew): CreateProject POST /projects with required Name, DatasetName, RecipeName, RoleArn and optional Sample/Tags; ListProjects GET /projects returns a required Projects list and is paginated by NextToken/MaxResults, so the newly created project appears as a row whose Name equals the template's Name; DescribeProject GET /projects/{Name} returns Name, ResourceArn (arn:<partition>:databrew:<region>:<account>:project/<name>), DatasetName, RecipeName, RoleArn, Sample and Tags, and answers ResourceNotFoundException (httpError 404) only for a project that does not exist. CloudFormation's own contract is that a resource reported created inside an UPDATE_COMPLETE stack exists in the underlying service.

Emulator: the stack update that introduces the Project resource reaches UPDATE_COMPLETE and the stack's Outputs Ref the project name, but DataBrew holds no such project. The check then polls the paginated ListProjects for that name; every page comes back without the row (ListProjects answers 200 with Projects not containing the declared name), so the eventual-consistency poll never settles and the check runs to its 60 s harness deadline instead of completing (reported as "Check timed out after 60.0s"). The same stub-provisioning is what makes DescribeProject for that name answer ResourceNotFoundException "The project <name> wasn't found." — the wording of that message is correct; the defect is that the project does not exist at all.

Why: a client that deploys a DataBrew project through CloudFormation and then drives it through the DataBrew API (ListProjects, DescribeProject, UpdateProject, StartProjectSession, CreateRecipeJob with ProjectName) is told the deployment succeeded and then finds nothing: list reads omit the project, describe reads 404, and an in-place Sample/Tags update of the same project can never be observed. Worse than a plain wrong answer, a client that waits for the resource CloudFormation reported as created never converges — it blocks until its own timeout, so automation around CloudFormation-managed DataBrew projects stalls rather than failing fast.

Fix: the AWS::DataBrew::Project resource provider in the CloudFormation service crate — its create handler must perform a real databrew CreateProject against DataBrew state on the UPDATE path exactly as on the CREATE path (propagating the stack's Tags plus the aws:cloudformation:stack-name / stack-id / logical-id system tags), its update handler must apply in-place Sample and Tags changes to that same project, and its delete handler must perform a real DeleteProject so the project disappears from ListProjects and DescribeProject after the stack delete.

Related but not covering this: open issue 20261216T214511Z-cloudformation-databrew-2-net-new-causes-an-aws.md describes the same stub-provisioning on the UPDATE path grounded in deploy-databrew-project-name-change-replaces-the-project (and 20261109T155800Z-cloudformation-databrew-2-net-new-causes-aws-databrew.md covers the CREATE path, 20261209T122558Z-...-d48f83.md the Job type); the suite did not mark this check as owned by any of them, so it is filed here with its own replay key. A fixer closing those should re-replay this check too.

Traces: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete.

## Evidence
Check: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete — verdict mismatch, "Check timed out after 60.0s".

Expected (AWS): after UpdateStack adds the logical resource "Project" (Type AWS::DataBrew::Project, Name=<project>, DatasetName={Ref Dataset}, RecipeName={Ref Recipe}, RoleArn={Fn::GetAtt Role.Arn}, Sample={Type: LAST_N, Size: 250}, Tags [{sim2real-layer: first}]) and the stack reports UPDATE_COMPLETE:
  - paginated ListProjects contains exactly one row named <project>, equal to the stack output ProjectRef;
  - DescribeProject(Name=<project>) returns Name=<project>, ResourceArn=arn:<partition>:databrew:<region>:<account>:project/<project>, DatasetName=<dataset>, RecipeName=<recipe>, RoleArn=<role arn>, Sample={Type: LAST_N, Size: 250}, Tags holding sim2real=<stack>, sim2real-layer=first plus aws:cloudformation:stack-name/stack-id/logical-id;
  - a second UpdateStack changing Sample to {Type: RANDOM, Size: 120} and the tag to second updates the SAME project (CreateDate, ResourceArn, DatasetName and RecipeName unchanged);
  - after the stack delete, DescribeProject(Name=<project>) and UpdateProject(Name=<project>) are both refused with ResourceNotFoundException "The project <project> wasn't found." (fixed text: "The project " + <name from the request> + " wasn't found.") and ListProjects no longer lists it.

Actual (emulator): the stack update settles UPDATE_COMPLETE, but the project is absent from DataBrew. The check's eventual-consistency poll over ListProjects (every 2 s, 90 s budget) never observes the row, so the check never reaches its first assertion and is killed at the 60 s harness deadline. No DataBrew CreateProject was performed by the AWS::DataBrew::Project create handler on the UPDATE path.

Smithy cited: databrew CreateProject (POST /projects; Name/DatasetName/RecipeName/RoleArn required, Sample optional), ListProjects (GET /projects; Projects required, paginated NextToken/MaxResults), DescribeProject (GET /projects/{Name}; returns ResourceArn/Sample/Tags; errors ResourceNotFoundException httpError 404).

## Steps to Reproduce
1. CreateStack with a template holding an S3 bucket, an IAM role trusted by databrew.amazonaws.com with read access to that bucket, an AWS::DataBrew::Dataset over an object in the bucket and an AWS::DataBrew::Recipe (no Project resource yet), Capabilities=[CAPABILITY_IAM]; poll DescribeStacks until CREATE_COMPLETE.
2. PutObject the dataset's source CSV at the key the dataset declares.
3. UpdateStack with the same template plus a logical resource "Project" of Type AWS::DataBrew::Project (Name=<project>, DatasetName={Ref Dataset}, RecipeName={Ref Recipe}, RoleArn={Fn::GetAtt Role.Arn}, Sample={Type: LAST_N, Size: 250}, Tags [{Key: sim2real-layer, Value: first}]) and an Output Ref-ing it; poll DescribeStacks until UPDATE_COMPLETE (observed: UPDATE_COMPLETE).
4. Call databrew ListProjects (paginated) and filter for <project>. Observed: no row — the poll never settles and the client blocks to its deadline. Expected: exactly [<project>].
5. Call databrew DescribeProject(Name=<project>). Observed: ResourceNotFoundException "The project <project> wasn't found." Expected: the project as declared, with ResourceArn arn:<partition>:databrew:<region>:<account>:project/<project> and Sample {Type: LAST_N, Size: 250}.
6. UpdateStack again changing only Sample to {Type: RANDOM, Size: 120} and the tag to second; after UPDATE_COMPLETE, DescribeProject should read the same project (unchanged CreateDate/ResourceArn/DatasetName/RecipeName) with the new Sample and tag.
7. Delete the stack; DescribeProject and UpdateProject for <project> should then be refused ResourceNotFoundException "The project <project> wasn't found." and ListProjects should not list it.
