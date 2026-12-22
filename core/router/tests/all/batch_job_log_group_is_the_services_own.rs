// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the job-log-group provisioning rule that the
//! OWNING crate drives over more rows.
//!
//! What it held — the log group a container job's output is delivered into being provisioned by
//! the SERVICE that holds it for its own workloads (`AttemptContainerDetail$logStreamName`:
//! "the log group for Batch jobs is `/aws/batch/job`") before any container is launched, so the
//! job's task execution role never needs the group-creating permission for it; a group the
//! job's own `logConfiguration` has the driver create (`awslogs-create-group`) being the
//! driver's creation, made as that execution role, so a role that may not create it fails the
//! job to start; and the delivery itself being made as that role either way, so a role allowed
//! no CloudWatch Logs action fails the job whoever created the group — is driven by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/default_job_log_group_is_the_services.rs`
//! over the same four stores (Amazon ECS holds the task, Amazon EC2 the network it is placed in,
//! CloudWatch Logs the group and the stream, IAM the documents in force on the role — its
//! fixture mounts them all beside Batch) and over MORE rows: what the execution role is granted
//! (the policy AWS publishes for a task execution role, exactly the two stream actions, a
//! document that explicitly DENIES the group creation, and one that allows it) crossed with how
//! the container's configuration names the group (naming none, naming Batch's own group, naming
//! it and asking the driver to create it too), plus the CONTRAST row naming a group of the
//! caller's that nobody created. Each row there is asserted to run as a task Amazon ECS answers
//! for, so the permissions it grants are the ones the agent's own delivery was decided against.
//! So nothing this file asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A suite driving a rule the crate which OWNS it already drives, over the same
//! services and with more rows, is where that reach is bought without losing coverage, as the
//! sibling husks of this directory were bought. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
