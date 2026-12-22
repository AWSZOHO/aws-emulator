// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove the plain Elastic Beanstalk application lifecycle — an environment-less
//! application deleted and gone, a single-instance environment in a caller-supplied
//! VPC launched and settled in `Ready`, the unforced `DeleteApplication` refused
//! `400` `InvalidParameterValue` with `Unable to delete application <ApplicationName>
//! because it has a version that is deployed to a running environment.` while
//! destroying nothing, and the forced one served — over a router this test process
//! assembled from three services.
//!
//! That rule now lives in the Elastic Beanstalk crate's own target, as
//! `tests/all/application_lifecycle_guard.rs`, which mounts Amazon EC2, Amazon EC2
//! Auto Scaling and IAM beside Elastic Beanstalk on the one engine — every one of
//! them already a dependency of that crate — and creates the VPC, the public subnet,
//! the internet gateway, the instance profile and the service role through those
//! services' own calls, so the launch still resolves each owning service's own
//! record. It carries the request forms a client sends (both describe filters, the
//! instance profile carrying a role of another name) that this suite did not.
//!
//! The file is left without items because this crate's one integration-test target
//! links every service crate, and its compiled code has to stay inside the link
//! budget: a suite whose services are all dependencies of one service crate costs
//! nothing there and is paid for here.
