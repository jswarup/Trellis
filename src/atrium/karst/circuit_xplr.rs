// circuit_xplr.rs ---------------------------------------------------------------------------------
//! Implements `fenst::xplr::CircuitXplr` and `fenst::xplr::Xplr` for Karst multi-die SoC fabrics,
//! dies, hosts, crossbar NoCs, memory channels, and near-memory VPUs.
//!
//! Architectural Topology:
//! - Top-Level Fascia / Karst Xplr Node (`KarstSystemCircuit`):
//!   Instantiates 8 Host processors (`Host 0..7`), 1 Karst Fabric Module (`KarstModule`),
//!   and 8 DDR5 memory channels (`MemChan 0..7`) at its first level of submodules.
//!   The Karst Fabric Module connects the Hosts to the DDR5 memory channels.
//! - Karst Fabric Module (`KarstFabricCircuit` / `KarstFabricXplr`):
//!   Contains the multi-die interconnect crossbar spanning 2 KarstHind dies (`Die 0` / `Die1Circuit`,
//!   `Die 1` / `Die2Circuit`) interconnected by 64-bit bidirectional inter-die links.
//! - KarstHind Die (`KarstDieCircuit` / `KarstDieXplr`):
//!   Houses the on-die crossbar NoC router connecting the die's host ports, memory channel ports,
//!   and inter-die links.
//! - DDR5 Memory Channel (`KarstMemChanCircuit`):
//!   Houses the DDR5 memory controller connected to its dedicated near-memory Vector Processing Unit (`VPU`).

use crate::fenst::xplr::{
    BranchXplr, CircuitXplr, PortDescriptor, PortDirection, PortSide, WireDescriptor, Xplr,
};
use crate::karst::fabric::KarstFabric;
use crate::silo::{Buff, Stash, USeg};

// Circuit hierarchy adapters exposing Karst systems, dies, hosts, and memory channels
// through port, wire, and child descriptors for the workbench.

//-------------------------------------------------------------------------------------------------
// System-Level Ports and Wires (Hosts <-> Karst Fabric Module <-> DDR5 Memory Channels)

// Build the external port descriptors for the system view
pub fn SystemPorts() -> Vec<PortDescriptor>
{
    vec![PortDescriptor::New("SysClk", PortDirection::In).WithSide(PortSide::West),
         PortDescriptor::New("Reset_n", PortDirection::In).WithSide(PortSide::West),
         PortDescriptor::New("Host_IO", PortDirection::In).WithSide(PortSide::West),
         PortDescriptor::New("Status", PortDirection::Out).WithSide(PortSide::East),
         PortDescriptor::New("Interrupt", PortDirection::Out).WithSide(PortSide::East),]
}

// System wires
pub fn SystemWires(root_name: &str, module_name: &str) -> Vec<WireDescriptor>
{
    let mut wires = Vec::new();

    USeg::FromLen(8).Traverse(|i| {
        let host_name = format!("Host {}", i);
        let chan_name = format!("MemChan {}", i);

        // Host <-> Karst Fabric Module
        wires.push(WireDescriptor::New(host_name.clone(), "Req", module_name, format!("Host_In_{}", i))
            .WithName(format!("HostReq_{}", i)));
        wires.push(WireDescriptor::New(module_name, format!("Host_Out_{}", i), host_name, "Resp")
            .WithName(format!("HostResp_{}", i))
            .AsFeedback());

        // Karst Fabric Module <-> DDR5 Memory Channel
        wires.push(WireDescriptor::New(module_name, format!("MC_Out_{}", i), chan_name.clone(), "Req")
            .WithName(format!("McReq_{}", i)));
        wires.push(WireDescriptor::New(chan_name, "Resp", module_name, format!("MC_In_{}", i))
            .WithName(format!("McResp_{}", i))
            .AsFeedback());
    });

    // Boundary connections
    wires.push(WireDescriptor::New(root_name, "SysClk", module_name, "SysClk"));
    wires.push(WireDescriptor::New(root_name, "Reset_n", module_name, "Reset_n"));
    wires.push(WireDescriptor::New(root_name, "Host_IO", module_name, "Host_IO"));
    wires.push(WireDescriptor::New(module_name, "Status", root_name, "Status"));
    wires.push(WireDescriptor::New(module_name, "Interrupt", root_name, "Interrupt"));

    wires
}

