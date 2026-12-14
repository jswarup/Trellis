// mod.rs ---------------------------------------------------------------------------------------------------------
pub mod context;
pub mod jeeves;
pub mod runner;
// Backward-compatibility alias
pub use jeeves as macros;
#[cfg( feature = "tests")]
pub mod _tests;
pub use context::{ TestCase, TestContext, TestKind };
pub use runner::{ RunOptions, run_all };

// Cove test context, registration macros, and runner exports.

//-------------------------------------------------------------------------------------------------
