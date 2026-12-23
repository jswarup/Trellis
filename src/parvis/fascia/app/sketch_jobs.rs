// sketch_jobs.rs ---------------------------------------------------------------------------------
//! Publish one worker result to its originating sketch, output record and optional preview tab.

use super::AppState;
use crate::fascia::geometry_view::{ GeometryViewerState, SketchPreview };
use crate::fascia::output::{ JobId, SketchOrigin };
use crate::fascia::sketch_job::{ RunSketchJobOnHeist, SketchJobKind, SketchJobOutcome };
use crate::fascia::tabs::TabId;
use std::sync::Arc;
use std::sync::atomic::{ AtomicBool, Ordering };

//-------------------------------------------------------------------------------------------------
impl AppState
{
    // Hand the worker an immutable snapshot and the issuing tab's cancellation token
    pub(super) fn  LaunchSketchJob( &mut self, tabId: TabId, kind: SketchJobKind)
    {
        let Some( viewer) = self._Documents.SketchMut( tabId) else { return; };
        let     ( generation, token, snapshot) = viewer.BeginJob();
        let     source = SketchOrigin { tab: tabId, generation, revision: snapshot.revision };
        let     jobId = self.output.StartSketchJob( kind.Title( &snapshot), source);
        RunSketchJobOnHeist( &self.heist, jobId, tabId, generation, snapshot, kind, token);
    }

    // Direct completions have no Heist record. Both paths check the same tab identity.
    pub(super) fn  CompleteSketchJob( &mut self, jobId: Option< JobId>, source: SketchOrigin,
                                      token: &Arc< AtomicBool>, outcome: SketchJobOutcome)
    {
        let     SketchOrigin { tab: tabId, generation, revision } = source;
        let     skip = |app: &mut Self, reason: &str| {
            if let Some( id) = jobId {
                app.output.CancelJobBecause( id, reason);
            }
        };
        let Some( viewer) = self._Documents.Sketch( tabId) else {
            return skip( self, "Source sketch closed");
        };
        if viewer.job_generation != generation || !Arc::ptr_eq( token, &viewer.job_cancellation) {
            return skip( self, "Source replaced or a newer request superseded this job");
        }
        if token.load( Ordering::Acquire) {
            return skip( self, "Source cancelled the request");
        }

        // A saved snapshot remains valid after an edit. A preview must match the live revision.
        let     preview = matches!( outcome, SketchJobOutcome::Wireframe( _) | SketchJobOutcome::Extrude { .. }
                                             | SketchJobOutcome::Revolve { .. });
        if preview && viewer.doc.Revision() != revision {
            let     live = viewer.doc.Revision();
            let     reason = format!( "Skipped preview for revision {revision}. The sketch is now at revision {live}.");
            skip( self, &reason);
            self.status_info.message = reason;
            return;
        }

        let     result = match outcome {
            SketchJobOutcome::Cancelled => return skip( self, "Worker cancelled before publication"),
            SketchJobOutcome::Failed( error) => Err( error),
            SketchJobOutcome::Save { path, metadata } => {
                let     point = viewer.history.CaptureSavePoint( revision);
                let     success = metadata.is_ok();
                self.handle_sketch_save_outcome( tabId, point, path, metadata);
                let     message = self.status_info.message.clone();
                if success { Ok( message) } else { Err( message) }
            }
            SketchJobOutcome::ExportSvg( result) => result
                .map( |path| format!( "Exported revision {revision} to {}", path.display()))
                .map_err( |error| format!( "SVG export failed: {error}")),
            SketchJobOutcome::Wireframe( asset) => self.OpenPreview(
                SketchPreview::New( &viewer.title, revision, "3D", "Wireframe".into()), asset),
            SketchJobOutcome::Extrude { depth, asset } => self.OpenPreview(
                SketchPreview::New( &viewer.title, revision, "Extrude", format!( "{depth} {}", viewer.doc.Units())), asset),
            SketchJobOutcome::Revolve { angle_deg, asset } => self.OpenPreview(
                SketchPreview::New( &viewer.title, revision, "Revolve", format!( "{angle_deg}°")), asset),
        };

        let     message = match result {
            Ok( summary) => {
                if let Some( id) = jobId {
                    self.output.CompleteJob( id, &summary, None);
                }
                summary
            }
            Err( error) => {
                if let Some( id) = jobId {
                    self.output.FailJob( id, &error);
                }
                error
            }
        };
        if let Some( viewer) = self._Documents.SketchMut( tabId) {
            viewer.status_message = Some( message.clone());
        }
        self.status_info.message = message;
    }

    // Only a successful operation creates a tab
    fn  OpenPreview( &mut self, preview: SketchPreview,
                     asset: Result< Arc< crate::fenst::geometry::GeometryAsset>, String>) -> Result< String, String>
    {
        let     asset = asset.map_err( |error| format!( "{} failed at revision {}: {error}",
                                                      preview.operation, preview.revision))?;
        let     title = format!( "{}: {}", preview.operation, preview.source);
        let     summary = format!( "{title} · {} · revision {}", preview.detail, preview.revision);
        let     ( _, _, id) = self.tab_manager.open_geometry_tab( title);
        self._Documents.InsertGeometry( id, GeometryViewerState::FromPreview( asset, preview));
        self.update_status_for_active_tab();
        Ok( summary)
    }
}

//-------------------------------------------------------------------------------------------------
