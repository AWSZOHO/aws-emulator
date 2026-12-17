Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__gamelift.game-server-group-builds-auto-scaling-group-from-launch-template
Issue-Key: gamelift|CreateGameServerGroup|NotImplemented
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.gamelift#GameLift
Issue-Commit: 117e00ef60053f4fa3f50682cce2ac0fb2f6027f

# Implement gamelift CreateGameServerGroup: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `117e00ef60053f4fa3f50682cce2ac0fb2f6027f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGameServerGroup

## Description
`CreateGameServerGroup` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-gamelift-gamelift/src/ops/create_game_server_group.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateGameServerGroup` call, so each one unblocks only when `CreateGameServerGroup` works: `autoscaling__ec2__gamelift.game-server-group-builds-auto-scaling-group-from-launch-template`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-gamelift-gamelift/src/ops/create_game_server_group.rs`. Replaying the corpus, the emulator refused the `CreateGameServerGroup` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateGameServerGroup operation: operation CreateGameServerGroup is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the gamelift emulator
Call CreateGameServerGroup and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