//-------------------------------------------------------------------------------------------------
// Fabric Module Ports and Wires (Multi-Die Interconnect)

// Build the port descriptors for the fabric view
pub fn FabricPorts() -> Vec<PortDescriptor>
{
    KarstModulePorts()
}

// Fabric wires
pub fn FabricWires() -> Vec<WireDescriptor>
{
    KarstModuleWires("KarstFabric", "Die 0", "Die 1")
}

// Karst module ports
pub fn KarstModulePorts() -> Vec<PortDescriptor>
{
    let mut ports = Vec::new();
    USeg::FromLen(8).Traverse(|i| {
                        ports.push(PortDescriptor::New(format!("Host_In_{}", i),
                                                       PortDirection::In)
                            .WithSide(PortSide::West));
                        ports.push(PortDescriptor::New(format!("Host_Out_{}", i),
                                                       PortDirection::Out)
                            .WithSide(PortSide::West));
                        ports.push(PortDescriptor::New(format!("MC_In_{}", i), PortDirection::In)
                            .WithSide(PortSide::East));
                        ports.push(PortDescriptor::New(format!("MC_Out_{}", i),
                                                       PortDirection::Out)
                            .WithSide(PortSide::East));
                    });
    ports.push(PortDescriptor::New("SysClk", PortDirection::In).WithSide(PortSide::West));
    ports.push(PortDescriptor::New("Reset_n", PortDirection::In).WithSide(PortSide::West));
    ports.push(PortDescriptor::New("Host_IO", PortDirection::In).WithSide(PortSide::West));
    ports.push(PortDescriptor::New("Status", PortDirection::Out).WithSide(PortSide::East));
    ports.push(PortDescriptor::New("Interrupt", PortDirection::Out).WithSide(PortSide::East));
    ports
}

// Karst module wires
pub fn KarstModuleWires(root_name: &str, die1_name: &str, die2_name: &str) -> Vec<WireDescriptor>
{
    let mut wires = Vec::new();

    // Die 1 connects to KarstModule Host ports 0..3 and MC ports 0..3
    USeg::FromLen(4).Traverse(|i| {
        wires.push(WireDescriptor::New(root_name, format!("Host_In_{}", i), die1_name, format!("Host_In_{}", i))
            .WithName(format!("ModHostIn_{}", i)));
        wires.push(WireDescriptor::New(die1_name, format!("Host_Out_{}", i), root_name, format!("Host_Out_{}", i))
            .WithName(format!("ModHostOut_{}", i))
            .AsFeedback());
        wires.push(WireDescriptor::New(die1_name, format!("MC_Out_{}", i), root_name, format!("MC_Out_{}", i))
            .WithName(format!("ModMcOut_{}", i)));
        wires.push(WireDescriptor::New(root_name, format!("MC_In_{}", i), die1_name, format!("MC_In_{}", i))
            .WithName(format!("ModMcIn_{}", i))
            .AsFeedback());
    });

    // Die 2 connects to KarstModule Host ports 4..7 and MC ports 4..7
    USeg::FromLen(4).Traverse(|i| {
        wires.push(WireDescriptor::New(root_name, format!("Host_In_{}", 4 + i), die2_name, format!("Host_In_{}", i))
            .WithName(format!("ModHostIn_{}", 4 + i)));
        wires.push(WireDescriptor::New(die2_name, format!("Host_Out_{}", i), root_name, format!("Host_Out_{}", 4 + i))
            .WithName(format!("ModHostOut_{}", 4 + i))
            .AsFeedback());
        wires.push(WireDescriptor::New(die2_name, format!("MC_Out_{}", i), root_name, format!("MC_Out_{}", 4 + i))
            .WithName(format!("ModMcOut_{}", 4 + i)));
        wires.push(WireDescriptor::New(root_name, format!("MC_In_{}", 4 + i), die2_name, format!("MC_In_{}", i))
            .WithName(format!("ModMcIn_{}", 4 + i))
            .AsFeedback());
    });

    // Inter-die bidirectional physical links between Die 1 and Die 2
    wires.push(WireDescriptor::New(die1_name, "InterDie_Tx", die2_name, "InterDie_Rx")
        .WithName("InterDie_Link_1_2")
        .WithWidth(64));
    wires.push(WireDescriptor::New(die2_name, "InterDie_Tx", die1_name, "InterDie_Rx")
        .WithName("InterDie_Link_2_1")
        .WithWidth(64));

    wires
}

