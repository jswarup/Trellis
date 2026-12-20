// app/math_examples.rs --------------------------------------------------------------------------
//! Fresco math evaluation/plotting and Rube/Dadda example simulation controllers on `AppState`.

use super::*;
pub use crate::fascia::document::TabDocument;
use crate::fascia::examples_workspace::{
    DetailViewMode, EXAMPLE_RUN_LINK_PREFIX,
};
use crate::fascia::output::{JobId, MathJobKind, MathJobSource, WAVEFORM_JOB_LINK_PREFIX};
use crate::fascia::plot2d::SampleFrescoPlot2dUntilCancelled;
use crate::fascia::plot3d::SampleFrescoSurface3dUntilCancelled;
use crate::fascia::popups::{
    CollectPaletteEntries, PALETTE_RESULT_LIMIT, QuickOpenEntry,
};
use crate::fascia::waveform::DaddaRecording;
use crate::fascia::{
    CommandContext, HeistUiEvent, PopupMode, TabId, TabKind,
    ToastLevel, WaveformState,
};
use crate::fenst::fresco_document::FrescoDocument;
use crate::fenst::fresco_resource::OpenFrescoExample;
use crate::fenst::rube_resource::{DADDA_EXAMPLE_URI, DADDA_SETTLE_CYCLES, DaddaRunError, RecordDadda, RecordRubeExample};
use crate::silo::{Arr, Buff, IArr};
use iced::Task;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) enum MathPlot
{
    Curves,
    Surface(u32),
}

impl MathPlot
{
    pub(super) fn Label(&self) -> &'static str
    {
        return match self {
            Self::Curves     => "2D Plot",
            Self::Surface(_) => "3D Surface",
        };
    }
}

pub(super) const PLOT_2D_EXAMPLE_URI: &str = "example://Fresco/Plot2dCurves";

impl AppState
{
    pub fn OpenFrescoDocument(&mut self, doc: crate::fenst::fresco_document::FrescoDocument)
                              -> TabId
    {
        let (_, _, id) = self.tab_manager.OpenFresco("Math View".to_string());
        self._Documents
            .InsertFresco(id, crate::fascia::math_view::FrescoViewerState::New(doc));
        self.update_status_for_active_tab();
        return id;
    }

    // Inspect active fresco
    pub(super) fn InspectActiveFresco(&mut self)
    {
        if let Some(tab) = self.tab_manager.active_tab()
            && let Some(viewer) = self._Documents.Fresco(tab.id)
            && let Some(props) = crate::fenst::fresco_properties::FrescoProperties::Read(
                viewer.Document(), viewer.SelectedRoot(), viewer.SelectedOccurrence())
        {
            self.properties.InspectFrescoResource(&props, tab.path.as_deref().and_then(|p| p.to_str()));
        }
    }

    // Resolve the active example run only when its schematic is displayed
    pub(super) fn ActiveSchematicRun( &self) -> Option<u64>
    {
        let     tab = self.tab_manager.active_tab()?;
        let     run = self.examples_ws.VisibleRun()?;
        return (tab.kind == TabKind::ExamplesWorkspace && run.view_mode == DetailViewMode::Schematic)
            .then_some(run.run_id);
    }

    // Sync active example schematic
    pub(super) fn SyncActiveExampleSchematic( &mut self)
    {
        if let Some(runId) = self.ActiveSchematicRun()
        {
            self.examples_ws.SetSchematicPalette(runId, self.palette());
            self.examples_ws.InspectSchematic(runId, &mut self.properties);
        }
    }

