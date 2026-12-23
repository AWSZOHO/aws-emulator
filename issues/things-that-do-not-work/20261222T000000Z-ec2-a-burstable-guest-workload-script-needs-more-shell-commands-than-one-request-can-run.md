Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.cpucredit-unlimited-sustains-guest-throughput-on-surplus-credits
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.cpucredit-unlimited-sustains-guest-throughput-on-surplus-credits|_run_guest#23|AssertionError|assert inv["Status"] == "Success", (
Issue-Commit: 2986c932db5644b5e53751894a3faacc2d59c288

# ec2: a burstable guest's CPU-burn workload script needs more shell commands than the in-process guest shell can perform inside one Run Command request

> _Filed out of cause 5 of
> `issues/things-that-now-work/20261116T044838Z-ec2-5-net-new-causes-createdefaultsubnet-and-deleteipampool.md`,
> whose other four causes are closed. This one is NOT closed: it is recorded here on its own,
> with what was measured about it, so the bundle's closure does not claim it._

## Operation
SendCommand / GetCommandInvocation (AWS-RunShellScript, in an EC2 guest)

## Description
On a running `t3.micro`, the recorded check delivers a shell script that drives sustained CPU load
through the instance's credit balance into surplus, reads back how much work it got through in each
window, and compares the two figures. AWS answers `GetCommandInvocation` with Status `Success` and
the script's stdout. This emulator answers Status `Failed`, ResponseCode 127, with the shell's own
`sh: this program has spent the commands one program may run` on standard error: the run reaches the
bound on how many commands one delivered script may perform and is given up on.

What was measured while working the bundle this came from, so the next attempt does not repeat it:

* The script does not stop because its own loop never ends. The per-run command budget
  (`state::guest_commands::MAX_GUEST_RUN_COMMANDS`, 1 000 in the checkout) was raised in steps to
  300 000, 900 000 and 5 000 000, with the guest's clock made to move on while the guest works so
  that a loop written against a deadline it read off `date` ends at that deadline. At every one of
  those budgets the script still spends the budget, so the work it asks for is more than five
  million shell commands.
* The guest's shell is an in-process interpreter (`::service_common::posix_shell_session`,
  `ShellSession`) walked command by command, and the walk happens inside the `SendCommand` request
  that delivers the script (`service-com-amazonaws-ssm-amazonssm/src/ops/send_command.rs` performs
  the run and then stores what it came to). It performs on the order of ten thousand commands a
  second, where a real guest's shell performs a million arithmetic iterations a second — so a
  workload sized to saturate a real vCPU for tens of seconds cannot be interpreted inside a request
  however the budget is set. Raising the budget far enough only turns the refusal into a call that
  does not return.
* Raising the budget is also a resource question in its own right: a delivered script is
  caller-supplied text, and the budget is what bounds the work one request can make this process do.

So closing this needs a way to run a guest's CPU work that is not "interpret every command of it
inside the request": the work would have to be performed by something that can actually spend the
time (a real process or runtime the emulator does not have today), or the guest's shell would have
to answer such a loop from an accounting of the work rather than by performing it — which must not
become output nothing computed.

## Evidence
```
AssertionError: burning CPU past the credit balance and into surplus: the guest script was 'Failed'
('Failed'); rc=127 stdout='' stderr='sh: this program has spent the commands one program may run\n…'
```
Expected: `GetCommandInvocation` Status `Success` with the burn script's stdout, from which the
check parses the work done in each window (`w1`, `w2`) and the processor count.

## Steps to Reproduce
1. RunInstances a `t3.micro` into a public subnet with an instance profile carrying
   `AmazonSSMManagedInstanceCore`; wait until it is `running` and an SSM managed node.
2. SendCommand(DocumentName=`AWS-RunShellScript`) with a script that defines a burn function —
   sustained CPU load for a window, reporting how much work it got through — calls it for a window
   before the credit balance is spent and again in surplus, and echoes both figures on one line.
3. GetCommandInvocation: expect Status `Success` with that line; observe Status `Failed`,
   ResponseCode 127 and the shell's command-budget diagnostic on standard error.
