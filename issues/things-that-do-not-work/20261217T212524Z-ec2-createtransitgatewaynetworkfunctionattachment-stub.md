Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.transit-gateway-network-function-attachment-created-by-zone-id-reads-back-zone-and-service
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateTransitGatewayNetworkFunctionAttachment|NotImplemented
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# Implement ec2 CreateTransitGatewayNetworkFunctionAttachment: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTransitGatewayNetworkFunctionAttachment

## Description
`CreateTransitGatewayNetworkFunctionAttachment` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_transit_gateway_network_function_attachment.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateTransitGatewayNetworkFunctionAttachment` call, so each one unblocks only when `CreateTransitGatewayNetworkFunctionAttachment` works: `ec2.transit-gateway-network-function-attachment-created-by-zone-id-reads-back-zone-and-service`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_transit_gateway_network_function_attachment.rs`. Replaying the corpus, the emulator refused the `CreateTransitGatewayNetworkFunctionAttachment` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateTransitGatewayNetworkFunctionAttachment operation: operation CreateTransitGatewayNetworkFunctionAttachment is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the ec2 emulator
Call CreateTransitGatewayNetworkFunctionAttachment and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
