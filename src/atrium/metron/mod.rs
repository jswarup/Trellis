// mod.rs -----------------------------------------------------------------------------------------
#[cfg( feature = "tests")]
pub mod _tests;
pub mod arith;
pub mod sat;
pub mod smt;

pub use arith::{ ArithResult, ArithWorkspace, DiffConstraint, K_ZERO_INT_VAR };
pub use sat::{
    ClauseRange, Lit, SatLimits, SatPrepError, SatProblem, SatResult, SatStats, SatVar,
    SatWorkspace, UnknownReason,
};
pub use smt::{ SmtModel, SmtPrepError, SmtProblem, SmtResult, SmtWorkspace };

// SAT and integer-difference SMT problem, result, and workspace exports.

//-------------------------------------------------------------------------------------------------
