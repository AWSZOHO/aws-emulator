Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codepipeline__lambda.runtime-sdk-lists-own-stack-and-pipelines-with-execution-role
Issue-Key: cloudformation__codepipeline__lambda.runtime-sdk-lists-own-stack-and-pipelines-with-execution-role|run#21|AssertionError|assert "FunctionError" not in resp, f"the handler failed: {raw[:400]!r}"
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# cloudformation__codepipeline__lambda: the Node.js Lambda runtime's bundled @aws-sdk/client-codepipeline exports no CodePipelineClient, so every handler importing it dies with Runtime.UserCodeSyntaxError

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1 — the AWS SDK for JavaScript v3 preinstalled in the emulator's Node.js Lambda runtime does not export the documented CodePipelineClient from @aws-sdk/client-codepipeline.
AWS: recorded behavior only (no Smithy member governs a runtime's bundled SDK). On the managed nodejs runtimes @aws-sdk/client-codepipeline is preinstalled under /var/runtime/node_modules and exports CodePipelineClient (and the command classes) as named ESM exports, so a handler doing `import { CodePipelineClient, ListPipelinesCommand } from "@aws-sdk/client-codepipeline"` loads and runs; the invocation returns the handler's own payload.
Emulator: the module resolves but has no such export, so the function never runs. Invoke returns the runtime's init error payload: {"errorMessage":"SyntaxError: Could not find export 'CodePipelineClient' in module 'file:///var/runtime/node_modules/@aws-sdk/client-codepipeline'","errorType":"Runtime.UserCodeSyntaxError","trace":[...]}.
Why: any function that calls CodePipeline from inside the emulator — the normal way a deployed stack's runtime inspects its own stack and pipelines — fails at module load with a syntax error that blames the user's code, even though the code is correct for the managed runtime. The whole class of in-function AWS SDK calls against codepipeline is unusable.
Fix: the Node.js Lambda runtime image's bundled @aws-sdk/client-codepipeline package (its export surface must match the published client).
Traces: cloudformation__codepipeline__lambda.runtime-sdk-lists-own-stack-and-pipelines-with-execution-role

## Evidence
AssertionError: the handler failed: b'{"errorMessage":"SyntaxError: Could not find export \'CodePipelineClient\' in module \'file:///var/runtime/node_modules/@aws-sdk/client-codepipeline\'","errorType":"Runtime.UserCodeSyntaxError","trace":["Runtime.UserCodeSyntaxError: SyntaxError: Could not find export \'CodePipelineClient\' in module \'file:///var/runtime/node_modules/@aws-sdk/client-codepipeline\'"]}' — AWS returns the handler's own payload (its listing of the stack and the account's pipelines).

## Steps to Reproduce
1. Deploy a stack with a nodejs Lambda function whose handler imports { CodePipelineClient } from '@aws-sdk/client-codepipeline' (no bundled dependency; relying on the runtime's preinstalled SDK).
2. Invoke the function with the stack's execution role.
3. The response is Runtime.UserCodeSyntaxError naming the missing export instead of the handler's result.
