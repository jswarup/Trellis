// examples_workspace.rs --------------------------------------------------------------------------
//! Dedicated Examples Workspace: Gallery discovery, Heist-backed execution, run-owned
//! result trees, and integrated Circuit / Fresco / Waveform / Tree inspection.

use crate::fascia::cask_view::{Cask2dAction, RunSchematic, ViewRunSchematic};
use crate::fascia::examples::ExampleCompletion;
use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState, ViewGeometry};
use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::math_view::{FrescoAction, FrescoViewerState, ViewMathTab};
use crate::fascia::output::JobId;
use crate::fascia::plot2d::{Plot2dAction, Plot2dState, ViewPlot2d};
use crate::fascia::properties::PropertiesState;
use crate::fascia::theme::{FasciaStyle, ThemePalette, default_code_font};
use crate::fascia::waveform::{DaddaRecording, WaveformAction, WaveformState, view_waveform};
use crate::fenst::Xplr;
use crate::fenst::example::{ExampleOperationReview, XplrExample};
use crate::fenst::rube_resource::{IsRubeExampleUri, LABYRINTH_AFFINE_EXAMPLE_URI, OpenLabyrinthAffineSchematic};
use crate::fenst::waveform::{CursorMarker, ParseWaveform, WaveformSignal};
use crate::silo::{Buff, IArr, Stash};
use crate::swarm::ops::StandardOpCompletion;
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, Background, Element, Length};
use std::collections::HashMap;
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
fn build_catalog(examples: &[&'static XplrExample]) -> Vec<CatalogItem>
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
    _Recording:         Option<(JobId, Arc<DaddaRecording>)>,
    _RecordingError:    Option<String>,
    _SplitRatio:        f32,
    _SimRounds:         u32,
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
    _Catalog:           Vec<CatalogItem>,
    pub screen:         WorkspaceScreen,
    pub search_query:   String,
    pub suite_filter:   Option<String>,
    pub active_run_id:  Option<u64>,
    pub runs:           HashMap<u64, ExampleRunRecord>,
    pub latest_by_uri:  HashMap<String, u64>,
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
            runs:          HashMap::new(),
            latest_by_uri: HashMap::new(),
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
fn read_node_preview(node: &dyn Xplr) -> Option<String>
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
fn unpack_xplr_children(children: Buff<Box<dyn Xplr>>) -> Vec<Box<dyn Xplr>>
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

/// Renders the compact Examples sidebar (Suites + Recent Runs) for `ActivityTab::Examples`.
pub fn ViewExamplesSidebar<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let header = row![
        text("EXAMPLES").size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        Space::new().width(Length::Fill),
        text(format!("{}", state.Catalog().len())).size(10).style(move |_| text::Style {
            color: Some(palette.text_muted),
        }),
    ]
    .align_y(Alignment::Center);

    let mut list = column![].spacing(2).width(Length::Fill);
    let mut suites: Vec<(&'static str, usize)> = Vec::new();
    for item in state.Catalog() {
        if let Some(e) = suites.iter_mut().find(|(s, _)| *s == item.suite) {
            e.1 += 1;
        } else {
            suites.push((item.suite, 1));
        }
    }

    let all_active = state.suite_filter.is_none();
    list = list.push(
        button(
            row![
                text("All").size(12).style(move |_| text::Style {
                    color: Some(if all_active { palette.accent } else { palette.text_primary }),
                }),
                Space::new().width(Length::Fill),
                text(format!("{}", state.Catalog().len())).size(11).style(move |_| text::Style {
                    color: Some(palette.text_muted),
                }),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([4, 8])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, all_active, st))
        .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(None))),
    );

    for (suite, count) in suites {
        let is_active = state.suite_filter.as_deref() == Some(suite);
        let owned = suite.to_string();
        list = list.push(
            button(
                row![
                    text(suite).size(12).style(move |_| text::Style {
                        color: Some(if is_active { palette.accent } else { palette.text_secondary }),
                    }),
                    Space::new().width(Length::Fill),
                    text(format!("{}", count)).size(11).style(move |_| text::Style {
                        color: Some(palette.text_muted),
                    }),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([4, 8])
            .style(move |_, st| FasciaStyle::tree_row_button(palette, is_active, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(Some(owned)))),
        );
    }

    if !state.run_order.is_empty() {
        list = list.push(Space::new().height(10));
        list = list.push(
            text("RECENT RUNS").size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        );
        for &rid in state.run_order.iter().rev().take(10) {
            if let Some(rec) = state.runs.get(&rid) {
                let status_str = match rec.status {
                    ExampleRunStatus::Running => "…",
                    ExampleRunStatus::Passed => "OK",
                    ExampleRunStatus::Failed(_) => "ERR",
                };
                list = list.push(
                    button(
                        row![
                            text(rec.title.clone()).size(11).style(move |_| text::Style {
                                color: Some(palette.text_primary),
                            }),
                            Space::new().width(Length::Fill),
                            text(status_str).size(10).style(move |_| text::Style {
                                color: Some(palette.accent),
                            }),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(move |_, st| FasciaStyle::tree_row_button(palette, false, st))
                    .on_press(on_action(ExamplesWorkspaceAction::SelectRun(rid))),
                );
            }
        }
    }

    return container(
        column![
            header,
            Space::new().height(8),
            scrollable(list).width(Length::Fill).height(Length::Fill),
        ]
        .padding([10, 12])
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| FasciaStyle::sidebar_container(palette))
    .into();
}

/// Renders the Examples Workspace (Gallery or Detail screen).
pub fn ViewExamplesWorkspace<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let Some(index) = state.SelectedCatalogIndex() else {
        return view_gallery(state, palette, on_action);
    };
    return view_detail(state, index, state.VisibleRun(), palette, on_action);
}

// Build the gallery view
fn view_gallery<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let header = row![
        ViewIcon(IconId::ExampleBolt, 16.0, palette.accent),
        Space::new().width(8),
        text("Examples").size(18).style(move |_| text::Style { color: Some(palette.text_primary) }),
        Space::new().width(Length::Fill),
        text_input("Search examples...", &state.search_query)
            .id(EXAMPLE_SEARCH_ID)
            .on_input(move |s| on_action(ExamplesWorkspaceAction::SearchChanged(s)))
            .width(Length::Fixed(240.0))
            .padding([6, 10])
            .size(12),
    ]
    .align_y(Alignment::Center);

    let catalog = state.Catalog();
    let mut suite_counts: Vec<(&'static str, usize)> = Vec::new();
    for item in catalog {
        if let Some(entry) = suite_counts.iter_mut().find(|(s, _)| *s == item.suite) {
            entry.1 += 1;
        } else {
            suite_counts.push((item.suite, 1));
        }
    }

    let all_active = state.suite_filter.is_none();
    let mut pills = row![
        button(text(format!("All {}", catalog.len())).size(12).style(move |_| text::Style {
            color: Some(if all_active { palette.accent } else { palette.text_secondary }),
        }))
        .padding([4, 10])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, all_active, st))
        .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(None))),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    for (suite, count) in suite_counts {
        let is_active = state.suite_filter.as_deref() == Some(suite);
        let suite_owned = suite.to_string();
        pills = pills.push(
            button(text(format!("{} {}", suite, count)).size(12).style(move |_| text::Style {
                color: Some(if is_active { palette.accent } else { palette.text_secondary }),
            }))
            .padding([4, 10])
            .style(move |_, st| FasciaStyle::tree_row_button(palette, is_active, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(Some(suite_owned)))),
        );
    }

    let q = state.search_query.trim().to_lowercase();
    let mut filtered: Vec<&CatalogItem> = catalog
        .iter()
        .filter(|item| {
            let suite_ok = state
                .suite_filter
                .as_deref()
                .is_none_or(|s| s == item.suite);
            let query_ok = q.is_empty()
                || item.title.to_lowercase().contains(&q)
                || item.name.to_lowercase().contains(&q)
                || item.suite.to_lowercase().contains(&q)
                || item.summary.to_lowercase().contains(&q);
            suite_ok && query_ok
        })
        .collect();

    let is_default_all = q.is_empty() && state.suite_filter.is_none();
    if is_default_all {
        filtered.sort_by_key(|item| (item.featured_rank.unwrap_or(u8::MAX), item.catalog_index));
    } else {
        filtered.sort_by(|a, b| a.title.cmp(&b.title));
    }

    let mut body = column![].spacing(12).width(Length::Fill);
    if catalog.is_empty() {
        body = body.push(
            container(
                text("This build contains no registered XplrExamples.")
                    .size(13)
                    .style(move |_| text::Style { color: Some(palette.text_muted) }),
            )
            .padding(24),
        );
    } else if filtered.is_empty() {
        body = body.push(
            container(
                column![
                    text("No examples match the current filter.").size(13).style(move |_| text::Style {
                        color: Some(palette.text_secondary),
                    }),
                    button(text("Clear filters").size(12))
                        .padding([5, 12])
                        .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                        .on_press(on_action(ExamplesWorkspaceAction::ClearFilters)),
                ]
                .spacing(10),
            )
            .padding(20),
        );
    } else {
        if is_default_all {
            let featured: Vec<&CatalogItem> = filtered
                .iter()
                .copied()
                .filter(|item| item.featured_rank.is_some())
                .collect();
            for pair in featured.chunks(2) {
                let mut r = row![].spacing(12).width(Length::Fill);
                for item in pair {
                    r = r.push(view_featured_card(item, state.LatestRunFor(item.catalog_index), palette, on_action));
                }
                if pair.len() == 1 {
                    r = r.push(Space::new().width(Length::Fill));
                }
                body = body.push(r);
            }
            for item in filtered.into_iter().filter(|item| item.featured_rank.is_none()) {
                body = body.push(view_catalog_row(item, state.LatestRunFor(item.catalog_index), palette, on_action));
            }
        } else {
            for item in filtered {
                body = body.push(view_catalog_row(item, state.LatestRunFor(item.catalog_index), palette, on_action));
            }
        }
    }

    return container(
        column![
            header,
            Space::new().height(12),
            scrollable(pills).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default().width(4.0),
            )),
            Space::new().height(12),
            scrollable(body).width(Length::Fill).height(Length::Fill),
        ]
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
}

