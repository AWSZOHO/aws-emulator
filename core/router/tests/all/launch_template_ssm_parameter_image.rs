// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove a launch template's `resolve:ssm:` `ImageId` over two services on one engine —
//! Amazon EC2, which stores the reference verbatim and resolves it on the launch path, and
//! Systems Manager, which owns the parameter it names and the version its selector selects: every
//! documented form of the reference stored as submitted and launched from the AMI its selected
//! version holds, and a reference Parameter Store produces no value for refused
//! `SsmInvalidParameter` by the writer and again at every later launch.
//!
//! It now lives in the crate that OWNS the launch template and the launch, at
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/launch_template_ssm_parameter_image.rs`,
//! where that crate's `tests/all/main.rs` picks it up with nothing to declare. Its rows, its rule
//! and its assertions moved with it unchanged; Systems Manager is mounted on the one engine there
//! as a `[dev-dependencies]` peer, the way that crate's suites already mount AWS KMS, ACM, Amazon
//! S3, CloudWatch Logs, Amazon Data Firehose, EventBridge, Amazon SQS, Resource Groups and AWS
//! Organizations beside it, and the ec2Query request writer and XML readers it needs are that
//! crate's own `ec2_query` test support rather than a second copy of this crate's.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory at once, and the x86-64
//! release refuses to link a binary whose compiled code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that needs no started
//! binary, and whose services a service crate can mount itself, is what moves out of this target
//! first. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a file should delete it.
