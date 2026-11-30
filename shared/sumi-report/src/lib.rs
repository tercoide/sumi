//! The suite's log and error reports, as the Gambas programs have them (`AppLog` and `ErrorReport`, from GambasCAD).
//!
//! - [`log`]: one file per day in the program's `logs` folder (the last [`log::KEEP_DAYS`] kept), stderr, and the
//!   last lines in memory for the reports. Only from the chosen level up; warnings and errors always.
//! - [`report`]: a panic nobody expected is logged with its backtrace; the program saves a recovery copy of the
//!   open design and shows the report (copy, save, or open an issue with it). Nothing is sent by itself: the user
//!   sees the report and decides. A panic outside the program's guard ([`report::guard`]) still leaves its report
//!   in the `reports` folder.
//!
//! The program gives its own folder, file prefix and context (the open design, the tool); the windows are its own.

pub mod log;
pub mod report;
