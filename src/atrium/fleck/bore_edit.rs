// bore_edit.rs -----------------------------------------------------------------------------------
//! Stage a fixed-centre radius edit using the same reversible patch as an approved change.

use super::{ Circle, DimensionKind, Extrusion, ExtrusionFace, GeometryAsset, SketchDocument,
             SketchExtrude, SketchHistory, SketchPatch, SketchPatchBuilder, SketchPrimitive,
             WallCheck, WallReport, WallStatus };
use crate::silo::IArr;
use crate::xeom::Tolerance;

// The immutable reports describe one patch. No editable draft is exposed to the caller.

//-------------------------------------------------------------------------------------------------

/// A checked replacement and its before and after measurements.
#[derive( Debug)]
pub struct BoreProposal
{
    _Patch:     SketchPatch,
    _Before:    WallReport,
    _After:     WallReport,
    _Face:      ExtrusionFace,
}

impl BoreProposal
{
    pub fn  Before( &self) -> &WallReport { &self._Before }

    pub fn  After( &self) -> &WallReport { &self._After }

    pub fn  Original( &self) -> WallCheck { self._Before.ForFace( self._Face).unwrap() }

    pub fn  Proposed( &self) -> WallCheck { self._After.ForFace( self._Face).unwrap() }

    // A sampled result or a remaining shortfall on this opening cannot authorize a change.
    pub fn  CanApply( &self) -> bool { self.Proposed().status == WallStatus::MeetsMinimum }

    // Re-extrude a private sketch. Updating the annotation dependencies here makes the
    // revision and the resulting sketch identical to applying the same patch through history.
    pub(crate) fn  Prepare( doc: &SketchDocument, model: &Extrusion, modelId: u64,
                           minimum: f64, bore: u32, radius: f64) -> Result< ( Self, GeometryAsset), String>
    {
        if model.Revision() != doc.Revision() || model.Units() != doc.Units() {
            return Err( "The sketch has changed. Generate a new extrusion.".into());
        }
        if !radius.is_finite() || radius <= Tolerance::SKETCH.Linear() {
            return Err( "A bore requires a positive finite radius above the sketch tolerance".into());
        }
        let     face = ExtrusionFace::Wall { source: bore, edge: 0 };
        let     before = model.CheckWalls( modelId, minimum)?;
        let     original = before.ForFace( face).filter( |check| check.bore == face)
            .ok_or( "Expected a circular opening")?;
        let     entity = doc.FindEntity( bore).ok_or( "Missing bore entity")?;
        let     SketchPrimitive::Circle( circle) = entity.Primitive() else {
            return Err( "Expected a circle".into());
        };
        if original.radius != circle._Radius || radius == circle._Radius {
            return Err( "The starting radius changed or the requested radius is unchanged".into());
        }
        if doc.FindLayer( entity.LayerId()).is_none_or( |layer| layer.IsLocked()) {
            return Err( "The bore layer is missing or locked".into());
        }
        if !doc.Dimensions().Span( |dim| {
            dim._TargetEntityId != bore || matches!( dim._Kind, DimensionKind::Radial | DimensionKind::Diametral)
        }) {
            return Err( "An unsupported dimension references this bore".into());
        }

        let mut updated = entity.clone();
        updated.SetPrimitive( SketchPrimitive::Circle( Circle::New( circle._Center, radius)));
        let mut builder = SketchPatchBuilder::New();
        builder.ReplaceEntity( entity.clone(), updated);
        let     patch = builder.Build();
        let mut draft = doc.clone();
        SketchHistory::New( 1).CommitPatch( &mut draft, patch.clone())?;
        let     asset = SketchExtrude::ExtrudeDocument( &draft, model.Depth())?;
        let     candidate = asset.Extrusion().unwrap();
        let     loops = model.Loops();
        let     next = candidate.Loops();
        if loops.Size() != next.Size() || !loops.USeg().Span( |i| {
            loops[i].source == next[i].source && loops[i].parent == next[i].parent && loops[i].hole == next[i].hole
        }) {
            return Err( "The proposed radius changes the nesting of sketch contours".into());
        }
        let     after = candidate.CheckWalls( modelId, minimum)?;
        let     proposed = after.ForFace( face).ok_or( "The proposed radius removes the opening")?;
        if proposed.wall != original.wall || proposed.radius != radius {
            return Err( "The rebuilt bore no longer matches the selected wall".into());
        }
        Ok( ( Self { _Patch: patch, _Before: before, _After: after, _Face: face }, asset))
    }

    // Called only by an explicit approval handler on the originating model.
    pub(crate) fn  Apply( &self, doc: &mut SketchDocument, history: &mut SketchHistory) -> Result< (), String>
    {
        if !self.CanApply() {
            return Err( "The proposed opening has no verified passing wall measurement".into());
        }
        let     replaced = self._Patch.Replaced();
        let     source = &replaced[0].0;
        if doc.Revision() != self._Before.revision || doc.Units() != self._Before.units
            || doc.FindEntity( source.Id()) != Some( source)
            || doc.FindLayer( source.LayerId()).is_none_or( |layer| layer.IsLocked()) {
            return Err( "The source changed. Preview the bore again.".into());
        }
        history.CommitPatch( doc, self._Patch.clone())?;
        Ok(())
    }
}

//-------------------------------------------------------------------------------------------------
