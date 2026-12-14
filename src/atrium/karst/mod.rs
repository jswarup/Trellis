// mod.rs --------------------------------------------------------------------------------------
// src/karst/mod.rs
pub mod _tests;
pub mod address;
pub mod config;
pub mod circuit_xplr;
pub mod fabric;
pub mod fabric_node;
pub mod host_node;
pub mod link;
pub mod memchan;
pub mod noc;
pub mod pipe;
pub mod scene;
pub mod vpu;
pub mod worker;
pub use address::{ DecodeLocalWord, MemoryFault };
pub use config::*;
pub use circuit_xplr::{ KarstComponentXplr, KarstDieCircuit, KarstDieXplr, KarstFabricCircuit, KarstFabricXplr, KarstMemChanCircuit, KarstSystemCircuit };
pub use fabric::{ KarstCycleTrace, KarstEngineInfo, KarstFabric, KarstLinkStats, KarstQueueStats, KarstStats, K_CYCLE_TRACE_CAPACITY };
pub use fabric_node::KarstFabricNode;
pub use host_node::{ HostResponse, HostStats, HostTransaction, KarstHostNode };
pub use link::{ KarstFlit, KarstLink, KarstLinkChannel };
pub use memchan::{ MemChan, MemChanStats };
pub use noc::{ KarstNoc, KarstNocQueueDepths };
pub use pipe::KarstPipe;
pub use vpu::Vpu;
pub use worker::{ KarstDmaRingBuffer, KarstWorker, KarstWorkerConfig, K_DMA_RING_CAPACITY };

// Fabric topology, memory transport, execution, and diagnostic exports.

// Compatibility aliases
pub type DChan = MemChan;
pub type DChanStats = MemChanStats;
pub type KarstDChan = MemChan;
pub type KarstVPU = Vpu;
pub type Epu = Vpu;

//-------------------------------------------------------------------------------------------------