    // Build and filter the quick-open entries available in the current context
    pub(super) fn  WorkbenchPaletteEntries( &self, ctx: &CommandContext) -> Vec<QuickOpenEntry>
    {
        if self.popups.mode == PopupMode::None
        {
            return Vec::new();
        }
        let     query = self.popups.query.trim();
        let     mut entries = CollectPaletteEntries(self.popups.mode, query, self.tab_manager.tabs(), ctx);
        entries.truncate(PALETTE_RESULT_LIMIT);
        if self.popups.mode != PopupMode::QuickOpen || query.is_empty() || query.starts_with('>')
        {
            return entries;
        }
        let     needle = query.to_lowercase();
        self.examples_ws.Catalog().iter()
            .filter(|item| item.title.to_lowercase().contains(&needle) || item.uri.to_lowercase().contains(&needle))
            .take(PALETTE_RESULT_LIMIT - entries.len())
            .for_each(|item| entries.push(QuickOpenEntry::Resource {
                title: item.title.clone(),
                uri:   item.uri.clone(),
            }));
        self.examples_ws.run_order.iter().rev()
            .filter_map(|id| self.examples_ws.runs.get(id))
            .filter(|run| matches!(run.status, crate::fascia::examples_workspace::ExampleRunStatus::Passed))
            .filter_map(|run| {
                let     title = format!("Run {} · {}", run.run_id, run.title);
                return title.to_lowercase().contains(&needle).then(|| QuickOpenEntry::Resource {
                    title,
                    uri: format!("{EXAMPLE_RUN_LINK_PREFIX}{}", run.run_id),
                });
            })
            .take(PALETTE_RESULT_LIMIT - entries.len())
            .for_each(|entry| entries.push(entry));
        let     jobs: &[_] = self.output.Jobs().into();
        jobs.iter().rev()
            .filter(|job| job.dadda.as_ref().is_some_and(|dadda| dadda.recording.is_some()))
            .filter_map(|job| {
                let     title = format!("Recording {} · Dadda multiplier", job.id.0);
                let     uri = format!("{WAVEFORM_JOB_LINK_PREFIX}{}", job.id.0);
                return (title.to_lowercase().contains(&needle) || uri.contains(&needle))
                    .then_some(QuickOpenEntry::Resource { title, uri });
            })
            .take(PALETTE_RESULT_LIMIT - entries.len())
            .for_each(|entry| entries.push(entry));
        return entries;
    }

    // Open waveform document with path
    pub fn OpenWaveformDocumentWithPath(
        &mut self,
        title: String,
        path: Option<PathBuf>,
        waveform: WaveformState,
    ) -> TabId
    {
        let (_, is_new, id) = self.tab_manager.open_waveform(title, path);
        if is_new {
            self._Documents.InsertWaveform(id, waveform);
        }
        self.update_status_for_active_tab();
        return id;
    }

    // Open waveform document
    pub fn OpenWaveformDocument(&mut self, title: String, waveform: WaveformState) -> TabId
    {
        return self.OpenWaveformDocumentWithPath(title, None, waveform);
    }

    /// Simulates a 4x4 structural Dadda multiplier on explicit stimulus vectors and captures real VCD transitions.
    pub fn SimulateDaddaMult(stimulus: &[(u8, u8)]) -> String
    {
        use crate::atrium::rube::dadda::DaddaMult4x4;
        use crate::atrium::rube::engine::SimEngine;
        use crate::atrium::rube::layout::Layout;

        let mut layout = Layout::New();
        let mult = DaddaMult4x4::New(&mut layout, "Dadda4x4");
        layout.Freeze();
        let mut engine = SimEngine::Create(&layout);

        let mut vcd = String::from(
            "$version Trellis Rube Engine $end\n\
             $timescale 1ns $end\n\
             $scope module Dadda4x4 $end\n\
             $var wire 1 ! clk $end\n\
             $var wire 4 \" a $end\n\
             $var wire 4 # b $end\n\
             $var wire 8 % prod $end\n\
             $upscope $end\n\
             $enddefinitions $end\n"
        );

        let mut time = 0;
        let mut clk = 0;
        for (idx, &(a, b)) in stimulus.iter().enumerate() {
            mult.SetA(&mut engine, a);
            mult.SetB(&mut engine, b);
            engine.Settle(20);
            let prod = mult.GetProduct(&engine);

            if idx == 0 {
                vcd.push_str("$dumpvars\n");
                vcd.push_str(&format!("{clk}!\n"));
                vcd.push_str(&format!("b{a:04b} \"\n"));
                vcd.push_str(&format!("b{b:04b} #\n"));
                vcd.push_str(&format!("b{prod:08b} %\n"));
                vcd.push_str("$end\n");
            } else {
                vcd.push_str(&format!("#{time}\n"));
                vcd.push_str(&format!("{clk}!\n"));
                vcd.push_str(&format!("b{a:04b} \"\n"));
                vcd.push_str(&format!("b{b:04b} #\n"));
                vcd.push_str(&format!("b{prod:08b} %\n"));
            }
            time += 10;
            clk = 1 - clk;
        }

        return vcd;
    }


