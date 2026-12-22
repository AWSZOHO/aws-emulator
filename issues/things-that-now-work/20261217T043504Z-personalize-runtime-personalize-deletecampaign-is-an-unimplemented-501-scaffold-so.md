Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize-runtime.get-personalized-ranking-round-trip personalize-runtime.recommendations-recipe-type-mismatch-rejected
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb

# personalize DeleteCampaign is an unimplemented 501 scaffold, so a campaign can never be torn down and the GetPersonalizedRanking round trip is killed in its teardown

> _Note: this issue was identified against the code base at commit `31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCampaign

## Description
Cause 1 of 1: DeleteCampaign answers HTTP 501 NotImplemented, so a campaign that was created over the wire can never be removed, and every caller that deletes a campaign (then waits for it to disappear, then deletes the solution behind it) is stuck. Failing check: personalize-runtime.get-personalized-ranking-round-trip (the check builds a full aws-personalized-ranking pipeline, calls GetPersonalizedRanking, then tears the pipeline down; its process is killed at the 60 s budget).

AWS: DeleteCampaign "Removes a campaign by deleting the solution deployment. The solution that the campaign is based on is not deleted and can be redeployed when needed. A deleted campaign can no longer be specified in a GetRecommendations request" (Smithy com.amazonaws.personalize#DeleteCampaign documentation). It takes one member, campaignArn (target Arn, @required, @length 0..256, @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$), is @idempotent, and returns an EMPTY output (output shape Unit) with HTTP 200. Its only modeled failures are InvalidInputException (HTTP 400), ResourceInUseException (HTTP 409) and ResourceNotFoundException (HTTP 404, documented "Could not find the specified resource"). After an accepted DeleteCampaign, DescribeCampaign for the same ARN is refused as ResourceNotFoundException — the fixed text of that refusal with the campaign ARN taken from the request. AWS never answers 501 for this operation, and nothing in the model admits a NotImplemented envelope.

Emulator: the handler is still the generated scaffold. services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs carries the '//! SCAFFOLDED, NOT IMPLEMENTED' marker at line 4 and its handle body ends in Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign")) at line 172, i.e. HTTP 501 NotImplemented for every well-formed request. Nothing is removed from the campaign map, so DescribeCampaign keeps answering 200 with the campaign ACTIVE forever, and DeleteSolution — which by its own documentation "refuses while a campaign still deploys one of those versions" (services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_solution.rs lines 3-6) — can then never succeed either, so the solution, its versions and ultimately the dataset group are equally unremovable. In the failing check this is what consumes the whole budget: the teardown retries DeleteCampaign three times sleeping 20 s between attempts (3 x 20 s = exactly the 60 s budget) and would then poll DescribeCampaign for an absent-resource error for a further 900 s; the process is killed before it ever returns.

NOT a regression of the already-fixed issue 20261110T163937Z-personalize-runtime-personalize-provisioning-never-reaches-an-active-campaign-inside.md, which carried this same check id: that fix landed (state.rs now has CREATE_SPAN = Duration::ZERO and creation_status derives ACTIVE at the create instant), so every provisioning poll loop now exits on its first iteration and the pipeline reaches an ACTIVE campaign in seconds. The remaining 60 s is spent in the teardown on this 501. No open or fixed issue names DeleteCampaign.

Why: a client cannot release a Personalize deployment. The documented lifecycle (create a campaign, serve inference, delete the campaign, redeploy the solution later) dead-ends: the campaign ARN and name stay occupied, a re-create of the same name collides on an ARN that is already present, the solution underneath stays undeletable, and any provisioning test or application that cleans up after itself hangs on its delete-then-wait loop instead of being told anything. A caller handling only the modeled 400/404/409 refusals sees an unmodeled 501 envelope its SDK surfaces as an unknown error.

Fix: the DeleteCampaign handler, services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs — resolve campaignArn against the campaign map in the Personalize state store, remove the record (and the entry CreateCampaign registered in the Personalize Runtime inference registry, so GetRecommendations/GetPersonalizedRanking/GetActionRecommendations stop serving it), answer 200 with the empty output, refuse an ARN that names no campaign with ResourceNotFoundException (404) and a campaign whose own create/update is still outstanding with ResourceInUseException (409); then delete the SCAFFOLDED marker line.

Traces: personalize-runtime.get-personalized-ranking-round-trip. The suite also reported a second personalize-runtime failure (2 of 14 failed) whose detail the report did not print; the companion end-to-end check that builds a campaign the same way is the likely second instance of this same teardown path, but it is not listed here because its id was not shown.

## Evidence
Suite report: personalize-runtime 12/14 (86%), 2 failed. [mismatch] personalize-runtime.get-personalized-ranking-round-trip — "the check timed out: its process outlived its 60s budget and was killed", with no botocore error reported. The check provisions schema -> dataset group -> dataset -> dataset import job -> solution -> solution version -> campaign (every poll now exits on its first iteration, since the create-status clock is zero), calls GetPersonalizedRanking, and then runs its registered cleanups, the first of which is:
    _delete_and_wait_gone(describe_fn=personalize.describe_campaign(campaignArn=<arn>), delete_fn=personalize.delete_campaign(campaignArn=<arn>), timeout_s=900, interval_s=15->20)
  for _ in range(3): try delete_fn() ... except Exception: time.sleep(20)
Expected: DeleteCampaign -> HTTP 200 with an empty body, then DescribeCampaign -> HTTP 404 ResourceNotFoundException whose message is the fixed absent-campaign text with the campaign ARN from the request, so the loop breaks on its first attempt and returns at once.
Actual: DeleteCampaign -> HTTP 501 NotImplemented (unmodeled; the operation models only 400 InvalidInputException / 409 ResourceInUseException / 404 ResourceNotFoundException), so all three attempts raise and the loop sleeps 3 x 20 s = 60 s, exhausting the check budget; DescribeCampaign would keep answering 200 with the campaign still ACTIVE for the remaining 900 s cap, and the subsequent DeleteSolution is refused because a campaign still deploys the version.
Source state: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs line 4 '//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented and asserts NOTHING about DeleteCampaign's real behaviour'; line 172 'Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign"))'. By contrast delete_dataset.rs, delete_dataset_group.rs, delete_schema.rs and delete_solution.rs carry no scaffold marker. The campaign ARN, the 20 s interval and the 900 s cap above are values of one run, not part of the requirement; the requirement is that an accepted DeleteCampaign answers 200/empty and that the following DescribeCampaign is refused as ResourceNotFoundException.

## Steps to Reproduce
1. Boot the emulator.
2. personalize.CreateSchema(name=<n>, schema=<Interactions avro schema>) -> 200; personalize.CreateDatasetGroup(name=<n>) -> 200; poll DescribeDatasetGroup until ACTIVE (first poll).
3. personalize.CreateDataset(datasetType="Interactions", schemaArn=<arn>, datasetGroupArn=<arn>) -> 200; put an interactions CSV in an S3 bucket and personalize.CreateDatasetImportJob(dataSource={"dataLocation": "s3://<bucket>/interactions.csv"}, roleArn=<role>) -> 200; poll DescribeDatasetImportJob until ACTIVE.
4. personalize.CreateSolution(recipeArn="arn:aws:personalize:::recipe/aws-personalized-ranking", datasetGroupArn=<arn>) -> 200; personalize.CreateSolutionVersion(solutionArn=<arn>) -> 200; poll DescribeSolutionVersion until ACTIVE.
5. personalize.CreateCampaign(name=<n>, solutionVersionArn=<arn>) -> 200; poll DescribeCampaign until ACTIVE.
6. personalize.DeleteCampaign(campaignArn=<the campaign ARN from step 5>). Observed: HTTP 501 NotImplemented. Expected: HTTP 200 with an empty body.
7. personalize.DescribeCampaign(campaignArn=<same ARN>). Observed: HTTP 200, campaign still present with status ACTIVE. Expected: HTTP 404 ResourceNotFoundException naming that campaign ARN.
8. personalize.DeleteSolution(solutionArn=<arn from step 4>). Observed: refused because a campaign still deploys one of its versions — a refusal no client can ever clear, since step 6 cannot succeed.
9. Replay personalize-runtime.get-personalized-ranking-round-trip: the provisioning and the GetPersonalizedRanking call complete, then the teardown's three DeleteCampaign attempts sleep 20 s apiece and the check process is killed at its 60 s budget.
