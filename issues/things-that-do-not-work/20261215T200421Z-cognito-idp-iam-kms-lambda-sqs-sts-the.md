Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__iam__kms__lambda__sqs__sts.deep-cognito-idp-1-real-code-forgot-password-policy-refusal-keeps-code-and-sessions
Issue-Key: cognito-idp__iam__kms__lambda__sqs__sts.deep-cognito-idp-1-real-code-forgot-password-policy-refusal-keeps-code-and-sessions|next_code#6|AssertionError|assert m.get("ok") is True, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# cognito-idp__iam__kms__lambda__sqs__sts: the CustomEmailSender_SignUp request.code cannot be decrypted by an Encryption SDK reader, so the forgot-password policy-refusal flow never obtains a real reset code

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
Cause 1 of 1: the code Cognito encrypts into the CustomEmailSender trigger payload is not readable by an AWS Encryption SDK reader.
AWS: Smithy model LambdaConfigType.KMSKeyID — "The ARN of an KMS key. Amazon Cognito uses the key to encrypt codes and temporary passwords sent to" the custom-sender triggers; CustomEmailSender targets CustomEmailLambdaVersionConfigType (required LambdaVersion=V1_0, LambdaArn). Beyond that the contract is recorded behavior only: AWS sets request.code to a base64 AWS Encryption SDK message whose data key is wrapped by the pool's KMSKeyID, and a trigger that reads it with the Encryption SDK (parse header, kms:Decrypt the aws-kms EDK under the header encryption context, derive the message key, authenticate the header, AES-GCM-decrypt the body frames) recovers the plaintext code.
Emulator: the trigger is invoked and receives a request.code, but the Encryption SDK reader cannot decrypt it — the trigger forwards ok=false and the check fails with "AssertionError: the CustomEmailSender trigger could not decrypt request.code: 'Error'" at the very first code the flow needs (the CustomEmailSender_SignUp code). No code is ever recovered, so the whole scenario — a reset code refused by password policy without being spent, then accepted, with pre-reset access and refresh tokens still valid — is never exercised.
Why: an application that implements the documented custom-sender contract gets an undecryptable blob instead of the verification code, so it cannot confirm sign-up, cannot complete ForgotPassword/ConfirmForgotPassword, and cannot deliver any code to its users, even though SignUp and ForgotPassword themselves answer 200.
Fix: the user-pool code-delivery component that builds the Encryption SDK message placed in the custom-sender trigger's request.code (the Cognito IdP trigger invoker's request.code encryption/serializer). The same defect in the sibling service cognito-idp__kms__lambda__sqs localises the failure to the ESDK body frame (the header and key derivation authenticate; the body frame's GCM authentication fails).
Traces: cognito-idp__iam__kms__lambda__sqs__sts.deep-cognito-idp-1-real-code-forgot-password-policy-refusal-keeps-code-and-sessions.

## Evidence
Expected: inbox.next_code(username, "CustomEmailSender_SignUp") returns ok=true with the decrypted 6-digit sign-up code, the message having been encrypted under the pool's LambdaConfig.KMSKeyID.
Actual: the trigger reports ok=false — AssertionError: the CustomEmailSender trigger could not decrypt request.code: 'Error' (check line 45 -> next_code line 278, `assert m.get("ok") is True`). The flow aborts at the first code, before ForgotPassword is ever reached, so the InvalidPasswordException refusal ("Password does not conform to policy: Password not long enough") and the subsequent accepted reset are never verified.

## Steps to Reproduce
1. Create a KMS key, an SQS queue, and an execution role allowing lambda.amazonaws.com to assume it with kms:Decrypt and sqs:SendMessage.
2. lambda.CreateFunction with a Node.js (ESM) handler that reads event.request.code, parses it as an AWS Encryption SDK message, decrypts the aws-kms encrypted data key via kms.Decrypt with the header's encryption context, derives the message key, authenticates the header, AES-GCM-decrypts the body frames, and forwards {ok, code|errorName} to the queue.
3. cognito-idp.CreateUserPool with LambdaConfig={CustomEmailSender:{LambdaVersion:"V1_0", LambdaArn:<fn arn>}, KMSKeyID:<key arn>}; lambda.AddPermission for principal cognito-idp.amazonaws.com with SourceArn=<pool arn>; CreateUserPoolClient.
4. SignUp a user with an email attribute and read the forwarded message: the trigger reports it could not decrypt request.code instead of returning the 6-digit code.
