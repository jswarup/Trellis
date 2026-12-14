// mod.rs --------------------------------------------------------------------------------------
#[cfg( feature = "tests")]
pub mod _tests;
pub mod atelier;
pub mod atelierinfo;
pub mod choretree;
pub mod corochore;
pub mod maestro;
pub mod placement;
pub mod scheduler;
pub mod scoped;
pub mod token;
pub mod worker;
pub use atelier::{ Atelier, AtelierState };
pub use atelierinfo::{ AtelierInfo, JobInfo };
pub use choretree::{ Chore, ChoreNode, ChoreTarget, PostChoreNode, SpawnQuellNode };
pub use corochore::CoroChore;
pub use maestro::Maestro;
pub use placement::ChorePlacement;
pub use scheduler::{ JobPriority, PriorityJob, PriorityScheduler };
pub use scoped::ScopedExecutor;
pub use token::{ CancellationToken, PreemptionEpoch };
pub use worker::PriorityWorker;

// Worker-pool, scoped execution, task placement, and cancellation exports.

//-------------------------------------------------------------------------------------------------
