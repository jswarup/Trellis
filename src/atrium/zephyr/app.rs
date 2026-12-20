// app.rs --------------------------------------------------------------------------------------
// src/zephyr/app.rs
use crate::crew::hub::CrewHub;
use crate::zephyr::config::{ ZephyrFlavor, ZephyrVmConfig };
use crate::zephyr::driver::ZephyrCrewDriver;
use crate::zephyr::runtime::{ HypervisorRuntime, IZephyrRuntime, LibRuntime, StepBudget };
use std::sync::Arc;

// Owned guest VM facade with runtime selection, Crew driver integration, and stepping.

//-------------------------------------------------------------------------------------------------
/// Owns a Zephyr guest configuration and its runtime, which runs the Crew driver and guest tasks.
pub struct ZephyrVm
{
    _config: ZephyrVmConfig,
    _runtime: Box< dyn IZephyrRuntime>,
}
impl ZephyrVm
{
    // Construct ZephyrVm
    pub fn  new( config: ZephyrVmConfig, hub: Arc< CrewHub>, node: impl crate::crew::hub::AsNodeId) -> Self
    {
        return Self::TryNew( config, hub, node).unwrap_or_else( |err| panic!( "{err}"));
    }

    // Construct ZephyrVm with explicit flavor validation
    pub fn  TryNew(
        config: ZephyrVmConfig,
        hub: Arc< CrewHub>,
        node: impl crate::crew::hub::AsNodeId,
    ) -> Result< Self, String>
    {
        let     runtime: Box< dyn IZephyrRuntime> = match config.flavor {
            ZephyrFlavor::Lib => {
                Box::new( LibRuntime::new( hub, node, config.machine.crew_base_addr))
            }
            ZephyrFlavor::Renode => Box::new( crate::zephyr::runtime::RenodeRuntime::new(
                config.clone(),
                hub,
                node,
            )),
            ZephyrFlavor::Hypervisor => {
                Box::new( HypervisorRuntime::new(
                    hub,
                    node,
                    config.machine.crew_base_addr,
                ))
            }
        };
        return Ok( Self {
            _config: config,
            _runtime: runtime,
        });
    }
    #[inline]
    pub fn  node_id( &self) -> u32
    {
        self._config.node_id
    }
    pub fn  runtime( &mut self) -> &mut dyn IZephyrRuntime
    {
        self._runtime.as_mut()
    }

    //---------------------------------------------------------------------------------------------
    // Convenience Helpers (Lib Flavor Only)
    fn  lib_driver( &self) -> &ZephyrCrewDriver
    {
        let     lib_runtime = self
            ._runtime
            .as_any()
            .downcast_ref::< LibRuntime>()
            .expect( "Convenience helpers only available on LibFlavor");
        lib_runtime.driver()
    }

    // Tick heartbeat
    pub fn  tick_heartbeat( &mut self) -> u32
    {
        let     budget = StepBudget {
            instruction_limit: self._config.execution.step_instruction_limit,
            time_ns: self._config.execution.step_time_ns,
        };
        // Ensure the runtime is started
        let     _ = self._runtime.start();
        let     _ = self._runtime.step( budget);
        let     lib_runtime = self
            ._runtime
            .as_any()
            .downcast_ref::< LibRuntime>()
            .expect( "Convenience helpers only available on LibFlavor");
        ( lib_runtime.diagnostics().uptime_ns / 1000) as u32
    }
    pub fn  heartbeat_ticks( &self) -> u32
    {
        let     lib_runtime = self
            ._runtime
            .as_any()
            .downcast_ref::< LibRuntime>()
            .expect( "Convenience helpers only available on LibFlavor");
        ( lib_runtime.diagnostics().uptime_ns / 1000) as u32
    }

    // Send message
    pub fn  send_message( &self, msg: &str) -> usize
    {
        self.lib_driver().send( msg.as_bytes().into())
    }

    // Recv message
    pub fn  recv_message( &self, max_bytes: usize) -> String
    {
        let     mut buf = crate::silo::buff::Buff::FromDispenser( max_bytes as u32, |_| 0u8);
        let     n = self.lib_driver().recv( buf.MutArr());
        let     bytes = buf.Arr().RSnip( buf.Len() - n as u32);
        let     raw = bytes.into();
        String::from_utf8_lossy( raw).to_string()
    }
}

//-------------------------------------------------------------------------------------------------
