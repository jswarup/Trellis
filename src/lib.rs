// lib.rs ----------------------------------------------------------------------------------------------------------
#![allow( non_snake_case)]
#![allow( clippy::neg_cmp_op_on_partial_ord)]
#![allow( clippy::needless_return)]                                    // Trellis requires explicit return statements.
// Re-export inventory for macro hygiene
#[doc( hidden)]
pub use inventory;

mod pedestel;
mod skene;
mod atrium;
mod parvis;

pub use pedestel::cove;
pub use pedestel::flux;
pub use pedestel::shard;
pub use pedestel::silo;
pub use pedestel::stalks;

pub use skene::drove;
pub use skene::flock;
pub use skene::heist;
pub use skene::swarm;
pub use skene::symph;

pub use atrium::crew;
pub use atrium::fleck;
pub use atrium::fresco;
pub use atrium::karst;
pub use atrium::labyrinth;
pub use atrium::metron;
pub use atrium::rube;
pub use atrium::series;
pub use atrium::shelf;
pub use atrium::traffic;
pub use atrium::xeom;
pub use atrium::zephyr;

#[cfg( feature = "desktop")]
pub use parvis::fascia;
pub use parvis::fenst;
#[cfg( feature = "python")]
pub use parvis::python;

// Re-export core macros and types
pub use cove::context::{ TestCase, TestContext, TestKind };
pub use cove::runner::{ RunOptions, run_all };

// Library facade assembling the four Trellis tiers and re-exporting subsystems and Cove APIs.

//-------------------------------------------------------------------------------------------------
