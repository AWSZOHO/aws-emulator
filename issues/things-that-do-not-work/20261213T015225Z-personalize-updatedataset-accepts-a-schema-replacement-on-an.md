Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-users-dataset-schema-replacement
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-users-dataset-schema-replacement
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|UpdateDataset|4xx->2xx|$.__type
Issue-Key: personalize|UpdateDataset|4xx->2xx|$.message
Issue-Key: personalize|UpdateDataset|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 635b34d1115014e0caeb9e0593fd1e0105611ddd

# personalize UpdateDataset accepts a schema replacement on an INTERACTIONS dataset that AWS refuses

> _Note: this issue was identified against the code base at commit `635b34d1115014e0caeb9e0593fd1e0105611ddd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDataset

## Description
One cause. UpdateDataset applies a schema replacement to an INTERACTIONS dataset instead of refusing it.

AWS: UpdateDataset replaces a dataset's schema (Smithy: UpdateDataset, input datasetArn + schemaArn both required, doc "Update a dataset to replace its schema with a new or existing one"), but the INTERACTIONS dataset type does not support schema replacement, so the call is refused with the modeled InvalidInputException (Smithy: UpdateDataset errors InvalidInputException, errorKind client, httpError 400, doc "Provide a valid value for the field or parameter"). The recorded refusal is HTTP 400 with __type 'InvalidInputException' and message 'Failed to update dataset: <datasetArn>. Updates to INTERACTIONS dataset is not supported.' - the fixed text is 'Failed to update dataset: ' ... '. Updates to INTERACTIONS dataset is not supported.' and the only variable part is the datasetArn taken verbatim from the request (whose trailing type segment is INTERACTIONS); the dataset-type word in the sentence is the type of the dataset named by that ARN.
Emulator: answers HTTP 200 with a success body and no __type/message at all, i.e. it treats the INTERACTIONS dataset like any other and performs the replacement - the following DescribeDataset then reports the new schemaArn where the recording still reports the original one.
Why: a client gets the opposite answer to AWS on a guarded mutation. Code whose error path handles InvalidInputException (falling back to creating a new dataset group, or surfacing 'interactions schemas cannot be replaced' to a user) never runs, and the emulator's stored interactions dataset is left pointing at a schema AWS would never have let it adopt - so every later import/validation against that dataset diverges from production, silently.
Fix: UpdateDataset's input validation in the Personalize operation handler - before writing, reject a datasetArn whose dataset type is INTERACTIONS with InvalidInputException (400) and the message above, instead of falling through to the state write.
Traces: personalize-users-dataset-schema-replacement#task#13.

Related but not covering this: open issue 20261209T092121Z-personalize-delete-stop-and-update-mutations-never-reach.md covers the opposite failure on the SAME fixture - a legitimate UpdateDataset on the USERS dataset (task#12) that is accepted but never reaches the following DescribeDataset. This step is the refusal that is missing, which the replay does not mark as owned by that issue.

## Evidence
personalize-users-dataset-schema-replacement#task#13, UpdateDataset: expected status 400, got 200. $.__type expected 'InvalidInputException', got None (absent). $.message expected 'Failed to update dataset: arn:aws:personalize:us-west-2:000000000000:dataset/<datasetGroupName>/INTERACTIONS. Updates to INTERACTIONS dataset is not supported.', got None (absent). The account id, region and dataset-group name in that ARN are this recording's values filling the template; the requirement is the fixed sentence plus the request's datasetArn. The downstream read confirms the write landed: at task#14 DescribeDataset reports $.dataset.schemaArn as the replacement schema where the recording reports the original one (that read is covered by the open delete/stop/update issue).

## Steps to Reproduce
1. Replay trace set simparity-wire-aws-v1 and run fixture personalize-users-dataset-schema-replacement.
2. The fixture creates a dataset group with an INTERACTIONS dataset and two schemas, then at step task#13 calls UpdateDataset with the INTERACTIONS dataset's datasetArn and the second schema's schemaArn.
3. Observe HTTP 200 with a success body instead of HTTP 400 {__type: 'InvalidInputException', message: 'Failed to update dataset: <datasetArn>. Updates to INTERACTIONS dataset is not supported.'}; the subsequent DescribeDataset (task#14) shows the replacement schema was applied.
