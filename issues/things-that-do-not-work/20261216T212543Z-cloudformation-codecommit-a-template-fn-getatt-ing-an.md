Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codecommit.deploy-codecommit-repository-get-att-unknown-clone-url-attribute-rejected cloudformation__codecommit.deploy-codecommit-repository-template-clone-url-http-ignored cloudformation__codecommit.deploy-codecommit-repository-template-repository-id-ignored
Issue-Key: cloudformation__codecommit.deploy-codecommit-repository-get-att-unknown-clone-url-attribute-rejected|run#19|AssertionError|assert status == "ROLLBACK_COMPLETE", f"unknown-attribute stack ended {status!r}: {rows!r}"
Issue-Key: cloudformation__codecommit.deploy-codecommit-repository-template-clone-url-http-ignored|run#11|AssertionError|assert out["SourceRef"] != name, "Ref returned the repository name, not its id"
Issue-Key: cloudformation__codecommit.deploy-codecommit-repository-template-repository-id-ignored|run#11|AssertionError|assert (out["RefId"], out["AttId"]) == (listed[0], listed[0]) and len(listed) == 1, (
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# cloudformation__codecommit: a template Fn::GetAtt-ing an attribute AWS::CodeCommit::Repository does not have reaches CREATE_COMPLETE, and Ref still resolves to the repository name instead of its id (2 causes)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
TWO net-new root causes in the CloudFormation provider for AWS::CodeCommit::Repository. A fixer must close BOTH before submitting.

