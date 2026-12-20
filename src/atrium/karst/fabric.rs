// fabric.rs -----------------------------------------------------------------------------------
// src/karst/fabric.rs
use crate::heist::Atelier;
use crate::karst::config::{
    K_HIND_DIES_PER_FABRIC, K_HOSTS_PER_FABRIC, K_HOSTS_PER_HIND, K_INTERDIE_PORT_BASE,
    K_KL_PORTS_PER_HIND, K_MC_PORTS_PER_HIND, K_MEM_CHANS_PER_FABRIC,
};
use crate::karst::fabric_node::KarstFabricNode;
use crate::karst::host_node::{HostResponse, KarstHostNode};
use crate::karst::memchan::MemChan;
use crate::karst::noc::KarstNocQueueDepths;
use crate::karst::vpu::Vpu;
use crate::silo::{Arr, Buff, MutArr, Stash, USeg};
use crate::swarm::cpu::ComputeDevice;

// Owned multi-die memory fabric, cycle stepping, VPU dispatch, and aggregate diagnostics.

pub const K_CYCLE_TRACE_CAPACITY: u32 = 1024;

//-------------------------------------------------------------------------------------------------
/// Aggregate diagnostic record of fabric traffic, bytes transferred, VPU dispatches, and cycle count.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct KarstStats
{
    pub _TotalTxCount:       u32,
    pub _TotalRxCount:       u32,
    pub _TotalBytesWritten:  u64,
    pub _TotalBytesRead:     u64,
    pub _TotalVPUDispatches: u32,
    pub _CycleCount:         u64,
}

//-------------------------------------------------------------------------------------------------
/// Inspection record carrying the fabric simulation's current cycle count.
#[derive(Copy, Clone, Debug, Default)]
pub struct KarstEngineInfo
{
    pub _CycleCount: u64,
}

/// Input-signal snapshot supplied to one fabric die for a simulation step.
#[derive(Copy, Clone, Debug, Default)]
pub struct DieInputSignals
{
    pub valid:         [bool; K_KL_PORTS_PER_HIND],
    pub data:          [u64; K_KL_PORTS_PER_HIND],
    pub ready:         [bool; K_KL_PORTS_PER_HIND],
    pub ingress_ready: [bool; K_KL_PORTS_PER_HIND],
    pub egress_valid:  [bool; K_KL_PORTS_PER_HIND],
    pub egress_data:   [u64; K_KL_PORTS_PER_HIND],
}

/// Dispatch record identifying the VPU, memory channel, and workgroup dimensions.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VpuDispatchDesc
{
    pub _vpu_idx:  u32,
    pub _chan_idx: u32,
    pub _dim:      crate::swarm::traits::WorkgroupDim,
}

