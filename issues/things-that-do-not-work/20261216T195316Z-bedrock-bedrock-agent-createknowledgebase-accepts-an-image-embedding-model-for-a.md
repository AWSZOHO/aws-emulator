Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__bedrock-agent.knowledge-base-refuses-an-image-embedding-model-rejected
Issue-Key: bedrock__bedrock-agent.knowledge-base-refuses-an-image-embedding-model-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected the request to be refused, but it was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# CreateKnowledgeBase accepts an image embedding model for a vector knowledge base

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKnowledgeBase

## Description
Cause 1 of 1: a VECTOR knowledge base is created with an embedding model it cannot use.

AWS: vectorKnowledgeBaseConfiguration.embeddingModelArn must name an embedding model the knowledge base supports. A model the Bedrock catalogue lists with outputModalities ['EMBEDDING'] but which knowledge bases do not support (e.g. the image embedding model amazon.titan-embed-image-v1) is refused with ValidationException whose message begins "The specified embedding model " and ends " is not supported." and names the refused model ARN in between (fixed text around the ARN taken from the request); the knowledge base is not created and does not appear in ListKnowledgeBases.
Emulator: the create is accepted - HTTP 200 with knowledgeBaseId, status CREATING and the image embedding model held in knowledgeBaseConfiguration.vectorKnowledgeBaseConfiguration.embeddingModelArn.
Why: a client validates its knowledge-base wiring against the emulator, then has the same CreateKnowledgeBase rejected by AWS; worse, it believes an unsupported embedding model is in use and plans ingestion around it.
Fix: CreateKnowledgeBase request validation (supported embedding models for vectorKnowledgeBaseConfiguration).
Traces: bedrock__bedrock-agent.knowledge-base-refuses-an-image-embedding-model-rejected

## Evidence
Expected ('ValidationException', message starting "The specified embedding model ", ending " is not supported." and containing the image model ARN). Got an accepted create: {'knowledgeBaseId': 'MHSN6FI944', 'knowledgeBaseConfiguration': {'type': 'VECTOR', 'vectorKnowledgeBaseConfiguration': {'embeddingModelArn': 'arn:aws:bedrock:us-west-2::foundation-model/amazon.titan-embed-image-v1'}}, 'status': 'CREATING', ...}. The control knowledge base using a text embedding model was created correctly.

## Steps to Reproduce
1. Create an S3 vector bucket and index, and an IAM role the knowledge base can assume.
2. CreateKnowledgeBase with knowledgeBaseConfiguration.type=VECTOR, storageConfiguration.type=S3_VECTORS, and vectorKnowledgeBaseConfiguration.embeddingModelArn = the catalogue ARN of amazon.titan-embed-image-v1.
3. AWS refuses with ValidationException "The specified embedding model <arn> is not supported."; the emulator returns a knowledge base in CREATING.
