// examples_workspace/mod.rs ----------------------------------------------------------------------
//! Dedicated Examples Workspace: Gallery discovery, Heist-backed execution, run-owned
//! result trees, and integrated Circuit / Fresco / Waveform / Tree inspection.

pub mod view;
pub use view::{ViewExamplesSidebar, ViewExamplesWorkspace};

use crate::fascia::cask_view::{Cask2dAction, RunSchematic};
use crate::fascia::examples::ExampleCompletion;
use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState};
use crate::fascia::math_view::{FrescoAction, FrescoViewerState};
use crate::fascia::output::JobId;
use crate::fascia::plot2d::{Plot2dAction, Plot2dState};
use crate::fascia::properties::PropertiesState;
use crate::fascia::theme::ThemePalette;
use crate::fascia::waveform::{DaddaRecording, WaveformAction, WaveformState};
use crate::fenst::Xplr;
use crate::fenst::example::{ExampleOperationReview, XplrExample};
use crate::fenst::rube_resource::{IsRubeExampleUri, LABYRINTH_AFFINE_EXAMPLE_URI, OpenLabyrinthAffineSchematic};
use crate::fenst::waveform::{ParseWaveform, WaveformSignal};
use crate::silo::{Buff, IArr, Stash};
/// Compact sorted-key map backed by `Vec<(K, V)>` for small UI state tables.
pub struct IndexedMap<K, V>(Vec<(K, V)>);

impl<K: Ord, V> Default for IndexedMap<K, V>
{
    fn default() -> Self { return Self::new(); }
}

impl<K: Ord, V> IndexedMap<K, V>
{
    pub fn new() -> Self { return Self(Vec::new()); }
    pub fn contains_key(&self, key: &K) -> bool { return self.0.binary_search_by(|(k, _)| k.cmp(key)).is_ok(); }
    pub fn get(&self, key: &K) -> Option<&V>
    {
        return self.0.binary_search_by(|(k, _)| k.cmp(key)).ok().map(|idx| &self.0[idx].1);
    }
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V>
    {
        return self.0.binary_search_by(|(k, _)| k.cmp(key)).ok().map(|idx| &mut self.0[idx].1);
    }
    pub fn insert(&mut self, key: K, val: V) -> Option<V>
    {
        match self.0.binary_search_by(|(k, _)| k.cmp(&key)) {
            Ok(idx) => Some(std::mem::replace(&mut self.0[idx].1, val)),
            Err(idx) => {
                self.0.insert(idx, (key, val));
                None
            }
        }
    }
    pub fn values(&self) -> impl Iterator<Item = &V> { return self.0.iter().map(|(_, v)| v); }
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> { return self.0.iter_mut().map(|(_, v)| v); }
}

impl<K: Ord, V> std::ops::Index<&K> for IndexedMap<K, V>
{
    type Output = V;
    fn index(&self, key: &K) -> &Self::Output { return self.get(key).expect("no entry found for key"); }
}
use std::sync::Arc;

// Example catalog snapshots, execution history, review panels, and split-pane state.

//-------------------------------------------------------------------------------------------------

/// Curated presentation metadata for known `XplrExample` registrations.
#[derive(Debug, Clone, Copy)]
pub struct CatalogDescriptor
{
    pub suite:         &'static str,
    pub name:          &'static str,
    pub title:         &'static str,
    pub summary:       &'static str,
    pub featured_rank: Option<u8>,
}