//-------------------------------------------------------------------------------------------------
/// Reference record of one cycle's ingress and egress link signals and host transfer counts.
/// Used to compare serial and parallel fabric cycle policies.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct KarstCycleTrace
{
    pub _Cycle:        u64,
    pub _IngressValid: [u16; K_HIND_DIES_PER_FABRIC as usize],
    pub _IngressReady: [u16; K_HIND_DIES_PER_FABRIC as usize],
    pub _IngressData:  [[u64; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _EgressValid:  [u16; K_HIND_DIES_PER_FABRIC as usize],
    pub _EgressReady:  [u16; K_HIND_DIES_PER_FABRIC as usize],
    pub _EgressData:   [[u64; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _HostTxCount:  u32,
    pub _HostRxCount:  u32,
}

//-------------------------------------------------------------------------------------------------
/// Per-link counters of accepted and stalled transfers across the lifetime of the fabric.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct KarstLinkStats
{
    pub _IngressAccepted: [[u64; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _IngressStalled:  [[u64; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _EgressAccepted:  [[u64; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _EgressStalled:   [[u64; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
}

//-------------------------------------------------------------------------------------------------
/// Diagnostic record of maximum queue occupancy per die and NoC queue class.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct KarstQueueStats
{
    pub _KlIngressHighWater:  [[u32; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _KlEgressHighWater:   [[u32; K_KL_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _McRequestHighWater:  [[u32; K_MC_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
    pub _McResponseHighWater: [[u32; K_MC_PORTS_PER_HIND]; K_HIND_DIES_PER_FABRIC as usize],
}

// Signal mask
fn SignalMask(signals: &[bool; K_KL_PORTS_PER_HIND]) -> u16
{
    let mut mask = 0u16;
    USeg::FromLen(K_KL_PORTS_PER_HIND as u32).Traverse(|port| {
                                                 if signals[port as usize] {
                                                     mask |= 1 << port;
                                                 }
                                             });
    mask
}

//-------------------------------------------------------------------------------------------------
/// Owns the compute device, eight KarstFore hosts, two KarstHind fabric dies, and cycle state.
/// Connects hosts and dies through KarstLinks and advances the balanced fabric topology.
pub struct KarstFabric
{
    _compute_device:         ComputeDevice,
    _hosts:                  [KarstHostNode; K_HOSTS_PER_FABRIC as usize],
    _fabrics:                [KarstFabricNode; K_HIND_DIES_PER_FABRIC as usize],
    _cycle_count:            u64,
    _workers:                u32,
    _cycle_trace:            Buff<KarstCycleTrace>,
    _cycle_trace_len:        u32,
    _cycle_trace_enabled:    bool,
    _cycle_trace_overflowed: bool,
    _link_stats:             KarstLinkStats,
    _queue_stats:            KarstQueueStats,
    _parallel_dies:          bool,
}
impl crate::rube::ICycleModel for KarstFabric
{
    type Error = core::convert::Infallible;

    // Advance the model by one simulation cycle
    fn  AdvanceCycle( &mut self) -> Result< (), Self::Error>
    {
        self.step_cycle();
        return Ok(());
    }
}

impl Default for KarstFabric
{
    // Construct the default KarstFabric
    fn default() -> Self { Self::new() }
}
impl KarstFabric
{
    // Construct KarstFabric
    pub fn new() -> Self { Self::with_workers(1) }

    // Construct with workers
    pub fn with_workers(workers: u32) -> Self
    {
        let compute_device = ComputeDevice::WithWorkers(workers);
        let hosts = [KarstHostNode::new(0),
                     KarstHostNode::new(1),
                     KarstHostNode::new(2),
                     KarstHostNode::new(3),
                     KarstHostNode::new(4),
                     KarstHostNode::new(5),
                     KarstHostNode::new(6),
                     KarstHostNode::new(7)];
        let fabrics = [KarstFabricNode::new(&compute_device, 0),
                       KarstFabricNode::new(&compute_device, 1)];
        Self { _compute_device:         compute_device,
               _hosts:                  hosts,
               _fabrics:                fabrics,
               _cycle_count:            0,
               _workers:                workers.max(1),
               _cycle_trace:            Buff::New(),
               _cycle_trace_len:        0,
               _cycle_trace_enabled:    false,
               _cycle_trace_overflowed: false,
               _link_stats:             KarstLinkStats::default(),
               _queue_stats:            KarstQueueStats::default(),
               _parallel_dies:          workers >= 2, }
    }
    #[inline]
    pub fn cycle_count(&self) -> u64 { self._cycle_count }
    #[inline]
    pub fn CycleCount(&self) -> u64 { self._cycle_count }
    #[inline]
    pub fn workers(&self) -> u32 { self._workers }

    // Enable parallel dies
    pub fn EnableParallelDies(&mut self, enabled: bool) { self._parallel_dies = enabled; }
    #[inline]
    pub fn ParallelDiesEnabled(&self) -> bool { self._parallel_dies }

    // Enable cycle trace
    pub fn EnableCycleTrace(&mut self, enabled: bool)
    {
        if enabled && self._cycle_trace.IsEmpty() {
            self._cycle_trace = Buff::FromDispenser(K_CYCLE_TRACE_CAPACITY, |_| KarstCycleTrace::default());
        }
        self._cycle_trace_enabled = enabled;
    }

    // Clear cycle trace
    pub fn ClearCycleTrace(&mut self)
    {
        self._cycle_trace_len = 0;
        self._cycle_trace_overflowed = false;
    }
    #[inline]
    pub fn CycleTrace(&self) -> Arr<'_, KarstCycleTrace>
    {
        self._cycle_trace.Arr().Slice(0, self._cycle_trace_len)
    }
    #[inline]
    pub fn CycleTraceOverflowed(&self) -> bool { self._cycle_trace_overflowed }
    #[inline]
    pub fn LinkStats(&self) -> KarstLinkStats { self._link_stats }
    #[inline]
    pub fn QueueStats(&self) -> KarstQueueStats { self._queue_stats }
    #[inline]
    pub fn compute_device(&self) -> &ComputeDevice { &self._compute_device }
    #[inline]
    pub fn compute_device_mut(&mut self) -> &mut ComputeDevice { &mut self._compute_device }
    #[inline]
    pub fn engine(&self) -> KarstEngineInfo { KarstEngineInfo { _CycleCount: self._cycle_count, } }

    // Borrow the live fabric through its circuit explorer adapter
    #[inline]
    pub fn AsCircuit(&self) -> crate::karst::circuit_xplr::KarstFabricXplr<'_>
    {
        crate::karst::circuit_xplr::KarstFabricXplr::New(self)
    }

    // Transfer into circuit
    #[inline]
    pub fn IntoCircuit(self) -> crate::karst::circuit_xplr::KarstFabricCircuit
    {
        crate::karst::circuit_xplr::KarstFabricCircuit::New()
    }
    #[inline]
    pub fn Engine(&self) -> KarstEngineInfo { self.engine() }
    #[inline]
    pub fn host(&self, id: u32) -> &KarstHostNode { &self._hosts[id as usize] }

    // Host mutable
    #[inline]
    pub fn host_mut(&mut self, id: u32) -> &mut KarstHostNode { &mut self._hosts[id as usize] }
    #[inline]
    pub fn Host(&self, id: u32) -> &KarstHostNode { self.host(id) }

    // Host mutable
    #[inline]
    pub fn HostMut(&mut self, id: u32) -> &mut KarstHostNode { self.host_mut(id) }
    #[inline]
    pub fn fabric_node(&self, die_id: u32) -> &KarstFabricNode { &self._fabrics[die_id as usize] }

    // Fabric node mutable
    #[inline]
    pub fn fabric_node_mut(&mut self, die_id: u32) -> &mut KarstFabricNode
    {
        &mut self._fabrics[die_id as usize]
    }
    #[inline]
    pub fn FabricNode(&self, die_id: u32) -> &KarstFabricNode { self.fabric_node(die_id) }

    // Fabric node mutable
    #[inline]
    pub fn FabricNodeMut(&mut self, die_id: u32) -> &mut KarstFabricNode
    {
        self.fabric_node_mut(die_id)
    }
    #[inline]
    pub fn mem_chan(&self, global_idx: u32) -> &MemChan
    {
        let die_id = global_idx / 4;
        let mc_idx = global_idx % 4;
        self._fabrics[die_id as usize].mem_chan(mc_idx as usize)
    }

    // Mem chan mutable
    #[inline]
    pub fn mem_chan_mut(&mut self, global_idx: u32) -> &mut MemChan
    {
        let die_id = global_idx / 4;
        let mc_idx = global_idx % 4;
        self._fabrics[die_id as usize].mem_chan_mut(mc_idx as usize)
    }
    #[inline]
    pub fn MemChan(&self, global_idx: u32) -> &MemChan { self.mem_chan(global_idx) }

    // Mem chan mutable
    #[inline]
    pub fn MemChanMut(&mut self, global_idx: u32) -> &mut MemChan { self.mem_chan_mut(global_idx) }
    // Trellis alias DChan -> MemChan
    #[inline]
    pub fn DChan(&self, global_idx: u32) -> &MemChan { self.mem_chan(global_idx) }

    // D chan mutable
    #[inline]
    pub fn DChanMut(&mut self, global_idx: u32) -> &mut MemChan { self.mem_chan_mut(global_idx) }
    #[inline]
    pub fn vpu(&self, global_idx: u32) -> &Vpu
    {
        let die_id = global_idx / 4;
        let mc_idx = global_idx % 4;
        self._fabrics[die_id as usize].vpu(mc_idx as usize)
    }

    // Vpu mutable
    #[inline]
    pub fn vpu_mut(&mut self, global_idx: u32) -> &mut Vpu
    {
        let die_id = global_idx / 4;
        let mc_idx = global_idx % 4;
        self._fabrics[die_id as usize].vpu_mut(mc_idx as usize)
    }
    #[inline]
    pub fn VPU(&self, global_idx: u32) -> &Vpu { self.vpu(global_idx) }

    // Vpu mutable
    #[inline]
    pub fn VPUMut(&mut self, global_idx: u32) -> &mut Vpu { self.vpu_mut(global_idx) }

    // Vpu mutable
    #[inline]
    pub fn VPU_mut(&mut self, global_idx: u32) -> &mut Vpu { self.vpu_mut(global_idx) }

    // Mem chan mutable
    #[inline]
    pub fn MemChan_mut(&mut self, global_idx: u32) -> &mut MemChan { self.mem_chan_mut(global_idx) }

    // Dispatch vpu
    pub fn dispatch_vpu(&self, vpu_idx: u32, chan_idx: u32,
                        dim: crate::swarm::traits::WorkgroupDim)
                        -> Result<(), crate::swarm::traits::SwarmError>
    {
        let vpu = self.vpu(vpu_idx);
        let chan = self.mem_chan(chan_idx);
        vpu.dispatch(&self._compute_device, chan, dim)
    }

    // Dispatch vpu batch
    pub fn dispatch_vpu_batch(&mut self, dispatches: &[VpuDispatchDesc])
                              -> Result<(), crate::swarm::traits::SwarmError>
    {
        if dispatches.is_empty() {
            return Ok(());
        }
        let mut invalid = false;
        USeg::FromLen(dispatches.len() as u32).Traverse(|idx| {
            let desc = dispatches[idx as usize];
            if desc._vpu_idx >= K_MEM_CHANS_PER_FABRIC || desc._chan_idx >= K_MEM_CHANS_PER_FABRIC {
                invalid = true;
            }
        });
        if invalid {
            return Err(crate::swarm::traits::SwarmError::ExecutionError("Invalid VPU or channel index"));
        }

        let mut chan_ops: [Stash<VpuDispatchDesc>; K_MEM_CHANS_PER_FABRIC as usize] =
            Default::default();
        USeg::FromLen(dispatches.len() as u32).Traverse(|idx| {
            let desc = dispatches[idx as usize];
            chan_ops[desc._chan_idx as usize].Push(desc);
        });

        let fabric: &KarstFabric = self;
        let mut active_indices = [0usize; K_MEM_CHANS_PER_FABRIC as usize];
        let mut active_channels = 0u32;
        USeg::FromLen(K_MEM_CHANS_PER_FABRIC).Traverse(|idx| {
            if !chan_ops[idx as usize].IsEmpty() {
                active_indices[active_channels as usize] = idx as usize;
                active_channels += 1;
            }
        });
        let worker_count = self._workers.max(1).min(active_channels);
        let run_worker = |worker: u32| {
            let device = ComputeDevice::WithWorkers(1);
            let mut first_error = None;
            let mut active_idx = worker as usize;
            while active_idx < active_channels as usize {
                let chan_idx = active_indices[active_idx];
                let ops = chan_ops[chan_idx].Arr();
                ops.USeg().Span(|i| {
                    let desc = ops[i];
                    if let Err(error) = fabric.vpu(desc._vpu_idx).dispatch(
                        &device, fabric.mem_chan(desc._chan_idx), desc._dim,
                    ) {
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                        return false;
                    }
                    return true;
                });
                active_idx += worker_count as usize;
            }
            first_error
        };

        if worker_count <= 1 {
            return run_worker(0).map_or(Ok(()), Err);
        }

        let first_error = std::sync::Mutex::new(None);
        std::thread::scope(|scope| {
            USeg::FromLen(worker_count - 1).Traverse(|worker| {
                let run_worker = &run_worker;
                let first_error = &first_error;
                scope.spawn(move || {
                    if let Some(error) = run_worker(worker) {
                        let mut slot = first_error.lock().unwrap();
                        if slot.is_none() {
                            *slot = Some(error);
                        }
                    }
                });
            });
            if let Some(error) = run_worker(worker_count - 1) {
                let mut slot = first_error.lock().unwrap();
                if slot.is_none() {
                    *slot = Some(error);
                }
            }
        });
        first_error.into_inner().unwrap().map_or(Ok(()), Err)
    }

    // Try to post host write
    pub fn try_post_host_write(&mut self, host_id: u32, addr: u32, data: u32)
                               -> Result<(), &'static str>
    {
        if host_id < K_HOSTS_PER_FABRIC {
            self._hosts[host_id as usize].post_write(addr, data)
        } else {
            Err("Invalid host id")
        }
    }

    // Post host write
    pub fn post_host_write(&mut self, host_id: u32, addr: u32, data: u32)
    {
        self.try_post_host_write(host_id, addr, data)
            .expect("Host write rejected");
    }

    // Post host write
    #[inline]
    pub fn PostHostWrite(&mut self, host_id: u32, addr: u32, data: u32)
    {
        self.post_host_write(host_id, addr, data);
    }

    // Try to post host read
    pub fn try_post_host_read(&mut self, host_id: u32, addr: u32) -> Result<(), &'static str>
    {
        if host_id < K_HOSTS_PER_FABRIC {
            self._hosts[host_id as usize].post_read(addr)
        } else {
            Err("Invalid host id")
        }
    }

    // Post host read
    pub fn post_host_read(&mut self, host_id: u32, addr: u32)
    {
        self.try_post_host_read(host_id, addr)
            .expect("Host read rejected");
    }

    // Post host read
    #[inline]
    pub fn PostHostRead(&mut self, host_id: u32, addr: u32) { self.post_host_read(host_id, addr); }

    // Pop host response
    pub fn pop_host_response(&mut self, host_id: u32, out: &mut HostResponse) -> bool
    {
        if host_id < K_HOSTS_PER_FABRIC {
            self._hosts[host_id as usize].pop_response(out)
        } else {
            false
        }
    }

    // Pop host response
    #[inline]
    pub fn PopHostResponse(&mut self, host_id: u32, out: &mut HostResponse) -> bool
    {
        self.pop_host_response(host_id, out)
    }

    // Aggregate host transfers, memory bytes, and VPU dispatches across the fabric
    pub fn stats(&self) -> KarstStats
    {
        let mut total = KarstStats { _TotalTxCount:       0,
                                     _TotalRxCount:       0,
                                     _TotalBytesWritten:  0,
                                     _TotalBytesRead:     0,
                                     _TotalVPUDispatches: 0,
                                     _CycleCount:         self._cycle_count, };
        USeg::FromLen(K_HOSTS_PER_FABRIC).Traverse(|h| {
            let hs = self._hosts[h as usize].stats();
            total._TotalTxCount += hs._TxCount;
            total._TotalRxCount += hs._RxCount;
        });
        USeg::FromLen(K_MEM_CHANS_PER_FABRIC).Traverse(|c| {
            let ds = self.mem_chan(c).stats();
            total._TotalBytesWritten += ds._BytesWritten;
            total._TotalBytesRead += ds._BytesRead;
            total._TotalVPUDispatches += self.vpu(c).dispatches();
        });
        total
    }
    #[inline]
    pub fn Stats(&self) -> KarstStats { self.stats() }

    // Prepare cycle inputs
    fn prepare_cycle_inputs(&mut self) -> (DieInputSignals, DieInputSignals)
    {
        // 1. Sample signals from Die 0 and Die 1 NoCs
        let d0_noc = self._fabrics[0].noc();
        let mut d0_kl_tx_valid = [false; K_KL_PORTS_PER_HIND];
        let mut d0_kl_tx_data = [0u64; K_KL_PORTS_PER_HIND];
        let mut d0_kl_rx_ready = [false; K_KL_PORTS_PER_HIND];
        USeg::FromLen(K_KL_PORTS_PER_HIND as u32).Traverse(|t| {
            let t = t as usize;
            d0_kl_tx_valid[t] = d0_noc.kl_tx_valid(t);
            d0_kl_tx_data[t] = d0_noc.kl_tx_data(t);
            d0_kl_rx_ready[t] = d0_noc.kl_rx_ready(t);
        });
        let d1_noc = self._fabrics[1].noc();
        let mut d1_kl_tx_valid = [false; K_KL_PORTS_PER_HIND];
        let mut d1_kl_tx_data = [0u64; K_KL_PORTS_PER_HIND];
        let mut d1_kl_rx_ready = [false; K_KL_PORTS_PER_HIND];
        USeg::FromLen(K_KL_PORTS_PER_HIND as u32).Traverse(|t| {
            let t = t as usize;
            d1_kl_tx_valid[t] = d1_noc.kl_tx_valid(t);
            d1_kl_tx_data[t] = d1_noc.kl_tx_data(t);
            d1_kl_rx_ready[t] = d1_noc.kl_rx_ready(t);
        });
        // 2. Sample signals from Hosts
        let mut h_l0_tx_valid = [false; K_HOSTS_PER_FABRIC as usize];
        let mut h_l0_tx_data = [0u64; K_HOSTS_PER_FABRIC as usize];
        let mut h_l0_rx_ready = [false; K_HOSTS_PER_FABRIC as usize];
        let mut h_l1_tx_valid = [false; K_HOSTS_PER_FABRIC as usize];
        let mut h_l1_tx_data = [0u64; K_HOSTS_PER_FABRIC as usize];
        let mut h_l1_rx_ready = [false; K_HOSTS_PER_FABRIC as usize];
        USeg::FromLen(K_HOSTS_PER_FABRIC).Traverse(|h| {
            let h = h as usize;
            let l0 = self._hosts[h].link0();
            h_l0_tx_valid[h] = l0.valid();
            h_l0_tx_data[h] = l0.data();
            h_l0_rx_ready[h] = l0.ready();
            let l1 = self._hosts[h].link1();
            h_l1_tx_valid[h] = l1.valid();
            h_l1_tx_data[h] = l1.data();
            h_l1_rx_ready[h] = l1.ready();
        });
        // 3. Step Hosts
        USeg::FromLen(K_HOSTS_PER_HIND as u32).Traverse(|h| {
            let h = h as usize;
            let l0_tx_ready = d0_kl_rx_ready[h];
            let l0_rx_valid = d0_kl_tx_valid[h];
            let l0_rx_data = d0_kl_tx_data[h];
            let l1_tx_ready = d1_kl_rx_ready[K_HOSTS_PER_HIND + h];
            let l1_rx_valid = d1_kl_tx_valid[K_HOSTS_PER_HIND + h];
            let l1_rx_data = d1_kl_tx_data[K_HOSTS_PER_HIND + h];
            self._hosts[h].step(l0_tx_ready,
                                l0_rx_valid,
                                l0_rx_data,
                                l1_tx_ready,
                                l1_rx_valid,
                                l1_rx_data);
        });
        USeg::WithLen(K_HOSTS_PER_HIND as u32, K_HOSTS_PER_HIND as u32).Traverse(|h| {
            let h = h as usize;
            let l0_tx_ready = d1_kl_rx_ready[h - K_HOSTS_PER_HIND];
            let l0_rx_valid = d1_kl_tx_valid[h - K_HOSTS_PER_HIND];
            let l0_rx_data = d1_kl_tx_data[h - K_HOSTS_PER_HIND];
            let l1_tx_ready = d0_kl_rx_ready[h];
            let l1_rx_valid = d0_kl_tx_valid[h];
            let l1_rx_data = d0_kl_tx_data[h];
            self._hosts[h].step(l0_tx_ready,
                                l0_rx_valid,
                                l0_rx_data,
                                l1_tx_ready,
                                l1_rx_valid,
                                l1_rx_data);
        });
        // 4. Form inputs for Die 0 and Die 1
        let mut d0_in_valid = [false; K_KL_PORTS_PER_HIND];
        let mut d0_in_data = [0u64; K_KL_PORTS_PER_HIND];
        let mut d0_in_ready = [false; K_KL_PORTS_PER_HIND];
        // Ports 0..3: Hosts 0..3 Link0
        d0_in_valid[..K_HOSTS_PER_HIND].copy_from_slice(&h_l0_tx_valid[..K_HOSTS_PER_HIND]);
        d0_in_data[..K_HOSTS_PER_HIND].copy_from_slice(&h_l0_tx_data[..K_HOSTS_PER_HIND]);
        d0_in_ready[..K_HOSTS_PER_HIND].copy_from_slice(&h_l0_rx_ready[..K_HOSTS_PER_HIND]);
        // Ports 4..7: Hosts 4..7 Link1
        d0_in_valid[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]
            .copy_from_slice( &h_l1_tx_valid[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]);
        d0_in_data[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]
            .copy_from_slice( &h_l1_tx_data[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]);
        d0_in_ready[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]
            .copy_from_slice( &h_l1_rx_ready[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]);
        // Ports 8..9: Inter-die links from Die 1
        d0_in_valid[K_INTERDIE_PORT_BASE] = d1_kl_tx_valid[K_INTERDIE_PORT_BASE];
        d0_in_data[K_INTERDIE_PORT_BASE] = d1_kl_tx_data[K_INTERDIE_PORT_BASE];
        d0_in_ready[K_INTERDIE_PORT_BASE] = d1_kl_rx_ready[K_INTERDIE_PORT_BASE];
        d0_in_valid[K_INTERDIE_PORT_BASE + 1] = d1_kl_tx_valid[K_INTERDIE_PORT_BASE + 1];
        d0_in_data[K_INTERDIE_PORT_BASE + 1] = d1_kl_tx_data[K_INTERDIE_PORT_BASE + 1];
        d0_in_ready[K_INTERDIE_PORT_BASE + 1] = d1_kl_rx_ready[K_INTERDIE_PORT_BASE + 1];
        let mut d1_in_valid = [false; K_KL_PORTS_PER_HIND];
        let mut d1_in_data = [0u64; K_KL_PORTS_PER_HIND];
        let mut d1_in_ready = [false; K_KL_PORTS_PER_HIND];
        // Ports 0..3: Hosts 4..7 Link0
        d1_in_valid[..K_HOSTS_PER_HIND].copy_from_slice(&h_l0_tx_valid[K_HOSTS_PER_HIND
                                                                       ..K_INTERDIE_PORT_BASE]);
        d1_in_data[..K_HOSTS_PER_HIND].copy_from_slice(&h_l0_tx_data[K_HOSTS_PER_HIND
                                                                     ..K_INTERDIE_PORT_BASE]);
        d1_in_ready[..K_HOSTS_PER_HIND].copy_from_slice(&h_l0_rx_ready[K_HOSTS_PER_HIND
                                                                       ..K_INTERDIE_PORT_BASE]);
        // Ports 4..7: Hosts 0..3 Link1
        d1_in_valid[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]
            .copy_from_slice( &h_l1_tx_valid[..K_HOSTS_PER_HIND]);
        d1_in_data[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]
            .copy_from_slice( &h_l1_tx_data[..K_HOSTS_PER_HIND]);
        d1_in_ready[K_HOSTS_PER_HIND..K_INTERDIE_PORT_BASE]
            .copy_from_slice( &h_l1_rx_ready[..K_HOSTS_PER_HIND]);
        // Ports 8..9: Inter-die links from Die 0
        d1_in_valid[K_INTERDIE_PORT_BASE] = d0_kl_tx_valid[K_INTERDIE_PORT_BASE];
        d1_in_data[K_INTERDIE_PORT_BASE] = d0_kl_tx_data[K_INTERDIE_PORT_BASE];
        d1_in_ready[K_INTERDIE_PORT_BASE] = d0_kl_rx_ready[K_INTERDIE_PORT_BASE];
        d1_in_valid[K_INTERDIE_PORT_BASE + 1] = d0_kl_tx_valid[K_INTERDIE_PORT_BASE + 1];
        d1_in_data[K_INTERDIE_PORT_BASE + 1] = d0_kl_tx_data[K_INTERDIE_PORT_BASE + 1];
        d1_in_ready[K_INTERDIE_PORT_BASE + 1] = d0_kl_rx_ready[K_INTERDIE_PORT_BASE + 1];
        (DieInputSignals { valid:         d0_in_valid,
                           data:          d0_in_data,
                           ready:         d0_in_ready,
                           ingress_ready: d0_kl_rx_ready,
                           egress_data:   d0_kl_tx_data,
                           egress_valid:  d0_kl_tx_valid, },
         DieInputSignals { valid:         d1_in_valid,
                           data:          d1_in_data,
                           ready:         d1_in_ready,
                           ingress_ready: d1_kl_rx_ready,
                           egress_data:   d1_kl_tx_data,
                           egress_valid:  d1_kl_tx_valid, })
    }

    // Record link statistics
    fn record_link_stats(&mut self, d0: &DieInputSignals, d1: &DieInputSignals)
    {
        let signals = [d0, d1];
        USeg::FromLen(K_HIND_DIES_PER_FABRIC).Traverse(|die| {
            let signal = signals[die as usize];
            USeg::FromLen(K_KL_PORTS_PER_HIND as u32).Traverse(|port| {
                                                         let port = port as usize;
                                                         if signal.valid[port] {
                                                             if signal.ingress_ready[port] {
                                                                 self._link_stats
                                                                     ._IngressAccepted
                                                                     [die as usize][port] += 1;
                                                             } else {
                                                                 self._link_stats
                                                                     ._IngressStalled
                                                                     [die as usize][port] += 1;
                                                             }
                                                         }
                                                         if signal.egress_valid[port] {
                                                             if signal.ready[port] {
                                                                 self._link_stats
                                                                     ._EgressAccepted
                                                                     [die as usize][port] += 1;
                                                             } else {
                                                                 self._link_stats._EgressStalled
                                                                     [die as usize][port] += 1;
                                                             }
                                                         }
                                                     });
        });
    }

    // Record queue high water
    fn record_queue_high_water(&mut self)
    {
        let depths: [KarstNocQueueDepths; K_HIND_DIES_PER_FABRIC as usize] =
            [self._fabrics[0].noc().QueueDepths(),
             self._fabrics[1].noc().QueueDepths()];
        USeg::FromLen(K_HIND_DIES_PER_FABRIC).Traverse(|die| {
            let die = die as usize;
            USeg::FromLen(K_KL_PORTS_PER_HIND as u32).Traverse(|port| {
                let port = port as usize;
                self._queue_stats._KlIngressHighWater[die][port] =
                    self._queue_stats._KlIngressHighWater[die][port].max(depths[die]._KlIngress
                                                                             [port]);
                self._queue_stats._KlEgressHighWater[die][port] =
                    self._queue_stats._KlEgressHighWater[die][port].max(depths[die]._KlEgress
                                                                            [port]);
            });
            USeg::FromLen(K_MC_PORTS_PER_HIND as u32).Traverse(|mc| {
                let mc = mc as usize;
                self._queue_stats._McRequestHighWater[die][mc] =
                    self._queue_stats._McRequestHighWater[die][mc].max(depths[die]._McRequest[mc]);
                self._queue_stats._McResponseHighWater[die][mc] =
                    self._queue_stats._McResponseHighWater[die][mc].max(depths[die]._McResponse
                                                                            [mc]);
            });
        });
    }

    // Capture cycle trace
    fn capture_cycle_trace(&mut self, d0: &DieInputSignals, d1: &DieInputSignals)
    {
        if !self._cycle_trace_enabled {
            return;
        }
        if self._cycle_trace_len >= K_CYCLE_TRACE_CAPACITY {
            self._cycle_trace_overflowed = true;
            return;
        }
        let mut host_tx_count = 0u32;
        let mut host_rx_count = 0u32;
        USeg::FromLen(K_HOSTS_PER_FABRIC).Traverse(|h| {
            let hs = self._hosts[h as usize].stats();
            host_tx_count += hs._TxCount;
            host_rx_count += hs._RxCount;
        });
        self._cycle_trace[self._cycle_trace_len] =
            KarstCycleTrace { _Cycle:        self._cycle_count,
                              _IngressValid: [SignalMask(&d0.valid), SignalMask(&d1.valid)],
                              _IngressReady: [SignalMask(&d0.ingress_ready),
                                              SignalMask(&d1.ingress_ready)],
                              _IngressData:  [d0.data, d1.data],
                              _EgressValid:  [SignalMask(&d0.egress_valid),
                                              SignalMask(&d1.egress_valid)],
                              _EgressReady:  [SignalMask(&d0.ready), SignalMask(&d1.ready)],
                              _EgressData:   [d0.egress_data, d1.egress_data],
                              _HostTxCount:  host_tx_count,
                              _HostRxCount:  host_rx_count, };
        self._cycle_trace_len += 1;
    }

    // Step cycle
    pub fn step_cycle(&mut self)
    {
        let (d0, d1) = self.prepare_cycle_inputs();
        self.record_link_stats(&d0, &d1);

        self._fabrics[0].step(&d0.valid, &d0.data, &d0.ready);
        self._fabrics[1].step(&d1.valid, &d1.data, &d1.ready);

        self.record_queue_high_water();
        self.capture_cycle_trace(&d0, &d1);
        self._cycle_count += 1;
    }

    // Advance the simulation state
    pub fn advance(&mut self, ticks: u32) -> u64
    {
        USeg::FromLen(ticks).Traverse(|_| {
            self.step_cycle();
        });
        self._cycle_count
    }
    /// Advance independent fabrics concurrently without changing per-fabric cycle order.
    /// This is intentionally separate from single-fabric die scheduling.
    pub fn AdvanceIndependent<'a>(fabrics: MutArr<'a, KarstFabric>, ticks: u32, workers: u32)
    {
        if fabrics.IsEmpty() || ticks == 0 {
            return;
        }
        let worker_count = workers.max(1).min(fabrics.Len());
        Self::AdvancePartition(fabrics, ticks, worker_count);
    }
    /// Advance independent fabrics concurrently with CPU core affinity mask pinning.
    pub fn AdvanceIndependentWithAffinity<'a>(
        mut fabrics: MutArr<'a, KarstFabric>, ticks: u32,
        affinities: Arr<'a, crate::stalks::affinity::CpuCoreMask>,
    )
    {
        if fabrics.IsEmpty() || ticks == 0 {
            return;
        }
        let     fabricLen = fabrics.Len();
        std::thread::scope( |scope| {
            let     mut i = 0u32;
            while i < fabricLen {
                let     mask = affinities.Get( i).copied().unwrap_or( crate::stalks::affinity::CpuCoreMask::All());
                let     ( mut current, rest) = fabrics.SplitAt( 1);
                fabrics = rest;
                scope.spawn( move || {
                    crate::stalks::affinity::ApplyThreadAffinity( &mask);
                    current.GetMut( 0).expect( "fabric partition index is valid").Advance( ticks);
                });
                i += 1;
            }
        });
    }

    // Advance partition
    fn AdvancePartition(mut fabrics: MutArr<'_, KarstFabric>, ticks: u32, workers: u32)
    {
        if workers == 1 {
            USeg::FromLen(fabrics.Len()).Traverse(|i| {
                fabrics.GetMut(i).expect("fabric partition index is valid").Advance(ticks);
            });
            return;
        }
        let left_workers = workers / 2;
        let right_workers = workers - left_workers;
        let left_len = ((u64::from(fabrics.Len()) * u64::from(left_workers))
            / u64::from(workers)) as u32;
        let (left, right) = fabrics.SplitAt(left_len);
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || Self::AdvancePartition(left, ticks, left_workers));
            Self::AdvancePartition(right, ticks, right_workers);
            worker.join().expect("Karst fabric worker panicked");
        });
    }

    // Advance independent coro
    pub fn AdvanceIndependentCoro<'a>(fabrics: MutArr<'a, KarstFabric>, ticks: u32, workers: u32,
                                      chunk_ticks: u32)
    {
        if fabrics.IsEmpty() || ticks == 0 {
            return;
        }
        assert!(chunk_ticks > 0, "chunk_ticks must be positive");
        let workers = workers.max(1).min(fabrics.Len());
        let atelier = Atelier::New(workers);
        let mut chore_tree: Option<crate::heist::choretree::ChoreNode> = None;
        let ptr = fabrics.Data() as usize;

        USeg::FromLen(fabrics.Len()).Traverse(|i| {
            let worker = i % workers;
            let fabric_ptr = ptr + (i as usize * std::mem::size_of::<KarstFabric>());

            let chore =
                crate::heist::corochore::CoroChore::FromClosure("AdvanceFabricCoro",
                                                                move |yielder, _worker| {
                                                                    // SAFETY: each chore indexes a distinct `KarstFabric` element within the caller-scoped slice.
                                                                    let f = unsafe {
                                                                        &mut *(fabric_ptr
                                                                               as *mut KarstFabric)
                                                                    };
                                                                    let mut rem = ticks;
                                                                    while rem > 0 {
                                                                        let step =
                                                                            rem.min(chunk_ticks);
                                                                        f.Advance(step);
                                                                        rem -= step;
                                                                        if rem > 0 {
                                                                            yielder.Suspend(());
                                                                        }
                                                                    }
                                                                }).Require(worker);

            if let Some(tree) = chore_tree.take() {
                chore_tree = Some(tree | crate::heist::choretree::ChoreNode::from(chore));
            } else {
                chore_tree = Some(crate::heist::choretree::ChoreNode::from(chore));
            }
        });

        if let Some(tree) = chore_tree {
            atelier.MainMaestro().PostChoreTree(tree);
            atelier.DoLaunch();
        }
    }

    // Advance the current execution state
    #[inline]
    pub fn Advance(&mut self, ticks: u32) -> u64 { self.advance(ticks) }
}

//-------------------------------------------------------------------------------------------------
