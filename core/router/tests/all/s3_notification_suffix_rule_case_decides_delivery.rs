// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays beside the other
//! suites only because an empty module compiles to nothing and this fixer's tool set can write
//! a file but not remove one. The next change to touch this directory should delete it.
//!
//! The rule it used to carry — a key-name `suffix` rule is compared with an object's key BYTE
//! FOR BYTE, so a configuration whose rule value is spelled in upper case admits the upper-case
//! key and suppresses the lower-case one, and a key differing from the rule's value only in case
//! is published to nobody whichever of the two spells the lower case — now lives in the Amazon S3
//! crate, as `notification_suffix_rule_case_symmetry.rs`, with a row added for the rule's value
//! sitting inside the key rather than at its end. That crate already owns the harness for this
//! rule (Amazon S3, Lambda, IAM and the token service over one engine, the deployment package and
//! the converting handler), and the pipeline the rule is about reaches no service this test target
//! links that that crate's own suites do not mount, so the coverage is the same while the binary
//! that links every service is smaller.