    pub(super) fn LaunchMathEval(&mut self, tab_id: TabId)
    {
        let Some(viewer) = self._Documents.FrescoMut(tab_id) else {
            return;
        };
        let prev_job = viewer.ActiveEvalJobId();
        let root_name = viewer.SelectedRootName().to_string();
        match viewer.PrepareEvalSnapshot() {
            Ok(snapshot) => {
                if let Some(old_job) = prev_job {
                    self.CancelWorkbenchJob(old_job);
                }
                let job_id = self.output.StartMathJob(format!("Evaluate {}", root_name),
                    MathJobSource::Document(tab_id), MathJobKind::Evaluate);
                if let Some(viewer) = self._Documents.FrescoMut(tab_id) {
                    viewer.SetActiveEvalJob(job_id, snapshot.request.clone());
                }
                self.status_info.message = format!("Evaluating {}...", root_name);
                self.heist.Submit(
                    job_id,
                    crate::heist::scheduler::JobPriority::Normal,
                    format!("Evaluate {}", root_name),
                    move |token, reporter| {
                        let limits = crate::fresco::EvalLimits {
                            _CancelFlag: Some(token.CancelFlag()),
                            ..crate::fresco::EvalLimits::default()
                        };
                        let response = snapshot.controller.EvaluateSnapshot(
                            &snapshot.doc_snapshot,
                            &snapshot.request,
                            &limits,
                        );
                        reporter.Emit(HeistUiEvent::FrescoEvalCompleted {
                            tab_id,
                            job_id,
                            response,
                        });
                    },
                );
            }
            Err(err) => {
                self.status_info.message = err.clone();
                self.popups.PushToast(ToastLevel::Warning, "Math Evaluation", Some(err));
            }
        }
    }

    // Retire math job
    pub(super) fn RetireMathJob(&mut self, jobId: JobId)
    {
        if let Some((MathJobSource::Document(source), MathJobKind::Evaluate)) =
            self.output.GetJob(jobId).and_then(|job| job.math)
            && let Some(viewer) = self.FrescoMut(source)
            && viewer.ActiveEvalJobId() == Some(jobId)
        {
            viewer.RetireEvalJob();
        }
    }

    // Cancel math jobs
    pub(super) fn CancelMathJobs(&mut self, source: Option<MathJobSource>, kind: Option<MathJobKind>)
    {
        crate::silo::USeg::FromLen(self.output.Jobs().Len()).Traverse(|index| {
            let jobs = self.output.Jobs();
            let job = &jobs[index];
            if !job.status.IsTerminal() && job.math.is_some_and(|(jobSource, jobKind)| {
                source.is_none_or(|expected| expected == jobSource)
                    && kind.is_none_or(|expected| expected == jobKind)
            }) {
                self.CancelWorkbenchJob(job.id);
            }
        });
    }

    // Cancel workbench job
    pub(super) fn CancelWorkbenchJob(&mut self, jobId: crate::fascia::output::JobId)
    {
        let Some(job) = self.output.GetJob(jobId).filter(|job| job.CanCancel()) else { return; };
        let     recording = job.dadda.is_some();
        self.RetireMathJob(jobId);
        self.heist.Cancel(jobId);
        if recording {
            self.CompleteDaddaRecording(jobId, Err(DaddaRunError::Cancelled));
        } else {
            self.output.CancelJob(jobId);
        }
    }

    // Export math tab
    pub(super) fn ExportMathTab(&mut self, tab_id: TabId, is_svg: bool) -> Task<AppMessage>
    {
        let Some(viewer) = self._Documents.FrescoMut(tab_id) else {
            return Task::none();
        };
        let action = if is_svg {
            crate::fascia::math_view::FrescoAction::ExportSvg
        } else {
            crate::fascia::math_view::FrescoAction::ExportDisplayText
        };
        viewer.Update(action);
        let result = if is_svg {
            viewer.LastExportSvg().cloned()
        } else {
            viewer.LastExportText().cloned()
        };
        let kind_label = if is_svg { "SVG" } else { "display text" };
        match result {
            Some(Ok(payload)) => {
                let msg = format!("Copied {} ({} bytes)", kind_label, payload.len());
                self.output.Log(
                    crate::fascia::output::DiagnosticSeverity::Info,
                    "Fresco",
                    format!("{}:\n{}", msg, payload),
                );
                self.status_info.message = msg.clone();
                self.popups.PushToast(ToastLevel::Success, "Math Export", Some(msg));
                return iced::clipboard::write(payload);
            }
            Some(Err(err)) => {
                let msg = format!("Export {} failed: {}", kind_label, err);
                self.output.Log(
                    crate::fascia::output::DiagnosticSeverity::Error,
                    "Fresco",
                    msg.clone(),
                );
                self.status_info.message = msg.clone();
                self.popups.PushToast(ToastLevel::Error, "Math Export", Some(err));
            }
            None => {}
        }
        return Task::none();
    }