//-------------------------------------------------------------------------------------------------
// Intra-Die Ports, Wires, and Submodules

// Build the host-facing ports for an individual die
pub fn DiePorts() -> Vec<PortDescriptor>
{
    let mut ports = Vec::new();
    USeg::FromLen(4).Traverse(|i| {
        ports.push(PortDescriptor::New(format!("Host_In_{}", i), PortDirection::In)
            .WithSide(PortSide::West));
        ports.push(PortDescriptor::New(format!("Host_Out_{}", i), PortDirection::Out)
            .WithSide(PortSide::West));
        ports.push(PortDescriptor::New(format!("MC_In_{}", i), PortDirection::In)
            .WithSide(PortSide::East));
        ports.push(PortDescriptor::New(format!("MC_Out_{}", i), PortDirection::Out)
            .WithSide(PortSide::East));
    });
    ports.push(PortDescriptor::New("InterDie_Rx", PortDirection::In)
        .WithType(64, "KarstLink")
        .WithSide(PortSide::East));
    ports.push(PortDescriptor::New("InterDie_Tx", PortDirection::Out)
        .WithType(64, "KarstLink")
        .WithSide(PortSide::East));
    ports
}

// Die wires
pub fn DieWires(die_id: u32, die_name: &str) -> Vec<WireDescriptor>
{
    let noc_name = format!("NoC {}", die_id);
    let mut wires = Vec::new();

    USeg::FromLen(4).Traverse(|i| {
        // Boundary Host ports <-> on-die NoC crossbar
        wires.push(WireDescriptor::New(die_name, format!("Host_In_{}", i), noc_name.clone(), format!("Host_In_{}", i))
            .WithName(format!("DieHostIn_{}", i)));
        wires.push(WireDescriptor::New(noc_name.clone(), format!("Host_Out_{}", i), die_name, format!("Host_Out_{}", i))
            .WithName(format!("DieHostOut_{}", i))
            .AsFeedback());

        // on-die NoC crossbar <-> Boundary MC ports
        wires.push(WireDescriptor::New(noc_name.clone(), format!("MC_Out_{}", i), die_name, format!("MC_Out_{}", i))
            .WithName(format!("DieMcOut_{}", i)));
        wires.push(WireDescriptor::New(die_name, format!("MC_In_{}", i), noc_name.clone(), format!("MC_In_{}", i))
            .WithName(format!("DieMcIn_{}", i))
            .AsFeedback());
    });

    // Boundary InterDie ports <-> on-die NoC crossbar
    wires.push(WireDescriptor::New(die_name, "InterDie_Rx", noc_name.clone(), "InterDie_In")
        .WithName("DieInterDie_Rx")
        .WithWidth(64));
    wires.push(WireDescriptor::New(noc_name, "InterDie_Out", die_name, "InterDie_Tx")
        .WithName("DieInterDie_Tx")
        .WithWidth(64));

    wires
}

// Die submodules
pub fn DieSubmodules(die_id: u32) -> Vec<Box<dyn CircuitXplr + 'static>>
{
    vec![Box::new(KarstComponentXplr::NewNoc(die_id))]
}

//-------------------------------------------------------------------------------------------------
// Top-Level KarstFabric Circuit Explorer (Multi-Die Fabric View)

/// Borrowed circuit explorer exposing a live Karst fabric and its two dies.
pub struct KarstFabricXplr<'a>
{
    _fabric: &'a KarstFabric,
}

impl<'a> KarstFabricXplr<'a>
{
    // Construct KarstFabricXplr
    pub fn New(fabric: &'a KarstFabric) -> Self { Self { _fabric: fabric } }

    pub fn Fabric(&self) -> &'a KarstFabric { self._fabric }
}

impl Xplr for KarstFabricXplr<'_>
{
    fn Name(&self) -> &str { "KarstFabric" }

