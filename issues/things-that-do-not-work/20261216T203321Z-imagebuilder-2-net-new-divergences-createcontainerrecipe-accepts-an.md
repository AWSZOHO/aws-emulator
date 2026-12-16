Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: imagebuilder.create-container-recipe-rejects-an-ecr-public-parent-without-a-platform-override imagebuilder.create-distribution-configuration-get-roundtrip imagebuilder.update-distribution-configuration-persists-new-region
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder.create-container-recipe-rejects-an-ecr-public-parent-without-a-platform-override|run#12|AssertionError|raise AssertionError("a recipe with an ECR Public parent and no platformOverride was created")
Issue-Key: imagebuilder|GetDistributionConfiguration|ResourceNotFoundException
Issue-Key: imagebuilder.update-distribution-configuration-persists-new-region|run#20|AssertionError|assert message == f"The following required resource 'DistributionConfiguration' cannot be found: '{resp['distributionConfigurationArn']}'.", (
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# imagebuilder: 2 net-new divergences — CreateContainerRecipe accepts an ECR Public parent with no platformOverride, and the distribution-configuration not-found refusal serves the bare-ARN wording again

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContainerRecipe

## Description
Two independent root causes in the imagebuilder emulator, both grounded in failing behavioral checks of this run.

Cause 1 of 2: CreateContainerRecipe does not refuse an ECR Public parent image that carries no platformOverride.
AWS: CreateContainerRecipe takes `parentImage` (@required, NonEmptyString length 1..1024) and an optional `platformOverride` (enum Platform) — Smithy: CreateContainerRecipe.parentImage, CreateContainerRecipe.platformOverride. When the parent image is hosted in an ECR Public repository, Image Builder cannot derive the platform from the image, so the request is refused; the model does not list this error for the operation, so the code and message are recorded behavior only: HTTP 400 `InvalidParameterCombinationException` with message "The value supplied for parameter 'parentImage' is not valid. You must specify a platform override when using ECR Public Repositories as your parent image." — the whole message is fixed text for this error class; only the member name 'parentImage' is taken from the offending request member. Nothing is stored: ListContainerRecipes(owner=Self) filtered on the name returns no recipe.
Emulator: the request is accepted with HTTP 200 and a containerRecipeArn is returned (replay: "a recipe with an ECR Public parent and no platformOverride was created"), so the recipe is created and listed.
Why: a client that relies on Image Builder catching an un-derivable platform at create time instead gets a recipe whose platform was silently invented; the build that uses it diverges later, and negative-path code that expects InvalidParameterCombinationException never runs.
Fix: CreateContainerRecipe's request validation (the parent-image/platform derivation step) in the operation's handler.
Traces: imagebuilder.create-container-recipe-rejects-an-ecr-public-parent-without-a-platform-override.

Cause 2 of 2: the distribution-configuration not-found refusal uses the bare-ARN wording where AWS uses the resource-labelled template.
AWS: Get/UpdateDistributionConfiguration for a distributionConfigurationArn that no longer exists is refused with the resource-labelled message "The following required resource 'DistributionConfiguration' cannot be found: '<distributionConfigurationArn>'." — fixed text is "The following required resource 'DistributionConfiguration' cannot be found: '" + the ARN from the request + "'."; the only variable part is the ARN the caller sent (recorded behavior only: the operation's modeled error list does not name this error).
Emulator: serves "The resource ARN '<arn>' was not found." instead (replay quotes exactly that for both the independent read after a delete and the mutation after a delete).
Why: a client that keys cleanup/idempotency logic on AWS's message text (or that greps the resource label out of it) mis-handles a deleted distribution configuration.
Note: this wording has ping-ponged. The most recent fixed issue 20261213T051757Z-imagebuilder-image-builder-distribution-configuration-not-found-refusal-serves--r2.md claims exactly this fix for exactly these two round-trip checks, and the open issues 20261214T162610Z-imagebuilder-wire-replay-getdistributionconfiguration-teardown-read-serves-bare-arn.md and 20261202T193036Z-ec2-iam-imagebuilder-getdistributionconfiguration-on-a-directly-deleted.md cover other call sites of the same wording; neither owns these two checks, so they are filed here. Whatever change lands must make ONE wording serve every not-found read of a distribution configuration.
Fix: the shared not-found refusal wording used by GetDistributionConfiguration and UpdateDistributionConfiguration (the service's error-wording helper in state), not a per-call-site override.
Traces: imagebuilder.create-distribution-configuration-get-roundtrip, imagebuilder.update-distribution-configuration-persists-new-region.

## Evidence
Cause 1 — expected (HTTP 400): ('InvalidParameterCombinationException', "The value supplied for parameter 'parentImage' is not valid. You must specify a platform override when using ECR Public Repositories as your parent image."); actual: HTTP 200 with containerRecipeArn, AssertionError "a recipe with an ECR Public parent and no platformOverride was created".
Cause 2 — expected message: "The following required resource 'DistributionConfiguration' cannot be found: '<arn>'."; actual message: "The resource ARN '<arn>' was not found." (replay: AssertionError "expected message ... got \"The resource ARN '...' was not found.\"" on the create round-trip, and "expected the exact ResourceNotFoundException message AWS returns" on the update check).

## Steps to Reproduce
1. Replay imagebuilder.create-container-recipe-rejects-an-ecr-public-parent-without-a-platform-override: create an ECR repository, then CreateContainerRecipe with a public.ecr.aws parent image and no platformOverride — the emulator answers 200 instead of 400 InvalidParameterCombinationException.
2. Replay imagebuilder.create-distribution-configuration-get-roundtrip and imagebuilder.update-distribution-configuration-persists-new-region: create a distribution configuration, DeleteDistributionConfiguration, then GetDistributionConfiguration / UpdateDistributionConfiguration on the dead ARN and compare the ResourceNotFoundException message.