    // Validate the active job's source and expected kind before selecting its plot destination
    pub(super) fn MathPlotDestination(&self, jobId: JobId, kind: MathJobKind) -> Option<MathJobSource>
    {
        let job = self.output.GetJob(jobId)?;
        let (source, expected) = job.math?;
        if job.status.IsTerminal() || expected != kind {
            return None;
        }
        let available = match source {
            MathJobSource::Document(tabId)   => self.Fresco(tabId).is_some(),
            MathJobSource::BuiltinExample(_) => true,
            MathJobSource::ExampleRun(runId) => self.examples_ws.runs.contains_key(&runId),
        };
        return available.then_some(source);
    }

    // Launch math plot
    pub(super) fn LaunchMathPlot(&mut self, tabId: TabId, plot: MathPlot)
    {
        let Some(viewer) = self._Documents.Fresco(tabId) else {
            return;
        };
        let doc = viewer.Document().clone();
        let mut baseTitle = "Math".to_string();
        self.tab_manager.tabs().Traverse(|tab| {
            if tab.id == tabId {
                baseTitle = tab.title.clone();
            }
        });
        let title = format!("{baseTitle} · {}", plot.Label());
        self.SubmitMathPlot(MathJobSource::Document(tabId), plot, title, move || Ok(doc));
    }

    // Switch example view
    pub(super) fn SwitchExampleView(&mut self, runId: u64, mode: DetailViewMode)
    {
        let Some(run) = self.examples_ws.runs.get_mut(&runId) else {
            return;
        };
        run.view_mode = mode;
        let Some(viewer) = run.fresco.as_ref() else {
            return;
        };
        let plot = match mode {
            DetailViewMode::Plot2d if run.plot_2d.is_none() => MathPlot::Curves,
            DetailViewMode::Plot3d if run.plot_3d.is_none() => MathPlot::Surface(viewer.SelectedRoot()),
            _ => return,
        };
        let title = format!("{} · {}", run.title, plot.Label());
        let doc   = viewer.Document().clone();
        self.SubmitMathPlot(MathJobSource::ExampleRun(runId), plot, title, move || Ok(doc));
    }