    fn Path(&self) -> &str { "karst://fabric" }

    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl CircuitXplr for KarstFabricXplr<'_>
{
    fn ComponentType(&self) -> &str { "SoC Fabric (Multi-Die)" }

    fn Ports(&self) -> Vec<PortDescriptor> { FabricPorts() }

    fn Wires(&self) -> Vec<WireDescriptor> { FabricWires() }

    // Build borrowed circuit explorers for the two fabric dies
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
    {
        vec![Box::new(KarstDieXplr::New(self._fabric, 0)),
             Box::new(KarstDieXplr::New(self._fabric, 1)),]
    }
}

//-------------------------------------------------------------------------------------------------
// Karst Die (KarstHind Memory Fabric Die) Circuit Explorer (Borrowed Reference)

/// Circuit explorer borrowing the fabric and identifying one die by its index and path.
pub struct KarstDieXplr<'a>
{
    _fabric: &'a KarstFabric,
    _die_id: u32,
    _name:   String,
    _path:   String,
}

impl<'a> KarstDieXplr<'a>
{
    // Construct KarstDieXplr
    pub fn New(fabric: &'a KarstFabric, die_id: u32) -> Self
    {
        Self { _fabric: fabric,
               _die_id: die_id,
               _name:   format!("Die {}", die_id),
               _path:   format!("karst://fabric/die{}", die_id), }
    }

    pub fn DieId(&self) -> u32 { self._die_id }
}

impl Xplr for KarstDieXplr<'_>
{
    fn Name(&self) -> &str { &self._name }

