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

    // Reuse the sketch worker for the expensive rebuild, keeping the original preview visible.
    pub(super) fn  PreviewBore( &mut self, id: TabId, face: crate::fleck::ExtrusionFace) -> Result< (), String>
    {
        let     view = self.Geometry( id).ok_or( "The extrusion preview closed")?;
        let     preview = view.Preview().ok_or( "Missing source sketch")?;
        let     source = TabId( preview.model_id);
        let     sketch = self.Sketch( source).ok_or( "The source sketch closed")?;
        if sketch.doc.Revision() != preview.revision {
            return Err( "The sketch changed. Generate a new extrusion.".into());
        }
        if self.SketchSaveInFlight( source) {
            return Err( "Wait for the sketch save to finish before starting a preview.".into());
        }
        let     job = view.BoreJob( face).ok_or( "No smaller radius is available for this wall")?;
        self.LaunchSketchJob( source, job);
        Ok(())
    }

    // Only the review tab holds the proposal. The source tab owns the patch and the undo stack.
    pub(super) fn  ApplyBore( &mut self, id: TabId) -> Result< String, String>
    {
        let     review = self.Geometry( id).and_then( GeometryViewerState::Review)
            .ok_or( "No pending bore change in this tab")?.clone();
        let     source = TabId( review.proposal.Before().model_id);
        let     sketch = self.SketchMut( source).ok_or( "The source sketch closed")?;
        sketch.ApproveBore( &review)?;
        let     revision = sketch.doc.Revision();
        let     dirty = sketch.IsDirty();
        let     message = format!( "Bore applied to {} at revision {revision}. Undo in the sketch tab.", sketch.title);
        sketch.status_message = Some( message.clone());
        self.GeometryMut( id).unwrap().MarkApplied( revision);
        let     tabs = self.tab_manager.tabs();
        let mut index = 0;
        while index < tabs.Size() && tabs[index].id != source {
            index += 1;
        }
        if index < tabs.Size() {
            self.tab_manager.mark_dirty( index as usize, dirty);
        }
        Ok( message)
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
                                             | SketchJobOutcome::Revolve { .. } | SketchJobOutcome::Bore( _));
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
            SketchJobOutcome::RoadSaved( result) => result.map( |path| format!( "Saved road run to {}", path.display())),
            SketchJobOutcome::RoadLoaded( result) => result.and_then( |run| {
                self._Documents.SketchMut( tabId).unwrap().ReceiveRoad( *run)
            }),
            SketchJobOutcome::ExportSvg( result) => result
                .map( |path| format!( "Exported revision {revision} to {}", path.display()))
                .map_err( |error| format!( "SVG export failed: {error}")),
            SketchJobOutcome::Bore( result) => {
                let     title = viewer.title.clone();
                result.and_then( |review| {
                    let     proposal = &review.proposal;
                    if proposal.Before().model_id != tabId.0 || proposal.Before().revision != revision {
                        return Err( "Bore preview belongs to a different source".into());
                    }
                    let     units = &proposal.Before().units;
                    let     radius = proposal.Proposed().radius;
                    let     header = SketchPreview::New( tabId.0, &title, revision, "Bore review",
                                                         format!( "R{radius} {units}"));
                    let     summary = format!( "Review R{radius} {units} on {title} · revision {revision}");
                    let     ( _, _, id) = self.tab_manager.open_geometry_tab( format!( "Bore · {title}"));
                    self._Documents.InsertGeometry( id, GeometryViewerState::FromReview( review, header));
                    self.update_status_for_active_tab();
                    Ok( summary)
                })
            }
            SketchJobOutcome::Wireframe( asset) => self.OpenPreview(
                SketchPreview::New( tabId.0, &viewer.title, revision, "3D", "Wireframe".into()), asset),
            SketchJobOutcome::Extrude { depth, asset } => self.OpenPreview(
                SketchPreview::New( tabId.0, &viewer.title, revision, "Extrude", format!( "{depth} {}", viewer.doc.Units())), asset),
            SketchJobOutcome::Revolve { angle_deg, asset } => self.OpenPreview(
                SketchPreview::New( tabId.0, &viewer.title, revision, "Revolve", format!( "{angle_deg}°")), asset),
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