=== Cause 1 of 2: Fn::GetAtt of an attribute the resource type does not declare is accepted and the stack succeeds ===
AWS: recorded behavior only (CloudFormation return values are not in a Smithy model). AWS::CodeCommit::Repository exposes exactly Arn, CloneUrlHttp, CloneUrlSsh, Name (and Id on newer provider versions); CloneUrlHttps is not one of them. A stack whose Outputs Fn::GetAtt the non-existent attribute does not deploy: the recording shows the stack settling ROLLBACK_COMPLETE, the Repository logical id passing through CREATE_COMPLETE then DELETE_COMPLETE, and GetRepository for that repository name afterwards answering RepositoryDoesNotExistException with the message '<repositoryName> for <accountId>' (fixed form: the name from the template, a space, 'for', the account id).
Emulator: the identical template settles CREATE_COMPLETE — observed rows [('Repository','CREATE_COMPLETE'), ('<stack>','CREATE_COMPLETE')] — so the unknown attribute is resolved (or silently ignored) and the repository is left behind instead of being rolled back and deleted.
Why: a typo in a GetAtt attribute name is the canonical template bug CloudFormation is expected to catch. A client gets a 'healthy' stack whose output is meaningless, and the whole negative deploy path (ROLLBACK_COMPLETE, the resource's DELETE_COMPLETE event, the repository ceasing to exist) is unobservable, so templates that must fail validation deploy instead.
Fix: attribute resolution for AWS::CodeCommit::Repository in the cloudformation service's resource-handler/intrinsic-function layer — an Fn::GetAtt naming an attribute the type does not declare must fail the stack operation (resource CREATE_FAILED -> rollback), not resolve to a value.
Traces: cloudformation__codecommit.deploy-codecommit-repository-get-att-unknown-clone-url-attribute-rejected.

=== Cause 2 of 2: {"Ref": "<repository>"} resolves to the repository NAME, so no template can obtain the repository id ===
AWS: recorded behavior only. Ref of an AWS::CodeCommit::Repository resolves to the repository's id — the uuid-shaped value codecommit reports as repositoryMetadata.repositoryId (Smithy com.amazonaws.codecommit: GetRepository -> RepositoryMetadata.repositoryId) and that ListRepositories/BatchGetRepositories pair with the name — while the name is reachable only through Fn::GetAtt <Repo>.Name. A RepositoryId supplied in the template is read-only and ignored: Ref and the id attribute both return the id CodeCommit minted, never the template's value.
Emulator: Ref returns the repository name. In the clone-url check the assertion 'Ref returned the repository name, not its id' fired; in the repository-id check Ref and the id GetAtt both came back as the repository name while ListRepositories reported a distinct uuid-shaped id for the same repository. The particular id of a run is not the requirement — that Ref equals the id the codecommit state holds, and differs from the name, is.
Why: a template that hands Ref downstream (an export, a parameter, a tag, an output a deploy script consumes) passes a name where AWS passes an id, so the consumer looks the repository up by the wrong key and never matches; and because Ref and GetAtt Name are now the same string, the id is unobtainable from CloudFormation at all.
Fix: the Ref / physical-identifier resolution of the AWS::CodeCommit::Repository provider in the cloudformation service's resource-handler layer — return the repository id from the codecommit repository record, reserving the name for the Name attribute.
Traces: cloudformation__codecommit.deploy-codecommit-repository-template-clone-url-http-ignored, cloudformation__codecommit.deploy-codecommit-repository-template-repository-id-ignored.

Relation to open issues: 20261109T165809Z-cloudformation-codecommit-3-net-new-causes-aws-codecommit.md describes the same Ref-vs-id fault as its Cause 1, but it carries only the replay keys of deploy-codecommit-repository-identity-and-deletion and deploy-codecommit-repository-invalid-kms-key-rejected; the two checks named under Cause 2 here are not covered by it and were reported as un-owned failures by this replay, and Cause 1 above is not described anywhere in it. If that issue's Cause 1 is fixed first, re-replaying the two check ids here is all that is needed to close Cause 2.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed, bootstrap_signal false; cloudformation__codecommit 1/6).

- Cause 1 — check cloudformation__codecommit.deploy-codecommit-repository-get-att-unknown-clone-url-attribute-rejected (mismatch): AssertionError "unknown-attribute stack ended 'CREATE_COMPLETE': [('Repository', 'CREATE_COMPLETE'), ('sim2real-ccurlbadstack-<suffix>', 'CREATE_COMPLETE')]". The check asserts status == 'ROLLBACK_COMPLETE', then that the Repository rows are [('Repository','CREATE_COMPLETE'), ('Repository','DELETE_COMPLETE')] and that GetRepository answers ('RepositoryDoesNotExistException', '<repo> for <account>'). The positive control in the same check (GetAtt CloneUrlHttp on a valid attribute) passed.
- Cause 2 — check cloudformation__codecommit.deploy-codecommit-repository-template-clone-url-http-ignored (mismatch): AssertionError 'Ref returned the repository name, not its id' at `assert out["SourceRef"] != name`.
- Cause 2 — check cloudformation__codecommit.deploy-codecommit-repository-template-repository-id-ignored (mismatch): AssertionError "Ref 'sim2real-ccrid-<suffix>' and GetAtt 'sim2real-ccrid-<suffix>' vs listed ids ['<uuid>']" at `assert (out["RefId"], out["AttId"]) == (listed[0], listed[0])`, where listed[0] is the uuid-shaped repositoryId ListRepositories reports for that name.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1: CreateStack with a template declaring one AWS::CodeCommit::Repository (RepositoryName=R) and an Output {"Fn::GetAtt": "Repo.CloneUrlHttps"} (an attribute the type does not declare). Wait for a terminal status. Expect ROLLBACK_COMPLETE, Repository events CREATE_COMPLETE then DELETE_COMPLETE, and codecommit.get_repository(repositoryName=R) answering RepositoryDoesNotExistException '<R> for <account>'. Observe CREATE_COMPLETE and a live repository.
3. Cause 2: CreateStack with a template declaring one AWS::CodeCommit::Repository and Outputs for {"Ref": "Repo"} and the repository-id attribute. Compare both with codecommit.list_repositories()/get_repository repositoryId for that name. Expect both outputs to equal the uuid-shaped repositoryId; observe both equal the repository name.
4. Re-replay the three check ids in trace_ids; all three must pass.