    fn Path(&self) -> &str { &self._path }

    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl CircuitXplr for KarstDieXplr<'_>
{
    fn ComponentType(&self) -> &str { "KarstHind Die" }

    fn Ports(&self) -> Vec<PortDescriptor> { DiePorts() }

    fn Wires(&self) -> Vec<WireDescriptor> { DieWires(self._die_id, self.Name()) }

    // Build the circuit submodules for the selected die
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
    {
        DieSubmodules(self._die_id).into_iter()
                                   .map(|s| s as Box<dyn CircuitXplr + '_>)
                                   .collect()
    }
}

//-------------------------------------------------------------------------------------------------
// Karst Leaf Component (Host, NoC, VPU)

/// Leaf circuit explorer owning the name, path, component kind, and port descriptors.
pub struct KarstComponentXplr
{
    _name:  String,
    _path:  String,
    _kind:  &'static str,
    _ports: Vec<PortDescriptor>,
}

impl KarstComponentXplr
{
    // Construct host
    pub fn NewHost(id: u32) -> Self
    {
        Self::NewHostWithPath(id, format!("karst://fabric/host/{}", id))
    }

    // Construct host with path
    pub fn NewHostWithPath(id: u32, path: String) -> Self
    {
        Self { _name:  format!("Host {}", id),
               _path:  path,
               _kind:  "KarstFore Host",
               _ports: vec![PortDescriptor::New("Req", PortDirection::Out).WithSide(PortSide::East),
                            PortDescriptor::New("Resp", PortDirection::In).WithSide(PortSide::East),], }
    }

    // Construct noc
    pub fn NewNoc(die_id: u32) -> Self
    {
        Self::NewNocWithPath(die_id, format!("karst://fabric/noc/{}", die_id))
    }

    // Construct noc with path
    pub fn NewNocWithPath(die_id: u32, path: String) -> Self
    {
        let mut ports = Vec::new();
        USeg::FromLen(4).Traverse(|i| {
                            ports.push(PortDescriptor::New(format!("Host_In_{}", i),
                                                           PortDirection::In)
                                .WithSide(PortSide::West));
                            ports.push(PortDescriptor::New(format!("Host_Out_{}", i),
                                                           PortDirection::Out)
                                .WithSide(PortSide::West));
                            ports.push(PortDescriptor::New(format!("MC_In_{}", i),
                                                           PortDirection::In)
                                .WithSide(PortSide::East));
                            ports.push(PortDescriptor::New(format!("MC_Out_{}", i),
                                                           PortDirection::Out)
                                .WithSide(PortSide::East));
                        });
        ports.push(PortDescriptor::New("InterDie_In", PortDirection::In).WithSide(PortSide::East));
        ports.push(PortDescriptor::New("InterDie_Out", PortDirection::Out).WithSide(PortSide::East));
        ports.push(PortDescriptor::New("Fabric_In", PortDirection::In).WithSide(PortSide::West));
        ports.push(PortDescriptor::New("Fabric_Out", PortDirection::Out).WithSide(PortSide::East));

        Self { _name:  format!("NoC {}", die_id),
               _path:  path,
               _kind:  "MemFabric Crossbar",
               _ports: ports, }
    }

    // Construct mem chan
    pub fn NewMemChan(id: u32) -> Self
    {
        Self::NewMemChanWithPath(id, format!("karst://fabric/memchan/{}", id))
    }

    // Construct mem chan with path
    pub fn NewMemChanWithPath(id: u32, path: String) -> Self
    {
        Self { _name:  format!("MemChan {}", id),
               _path:  path,
               _kind:  "DDR5 Controller",
               _ports: vec![PortDescriptor::New("Req", PortDirection::In).WithSide(PortSide::West),
                            PortDescriptor::New("Resp", PortDirection::Out).WithSide(PortSide::West),
                            PortDescriptor::New("Vpu_Out", PortDirection::Out).WithSide(PortSide::East),
                            PortDescriptor::New("Vpu_In", PortDirection::In).WithSide(PortSide::East),], }
    }

    // Construct vpu
    pub fn NewVpu(id: u32) -> Self
    {
        Self::NewVpuWithPath(id, format!("karst://fabric/vpu/{}", id))
    }

    // Construct vpu with path
    pub fn NewVpuWithPath(id: u32, path: String) -> Self
    {
        Self { _name:  format!("VPU {}", id),
               _path:  path,
               _kind:  "Near-Memory VPU",
               _ports: vec![PortDescriptor::New("Stream_In", PortDirection::In).WithSide(PortSide::West),
                            PortDescriptor::New("Writeback_Out", PortDirection::Out).WithSide(PortSide::West),], }
    }
}

impl Xplr for KarstComponentXplr
{
    fn Name(&self) -> &str { &self._name }

    fn Path(&self) -> &str { &self._path }

    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl CircuitXplr for KarstComponentXplr
{
    fn ComponentType(&self) -> &str { self._kind }

    fn Ports(&self) -> Vec<PortDescriptor> { self._ports.clone() }

    fn Wires(&self) -> Vec<WireDescriptor> { Vec::new() }

    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>> { Vec::new() }
}

//-------------------------------------------------------------------------------------------------
// DDR5 Memory Channel Circuit Explorer (Contains near-memory VPU)

/// Memory-channel circuit explorer carrying the channel ID and its hierarchy path.
#[derive(Clone)]
pub struct KarstMemChanCircuit
{
    _id:   u32,
    _name: String,
    _path: String,
}

impl KarstMemChanCircuit
{
    // Construct KarstMemChanCircuit
    pub fn New(id: u32) -> Self { Self::NewWithPath(id, format!("karst://fabric/memchan/{}", id)) }

    // Construct with path
    pub fn NewWithPath(id: u32, path: impl Into<String>) -> Self
    {
        Self { _id:   id,
               _name: format!("MemChan {}", id),
               _path: path.into(), }
    }

    pub fn Id(&self) -> u32 { self._id }
}

impl Xplr for KarstMemChanCircuit
{
    fn Name(&self) -> &str { &self._name }
    fn Path(&self) -> &str { &self._path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl BranchXplr for KarstMemChanCircuit
{
    // Build the child explorer for the memory channel's VPU
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = Stash::New();
        let vpu_path = format!("{}/VPU {}", self._path, self._id);
        stash.Push(Box::new(KarstComponentXplr::NewVpuWithPath(self._id, vpu_path))
                   as Box<dyn Xplr>);
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(1) }
}

impl CircuitXplr for KarstMemChanCircuit
{
    fn ComponentType(&self) -> &str { "DDR5 Memory Channel" }

    fn Ports(&self) -> Vec<PortDescriptor>
    {
        vec![PortDescriptor::New("Req", PortDirection::In).WithSide(PortSide::West),
             PortDescriptor::New("Resp", PortDirection::Out).WithSide(PortSide::West),
             PortDescriptor::New("Vpu_Out", PortDirection::Out).WithSide(PortSide::East),
             PortDescriptor::New("Vpu_In", PortDirection::In).WithSide(PortSide::East),]
    }

    // Build the stream connections between the memory channel and its VPU
    fn Wires(&self) -> Vec<WireDescriptor>
    {
        let vpu_name = format!("VPU {}", self._id);
        vec![
            WireDescriptor::New(&self._name, "Vpu_Out", vpu_name.clone(), "Stream_In")
                .WithName(format!("VpuStream_{}", self._id)),
            WireDescriptor::New(vpu_name, "Writeback_Out", &self._name, "Vpu_In")
                .WithName(format!("VpuWriteback_{}", self._id)),
        ]
    }

    // Build the memory channel's circuit submodule explorer
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
    {
        let vpu_path = format!("{}/VPU {}", self._path, self._id);
        vec![Box::new(KarstComponentXplr::NewVpuWithPath(self._id, vpu_path))]
    }
}

//-------------------------------------------------------------------------------------------------
// Karst Fabric Module (`KarstModule`) Circuit Explorer
//
// The central multi-die fabric module interconnecting Hosts to DDR5 Memory Channels.
// Contains 2 KarstHind dies connected by 64-bit inter-die links.

/// Owned circuit descriptor exposing the fabric's ports, wires, and die hierarchy.
#[derive(Clone)]
pub struct KarstFabricCircuit
{
    _name: String,
    _path: String,
}

impl KarstFabricCircuit
{
    // Construct KarstFabricCircuit
    pub fn New() -> Self { Self::NewNamed("KarstModule", "example://Karst/System/KarstModule") }

    // Construct named
    pub fn NewNamed(name: impl Into<String>, path: impl Into<String>) -> Self
    {
        Self { _name: name.into(),
               _path: path.into(), }
    }
}

impl Default for KarstFabricCircuit
{
    // Construct the default KarstFabricCircuit
    fn default() -> Self { Self::New() }
}

impl Xplr for KarstFabricCircuit
{
    fn Name(&self) -> &str { &self._name }
    fn Path(&self) -> &str { &self._path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl BranchXplr for KarstFabricCircuit
{
    // Build the two die explorers beneath the fabric branch
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = Stash::New();
        let die1_path = format!("{}/Die1Circuit", self._path);
        let die2_path = format!("{}/Die2Circuit", self._path);
        stash.Push(Box::new(KarstDieCircuit::NewWithLabel(0, "Die1Circuit", die1_path))
                   as Box<dyn Xplr>);
        stash.Push(Box::new(KarstDieCircuit::NewWithLabel(1, "Die2Circuit", die2_path))
                   as Box<dyn Xplr>);
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(2) }
}

impl CircuitXplr for KarstFabricCircuit
{
    fn ComponentType(&self) -> &str { "Karst Fabric Module" }

    fn Ports(&self) -> Vec<PortDescriptor> { KarstModulePorts() }

    // Build the wires connecting the two dies within the fabric
    fn Wires(&self) -> Vec<WireDescriptor> { KarstModuleWires(&self._name, "Die1Circuit", "Die2Circuit") }

    // Build owned circuit descriptors for both fabric dies
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
    {
        let die1_path = format!("{}/Die1Circuit", self._path);
        let die2_path = format!("{}/Die2Circuit", self._path);
        vec![Box::new(KarstDieCircuit::NewWithLabel(0, "Die1Circuit", die1_path)),
             Box::new(KarstDieCircuit::NewWithLabel(1, "Die2Circuit", die2_path)),]
    }
}

//-------------------------------------------------------------------------------------------------
// Karst Die (KarstHind Memory Fabric Die) Circuit Explorer

/// Owned circuit descriptor for a die, carrying its index, name, and hierarchy path.
#[derive(Clone)]
pub struct KarstDieCircuit
{
    _die_id: u32,
    _name:   String,
    _path:   String,
}

impl KarstDieCircuit
{
    // Construct KarstDieCircuit
    pub fn New(die_id: u32) -> Self
    {
        let name = if die_id == 0 {
            "Die1Circuit"
        } else {
            "Die2Circuit"
        };
        let path = if die_id == 0 {
            "example://Karst/System/KarstModule/Die1Circuit".to_string()
        } else {
            "example://Karst/System/KarstModule/Die2Circuit".to_string()
        };
        Self::NewWithLabel(die_id, name, path)
    }

    // Construct with label
    pub fn NewWithLabel(die_id: u32, name: impl Into<String>, path: impl Into<String>) -> Self
    {
        Self { _die_id: die_id,
               _name:   name.into(),
               _path:   path.into(), }
    }

    pub fn DieId(&self) -> u32 { self._die_id }
}

impl Xplr for KarstDieCircuit
{
    fn Name(&self) -> &str { &self._name }
    fn Path(&self) -> &str { &self._path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl BranchXplr for KarstDieCircuit
{
    // Build the die's component explorers under their hierarchy paths
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = Stash::New();
        let noc_name = format!("NoC {}", self._die_id);
        let noc_path = format!("{}/{}", self._path, noc_name);
        stash.Push(Box::new(KarstComponentXplr::NewNocWithPath(self._die_id, noc_path))
                   as Box<dyn Xplr>);
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(1) }
}

impl CircuitXplr for KarstDieCircuit
{
    fn ComponentType(&self) -> &str { "KarstHind Die" }
    fn Ports(&self) -> Vec<PortDescriptor> { DiePorts() }

    // Build the wire descriptors for the selected die
    fn Wires(&self) -> Vec<WireDescriptor> { DieWires(self._die_id, &self._name) }

    // Build circuit submodules for the selected die
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
    {
        DieSubmodules(self._die_id).into_iter()
                                   .map(|s| s as Box<dyn CircuitXplr + '_>)
                                   .collect()
    }
}

//-------------------------------------------------------------------------------------------------
// Top-Level Karst System Circuit Explorer (`example://Karst/System`)
//
// At its first level of submodules, instantiates:
// 1. Hosts 0..7 (`KarstFore Host`)
// 2. Karst Fabric Module (`KarstModule`)
// 3. DDR5 Memory Channels 0..7 (`MemChan 0..7`)
// The Karst Fabric Module connects Hosts to DDR5 Memory Channels.

/// Stateless root circuit explorer describing the Karst system topology.
#[derive(Clone, Default)]
pub struct KarstSystemCircuit;

impl KarstSystemCircuit
{
    // Construct KarstSystemCircuit
    pub fn New() -> Self { Self }
}

impl Xplr for KarstSystemCircuit
{
    fn Name(&self) -> &str { "Karst" }
    fn Path(&self) -> &str { "example://Karst/System" }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
    fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
}

impl BranchXplr for KarstSystemCircuit
{
    // Build the system explorer children for hosts, fabric, and memory channels
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = Stash::New();

        // 1. Hosts 0..7
        USeg::FromLen(8).Traverse(|i| {
                            let path = format!("{}/Host {}", self.Path(), i);
                            stash.Push(Box::new(KarstComponentXplr::NewHostWithPath(i, path))
                                       as Box<dyn Xplr>);
                        });

        // 2. Karst Fabric Module
        let km_path = format!("{}/KarstModule", self.Path());
        stash.Push(Box::new(KarstFabricCircuit::NewNamed("KarstModule", km_path)) as Box<dyn Xplr>);

        // 3. DDR5 Memory Channels 0..7
        USeg::FromLen(8).Traverse(|i| {
                            let path = format!("{}/MemChan {}", self.Path(), i);
                            stash.Push(Box::new(KarstMemChanCircuit::NewWithPath(i, path))
                                       as Box<dyn Xplr>);
                        });

        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(17) }
}

impl CircuitXplr for KarstSystemCircuit
{
    fn ComponentType(&self) -> &str { "Multi-Die SoC System" }

    fn Ports(&self) -> Vec<PortDescriptor> { SystemPorts() }

    // Build the system-level wire descriptors
    fn Wires(&self) -> Vec<WireDescriptor> { SystemWires(self.Name(), "KarstModule") }

    // Build circuit descriptors for the system's hosts, fabric, and memory channels
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
    {
        let mut subs: Vec<Box<dyn CircuitXplr + '_>> = Vec::new();

        // 1. Hosts 0..7
        USeg::FromLen(8).Traverse(|i| {
                            let path = format!("{}/Host {}", self.Path(), i);
                            subs.push(Box::new(KarstComponentXplr::NewHostWithPath(i, path)));
                        });

        // 2. Karst Fabric Module
        let km_path = format!("{}/KarstModule", self.Path());
        subs.push(Box::new(KarstFabricCircuit::NewNamed("KarstModule", km_path)));

        // 3. DDR5 Memory Channels 0..7
        USeg::FromLen(8).Traverse(|i| {
                            let path = format!("{}/MemChan {}", self.Path(), i);
                            subs.push(Box::new(KarstMemChanCircuit::NewWithPath(i, path)));
                        });

        subs
    }
}

//-------------------------------------------------------------------------------------------------