// Build the featured card view
fn view_featured_card<'a, Message: 'static + Clone>(
    item: &CatalogItem,
    latest_run: Option<&ExampleRunRecord>,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let status_badge = match latest_run.map(|r| &r.status) {
        Some(ExampleRunStatus::Running) => "Running…",
        Some(ExampleRunStatus::Passed) => "Passed",
        Some(ExampleRunStatus::Failed(_)) => "Failed",
        None => item.suite,
    };
    let card = container(
        column![
            row![
                text(item.title.clone()).size(14).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
                Space::new().width(Length::Fill),
                text(status_badge.to_string()).size(11).style(move |_| text::Style {
                    color: Some(palette.accent),
                }),
            ]
            .align_y(Alignment::Center),
            text(item.summary.clone()).size(12).style(move |_| text::Style {
                color: Some(palette.text_secondary),
            }),
            text(format!("{} · {}", item.suite, item.name))
                .size(11)
                .font(default_code_font(crate::fascia::FasciaTheme::default()))
                .style(move |_| text::Style { color: Some(palette.text_muted) }),
        ]
        .spacing(6),
    )
    .padding(14)
    .width(Length::Fill)
    .style(move |_| FasciaStyle::card_container(palette));

    return mouse_area(card)
        .on_press(on_action(ExamplesWorkspaceAction::RunExample(item.catalog_index)))
        .into();
}

