// SPDX-License-Identifier: CC0-1.0

//! WHERE the delivery harness of this test target lives: `recorded_report_delivery`.
//!
//! That suite publishes the emulator a delivery suite drives (this service and Amazon S3 over
//! one shared engine, with the emulator's clock stopped), the table of destinations the rows
//! of a delivery suite span, and the delivery grant a destination carries — all `pub(crate)`,
//! so a suite about delivery consumes them (`use super::recorded_report_delivery::{…}`) rather
//! than standing a second emulator up for itself. This module holds no harness of its own, so
//! there is only ever the one.