static DESCRIPTORS: &[CatalogDescriptor] = &[
    CatalogDescriptor {
        suite: "Rube",
        name: "DaddaMultiplier4x4",
        title: "4x4 Dadda multiplier",
        summary: "Inspect gates, module hierarchy, and signal flow",
        featured_rank: Some(1),
    },
    CatalogDescriptor {
        suite: "Fresco",
        name: "FunctionPlotting2dAnd3d",
        title: "Function plotting in 2D and 3D",
        summary: "Explore curves and 3D heightfield surfaces",
        featured_rank: Some(2),
    },
    CatalogDescriptor {
        suite: "Fleck",
        name: "ExtrudeAndCsg3d",
        title: "Sketch extrusion and solid operations",
        summary: "Inspect the 3D geometry built from a sketch",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fenst",
        name: "SketchConstraintSolverIterativeRelaxationAndDocumentIntegration",
        title: "Sketch constraint solver & document integration",
        summary: "Inspect iterative constraint relaxation on a live sketch document",
        featured_rank: Some(3),
    },
    CatalogDescriptor {
        suite: "Crew",
        name: "HubTopology",
        title: "Hub topology",
        summary: "Follow a multicast and its routing replies",
        featured_rank: Some(4),
    },
    CatalogDescriptor {
        suite: "Karst",
        name: "System",
        title: "System circuit",
        summary: "Explore the top-level module hierarchy",
        featured_rank: Some(5),
    },
    CatalogDescriptor {
        suite: "Rube",
        name: "FullAdderExample",
        title: "Full adder",
        summary: "One-bit adder schematic with selectable gates and ports",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Rube",
        name: "Adder8Example",
        title: "8-bit ripple adder",
        summary: "Multi-bit adder schematic with hierarchy drill-down",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fresco",
        name: "SymbolicParsingAndDag",
        title: "Symbolic parsing, DAG & conditionals",
        summary: "Parsed expressions, shared DAG nodes, piecewise conditionals, checkpoints, and Flux JSON export",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fresco",
        name: "TensorsAndDifferentialCalculus",
        title: "Tensors & differential calculus",
        summary: "TensorShape roots, symbolic 2x2 Jacobian differentiation, and CompiledProgram bytecode evaluation",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fresco",
        name: "LeastSquaresOptimization",
        title: "Least-squares optimization",
        summary: "Levenberg-Marquardt solve on Rosenbrock with Reverse AD",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fenst",
        name: "FilesystemExplorer",
        title: "Filesystem explorer",
        summary: "Lazy directory tree with bounded file previews",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fenst",
        name: "XplrExampleProtocolDemo",
        title: "Protocol demo",
        summary: "Subsystem hierarchy and inspectable result leaves",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fascia",
        name: "VcdWaveformViewer",
        title: "Navigate a waveform",
        summary: "Step between clock transitions and inspect their times",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fleck",
        name: "SweptAndRevolvedSolids",
        title: "Swept, lofted & revolved solids",
        summary: "Inspect interactive 3D revolve, sweep, and loft solid meshes and topology metrics",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Fleck",
        name: "MechanicalHingeAndConstraintSolve",
        title: "Mechanical hinge & constraint solve",
        summary: "Inspect RTL-driven hinge and constraint-solver reset/retry VCD waveforms",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Flock",
        name: "CpuOutputPartitionExecutesInScopedHeistWorkers",
        title: "Partition writable output",
        summary: "Give three Heist workers disjoint ranges and join their writes",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Flux",
        name: "NativeFileGoldenAndTypedParity",
        title: "Round-trip a typed Flux file",
        summary: "Compare the same values in binary and text",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Heist",
        name: "HeistDAGExecutionExample",
        title: "Run dependent chores",
        summary: "Wait for two scheduled steps to complete in order",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Labyrinth",
        name: "AffineRubeReplayAndPublicationBudget",
        title: "Replay affine inference through Rube",
        summary: "Inspect the waveform for command acceptance, execution, and publication",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Labyrinth",
        name: "DecoderTrainsBelowUniformAndCheckpointsReplay",
        title: "Train and resume a byte decoder",
        summary: "Compare validation loss, replay a Flux checkpoint, and generate a continuation",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Python",
        name: "SessionGoldenWorkflowsParity",
        title: "Run a workbench session from Python",
        summary: "Open and inspect a document, submit a circuit job, and read its result",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Xeom",
        name: "PlateWallDiagnosis",
        title: "Analytic plate-wall diagnosis",
        summary: "Measure plane-to-cylinder clearance and 3D axis alignment without meshing",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Shard",
        name: "GrammarAndJsonRoundTrip",
        title: "Grammar & JSON round-trip",
        summary: "Parse nested JSON and populate typed Flux records",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Silo",
        name: "ContiguousCollectionsAndViews",
        title: "Contiguous collections & views",
        summary: "Explore Stash/Buff, Cast, Fifo, Stk, and Dset in one hierarchy",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Swarm",
        name: "SwarmVectorAddExample",
        title: "Dispatch a vector addition",
        summary: "Validate bindings, check the active range, and read completed CPU output",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Symph",
        name: "SymphPipelineExample",
        title: "Evaluate shared shader math",
        summary: "Project a point and inspect deterministic compute functions",
        featured_rank: None,
    },
    CatalogDescriptor {
        suite: "Zephyr",
        name: "CosimHarnessLockstepAndMmio",
        title: "Step a guest and a circuit in lockstep",
        summary: "Inspect MMIO port mapping, lockstep cycles, and constraint-solver fault handling",
        featured_rank: None,
    },
];

