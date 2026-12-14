// config.rs -----------------------------------------------------------------------------------
// src/zephyr/config.rs
use std::path::PathBuf;

// Guest board, memory, execution, and observability configuration records.

#[derive( Clone, Debug, PartialEq)]
pub enum ZephyrFlavor {
    Lib,
    Renode,
    Hypervisor,
}

/// Board-selection record identifying the guest platform and its machine settings.
#[derive( Clone, Debug, PartialEq)]
pub struct ZephyrBoard
{
    pub name: String,
}

/// Guest memory-map configuration record.
#[derive( Clone, Debug, PartialEq)]
pub struct ZephyrMemoryConfig
{
    pub size_bytes: u64,
}

/// Guest machine and board configuration record.
#[derive( Clone, Debug, PartialEq)]
pub struct ZephyrMachineConfig
{
    pub crew_base_addr: u64,
    pub firmware_elf: Option< PathBuf>,
    pub board: ZephyrBoard,
    pub memory: ZephyrMemoryConfig,
    pub renode_executable: Option< PathBuf>,
    pub renode_script: Option< PathBuf>,
    pub handshake_timeout_ms: u64,
}

/// Guest step-limit, timing, reset, and receive-interrupt configuration record.
#[derive( Clone, Debug, PartialEq)]
pub struct ZephyrExecutionConfig
{
    pub step_instruction_limit: u64,
    pub step_time_ns: u64,
    pub reset_on_start: bool,
    pub rx_interrupt: bool,
}

/// Guest tracing and diagnostic-output configuration record.
#[derive( Clone, Debug, PartialEq, Default)]
pub struct ZephyrObservabilityConfig
{
    pub trace_enabled: bool,
}

/// Aggregate guest VM configuration containing machine, memory, execution, and tracing options.
#[derive( Clone, Debug, PartialEq)]
pub struct ZephyrVmConfig
{
    pub flavor: ZephyrFlavor,
    pub node_id: u32,
    pub machine: ZephyrMachineConfig,
    pub execution: ZephyrExecutionConfig,
    pub observability: ZephyrObservabilityConfig,
}
impl Default for ZephyrVmConfig {
    // Construct the default ZephyrVmConfig
    fn  default() -> Self
    {
        Self {
            flavor: ZephyrFlavor::Lib,
            node_id: 0,
            machine: ZephyrMachineConfig {
                crew_base_addr: 0x50000000,
                firmware_elf: None,
                board: ZephyrBoard {
                    name: "default".to_string(),
                },
                memory: ZephyrMemoryConfig {
                    size_bytes: 1024 * 1024,                           // 1MB default
                },
                renode_executable: None,
                renode_script: None,
                handshake_timeout_ms: 5000,
            },
            execution: ZephyrExecutionConfig {
                step_instruction_limit: 1000,
                step_time_ns: 1000,
                reset_on_start: true,
                rx_interrupt: false,
            },
            observability: ZephyrObservabilityConfig::default(),
        }
    }
}

//-------------------------------------------------------------------------------------------------
