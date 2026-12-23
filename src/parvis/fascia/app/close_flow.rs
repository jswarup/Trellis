// app/close_flow.rs -----------------------------------------------------------------------------
//! Tab close queue, save-before-close orchestration, and sketch save completion.

use super::*;
use crate::fascia::document::IWorkbenchDocument;
pub use crate::fascia::document::TabDocument;
use crate::fascia::output::JobId;
use crate::fascia::{
    HeistUiEvent, TabId,
};
use crate::fleck::sketch_edit::SketchSavePoint;
use crate::silo::{ IArr, ISortedPairs };
use iced::Task;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
pub enum SketchCloseDecision
{
    Save,
    Discard,
    Cancel,
}


pub(super) struct PendingSketchSave
{
    _Tab:    TabId,
    pub(super) _Path:   PathBuf,
    _Target: PathBuf,
    pub(super) _Point:  SketchSavePoint,
}


impl AppState
{
    pub(super) fn CancelClosing(&mut self)
    {
        self._CloseQueue.Clear();
        self._ClosePrompt = None;
        self._CloseAfterSave = None;
        self._ExitAfterClose = false;
    }

    // Begin closing
    pub(super) fn BeginClosing(&mut self, select: impl Fn(TabId) -> bool, exit: bool) -> Task<AppMessage>
    {
        self.CancelClosing();
        self._ExitAfterClose = exit;
        self.tab_manager.tabs().Traverse(|tab| {
            if select(tab.id) {
                self._CloseQueue.Push(tab.id);
            }
        });
        return self.ContinueClosing();
    }

    // Continue closing
    pub(super) fn ContinueClosing(&mut self) -> Task<AppMessage>
    {
        while !self._CloseQueue.IsEmpty() {
            let id = self._CloseQueue[self._CloseQueue.Size() - 1];
            let mut index = None;
            let mut i = 0;
            self.tab_manager.tabs().Traverse(|tab| {
                                       if tab.id == id {
                                           index = Some(i);
                                       }
                                       i += 1;
                                   });
            if let Some(index) = index {
                if self.SketchSaveInFlight(id) {
                    self._CloseAfterSave = Some(id);
                    return Task::none();
                }
                if self._Documents.Get(id)
                       .is_some_and(IWorkbenchDocument::RequiresCloseConfirmation)
                {
                    self.tab_manager.select_tab(index);
                    self._ClosePrompt = Some(id);
                    return Task::none();
                }
                self.close_tab_internal(index);
            }
            self._CloseQueue.Pop();
        }
        if self._CloseQueue.IsEmpty() && self.tab_manager.tabs().IsEmpty() {
            self.status_info.message = "All tabs closed".to_string();
        }
        if self._ExitAfterClose {
            self._ExitAfterClose = false;
            if self.console.is_running {
                self.console.RequestInterrupt();
            }
            return iced::exit();
        }
        return Task::none();
    }

    pub(super) fn  HasSketchSave( &self, jobId: JobId) -> bool
    {
        self._SketchSaves.FindKey( &jobId).is_ok()
    }

    // A tab may own at most one pending save
    pub(super) fn  SketchSaveInFlight( &self, tabId: TabId) -> bool
    {
        self._SketchSaves.Arr().Any( |( _, save)| save._Tab == tabId)
    }

    // Launch sketch save
    pub(super) fn LaunchSketchSave(&mut self, tabId: TabId, path: PathBuf)
    {
        if self.SketchSaveInFlight(tabId) {
            self.status_info.message = "A save is already in progress for this sketch".into();
            return;
        }
        let     target = SketchSaveTarget(&path);
        if self._SketchSaves.Arr().Any( |( _, save)| SameSaveTarget( &save._Target, &target)) {
            self.status_info.message = format!("A save is already in progress for {}", path.display());
            if self._CloseAfterSave == Some(tabId) {
                self.CancelClosing();
            }
            return;
        }
        let Some(viewer) = self._Documents.SketchMut(tabId) else { return; };
        let     snapshot = viewer.Snapshot();
        let     point = viewer.history.CaptureSavePoint(snapshot.revision);
        let     title = format!("Save sketch revision {}", snapshot.revision);
        let     jobId = self.output.StartFileSave(title.clone());
        let     message = format!("Saving revision {} to {}", snapshot.revision, path.display());
        viewer.status_message = Some(message.clone());
        self.status_info.message = message;
        let     save = PendingSketchSave { _Tab: tabId, _Path: path, _Target: target.clone(), _Point: point };
        self._SketchSaves.InsertKey( jobId, save);
        self.heist.Submit(jobId, crate::heist::scheduler::JobPriority::High, title, move |_, reporter| {
            reporter.ReportProgress(0.0, "Writing sketch snapshot");
            let     result = crate::fascia::sketch_job::SaveSketchSnapshot(&snapshot, &target);
            reporter.Emit(HeistUiEvent::SketchSaved { job_id: jobId, result });
        });
    }

    // Complete sketch save
    pub(super) fn CompleteSketchSave(&mut self, jobId: JobId, result: Result<crate::flux::FluxValue, String>) -> Task<AppMessage>
    {
        let Some( save) = self._SketchSaves.RemoveKey( &jobId) else { return Task::none(); };
        let     succeeded = result.is_ok();
        match &result {
            Ok(_) => self.output.CompleteJob(jobId, format!("Saved revision {} to {}", save._Point.Revision(), save._Path.display()), None),
            Err(error) => self.output.FailJob(jobId, error),
        }
        self.handle_sketch_save_outcome(save._Tab, save._Point, save._Path, result);
        if self._CloseAfterSave == Some(save._Tab) {
            self._CloseAfterSave = None;
            if succeeded {
                return self.ContinueClosing();
            }
            self.CancelClosing();
        }
        return Task::none();
    }

    // Handle sketch save outcome
    pub(super) fn handle_sketch_save_outcome(&mut self, tab_id: TabId, point: SketchSavePoint, path: PathBuf,
                                  metadata: Result<crate::flux::FluxValue, String>)
    {
        let Some(viewer) = self._Documents.SketchMut(tab_id) else {
            return;
        };
        match metadata {
            Ok(meta) => {
                viewer.ApplySavedSnapshot(path.clone(), point, meta);
                let is_dirty = viewer.IsDirty();
                let mut found_idx = None;
                let mut idx = 0u32;
                self.tab_manager.tabs().Traverse(|tab| {
                    if tab.id == tab_id {
                        found_idx = Some(idx);
                    }
                    idx += 1;
                });
                if let Some(i) = found_idx {
                    self.tab_manager.mark_dirty(i as usize, is_dirty);
                    self.tab_manager.SetFileIdentity(i as usize, path, viewer.title.clone());
                }
                self.status_info.message = viewer.status_message.clone().unwrap_or_default();
            }
            Err(e) => {
                let msg = format!("Error saving sketch: {}", e);
                viewer.status_message = Some(msg.clone());
                self.status_info.message = msg;
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------

// Sketch save target
fn SketchSaveTarget(path: &Path) -> PathBuf
{
    let Some(name) = path.file_name() else { return path.to_path_buf(); };
    let     parent = path.parent().filter(|part| !part.as_os_str().is_empty()).unwrap_or(Path::new("."));
    return parent.canonicalize().map(|root| root.join(name))
        .or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf());
}

// Same save target
fn SameSaveTarget(left: &Path, right: &Path) -> bool
{
    return if cfg!(windows) {
        left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
    } else {
        left == right
    };
}