    // Launch dadda recording
    pub(crate) fn LaunchDaddaRecording(&mut self, runId: Option<u64>, stimulus: Arr<'_, (u8, u8)>) -> Option<JobId>
    {
        if let Some(runId) = runId
            && !self.examples_ws.runs.get(&runId).is_some_and(|run| run.CanRecordDadda())
        {
            return None;
        }
        let     title = "Simulate Dadda multiplier";
        let     jobId = self.output.StartDaddaJob(title, runId);
        if let Some(runId) = runId {
            let     run = self.examples_ws.runs.get_mut(&runId).unwrap();
            run.SetSimRounds(1);
            run.BeginRecording(jobId);
        }
        self.output.UpdateJobProgress(jobId, 0.0, "Recording simulation");
        let     stimulus = Buff::FromArr(stimulus);
        self.heist.Submit(jobId, crate::heist::scheduler::JobPriority::Normal, title, move |token, reporter| {
            let     result = RecordDadda(stimulus.Arr(), DADDA_SETTLE_CYCLES, || token.IsCancelled())
                .and_then(DaddaRecording::Prepare);
            reporter.Emit(HeistUiEvent::DaddaRecorded { job_id: jobId, result });
        });
        return Some(jobId);
    }

    // Launch rube recording
    pub(super) fn LaunchRubeRecording(&mut self, runId: Option<u64>, rounds: u32) -> Option<JobId>
    {
        let     uri = if let Some(id) = runId {
            let     run = self.examples_ws.runs.get(&id)?;
            if !run.CanRecordDadda() { return None; }
            run.uri.clone()
        } else {
            DADDA_EXAMPLE_URI.to_string()
        };
        let     rounds = rounds.max(1);
        let     title = format!("Simulate {uri}");
        let     jobId = self.output.StartDaddaJob(&title, runId);
        if let Some(id) = runId {
            let     run = self.examples_ws.runs.get_mut(&id).unwrap();
            run.SetSimRounds(rounds);
            run.BeginRecording(jobId);
        }
        self.output.UpdateJobProgress(jobId, 0.0, "Running circuit simulation");
        self.heist.Submit(jobId, crate::heist::scheduler::JobPriority::Normal, &title, move |token, reporter| {
            let     result = RecordRubeExample(&uri, rounds, || token.IsCancelled())
                .and_then(DaddaRecording::PrepareRube);
            reporter.Emit(HeistUiEvent::DaddaRecorded { job_id: jobId, result });
        });
        return Some(jobId);
    }

    // Complete dadda recording
    pub(super) fn CompleteDaddaRecording(&mut self, jobId: JobId, result: Result<(String, Arc<DaddaRecording>), DaddaRunError>)
    {
        let Some(dadda) = self.output.GetJob(jobId).filter(|job| !job.status.IsTerminal())
            .and_then(|job| job.dadda.as_ref()) else { return; };
        if let Some(runId) = dadda.run_id {
            let     clearProperties = result.is_ok() && self.ActiveSchematicRun() == Some(runId);
            let Some(run) = self.examples_ws.runs.get_mut(&runId) else { return; };
            let     error = match &result {
                Ok(_) => None,
                Err(DaddaRunError::Cancelled) => Some("Recording cancelled".into()),
                Err(DaddaRunError::Failed(error)) => Some(error.clone()),
            };
            if !run.FinishRecording(jobId, error) {
                return;
            }
            if let Ok((_, recording)) = &result {
                run.ShowRecording(jobId, recording.clone());
                if clearProperties {
                    self.properties.Clear();
                }
            }
        }
        match result {
            Ok((vcd, recording)) => self.output.CompleteDaddaJob(jobId, vcd, recording),
            Err(DaddaRunError::Cancelled) => self.output.CancelJob(jobId),
            Err(DaddaRunError::Failed(error)) => self.output.FailJob(jobId, error),
        }
    }

    // Launch builtin plot
    pub(super) fn LaunchBuiltinPlot(&mut self, uri: &'static str, plot: MathPlot, title: &str)
    {
        self.SubmitMathPlot(MathJobSource::BuiltinExample(uri), plot, title.to_string(), move || {
            return OpenFrescoExample(uri).ok_or_else(|| format!("Could not prepare {uri}"));
        });
    }

    // Submit math plot
    pub(super) fn SubmitMathPlot(&mut self, source: MathJobSource, plot: MathPlot, title: String,
                      prepare: impl FnOnce() -> Result<FrescoDocument, String> + Send + 'static)
    {
        let kind = match plot {
            MathPlot::Curves     => MathJobKind::Plot2d,
            MathPlot::Surface(_) => MathJobKind::Plot3d,
        };
        self.CancelMathJobs(Some(source), Some(kind));
        let jobId = self.output.StartMathJob(title.clone(), source, kind);
        self.status_info.message = format!("Preparing {title}...");
        self.heist.Submit(
            jobId,
            crate::heist::scheduler::JobPriority::Normal,
            title.clone(),
            move |token, reporter|
            {
                if token.IsCancelled() {
                    return;
                }
                let doc = prepare();
                let cancelled = || token.IsCancelled();
                let event = match plot {
                    MathPlot::Curves => {
                        let (xMin, xMax) = (-5.0, 5.0);
                        let result = doc.and_then(|doc| {
                            return SampleFrescoPlot2dUntilCancelled(&doc, xMin, xMax, 240, cancelled);
                        });
                        HeistUiEvent::FrescoPlot2dCompleted { job_id: jobId, title, x_min: xMin, x_max: xMax, result }
                    }
                    MathPlot::Surface(root) => {
                        let result = doc.and_then(|doc| {
                            return SampleFrescoSurface3dUntilCancelled(&doc, root, (-3.0, 3.0), (-3.0, 3.0), 40,
                                                                       cancelled);
                        });
                        HeistUiEvent::FrescoPlot3dCompleted { job_id: jobId, title, result }
                    }
                };
                reporter.Emit(event);
            },
        );
    }

    // Update status for active tab
}
