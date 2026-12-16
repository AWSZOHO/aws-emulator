Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__imagebuilder.ibp-e2e-ec2-image-builder-pipeline-lifecycle
Issue-Key: ec2__iam__imagebuilder.ibp-e2e-ec2-image-builder-pipeline-lifecycle|phase#13|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# ec2__iam__imagebuilder: a build started by StartImagePipelineExecution is already AVAILABLE on the first read — the e2e pipeline lifecycle never observes PENDING/BUILDING

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImagePipelineExecution

## Description
Cause 1 of 1: an image build has no in-flight life — StartImagePipelineExecution produces an image that reports state.status AVAILABLE immediately, so nothing can ever be observed building.
AWS: StartImagePipelineExecution returns an imageBuildVersionArn for a build that enters PENDING and then BUILDING while the build instance is launched and the workflow runs, and BUILDING lasts minutes (the check's own measurement: start→BUILDING is seconds to a few minutes, BUILDING then persists, which is why polling into it is not sampling luck). GetImage reports image.state.status BUILDING for that whole span, and ListImagePipelines/GetImagePipeline report the run as in progress with lastRunStatus set and dateLastRun populated (recorded behavior only; Smithy models image.state as an ImageState structure with status/reason but states no timing).
Emulator: the first GetImage after the start already reads {'status': 'AVAILABLE'} — phase 3 of the e2e lifecycle fails with "the started build is {'status': 'AVAILABLE'}, not BUILDING — read the reason" — so the whole in-flight half of the lifecycle (observing BUILDING, then cancelling and deleting an in-flight build in the post-invoke reset) is unreachable.
Why: a client that waits for a build (its own poll loop, or CancelImageCreation on a build in progress) can never see the state AWS reports; a build that in reality takes minutes and can fail is reported as instantly successful, so neither progress handling nor cancellation can be written against the emulator.
Note: the open issue 20261215T143734Z-ec2-iam-imagebuilder-a-healthy-pipeline-execution-lands.md describes the same instant-AVAILABLE behavior for the missing-security-group check and owns that check only; it does not carry this e2e check's replay key, so this check is filed here and should be re-replayed with it. The earlier fixed issue 20261115T043558Z-ec2-iam-imagebuilder-image-builder-image-builds-never-run-startimagepipelineexecution-lands.md covered the same ground and the behavior is back on this path.
Fix: the image-build state machine behind StartImagePipelineExecution (the state module that creates the image build version and the GetImage read of its state), so a started build is PENDING/BUILDING until its workflow completes rather than being written AVAILABLE at start.
Traces: ec2__iam__imagebuilder.ibp-e2e-ec2-image-builder-pipeline-lifecycle (phase 3/6 solve).

## Evidence
Expected: GetImage on the arn returned by StartImagePipelineExecution reports image.state.status == 'BUILDING' (durably, with the pipeline reporting a non-FAILED lastRunStatus and a dateLastRun). Actual: AssertionError "[phase 3/6 solve] the started build is {'status': 'AVAILABLE'}, not BUILDING — read the reason".

## Steps to Reproduce
Replay ec2__iam__imagebuilder.ibp-e2e-ec2-image-builder-pipeline-lifecycle: deploy the build network stack, create the IAM role/instance profile, CreateComponent, CreateInfrastructureConfiguration, CreateDistributionConfiguration, CreateImageRecipe, CreateImagePipeline, StartImagePipelineExecution, then GetImage on the returned imageBuildVersionArn and read state.status.