/// Resolved catalog entry preserving its original index in `XplrExample::Registered()`.
#[derive(Debug, Clone)]
pub struct CatalogItem
{
    pub catalog_index: usize,
    pub suite:         &'static str,
    pub name:          &'static str,
    pub uri:           String,
    pub title:         String,
    pub summary:       String,
    pub featured_rank: Option<u8>,
}

// Build catalog
pub(super) fn build_catalog(examples: &[&'static XplrExample]) -> Vec<CatalogItem>
{
    let mut items = Vec::with_capacity(examples.len());
    for (idx, ex) in examples.iter().enumerate() {
        let desc = DESCRIPTORS
            .iter()
            .find(|d| d.suite == ex.suite && d.name == ex.name);
        let uri = format!("example://{}/{}", ex.suite, ex.name);
        let title = desc.map(|d| d.title.to_string()).unwrap_or_else(|| ex.name.to_string());
        let summary = desc.map(|d| d.summary.to_string()).unwrap_or_else(|| uri.clone());
        let featured_rank = desc.and_then(|d| d.featured_rank);
        items.push(CatalogItem {
            catalog_index: idx,
            suite: ex.suite,
            name: ex.name,
            uri,
            title,
            summary,
            featured_rank,
        });
    }
    return items;
}

//-------------------------------------------------------------------------------------------------

/// Active screen inside the Examples Workspace tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceScreen
{
    Gallery,
    Detail(usize),
    Run(u64),
}

pub(super) const EXAMPLE_RUN_LINK_PREFIX: &str = "example-run://";
pub(super) const FULL_ADDER_EXAMPLE_URI: &str = "example://Rube/FullAdderExample";
pub(super) const EXAMPLE_SEARCH_ID: &str = "examples-workspace-search";

/// Active renderer mode inside an example's Detail screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailViewMode
{
    Schematic,
    MathView,
    Plot2d,
    Plot3d,
    ResultTree,
    Waveform,
    OperationReview,
}

/// Lifecycle state of an example run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExampleRunStatus
{
    Running,
    Passed,
    Failed(String),
}

/// Owned tree node stored inside a completed `ExampleRunRecord`.
pub struct RunTreeNode
{
    pub xplr:     Box<dyn Xplr>,
    pub children: Option<Result<Vec<u32>, String>>,
    pub expanded: bool,
    pub preview:  Option<String>,
}

/// Complete state and cached derived views for one example execution.
pub struct ExampleRunRecord
{
    pub run_id:          u64,
    pub catalog_index:   usize,
    pub uri:             String,
    pub title:           String,
    pub job_id:          JobId,
    pub status:          ExampleRunStatus,
    pub nodes:           Vec<RunTreeNode>,
    pub selected_node:   u32,
    pub inspector_open:  bool,
    pub view_mode:       DetailViewMode,
    pub schematic:       Option<RunSchematic>,
    pub fresco:          Option<FrescoViewerState>,
    pub plot_2d:         Option<Plot2dState>,
    pub plot_3d:         Option<GeometryViewerState>,
    pub waveform:        Option<WaveformState>,
    _PendingRecording:  Option<JobId>,
    pub(super) _Recording:         Option<(JobId, Arc<DaddaRecording>)>,
    pub(super) _RecordingError:    Option<String>,
    pub(super) _SplitRatio:        f32,
    pub(super) _SimRounds:         u32,
}

impl ExampleRunRecord
{
    pub(super) fn OperationReview(&self) -> Option<&ExampleOperationReview>
    {
        return self.nodes.first()?.xplr.AsAny()?.downcast_ref();
    }

    // Check that a completed circuit example has a schematic and no pending recording
    pub(super) fn CanRecordDadda(&self) -> bool
    {
        return IsRubeExampleUri(&self.uri) && matches!(self.status, ExampleRunStatus::Passed)
            && self.schematic.is_some() && self._PendingRecording.is_none();
    }

    pub(super) fn SimRounds(&self) -> u32 { return self._SimRounds; }

    pub(super) fn SetSimRounds(&mut self, rounds: u32) { self._SimRounds = rounds; }

    // Adjust split
    pub(super) fn AdjustSplit(&mut self, delta: f32)
    {
        self._SplitRatio = (self._SplitRatio + delta).clamp(0.20, 0.80);
    }

    pub(super) fn PendingRecording(&self) -> Option<JobId> { return self._PendingRecording; }

    // Begin recording
    pub(super) fn BeginRecording(&mut self, jobId: JobId)
    {
        self._PendingRecording = Some(jobId);
        self._RecordingError = None;
    }

    // Finish recording
    pub(super) fn FinishRecording(&mut self, jobId: JobId, error: Option<String>) -> bool
    {
        if self._PendingRecording != Some(jobId) {
            return false;
        }
        self._PendingRecording = None;
        self._RecordingError = error;
        return true;
    }

    // Show recording
    pub(super) fn ShowRecording(&mut self, jobId: JobId, recording: Arc<DaddaRecording>)
    {
        let     isNew = self._Recording.as_ref().is_none_or(|(current, _)| *current != jobId);
        let     mut prevBindings = Vec::new();
        if isNew {
            if self._SimRounds > 1 && let Some(prev) = &self.waveform {
                prev.Bindings().Traverse(|b| {
                    prevBindings.push((b.Signal, b.Scope.clone(), b.Net.clone()));
                });
            }
            self.waveform = Some(recording.View());
            self._Recording = Some((jobId, recording));
        }
        self.view_mode = DetailViewMode::Schematic;
        if isNew {
            if prevBindings.is_empty() {
                self.SeedTopLevelProbes();
            } else if let Some(waveform) = &mut self.waveform {
                crate::silo::Arr::from(prevBindings.as_slice()).Traverse(|(signal, scope, net)| {
                    waveform.Bind(*signal, scope.clone(), net.clone());
                });
            }
        }
        self.ProbeSelection();
    }

    // Resolve a schematic module port to its corresponding recorded waveform signal
    fn RecordedSignal(&self, module: &str, port: &str) -> Option<(&dyn WaveformSignal, u64)>
    {
        let     path = &self.schematic.as_ref()?.Viewer().uri;
        let     waveform = self.waveform.as_ref()?;
        let     scope = if let Some(root) = self.nodes.first().and_then(|n| n.xplr.Circuit()) {
            let     relative = path.strip_prefix(root.Path())?;
            let     mut s = format!("{}{}", root.Name(), relative.replace('/', "."));
            let     visibleModule = relative.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(root.Name());
            if module != visibleModule {
                s.push('.');
                s.push_str(module);
            }
            s
        } else {
            module.to_string()
        };
        let     name = format!("{scope}.{port}");
        let     model = waveform.Model();
        let     signal = model.Signal(model.FindSignal(&name)).filter(|signal| signal.FullName() == name)?;
        return Some((signal, waveform.CursorTime()));
    }

    // Seed top level probes
    fn  SeedTopLevelProbes( &mut self)
    {
        let     mut seeds: Vec<(u32, String, String)> = Vec::new();
        if let (Some( schematic), Some( waveform)) = (&self.schematic, &self.waveform)
        {
            if let Some( root) = self.nodes.first().and_then( |n| n.xplr.Circuit())
            {
                let     topModule = root.Name();
                let     rootScope = root.Path().to_string();
                let     ports = root.Ports();
                crate::silo::Arr::from( ports.as_slice()).Traverse( |port| {
                    let     sigName = format!( "{}.{}", topModule, port.name);
                    let     index = waveform.Model().FindSignal( &sigName);
                    if index >= waveform.Model().SignalCount()
                        || !waveform.Model().Signal( index).is_some_and( |s| s.FullName() == sigName)
                    {
                        return;
                    }
                    let     net = if schematic.Viewer().uri == rootScope
                        && let Some( layout) = &schematic.Viewer().layout
                        && let Some( wire) = layout.Wires().iter().find( |w|
                            (w.DriverModule() == topModule && w.DriverPort() == port.name)
                            || (w.SinkModule() == topModule && w.SinkPort() == port.name))
                    {
                        wire.NetName().to_string()
                    } else {
                        port.name.clone()
                    };
                    if !seeds.iter().any( |(existing, _, _)| *existing == index)
                    {
                        seeds.push( (index, rootScope.clone(), net));
                    }
                });
            }
            else if let Some( layout) = &schematic.Viewer().layout
            {
                let     scope = schematic.Viewer().uri.clone();
                crate::silo::Arr::from( layout.Pins()).Traverse( |pin| {
                    let     sigName = format!( "{}.{}", pin.ModuleName(), pin.PortName());
                    let     index = waveform.Model().FindSignal( &sigName);
                    if index < waveform.Model().SignalCount()
                        && waveform.Model().Signal( index).is_some_and( |s| s.FullName() == sigName)
                        && !seeds.iter().any( |(existing, _, _)| *existing == index)
                    {
                        seeds.push( (index, scope.clone(), pin.NetName().to_string()));
                    }
                });
            }
        }
        if let Some( waveform) = &mut self.waveform
        {
            crate::silo::Arr::from( seeds.as_slice()).Traverse( |(signal, scope, net)| {
                waveform.Bind( *signal, scope.clone(), net.clone());
            });
        }
    }

    // Probe selection
    fn  ProbeSelection( &mut self)
    {
        let     binding = (|| {
            let     view = self.schematic.as_ref()?.Viewer();
            let     net = view.SelectedPin().map( |p| p.NetName()).or_else( || view.SelectedNet())?;
            let     wire = view.layout.as_ref()?.Wires().iter().find( |w| w.NetName() == net)?;
            let     (module, port) = if let Some(root) = self.nodes.first().and_then(|n| n.xplr.Circuit())
                && view.uri == root.Path() && wire.SinkModule() == root.Name()
            {
                (wire.SinkModule(), wire.SinkPort())
            } else {
                (wire.DriverModule(), wire.DriverPort())
            };
            let     (signal, _) = self.RecordedSignal( module, port)?;
            let     index = self.waveform.as_ref()?.Model().FindSignal( signal.FullName());
            return Some( (index, view.uri.clone(), net.to_string()));
        })();
        if let Some( (signal, scope, net)) = binding && let Some( waveform) = &mut self.waveform
        {
            waveform.Bind( signal, scope, net);
        }
        self.SyncReadouts();
    }

    // Update waveform
    pub(super) fn   UpdateWaveform( &mut self, action: WaveformAction)
    {
        let     select = matches!( action, WaveformAction::SelectSignal( _));
        if let Some( waveform) = &mut self.waveform { waveform.Update( action); }
        if select && let (Some( waveform), Some( schematic)) = (&self.waveform, &mut self.schematic)
        {
            waveform.Bindings().Traverse( |binding| {
                if binding.Signal == waveform.SelectedSignal() && binding.Scope == schematic.Viewer().uri
                {
                    schematic.Highlight( binding.Net.clone());
                }
            });
        }
        self.SyncReadouts();
    }

    // Sync readouts
    fn  SyncReadouts( &mut self)
    {
        if let Some( schematic) = &mut self.schematic
        {
            let     mut readouts = Stash::New();
            if let Some( waveform) = &self.waveform
            {
                waveform.Bindings().Traverse( |b| {
                    if b.Scope == schematic.Viewer().uri && let Some( signal) = waveform.Model().Signal( b.Signal)
                    {
                        readouts.Push( crate::fascia::cask_view::WireReadout {
                            Net: b.Net.clone(),
                            Value: waveform.Radix().Format( signal.ValueAt( waveform.CursorTime()), signal.Bits()),
                        });
                    }
                });
            }
            schematic.SetReadouts( readouts.IntoBuff());
        }
    }
}

/// Actions emitted by the Examples Workspace UI.
#[derive(Debug, Clone)]
pub enum ExamplesWorkspaceAction
{
    SearchChanged(String),
    SelectSuite(Option<String>),
    ClearFilters,
    OpenDetail(usize),
    BackToGallery,
    RunExample(usize),
    SelectRun(u64),
    SwitchView(u64, DetailViewMode),
    ToggleNode(u64, u32),
    SelectNode(u64, u32),
    CloseInspector(u64),
    ViewRunDetails(JobId),
    RecordDaddaWaveform(u64),
    RestartSimulation(u64),
    ExtendSimulation(u64),
    AdjustSplit(u64, f32),
    Schematic(u64, Cask2dAction),
    MathView(u64, FrescoAction),
    Plot2d(u64, Plot2dAction),
    Plot3d(u64, GeometryAction),
    Waveform(u64, WaveformAction),
}

/// Persistent workspace state owned by `AppState` (survives tab close/reopen).
pub struct ExamplesWorkspaceState
{
    _Examples:          Vec<&'static XplrExample>,
    pub(super) _Catalog:           Vec<CatalogItem>,
    pub screen:         WorkspaceScreen,
    pub search_query:   String,
    pub suite_filter:   Option<String>,
    pub active_run_id:  Option<u64>,
    pub runs:           IndexedMap<u64, ExampleRunRecord>,
    pub latest_by_uri:  IndexedMap<String, u64>,
    pub run_order:      Vec<u64>,
    _NextRunId:         u64,
    _DefaultSplitRatio: f32,
}

impl Default for ExamplesWorkspaceState
{
    // Construct the default ExamplesWorkspaceState
    fn default() -> Self { return Self::New(); }
}

impl ExamplesWorkspaceState
{
    // Construct ExamplesWorkspaceState
    pub fn New() -> Self
    {
        let reg = XplrExample::Registered();
        let mut examples = Vec::with_capacity(reg.Len() as usize);
        crate::silo::USeg::FromLen(reg.Len()).Traverse(|i| {
            examples.push(reg[i]);
        });
        let catalog = build_catalog(&examples);
        return Self {
            _Examples:     examples,
            _Catalog:      catalog,
            screen:        WorkspaceScreen::Gallery,
            search_query:  String::new(),
            suite_filter:  None,
            active_run_id: None,
            runs:          IndexedMap::new(),
            latest_by_uri: IndexedMap::new(),
            run_order:     Vec::new(),
            _NextRunId:    1,
            _DefaultSplitRatio: 0.55,
        };
    }

    pub fn CircuitSplit(&self) -> f32 { return self._DefaultSplitRatio; }

    pub fn SetCircuitSplit(&mut self, ratio: f32)
    {
        self._DefaultSplitRatio = ratio.clamp(0.20, 0.80);
    }

    pub fn Catalog(&self) -> &[CatalogItem] { return &self._Catalog; }

    pub fn ExampleAt(&self, catalog_idx: usize) -> Option<&'static XplrExample>
    {
        return self._Examples.get(catalog_idx).copied();
    }

    pub fn IsBusy(&self) -> bool { return self.active_run_id.is_some(); }

    // Allocate run
    pub fn AllocateRun(&mut self, catalog_idx: usize, job_id: JobId) -> Option<(u64, &'static XplrExample)>
    {
        if self.active_run_id.is_some() {
            return None;
        }
        let ex = *self._Examples.get(catalog_idx)?;
        let item = self._Catalog.get(catalog_idx)?;
        let run_id = self._NextRunId;
        self._NextRunId += 1;
        let record = ExampleRunRecord {
            run_id,
            catalog_index: catalog_idx,
            uri: item.uri.clone(),
            title: item.title.clone(),
            job_id,
            status: ExampleRunStatus::Running,
            nodes: Vec::new(),
            selected_node: u32::MAX,
            inspector_open: false,
            view_mode: DetailViewMode::ResultTree,
            schematic: None,
            fresco: None,
            plot_2d: None,
            plot_3d: None,
            waveform: None,
            _PendingRecording: None,
            _Recording: None,
            _RecordingError: None,
            _SplitRatio: self._DefaultSplitRatio,
            _SimRounds: 0,
        };
        self.runs.insert(run_id, record);
        self.latest_by_uri.insert(item.uri.clone(), run_id);
        self.run_order.push(run_id);
        self.active_run_id = Some(run_id);
        return Some((run_id, ex));
    }

    // Complete run
    pub fn CompleteRun(&mut self, run_id: u64, completion: ExampleCompletion, palette: &ThemePalette) -> bool
    {
        if self.active_run_id != Some(run_id) {
            return false;
        }
        let Some(rec) = self.runs.get_mut(&run_id) else {
            return false;
        };
        if !matches!(rec.status, ExampleRunStatus::Running) {
            return false;
        }
        let Some(result) = completion.Take() else {
            return false;
        };
        self.active_run_id = None;
        match result {
            Ok(root) => {
                let root_dyn: Box<dyn Xplr> = root;
                let circuit = root_dyn.Circuit();
                let has_circuit = circuit.is_some();
                if let Some(circuit) = circuit {
                    rec.schematic = Some(RunSchematic::New(circuit, *palette));
                    rec.view_mode = DetailViewMode::Schematic;
                } else if let Some(doc) = root_dyn.BuildFrescoDocument() {
                    rec.fresco = Some(FrescoViewerState::New(doc));
                    rec.view_mode = DetailViewMode::MathView;
                } else if let Some(asset) = root_dyn.BuildGeometryAsset() {
                    let mut geometry = GeometryViewerState::default();
                    geometry.Complete(Ok(Arc::new(asset)));
                    rec.plot_3d = Some(geometry);
                    rec.view_mode = DetailViewMode::Plot3d;
                } else if let Some( leaf) = root_dyn.Leaf()
                    && leaf.Extension() == "vcd"
                    && leaf.Size() <= 1024 * 1024
                {
                    let     waveform = leaf.ReadChunk( 0, leaf.Size() as u32).and_then( |chunk| {
                        return ParseWaveform( "vcd", chunk.Content());
                    }).map( |model| WaveformState::New( model.into()));
                    rec.waveform = Some( waveform.unwrap_or_else( WaveformState::FromError));
                    if rec.uri == LABYRINTH_AFFINE_EXAMPLE_URI {
                        let     circuit = OpenLabyrinthAffineSchematic();
                        rec.schematic = Some(RunSchematic::New(&circuit, *palette));
                        rec.view_mode = DetailViewMode::Schematic;
                    } else {
                        rec.view_mode = DetailViewMode::Waveform;
                    }
                } else if root_dyn.AsAny().is_some_and(|node| node.is::<ExampleOperationReview>()) {
                    rec.view_mode = DetailViewMode::OperationReview;
                } else {
                    rec.view_mode = DetailViewMode::ResultTree;
                }
                let preview = read_node_preview(root_dyn.as_ref());
                rec.nodes.push(RunTreeNode {
                    xplr: root_dyn,
                    children: None,
                    expanded: !has_circuit,
                    preview,
                });
                rec.selected_node = 0;
                rec.status = ExampleRunStatus::Passed;
                if rec.schematic.is_some() && rec.waveform.is_some() {
                    rec.SeedTopLevelProbes();
                    rec.SyncReadouts();
                }
            }
            Err(err) => {
                rec.status = ExampleRunStatus::Failed(err);
            }
        }
        return true;
    }

    // Look up the most recent run of the selected catalog example
    pub fn LatestRunFor(&self, catalog_idx: usize) -> Option<&ExampleRunRecord>
    {
        let item = self._Catalog.get(catalog_idx)?;
        return self.latest_by_uri.get(&item.uri).and_then(|id| self.runs.get(id));
    }

    pub(super) fn SelectedCatalogIndex(&self) -> Option<usize>
    {
        return match self.screen {
            WorkspaceScreen::Gallery       => None,
            WorkspaceScreen::Detail(index) => Some(index),
            WorkspaceScreen::Run(runId)   => self.runs.get(&runId).map(|run| run.catalog_index),
        };
    }

    // Select run
    pub(super) fn SelectRun(&mut self, runId: u64) -> bool
    {
        if !self.runs.contains_key(&runId) {
            return false;
        }
        self.screen = WorkspaceScreen::Run(runId);
        return true;
    }

    pub(super) fn  VisibleRun( &self) -> Option<&ExampleRunRecord>
    {
        return match self.screen {
            WorkspaceScreen::Gallery       => None,
            WorkspaceScreen::Detail(index) => self.LatestRunFor(index),
            WorkspaceScreen::Run(runId)    => self.runs.get(&runId),
        };
    }

    // Update schematic
    pub(super) fn  UpdateSchematic( &mut self, runId: u64, action: Cask2dAction)
    {
        let     probing = matches!( &action, Cask2dAction::SelectNet( Some( _)) | Cask2dAction::SelectPin( Some( _)));
        if let Some(run) = self.runs.get_mut(&runId)
            && let (Some(schematic), Some(root)) = (&mut run.schematic, run.nodes.first())
            && let Some(circuit) = root.xplr.Circuit()
        {
            schematic.Update(circuit, action);
            if probing { run.ProbeSelection(); } else { run.SyncReadouts(); }
        }
    }

    // Set schematic palette
    pub(super) fn  SetSchematicPalette( &mut self, runId: u64, palette: ThemePalette)
    {
        if let Some(run) = self.runs.get_mut(&runId)
            && let (Some(schematic), Some(root)) = (&mut run.schematic, run.nodes.first())
            && let Some(circuit) = root.xplr.Circuit()
        {
            schematic.SetPalette(circuit, palette);
        }
    }

    // Inspect schematic
    pub(super) fn  InspectSchematic( &self, runId: u64, properties: &mut PropertiesState)
    {
        if properties.IsPinned()
        {
            return;
        }
        let Some(run) = self.runs.get(&runId) else { return; };
        let Some(schematic) = &run.schematic else { return; };
        let     viewer = schematic.Viewer();
        let     source = format!("Run {runId} · {}", viewer.uri);
        if let Some(pin) = viewer.SelectedPin()
        {
            let     mut fields = vec![
                ("Module".into(),    pin.ModuleName().into()),
                ("Port".into(),      pin.PortName().into()),
                ("Direction".into(), format!("{:?}", pin.Direction())),
                ("Net".into(),       pin.NetName().into()),
            ];
            if let Some((signal, cycle)) = run.RecordedSignal(pin.ModuleName(), pin.PortName()) {
                fields.push((format!("Cycle {cycle}"), signal.ValueAt(cycle).into()));
            }
            properties.InspectCustom("Circuit Pin", source, fields);
        }
        else if let Some(net) = viewer.SelectedNet()
        {
            let     mut fields = vec![("Net".into(), net.into())];
            if let Some(wire) = viewer.layout.as_ref().and_then(|layout| layout.Wires().iter().find(|wire| wire.NetName() == net))
                && let Some((signal, cycle)) = run.RecordedSignal(wire.DriverModule(), wire.DriverPort())
            {
                fields.push((format!("Cycle {cycle}"), signal.ValueAt(cycle).into()));
            }
            properties.InspectCustom("Circuit Net", source, fields);
        }
        else if let Some(circuit) = run.nodes.first().and_then(|node| node.xplr.Circuit())
        {
            schematic.InspectModule(circuit, |module| {
                properties.InspectCustom("Circuit Module", source, vec![
                    ("Module".into(),     module.Name().into()),
                    ("Type".into(),       module.ComponentType().into()),
                    ("Ports".into(),      module.Ports().len().to_string()),
                    ("Submodules".into(), module.Submodules().len().to_string()),
                ]);
            });
        }
    }

    // Toggle or expand node
    pub fn ToggleOrExpandNode(&mut self, run_id: u64, node_id: u32)
    {
        let Some(rec) = self.runs.get_mut(&run_id) else { return; };
        let Some(node) = rec.nodes.get(node_id as usize) else { return; };
        if node.expanded {
            if let Some(n) = rec.nodes.get_mut(node_id as usize) {
                n.expanded = false;
            }
            return;
        }
        if node.children.is_none() {
            let children_res = node.xplr.Branch().map(|b| b.Children());
            match children_res {
                Some(Ok(buff)) => {
                    let unpacked = unpack_xplr_children(buff);
                    let mut child_ids = Vec::with_capacity(unpacked.len());
                    for child in unpacked {
                        let id = rec.nodes.len() as u32;
                        let preview = read_node_preview(child.as_ref());
                        rec.nodes.push(RunTreeNode {
                            xplr: child,
                            children: None,
                            expanded: false,
                            preview,
                        });
                        child_ids.push(id);
                    }
                    if let Some(n) = rec.nodes.get_mut(node_id as usize) {
                        n.children = Some(Ok(child_ids));
                        n.expanded = true;
                    }
                }
                Some(Err(err)) => {
                    if let Some(n) = rec.nodes.get_mut(node_id as usize) {
                        n.children = Some(Err(err));
                        n.expanded = true;
                    }
                }
                None => {}
            }
        } else if let Some(n) = rec.nodes.get_mut(node_id as usize) {
            n.expanded = true;
        }
    }

    // Select node
    pub fn SelectNode(&mut self, run_id: u64, node_id: u32)
    {
        let Some(rec) = self.runs.get_mut(&run_id) else { return; };
        if (node_id as usize) < rec.nodes.len() {
            rec.selected_node = node_id;
            rec.inspector_open = true;
        }
    }

}

// Read node preview
pub(super) fn read_node_preview(node: &dyn Xplr) -> Option<String>
{
    let leaf = node.Leaf()?;
    match leaf.ReadChunk(0, 4096) {
        Ok(chunk) => {
            let mut s = format!("{} ({} bytes)\n{}", node.Path(), leaf.Size(), chunk.Content());
            if !chunk.IsEof() {
                s.push_str("\n[Preview truncated at 4096 bytes]");
            }
            return Some(s);
        }
        Err(err) => return Some(format!("Read error: {}", err)),
    }
}

// Unpack xplr children
pub(super) fn unpack_xplr_children(children: Buff<Box<dyn Xplr>>) -> Vec<Box<dyn Xplr>>
{
    let (ptr, len) = children.IntoRawParts();
    let mut out = Vec::with_capacity(len as usize);
    for idx in 0..len {
        // SAFETY: `idx < len` from `IntoRawParts()` so `ptr.add(idx)` is initialized and moved once.
        let item = unsafe { std::ptr::read(ptr.add(idx as usize)) };
        out.push(item);
    }
    if len > 0 {
        let layout = std::alloc::Layout::array::<Box<dyn Xplr>>(len as usize).unwrap();
        // SAFETY: all `len` elements were moved out above and `ptr` was allocated by `Buff` with `layout`.
        unsafe { std::alloc::dealloc(ptr as *mut u8, layout); }
    }
    return out;
}

//-------------------------------------------------------------------------------------------------