// Build the catalog row view
fn view_catalog_row<'a, Message: 'static + Clone>(
    item: &CatalogItem,
    latest_run: Option<&ExampleRunRecord>,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let status_txt = match latest_run.map(|r| &r.status) {
        Some(ExampleRunStatus::Running) => "Running",
        Some(ExampleRunStatus::Passed) => "Passed",
        Some(ExampleRunStatus::Failed(_)) => "Failed",
        None => "",
    };
    let row_content = row![
        column![
            text(item.title.clone()).size(13).style(move |_| text::Style {
                color: Some(palette.text_primary),
            }),
            text(item.summary.clone()).size(11).style(move |_| text::Style {
                color: Some(palette.text_secondary),
            }),
        ]
        .spacing(2)
        .width(Length::Fill),
        text(item.suite).size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        Space::new().width(12),
        text(status_txt.to_string()).size(11).style(move |_| text::Style {
            color: Some(palette.accent),
        }),
    ]
    .align_y(Alignment::Center);

    return button(row_content)
        .width(Length::Fill)
        .padding([8, 12])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, false, st))
        .on_press(on_action(ExamplesWorkspaceAction::RunExample(item.catalog_index)))
        .into();
}

// Build the detail view
fn view_detail<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    catalog_idx: usize,
    run: Option<&'a ExampleRunRecord>,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let Some(item) = state.Catalog().get(catalog_idx) else {
        return view_gallery(state, palette, on_action);
    };
    let header = row![
        button(text("< Examples").size(12))
            .padding([4, 10])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::BackToGallery)),
        Space::new().width(10),
        text(format!("{} / {}", item.suite, item.title)).size(15).style(move |_| text::Style {
            color: Some(palette.text_primary),
        }),
    ]
    .align_y(Alignment::Center);

    let Some(rec) = run else {
        return container(
            column![
                header,
                Space::new().height(24),
                container(
                    column![
                        text(item.title.clone()).size(18).style(move |_| text::Style {
                            color: Some(palette.text_primary),
                        }),
                        text(item.summary.clone()).size(13).style(move |_| text::Style {
                            color: Some(palette.text_secondary),
                        }),
                        text(item.uri.clone()).size(11).style(move |_| text::Style {
                            color: Some(palette.text_muted),
                        }),
                    ]
                    .spacing(8),
                )
                .padding(20)
                .width(Length::Fill)
                .style(move |_| FasciaStyle::card_container(palette)),
            ]
            .padding(20)
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let rid = rec.run_id;
    let mut tabs_row = row![].spacing(6).align_y(Alignment::Center);
    if rec.schematic.is_some() {
        tabs_row = tabs_row.push(mode_tab("Circuit + timing", DetailViewMode::Schematic, rec.view_mode, rid, palette, on_action));
    }
    if rec.fresco.is_some() {
        tabs_row = tabs_row.push(mode_tab("MathView", DetailViewMode::MathView, rec.view_mode, rid, palette, on_action));
        tabs_row = tabs_row.push(mode_tab("2D Plot", DetailViewMode::Plot2d, rec.view_mode, rid, palette, on_action));
        tabs_row = tabs_row.push(mode_tab("3D Surface", DetailViewMode::Plot3d, rec.view_mode, rid, palette, on_action));
    } else if rec.plot_3d.is_some() {
        tabs_row = tabs_row.push(mode_tab("3D View", DetailViewMode::Plot3d, rec.view_mode, rid, palette, on_action));
    }
    if rec.waveform.is_some() && rec.schematic.is_none() {
        tabs_row = tabs_row.push(mode_tab("Timing focus", DetailViewMode::Waveform, rec.view_mode, rid, palette, on_action));
    }
    if rec.OperationReview().is_some() {
        tabs_row = tabs_row.push(mode_tab("Compute review", DetailViewMode::OperationReview, rec.view_mode, rid, palette, on_action));
    }
    let has_primary_view = rec.schematic.is_some() || rec.waveform.is_some() || rec.fresco.is_some()
        || rec.plot_2d.is_some() || rec.plot_3d.is_some() || rec.OperationReview().is_some();
    if !has_primary_view {
        tabs_row = tabs_row.push(mode_tab("Result tree", DetailViewMode::ResultTree, rec.view_mode, rid, palette, on_action));
    }
    tabs_row = tabs_row.push(Space::new().width(Length::Fill));

    if IsRubeExampleUri(&item.uri) && matches!(rec.status, ExampleRunStatus::Passed) {
        if rec.PendingRecording().is_some() {
            tabs_row = tabs_row.push(
                button(text("Simulating…").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st)),
            );
        } else if rec.waveform.is_some() {
            tabs_row = tabs_row.push(
                button(text("Restart sim").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                    .on_press_maybe(rec.CanRecordDadda().then(|| on_action(ExamplesWorkspaceAction::RestartSimulation(rid)))),
            );
            tabs_row = tabs_row.push(
                button(text("Extend sim").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                    .on_press_maybe(rec.CanRecordDadda().then(|| on_action(ExamplesWorkspaceAction::ExtendSimulation(rid)))),
            );
        } else {
            tabs_row = tabs_row.push(
                button(text("Simulate").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                    .on_press_maybe(rec.CanRecordDadda().then(|| on_action(ExamplesWorkspaceAction::RestartSimulation(rid)))),
            );
        }
    }

    let main_pane: Element<'a, Message> = match rec.status {
        ExampleRunStatus::Running => container(
            text("Executing example on Heist worker...")
                .size(13)
                .style(move |_| text::Style { color: Some(palette.text_secondary) }),
        )
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        ExampleRunStatus::Failed(ref err) => container(
            column![
                text("Execution Failed").size(15).style(move |_| text::Style {
                    color: Some(palette.status_error()),
                }),
                text(err.clone()).size(12).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
            ]
            .spacing(8),
        )
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        ExampleRunStatus::Passed => match rec.view_mode {
            DetailViewMode::Schematic => {
                if let Some(ref schematic) = rec.schematic {
                    if let Some(waveform) = &rec.waveform {
                        view_circuit_and_timing(rid, rec, schematic, waveform, palette, on_action)
                    } else {
                        let circuit = ViewRunSchematic(schematic, palette, move |action| {
                            return on_action(ExamplesWorkspaceAction::Schematic(rid, action));
                        });
                        column![circuit, container(row![
                            ViewIcon(IconId::Pin, 18.0, palette.accent),
                            text(format!("{} · Click pin/wire to inspect · Double-click module to drill in",
                                schematic.Viewer().uri)).size(12)
                        ].spacing(10)).padding(10)].height(Length::Fill).into()
                    }
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::MathView => {
                if let Some(ref mv) = rec.fresco {
                    ViewMathTab(mv, move |a| on_action(ExamplesWorkspaceAction::MathView(rid, a)), palette)
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::Plot2d => {
                if let Some(ref p2) = rec.plot_2d {
                    ViewPlot2d(p2, palette, move |a| on_action(ExamplesWorkspaceAction::Plot2d(rid, a)))
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::Plot3d => {
                if let Some(ref p3) = rec.plot_3d {
                    ViewGeometry(rid, p3, palette, move |a| on_action(ExamplesWorkspaceAction::Plot3d(rid, a)))
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::Waveform => {
                if let (Some(schematic), Some(waveform)) = (&rec.schematic, &rec.waveform) {
                    view_circuit_and_timing(rid, rec, schematic, waveform, palette, on_action)
                } else if let Some(ref wf) = rec.waveform {
                    let waveform = view_waveform(wf, palette, move |a| on_action(ExamplesWorkspaceAction::Waveform(rid, a)));
                    if let Some(samples) = view_recording_samples(rid, rec, wf, palette, on_action) {
                        column![samples, waveform].spacing(4).width(Length::Fill).height(Length::Fill).into()
                    } else {
                        waveform
                    }
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::ResultTree => view_result_tree(rec, palette, on_action),
            DetailViewMode::OperationReview => {
                if let Some(result) = rec.OperationReview() {
                    ViewOperationReview(result)
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
        },
    };

    let mut content_row = row![
        container(main_pane)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| FasciaStyle::card_container(palette)),
    ]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill);

    if rec.view_mode == DetailViewMode::ResultTree && rec.inspector_open
        && rec.selected_node != u32::MAX && let Some(node) = rec.nodes.get(rec.selected_node as usize)
    {
        let mut insp = column![
            row![
                text("Inspector").size(12).style(move |_| text::Style { color: Some(palette.text_primary) }),
                Space::new().width(Length::Fill),
                button(ViewIcon(IconId::Close, 10.0, palette.text_muted))
                    .padding(3)
                    .style(move |_, st| FasciaStyle::tab_close_button(palette, st))
                    .on_press(on_action(ExamplesWorkspaceAction::CloseInspector(rid))),
            ]
            .align_y(Alignment::Center),
            text(node.xplr.Name().to_string()).size(13).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            text(node.xplr.Path().to_string()).size(11).style(move |_| text::Style {
                color: Some(palette.text_muted),
            }),
        ]
        .spacing(6);

        if let Some(ref prev) = node.preview {
            insp = insp.push(
                scrollable(
                    text(prev.clone())
                        .size(11)
                        .font(default_code_font(crate::fascia::FasciaTheme::default()))
                        .style(move |_| text::Style { color: Some(palette.text_secondary) }),
                )
                .height(Length::Fill),
            );
        }
        content_row = content_row.push(
            container(insp)
                .width(Length::Fixed(300.0))
                .height(Length::Fill)
                .padding(12)
                .style(move |_| FasciaStyle::card_container(palette)),
        );
    }

    let status_text = match &rec.status {
        ExampleRunStatus::Running => format!("Run {} · Running", rec.run_id),
        ExampleRunStatus::Passed => format!("Run {} · Passed", rec.run_id),
        ExampleRunStatus::Failed(_) => format!("Run {} · Failed", rec.run_id),
    };
    let mut footer = row![
        text(status_text).size(11).style(move |_| text::Style { color: Some(palette.text_secondary) }),
        Space::new().width(Length::Fill),
        button(text("View run details").size(11).style(move |_| text::Style { color: Some(palette.accent) }))
            .padding([2, 8])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::ViewRunDetails(rec.job_id))),
    ]
    .align_y(Alignment::Center);

    if let Some(latest) = state.LatestRunFor(catalog_idx)
        && latest.run_id != rid
    {
        footer = footer.push(button(text("Latest run").size(11))
            .padding([2, 8])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectRun(latest.run_id))));
    }
    if matches!(rec.status, ExampleRunStatus::Failed(_))
        && let Some(passed) = state.run_order.iter().rev().filter_map(|id| state.runs.get(id))
            .find(|run| run.catalog_index == catalog_idx && matches!(run.status, ExampleRunStatus::Passed))
    {
        footer = footer.push(button(text("Last successful run").size(11))
            .padding([2, 8])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectRun(passed.run_id))));
    }

    let     mut detail = column![header, Space::new().height(10), tabs_row];
    if let Some(error) = &rec._RecordingError {
        detail = detail.push(text(error.as_str()).size(12).style(move |_| text::Style { color: Some(palette.status_error()) }));
    }
    return container(
        detail.push(Space::new().height(8)).push(content_row).push(Space::new().height(8)).push(footer)
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
}

// Build the recording samples view
fn  view_recording_samples<'a, Message: 'static + Clone>(
    rid: u64,
    rec: &'a ExampleRunRecord,
    wf: &'a WaveformState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Option<Element<'a, Message>>
{
    let     (_, recording) = rec._Recording.as_ref()?;
    if recording.Vectors().is_empty() { return None; }
    let     mut chips: Vec<Element<'a, Message>> = vec![
        text("Vectors:").size(11).color(palette.text_secondary).into(),
    ];
    crate::silo::Arr::from(recording.Vectors()).Traverse(|(label, cycle)| {
        let     action = match wf.ActiveMarker() {
            CursorMarker::MarkerA => WaveformAction::SetCursorA(*cycle),
            CursorMarker::MarkerB => WaveformAction::SetCursorB(*cycle),
        };
        let     active = *cycle == wf.CursorTime();
        chips.push(button(text(label.clone()).size(11))
            .padding([3, 7])
            .style(move |_, state| {
                let     mut style = FasciaStyle::toolbar_button(palette, state);
                if active { style.border = iced::Border { color: palette.accent, width: 1.5, radius: 5.0.into() }; }
                style
            })
            .on_press(on_action(ExamplesWorkspaceAction::Waveform(rid, action)))
            .into());
    });
    return Some(scrollable(iced::widget::Row::with_children(chips).spacing(5).align_y(Alignment::Center))
        .direction(scrollable::Direction::Horizontal(Default::default()))
        .into());
}

/// Canvas program drawing and handling the examples-workspace splitter.
struct SplitHandle
{
    _Palette: ThemePalette,
}

impl iced::widget::canvas::Program<f32> for SplitHandle
{
    type State = Option<f32>;

    // Apply an input event to the canvas state
    fn update(
        &self,
        dragY: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<f32>>
    {
        use iced::mouse;
        use iced::widget::canvas;
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if cursor.is_over(bounds) => {
                *dragY = cursor.position().map(|p| p.y);
                return Some(canvas::Action::capture());
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Window(iced::window::Event::Unfocused) => {
                *dragY = None;
                return None;
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if dragY.is_some() => {
                let pos = cursor.position()?;
                let prev = (*dragY)?;
                *dragY = Some(pos.y);
                let dy = pos.y - prev;
                if dy.abs() > 0.5 {
                    return Some(canvas::Action::publish(dy / 600.0).and_capture());
                }
                return None;
            }
            _ => return None,
        }
    }

    // Show a vertical resize cursor while dragging or hovering over the splitter
    fn mouse_interaction(&self, dragY: &Self::State, bounds: iced::Rectangle, cursor: iced::mouse::Cursor)
        -> iced::mouse::Interaction
    {
        if dragY.is_some() || cursor.is_over(bounds) {
            return iced::mouse::Interaction::ResizingVertically;
        }
        return iced::mouse::Interaction::default();
    }

    // Draw the current canvas contents
    fn draw(
        &self,
        dragY: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry>
    {
        let     mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(iced::Point::ORIGIN, bounds.size(), self._Palette.border_subtle);
        let     gripColor = if dragY.is_some() || cursor.is_over(bounds) {
            self._Palette.accent
        } else {
            self._Palette.text_muted
        };
        let     gripW = 48.0_f32.min(bounds.width);
        let     gripX = (bounds.width - gripW) * 0.5;
        frame.fill_rectangle(iced::Point::new(gripX, 2.0), iced::Size::new(gripW, 2.0), gripColor);
        return vec![frame.into_geometry()];
    }
}

// Build the circuit and timing view
fn  view_circuit_and_timing<'a, Message: 'static + Clone>(
    rid: u64,
    rec: &'a ExampleRunRecord,
    schematic: &'a RunSchematic,
    waveform: &'a WaveformState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let     circuitPortion = (rec._SplitRatio * 100.0).round().clamp(20.0, 80.0) as u16;
    let     timingPortion = 100 - circuitPortion;
    let     circuit = ViewRunSchematic(schematic, palette, move |a| on_action(ExamplesWorkspaceAction::Schematic(rid, a)));
    let     splitter: Element<'a, Message> = Element::from(
        iced::widget::canvas(SplitHandle { _Palette: palette })
            .width(Length::Fill)
            .height(Length::Fixed(6.0)),
    ).map(move |delta| on_action(ExamplesWorkspaceAction::AdjustSplit(rid, delta)));
    let     dock = crate::fascia::waveform::ViewProbeDock(waveform, palette,
        move |a| on_action(ExamplesWorkspaceAction::Waveform(rid, a)));
    let     mut col = column![
        container(circuit).height(Length::FillPortion(circuitPortion)),
        splitter,
    ];
    if let Some(samples) = view_recording_samples(rid, rec, waveform, palette, on_action)
    {
        col = col.push(container(samples).padding([2, 8]));
    }
    return col.push(container(dock).height(Length::FillPortion(timingPortion)))
        .height(Length::Fill).into();
}

// Mode tab
fn mode_tab<'a, Message: 'static + Clone>(
    label: &'static str,
    mode: DetailViewMode,
    active: DetailViewMode,
    run_id: u64,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let is_active = mode == active;
    let underline = container(Space::new().width(Length::Fill).height(Length::Fixed(2.0)))
        .style(move |_| container::Style {
            background: is_active.then_some(Background::Color(palette.accent)),
            ..Default::default()
        });
    return button(
        column![
            text(label).size(12).style(move |_| text::Style {
                color: Some(if is_active { palette.text_primary } else { palette.text_secondary }),
            }),
            underline,
        ]
        .spacing(2),
    )
    .padding([4, 10])
    .style(move |_, st| FasciaStyle::tree_row_button(palette, is_active, st))
    .on_press(on_action(ExamplesWorkspaceAction::SwitchView(run_id, mode)))
    .into();
}

// Build the operation review view
fn ViewOperationReview<Message: 'static>(result: &ExampleOperationReview) -> Element<'_, Message>
{
    let     review = result.Review();
    let     completion = match review.Completion() {
        StandardOpCompletion::BackendSynchronization => "Writes available after backend synchronization",
    };
    let     ranges = review.Bindings();
    let     mut rows = vec![text("Buffer access and byte ranges").size(14).into()];
    ranges.Traverse(|range| {
        let     end = range.byte_offset + range.byte_len;
        rows.push(text(format!("{}  ·  {:?}  ·  {} × {:?}  ·  bytes {}..{}",
            range.name, range.access, range.element_count, range.element, range.byte_offset, end)).size(13).into());
    });
    return scrollable(column![
        text(review.label).size(18),
        text(format!("{} · {} active elements in {} invocation slots", review.backend.Str(),
            review.ActiveItems(), review.Invocations())).size(13),
        column(rows).spacing(6),
        text(completion).size(13),
        text(result.Summary()).size(13),
    ].spacing(14).padding(16)).width(Length::Fill).height(Length::Fill).into();
}

// Build the result tree view
fn view_result_tree<'a, Message: 'static + Clone>(
    rec: &'a ExampleRunRecord,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    if rec.nodes.is_empty() {
        return container(text("No result nodes.").size(12)).padding(16).into();
    }
    let mut rows_col = column![].spacing(2).width(Length::Fill);
    let mut stack: Vec<(u32, u32)> = vec![(0, 0)];
    while let Some((nid, depth)) = stack.pop() {
        let Some(node) = rec.nodes.get(nid as usize) else { continue; };
        let is_selected = rec.selected_node == nid;
        let is_branch = node.xplr.Branch().is_some();
        let disclosure: Element<'a, Message> = if is_branch {
            button(ViewIcon(
                if node.expanded { IconId::ChevronDown } else { IconId::ChevronRight },
                11.0,
                palette.text_secondary,
            ))
            .padding(2)
            .style(move |_, st| FasciaStyle::tab_close_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::ToggleNode(rec.run_id, nid)))
            .into()
        } else {
            Space::new().width(Length::Fixed(15.0)).into()
        };
        let label_btn = button(
            text(node.xplr.Name().to_string()).size(12).style(move |_| text::Style {
                color: Some(if is_selected { palette.text_primary } else { palette.text_secondary }),
            }),
        )
        .width(Length::Fill)
        .padding([3, 6])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, is_selected, st))
        .on_press(on_action(ExamplesWorkspaceAction::SelectNode(rec.run_id, nid)));

        rows_col = rows_col.push(
            container(row![disclosure, label_btn].spacing(4).align_y(Alignment::Center))
                .padding(iced::Padding::default().left((depth.min(16) as f32) * 14.0)),
        );

        if node.expanded {
            if let Some(Ok(ref children)) = node.children {
                for &cid in children.iter().rev() {
                    stack.push((cid, depth + 1));
                }
            } else if let Some(Err(ref err)) = node.children {
                rows_col = rows_col.push(
                    container(text(format!("Error: {}", err)).size(11).style(move |_| text::Style {
                        color: Some(palette.status_error()),
                    }))
                    .padding(iced::Padding::default().left(((depth + 1).min(16) as f32) * 14.0)),
                );
            }
        }
    }
    return scrollable(container(rows_col).padding(10).width(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
}

//-------------------------------------------------------------------------------------------------
