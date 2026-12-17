Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.inline-zipfile-package-without-cfn-response-is-the-index-file-its-code-sha256-and-size-describe cloudformation__lambda.inline-zipfile-python-from-cfnresponse-import-is-not-packaged-and-fails-to-import-rejected cloudformation__lambda.inline-zipfile-node-require-cfn-response-packages-the-module-at-the-root-and-in-node-modules cloudformation__lambda.deploy-custom-resource-getatt-id-without-response-data-id-rejected cloudformation__lambda.deploy-lambda-function-name-conflict-rejected-by-validation-unless-disabled
Issue-Key: cloudformation__lambda.inline-zipfile-package-without-cfn-response-is-the-index-file-its-code-sha256-and-size-describe|_check_package#6|AssertionError|assert archive.namelist() == [index], (
Issue-Key: cloudformation__lambda.inline-zipfile-python-from-cfnresponse-import-is-not-packaged-and-fails-to-import-rejected|run#6|AssertionError|assert names == ["index.py"], f"the package of {name} holds {names!r}, expected ['index.py']"
Issue-Key: cloudformation__lambda.inline-zipfile-node-require-cfn-response-packages-the-module-at-the-root-and-in-node-modules|run#10|AssertionError|assert names == want_names, f"the package holds {names!r}, expected {want_names!r}"
Issue-Key: cloudformation__lambda.deploy-custom-resource-getatt-id-without-response-data-id-rejected|run#23|AssertionError|assert bad["StackStatus"] == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__lambda.deploy-lambda-function-name-conflict-rejected-by-validation-unless-disabled|run#28|AssertionError|assert _ALREADY_EXISTS.search(failed), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudformation__lambda: 3 causes — inline ZipFile packaging bundles/omits the cfn-response module wrongly, and a custom resource with no Data.Id completes instead of rolling back

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three net-new root causes in CloudFormation's AWS::Lambda::Function inline-code path and its custom-resource handling.

Cause 1 of 3: a Python inline ZipFile package always gets cfnresponse.py added, even when the code never imports it.
AWS: recorded behavior only. CloudFormation bundles the cfnresponse module into an inline (Code.ZipFile) Python function ONLY when the source actually imports it; a function that does not import it is packaged as the single index.py, and that package is what CodeSha256/CodeSize describe. A source that does `from cfnresponse import send` is not given the module at all and fails at import time with Runtime.ImportModuleError.
Emulator: the package of every inline Python function holds ['index.py', 'cfnresponse.py'] — the check read exactly that where ['index.py'] was required, so CodeSha256 and CodeSize describe a package AWS never built, and the `from cfnresponse import ...` function imports successfully instead of being rejected.
Why: a client that computes or compares CodeSha256/CodeSize of a deployed inline function, or that relies on the documented import failure, sees a different artifact than AWS produces.
Fix: the AWS::Lambda::Function resource handler's inline-code packaging step (decide per-source whether to add the module, do not add it unconditionally).
Traces: cloudformation__lambda.inline-zipfile-package-without-cfn-response-is-the-index-file-its-code-sha256-and-size-describe; cloudformation__lambda.inline-zipfile-python-from-cfnresponse-import-is-not-packaged-and-fails-to-import-rejected

Cause 2 of 3: a Node.js inline ZipFile that requires cfn-response is never given the module.
AWS: recorded behavior only. For an inline Node.js function whose source requires cfn-response, CloudFormation packages the module twice — at the package root as cfn-response.js and under node_modules/cfn-response.js — so the package holds ['cfn-response.js', 'index.js', 'node_modules/cfn-response.js'].
Emulator: the package holds only ['index.js'].
Why: the deployed function cannot resolve `require('cfn-response')` and every custom resource written in the documented inline Node.js style fails at runtime.
Fix: the same inline-code packaging step, Node.js branch.
Traces: cloudformation__lambda.inline-zipfile-node-require-cfn-response-packages-the-module-at-the-root-and-in-node-modules

Cause 3 of 3: a custom resource whose provider answers SUCCESS without Data.Id is accepted, so a Fn::GetAtt of Id resolves and the stack completes.
AWS: recorded behavior only. A Fn::GetAtt naming a key absent from the provider's Data fails the resource, and the create attempt ends ROLLBACK_COMPLETE.
Emulator: the stack whose provider returned no Data.Id ended 'CREATE_COMPLETE'.
Why: a template with a typo'd or missing custom-resource attribute deploys green against the emulator and fails only on real AWS.
Fix: the custom-resource attribute resolution in the CloudFormation stack engine (GetAtt against the provider response Data), and the failure/rollback path it must drive.
Traces: cloudformation__lambda.deploy-custom-resource-getatt-id-without-response-data-id-rejected

Also note the neighbouring open issue 20261127T225047Z-cloudformation-lambda-9-net-new-causes-resource-schema.md — it owns other checks in this service and does not carry any of the three causes above.

## Evidence
Cause 1 — AssertionError: the package of sim2real-xsvc-cfnpkg-py-<id> holds ['index.py', 'cfnresponse.py'], expected ['index.py'] (same for the `from cfnresponse import` twin).
Cause 2 — AssertionError: the package holds ['index.js'], expected ['cfn-response.js', 'index.js', 'node_modules/cfn-response.js'].
Cause 3 — AssertionError: stack whose provider returned no Data.Id ended 'CREATE_COMPLETE', expected ROLLBACK_COMPLETE.

## Steps to Reproduce
1. CreateStack with an AWS::Lambda::Function whose Code.ZipFile is a Python source that does NOT import cfnresponse; GetFunction and list the package entries — AWS: ['index.py'].
2. Same with a Python source doing `from cfnresponse import send`; invoke it — AWS: Runtime.ImportModuleError.
3. Same with a Node.js source doing `require('cfn-response')`; list the package entries — AWS: cfn-response.js at the root and under node_modules/.
4. CreateStack with a Custom:: resource whose provider sends SUCCESS with no Data.Id and an Output using Fn::GetAtt [Res, Id]; wait for the stack to settle — AWS: ROLLBACK_COMPLETE.
