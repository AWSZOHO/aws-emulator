// SPDX-License-Identifier: CC0-1.0

//! The managed launch hook now lives in `managed_hooks`, the module that keeps BOTH
//! managed hooks CodeDeploy installs on an Auto Scaling group: the launch hook every
//! wired deployment group installs, and the termination hook a group may ask for. The
//! module was renamed when the second hook joined the first, so this file holds no
//! code and nothing declares it.
