// sketch_edit.rs ---------------------------------------------------------------------------------------------------
//! Transactional atomic patch application, change sets, and bounded undo/redo history for `SketchDocument`.

use crate::fleck::sketch::{SketchBounds, SketchDocument, SketchEntity, SketchGroup, SketchLayer, SketchPlane, SketchPoint};
use crate::fleck::sketch_dimension::SketchDimension;
use crate::silo::{Arr, Buff, IArr, Stash};

// Staged sketch edits, atomic patch application, change notifications, and bounded undo/redo history.

//-------------------------------------------------------------------------------------------------
// Atomic Mutation Patch (Non-Record)

/// Owns an immutable set of before-and-after sketch changes for atomic application or reversal.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchPatch
{
    _Added:              Buff<SketchEntity>,
    _Removed:            Buff<SketchEntity>,
    _Replaced:           Buff<(SketchEntity, SketchEntity)>,
    _Points:             Buff<SketchPoint>,
    _PointOffset:        u32,
    _AddedDimensions:    Buff<SketchDimension>,
    _RemovedDimensions:  Buff<SketchDimension>,
    _ReplacedDimensions: Buff<(SketchDimension, SketchDimension)>,
    _PlaneChange:        Option<(SketchPlane, SketchPlane)>,
    _LayerChanges:       Buff<(SketchLayer, SketchLayer)>,
    _GroupChanges:       Buff<(SketchGroup, SketchGroup)>,
    _UnitsChange:        Option<(String, String)>,
}

impl Default for SketchPatch
{
    // Construct the default SketchPatch
    fn default() -> Self { Self::Empty() }
}

impl SketchPatch
{
    // Construct an empty value
    pub fn Empty() -> Self
    {
        Self {
            _Added:              Buff::New(),
            _Removed:            Buff::New(),
            _Replaced:           Buff::New(),
            _Points:             Buff::New(),
            _PointOffset:        0,
            _AddedDimensions:    Buff::New(),
            _RemovedDimensions:  Buff::New(),
            _ReplacedDimensions: Buff::New(),
            _PlaneChange:        None,
            _LayerChanges:       Buff::New(),
            _GroupChanges:       Buff::New(),
            _UnitsChange:        None,
        }
    }

    // Construct SketchPatch
    pub fn New(added: Buff<SketchEntity>, removed: Buff<SketchEntity>,
               replaced: Buff<(SketchEntity, SketchEntity)>)
               -> Self
    {
        Self {
            _Added:              added,
            _Removed:            removed,
            _Replaced:           replaced,
            _Points:             Buff::New(),
            _PointOffset:        0,
            _AddedDimensions:    Buff::New(),
            _RemovedDimensions:  Buff::New(),
            _ReplacedDimensions: Buff::New(),
            _PlaneChange:        None,
            _LayerChanges:       Buff::New(),
            _GroupChanges:       Buff::New(),
            _UnitsChange:        None,
        }
    }

    // Construct a patch that adds a dimension
    pub fn DimensionAdd(dim: SketchDimension) -> Self
    {
        let mut added = Stash::WithCapacity(1);
        added.Push(dim);
        Self {
            _AddedDimensions: added.IntoBuff(),
            ..Self::Empty()
        }
    }

    // Construct a patch that removes a dimension
    pub fn DimensionRemove(dim: SketchDimension) -> Self
    {
        let mut removed = Stash::WithCapacity(1);
        removed.Push(dim);
        Self {
            _RemovedDimensions: removed.IntoBuff(),
            ..Self::Empty()
        }
    }

    // Construct a reversible workplane change
    pub fn PlaneChangePatch(old: SketchPlane, new: SketchPlane) -> Self
    {
        Self {
            _PlaneChange: Some((old, new)),
            ..Self::Empty()
        }
    }

    // Construct a reversible layer change
    pub fn LayerChangePatch(old: SketchLayer, new: SketchLayer) -> Self
    {
        let mut stash = Stash::WithCapacity(1);
        stash.Push((old, new));
        Self {
            _LayerChanges: stash.IntoBuff(),
            ..Self::Empty()
        }
    }

    // Construct a reversible group change
    pub fn GroupChangePatch(old: SketchGroup, new: SketchGroup) -> Self
    {
        let mut stash = Stash::WithCapacity(1);
        stash.Push((old, new));
        Self {
            _GroupChanges: stash.IntoBuff(),
            ..Self::Empty()
        }
    }

    // Construct a reversible unit change
    pub fn UnitsChangePatch(old: String, new: String) -> Self
    {
        Self {
            _UnitsChange: Some((old, new)),
            ..Self::Empty()
        }
    }

    pub fn Added(&self) -> Arr<'_, SketchEntity> { self._Added.Arr() }

    pub fn Removed(&self) -> Arr<'_, SketchEntity> { self._Removed.Arr() }

    pub fn Replaced(&self) -> Arr<'_, (SketchEntity, SketchEntity)> { self._Replaced.Arr() }

    pub fn AddedCount(&self) -> u32 { self._Added.Size() }

    pub fn RemovedCount(&self) -> u32 { self._Removed.Size() }

    pub fn ReplacedCount(&self) -> u32 { self._Replaced.Size() }

    pub fn AddedDimensions(&self) -> Arr<'_, SketchDimension> { self._AddedDimensions.Arr() }

    pub fn RemovedDimensions(&self) -> Arr<'_, SketchDimension> { self._RemovedDimensions.Arr() }

    pub fn PlaneChange(&self) -> Option<&(SketchPlane, SketchPlane)> { self._PlaneChange.as_ref() }

    pub fn LayerChanges(&self) -> Arr<'_, (SketchLayer, SketchLayer)> { self._LayerChanges.Arr() }

    // Group changes
    pub fn GroupChanges(&self) -> Arr<'_, (SketchGroup, SketchGroup)> { self._GroupChanges.Arr() }

    pub fn UnitsChange(&self) -> Option<&(String, String)> { self._UnitsChange.as_ref() }

    pub fn IsEmpty(&self) -> bool
    {
        self._Added.IsEmpty()
            && self._Removed.IsEmpty()
            && self._Replaced.IsEmpty()
            && self._AddedDimensions.IsEmpty()
            && self._RemovedDimensions.IsEmpty()
            && self._ReplacedDimensions.IsEmpty()
            && self._PlaneChange.is_none()
            && self._LayerChanges.IsEmpty()
            && self._GroupChanges.IsEmpty()
            && self._UnitsChange.is_none()
    }

    // Construct the inverse reversible patch
    pub fn Invert(&self) -> Self
    {
        let mut inv_added = Stash::WithCapacity(self._Removed.Size());
        let mut inv_removed = Stash::WithCapacity(self._Added.Size());
        let mut inv_replaced = Stash::WithCapacity(self._Replaced.Size());

        self._Removed.Arr().Traverse(|e| {
                               inv_added.Push(e.clone());
                           });

        self._Added.Arr().Traverse(|e| {
                             inv_removed.Push(e.clone());
                         });

        self._Replaced.Arr().Traverse(|(old, new)| {
                                inv_replaced.Push((new.clone(), old.clone()));
                            });

        let mut inv_add_dims = Stash::WithCapacity(self._RemovedDimensions.Size());
        let mut inv_rem_dims = Stash::WithCapacity(self._AddedDimensions.Size());
        let mut inv_rep_dims = Stash::WithCapacity(self._ReplacedDimensions.Size());

        self._RemovedDimensions.Arr().Traverse(|d| inv_add_dims.Push(*d));
        self._AddedDimensions.Arr().Traverse(|d| inv_rem_dims.Push(*d));
        self._ReplacedDimensions.Arr().Traverse(|(old, new)| inv_rep_dims.Push((*new, *old)));

        let inv_plane = self._PlaneChange.map(|(old, new)| (new, old));
        let mut inv_layers = Stash::WithCapacity(self._LayerChanges.Size());
        self._LayerChanges.Arr().Traverse(|(old, new)| inv_layers.Push((new.clone(), old.clone())));
        let mut inv_groups = Stash::WithCapacity(self._GroupChanges.Size());
        self._GroupChanges.Arr().Traverse(|(old, new)| inv_groups.Push((new.clone(), old.clone())));
        let inv_units = self._UnitsChange.as_ref().map(|(old, new)| (new.clone(), old.clone()));

        Self {
            _Added:              inv_added.IntoBuff(),
            _Removed:            inv_removed.IntoBuff(),
            _Replaced:           inv_replaced.IntoBuff(),
            _Points:             self._Points.clone(),
            _PointOffset:        self._PointOffset,
            _AddedDimensions:    inv_add_dims.IntoBuff(),
            _RemovedDimensions:  inv_rem_dims.IntoBuff(),
            _ReplacedDimensions: inv_rep_dims.IntoBuff(),
            _PlaneChange:        inv_plane,
            _LayerChanges:       inv_layers.IntoBuff(),
            _GroupChanges:       inv_groups.IntoBuff(),
            _UnitsChange:        inv_units,
        }
    }
}

//-------------------------------------------------------------------------------------------------
// Builder for Assembling a Patch

/// Owns staged entity, point, dimension, and metadata edits until they are assembled into a patch.
#[derive(Default)]
pub struct SketchPatchBuilder
{
    _Added:               Stash<SketchEntity>,
    _Removed:             Stash<SketchEntity>,
    _Replaced:            Stash<(SketchEntity, SketchEntity)>,
    _Points:              Buff<SketchPoint>,
    _PointOffset:         u32,
    _AddedDimensions:     Stash<SketchDimension>,
    _RemovedDimensions:   Stash<SketchDimension>,
    _ReplacedDimensions:  Stash<(SketchDimension, SketchDimension)>,
    _PlaneChange:         Option<(SketchPlane, SketchPlane)>,
    _LayerChanges:        Stash<(SketchLayer, SketchLayer)>,
    _GroupChanges:        Stash<(SketchGroup, SketchGroup)>,
    _UnitsChange:         Option<(String, String)>,
}

impl SketchPatchBuilder
{
    // Construct SketchPatchBuilder
    pub fn New() -> Self
    {
        Self {
            _Added:               Stash::New(),
            _Removed:             Stash::New(),
            _Replaced:            Stash::New(),
            _Points:              Buff::New(),
            _PointOffset:         0,
            _AddedDimensions:     Stash::New(),
            _RemovedDimensions:   Stash::New(),
            _ReplacedDimensions:  Stash::New(),
            _PlaneChange:         None,
            _LayerChanges:        Stash::New(),
            _GroupChanges:        Stash::New(),
            _UnitsChange:         None,
        }
    }

    // Add entity
    pub fn AddEntity(&mut self, entity: SketchEntity) { self._Added.Push(entity); }

    // Remove entity
    pub fn RemoveEntity(&mut self, entity: SketchEntity) { self._Removed.Push(entity); }

    // Add dimension
    pub fn AddDimension(&mut self, dim: SketchDimension) { self._AddedDimensions.Push(dim); }

    // Remove dimension
    pub fn RemoveDimension(&mut self, dim: SketchDimension) { self._RemovedDimensions.Push(dim); }

    // Replace dimension
    pub fn ReplaceDimension(&mut self, old: SketchDimension, new: SketchDimension)
    {
        self._ReplacedDimensions.Push((old, new));
    }

    // Set plane
    pub fn SetPlane(&mut self, old: SketchPlane, new: SketchPlane)
    {
        self._PlaneChange = Some((old, new));
    }

    // Replace layer
    pub fn ReplaceLayer(&mut self, old: SketchLayer, new: SketchLayer)
    {
        self._LayerChanges.Push((old, new));
    }

    // Replace group
    pub fn ReplaceGroup(&mut self, old: SketchGroup, new: SketchGroup)
    {
        self._GroupChanges.Push((old, new));
    }

    // Set units
    pub fn SetUnits(&mut self, old: impl Into<String>, new: impl Into<String>)
    {
        self._UnitsChange = Some((old.into(), new.into()));
    }

    // Append points
    pub fn AppendPoints(&mut self, offset: u32, points: Arr<'_, SketchPoint>)
    {
        self._PointOffset = offset;
        self._Points = Buff::FromDispenser(points.Size(), |i| points[i]);
    }

    // Replace entity
    pub fn ReplaceEntity(&mut self, old: SketchEntity, new: SketchEntity)
    {
        self._Replaced.Push((old, new));
    }

    // Consume the builder and transfer all staged changes into an owned patch
    pub fn Build(mut self) -> SketchPatch
    {
        SketchPatch {
            _Added:              self._Added.TakeBuff(),
            _Removed:            self._Removed.TakeBuff(),
            _Replaced:           self._Replaced.TakeBuff(),
            _Points:             self._Points,
            _PointOffset:        self._PointOffset,
            _AddedDimensions:    self._AddedDimensions.TakeBuff(),
            _RemovedDimensions:  self._RemovedDimensions.TakeBuff(),
            _ReplacedDimensions: self._ReplacedDimensions.TakeBuff(),
            _PlaneChange:        self._PlaneChange,
            _LayerChanges:       self._LayerChanges.TakeBuff(),
            _GroupChanges:       self._GroupChanges.TakeBuff(),
            _UnitsChange:        self._UnitsChange,
        }
    }
}

//-------------------------------------------------------------------------------------------------
// Mutation Notification ChangeSet Record (DTO)

/// Diagnostic delta emitted when a patch is committed, allowing targeted cache invalidation.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchChangeSet
{
    pub _AffectedIds: Buff<u32>,
    pub _DirtyBounds: SketchBounds,
    pub _Revision:    u64,
}

impl SketchChangeSet
{
    // Construct SketchChangeSet
    pub fn New(affected_ids: Buff<u32>, dirty_bounds: SketchBounds, revision: u64) -> Self
    {
        Self { _AffectedIds: affected_ids,
               _DirtyBounds: dirty_bounds,
               _Revision:    revision, }
    }
}

//-------------------------------------------------------------------------------------------------
// Bounded Undo / Redo History Engine (Non-Record)

/// Record capturing the document revision and history state associated with a save.
#[cfg(feature = "desktop")]
#[derive(Clone, Copy)]
pub(crate) struct SketchSavePoint
{
    _Revision: u64,
    _State:    Option<u64>,
}

#[cfg(feature = "desktop")]
impl SketchSavePoint
{
    pub(crate) fn Revision(&self) -> u64 { return self._Revision; }
}

/// Bounded undo/redo history manager tracking document revisions and dirty status.
pub struct SketchHistory
{
    _UndoStack:        Stash<SketchPatch>,
    _RedoStack:        Stash<SketchPatch>,
    _SavedRevision:    u64,
    _MaxDepth:         u32,
    _UndoStates:       Stash<(u64, u64)>,
    _RedoStates:       Stash<(u64, u64)>,
    _State:            u64,
    _SavedState:       Option<u64>,
    _NextState:        u64,
    _ObservedRevision: u64,
}

impl Default for SketchHistory
{
    // Construct the default SketchHistory
    fn default() -> Self { Self::New(128) }
}

impl SketchHistory
{
    // Construct SketchHistory
    pub fn New(max_depth: u32) -> Self
    {
        Self { _UndoStack:     Stash::New(),
               _RedoStack:     Stash::New(),
               _SavedRevision: 0,
               _MaxDepth:      max_depth.max(1), _UndoStates: Stash::New(), _RedoStates: Stash::New(), _State: 0, _SavedState: Some(0), _NextState: 1, _ObservedRevision: 0, }
    }

    pub fn CanUndo(&self) -> bool { !self._UndoStack.IsEmpty() }

    pub fn CanRedo(&self) -> bool { !self._RedoStack.IsEmpty() }

    pub fn UndoCount(&self) -> u32 { self._UndoStack.Size() }

    pub fn RedoCount(&self) -> u32 { self._RedoStack.Size() }

    // Mark saved
    pub fn MarkSaved(&mut self, current_revision: u64)
    {
        self._SavedRevision = current_revision;
        self._SavedState = Some(self._State);
        self._ObservedRevision = current_revision;
    }

    // Capture save point
    #[cfg(feature = "desktop")]
    pub(crate) fn CaptureSavePoint(&self, revision: u64) -> SketchSavePoint
    {
        return SketchSavePoint {
            _Revision: revision,
            _State:    (self._ObservedRevision == revision).then_some(self._State),
        };
    }

    // Mark save point
    #[cfg(feature = "desktop")]
    pub(crate) fn MarkSavePoint(&mut self, point: SketchSavePoint, currentRevision: u64)
    {
        if point._Revision == currentRevision {
            self.MarkSaved(currentRevision);
        } else {
            self._SavedRevision = point._Revision;
            self._SavedState = point._State;
        }
    }

    pub fn IsDirty(&self, current_revision: u64) -> bool
    {
        return self._SavedState != Some(self._State) || self._ObservedRevision != current_revision;
    }

    /// Applies a validated forward patch to the document and records it on the undo stack.
    pub fn CommitPatch(&mut self, doc: &mut SketchDocument, patch: SketchPatch)
                       -> Result<SketchChangeSet, String>
    {
        if patch.IsEmpty() {
            return Ok(SketchChangeSet::New(Buff::New(),
                                           SketchBounds::Empty(),
                                           doc.Revision()));
        }

        let mut patch = patch;
        Self::ExpandDependencies(doc, &mut patch);

        let change_set = Self::ApplyPatchInternal(doc, &patch)?;

        // Pushing a new commit invalidates the redo stack
        self._RedoStack.Clear();
        self._RedoStates.Clear();

        // Enforce max depth
        if self._UndoStack.Size() >= self._MaxDepth {
            let mut pruned = Stash::WithCapacity(self._MaxDepth);
            let mut states = Stash::WithCapacity(self._MaxDepth);
            let arr = self._UndoStack.Arr();
            let mut i = 1u32;
            while i < arr.Len() {
                pruned.Push(arr.Get(i).unwrap().clone());
                states.Push(self._UndoStates[i]);
                i += 1;
            }
            self._UndoStack = pruned;
            self._UndoStates = states;
        }

        self._UndoStack.Push(patch);
        self._UndoStates.Push((self._State, self._NextState));
        self._State = self._NextState;
        self._NextState += 1;
        self._ObservedRevision = doc.Revision();
        Ok(change_set)
    }

    // Rebuild a prospective undo without consuming the history entry on a failed validation.
    pub(crate) fn  PreviewUndo( &self, doc: &SketchDocument) -> Result< SketchDocument, String>
    {
        let     count = self._UndoStack.Size();
        if count == 0 {
            return Err( "No approved bore edit to undo".into());
        }
        let mut draft = doc.clone();
        Self::ApplyPatchInternal( &mut draft, &self._UndoStack[count - 1].Invert())?;
        Ok( draft)
    }

    /// Undoes the most recent patch and pushes its inverse onto the redo stack.
    pub fn Undo(&mut self, doc: &mut SketchDocument) -> Result<Option<SketchChangeSet>, String>
    {
        let Some(patch) = self._UndoStack.Pop() else {
            return Ok(None);
        };

        let inv_patch = patch.Invert();
        let change_set = Self::ApplyPatchInternal(doc, &inv_patch)?;
        self._RedoStack.Push(patch);
        let states = self._UndoStates.Pop().unwrap();
        self._State = states.0;
        self._RedoStates.Push(states);
        self._ObservedRevision = doc.Revision();
        Ok(Some(change_set))
    }

    /// Redoes the most recently undone patch.
    pub fn Redo(&mut self, doc: &mut SketchDocument) -> Result<Option<SketchChangeSet>, String>
    {
        let Some(patch) = self._RedoStack.Pop() else {
            return Ok(None);
        };

        let change_set = Self::ApplyPatchInternal(doc, &patch)?;
        self._UndoStack.Push(patch);
        let states = self._RedoStates.Pop().unwrap();
        self._State = states.1;
        self._UndoStates.Push(states);
        self._ObservedRevision = doc.Revision();
        Ok(Some(change_set))
    }

    // Expand dependencies
    fn ExpandDependencies(doc: &SketchDocument, patch: &mut SketchPatch)
    {
        Self::ExpandRemovedDimensions(doc, patch);
        Self::ExpandReplacedDimensions(doc, patch);
    }

    // Expand removed dimensions
    fn ExpandRemovedDimensions(doc: &SketchDocument, patch: &mut SketchPatch)
    {
        if patch._Removed.IsEmpty() {
            return;
        }
        let mut removed_dim_ids = std::collections::BTreeSet::new();
        patch._RemovedDimensions.Arr().Traverse(|d| {
            removed_dim_ids.insert(d._Id);
        });
        let mut extra = Stash::New();
        patch._Removed.Arr().Traverse(|rem| {
            doc.Dimensions().Traverse(|dim| {
                if dim._TargetEntityId == rem.Id() && !removed_dim_ids.contains(&dim._Id) {
                    removed_dim_ids.insert(dim._Id);
                    extra.Push(*dim);
                }
            });
        });
        if !extra.IsEmpty() {
            let mut combined = Stash::WithCapacity(patch._RemovedDimensions.Size() + extra.Size());
            patch._RemovedDimensions.Arr().Traverse(|d| combined.Push(*d));
            extra.Arr().Traverse(|d| combined.Push(*d));
            patch._RemovedDimensions = combined.IntoBuff();
        }
    }

    // Expand replaced dimensions
    fn ExpandReplacedDimensions(doc: &SketchDocument, patch: &mut SketchPatch)
    {
        if patch._Replaced.IsEmpty() {
            return;
        }
        let mut replaced_dim_ids = std::collections::BTreeSet::new();
        patch._ReplacedDimensions.Arr().Traverse(|(old, _)| {
            replaced_dim_ids.insert(old._Id);
        });
        let mut extra = Stash::New();
        patch._Replaced.Arr().Traverse(|(_old_ent, new_ent)| {
            doc.Dimensions().Traverse(|dim| {
                if dim._TargetEntityId == new_ent.Id() && !replaced_dim_ids.contains(&dim._Id) {
                    replaced_dim_ids.insert(dim._Id);
                    if let Some(up) = Self::ComputeUpdatedDimension(dim, new_ent) {
                        extra.Push((*dim, up));
                    }
                }
            });
        });
        if !extra.IsEmpty() {
            let mut combined = Stash::WithCapacity(patch._ReplacedDimensions.Size() + extra.Size());
            patch._ReplacedDimensions.Arr().Traverse(|p| combined.Push(*p));
            extra.Arr().Traverse(|p| combined.Push(*p));
            patch._ReplacedDimensions = combined.IntoBuff();
        }
    }

    // Compute updated dimension
    fn ComputeUpdatedDimension(dim: &SketchDimension, new_ent: &SketchEntity) -> Option<SketchDimension>
    {
        let mut updated = *dim;
        match (dim._Kind, new_ent.Primitive()) {
            (crate::fleck::sketch_dimension::DimensionKind::LinearAligned
             | crate::fleck::sketch_dimension::DimensionKind::LinearHorizontal
             | crate::fleck::sketch_dimension::DimensionKind::LinearVertical,
             crate::fleck::sketch::SketchPrimitive::Line(l)) => {
                updated._P1 = l._Start;
                updated._P2 = l._End;
                updated._TextPos = SketchDimension::ComputeDefaultTextPos(
                    updated._Kind, updated._P1, updated._P2, updated._Offset,
                );
                Some(updated)
            }
            (crate::fleck::sketch_dimension::DimensionKind::Radial
             | crate::fleck::sketch_dimension::DimensionKind::Diametral,
             crate::fleck::sketch::SketchPrimitive::Circle(c)) => {
                let dx = dim._P2._X - dim._P1._X;
                let dy = dim._P2._Y - dim._P1._Y;
                let angle = if dx.abs() > 1e-9 || dy.abs() > 1e-9 { dy.atan2(dx) } else { 0.0 };
                updated._P1 = c._Center;
                updated._P2 = SketchPoint::New(
                    c._Center._X + c._Radius * angle.cos(),
                    c._Center._Y + c._Radius * angle.sin(),
                );
                updated._TextPos = SketchDimension::ComputeDefaultTextPos(
                    updated._Kind, updated._P1, updated._P2, updated._Offset,
                );
                Some(updated)
            }
            (crate::fleck::sketch_dimension::DimensionKind::Radial
             | crate::fleck::sketch_dimension::DimensionKind::Diametral,
             crate::fleck::sketch::SketchPrimitive::Arc(a)) => {
                let dx = dim._P2._X - dim._P1._X;
                let dy = dim._P2._Y - dim._P1._Y;
                let angle = if dx.abs() > 1e-9 || dy.abs() > 1e-9 { dy.atan2(dx) } else { a._StartAngle };
                updated._P1 = a._Center;
                updated._P2 = SketchPoint::New(
                    a._Center._X + a._Radius * angle.cos(),
                    a._Center._Y + a._Radius * angle.sin(),
                );
                updated._TextPos = SketchDimension::ComputeDefaultTextPos(
                    updated._Kind, updated._P1, updated._P2, updated._Offset,
                );
                Some(updated)
            }
            _ => None,
        }
    }

    // Apply patch internal
    fn ApplyPatchInternal(doc: &mut SketchDocument, patch: &SketchPatch)
                          -> Result<SketchChangeSet, String>
    {
        if !patch._Points.IsEmpty() {
            doc.AppendPointData(patch._PointOffset, patch._Points.Arr())?;
        }
        let mut affected = Stash::New();
        let mut dirty_bounds = SketchBounds::Empty();

        // Pass 1: Compute dirty bounds while doc is borrowed immutably
        {
            let arena = doc.PointArena();
            patch._Removed.Arr().Traverse(|rem| {
                                    dirty_bounds.ExpandByBounds(rem.Bounds(arena));
                                });
            patch._Replaced.Arr().Traverse(|(old_ent, new_ent)| {
                                     dirty_bounds.ExpandByBounds(old_ent.Bounds(arena));
                                     dirty_bounds.ExpandByBounds(new_ent.Bounds(arena));
                                 });
            patch._Added.Arr().Traverse(|add| {
                                  dirty_bounds.ExpandByBounds(add.Bounds(arena));
                              });
        }

        // Pass 2: Apply mutations to doc
        patch._Removed.Arr().Traverse(|rem| {
            affected.Push(rem.Id());
            let _ = doc.RemoveEntity(rem.Id());
        });

        patch._Replaced.Arr().Traverse(|(old_ent, new_ent)| {
            affected.Push(old_ent.Id());
            if let Some(existing) = doc.FindEntityMut(old_ent.Id()) {
                *existing = new_ent.clone();
            }
        });

        patch._Added.Arr().Traverse(|add| {
            affected.Push(add.Id());
            let _ = doc.RemoveEntity(add.Id()); // in case re-inserting during redo
            doc.InsertEntity(add.clone());
        });

        // Apply dimension mutations
        patch._RemovedDimensions.Arr().Traverse(|rem| {
            let _ = doc.RemoveDimension(rem._Id);
        });

        patch._ReplacedDimensions.Arr().Traverse(|(_old, new)| {
            doc.InsertDimension(*new);
        });

        patch._AddedDimensions.Arr().Traverse(|add| {
            doc.InsertDimension(*add);
        });

        // Apply document-level setting mutations
        if let Some((_old, new)) = &patch._PlaneChange {
            doc.SetPlane(*new);
        }

        patch._LayerChanges.Arr().Traverse(|(_old, new)| {
            if let Some(layer) = doc.FindLayerMut(new.Id()) {
                *layer = new.clone();
            }
        });

        patch._GroupChanges.Arr().Traverse(|(_old, new)| {
            if let Some(group) = doc.FindGroupMut(new.Id()) {
                *group = new.clone();
            }
        });

        if let Some((_old, new)) = &patch._UnitsChange {
            doc.SetUnits(new.clone());
        }

        if !patch._Replaced.IsEmpty()
            || !patch._AddedDimensions.IsEmpty()
            || !patch._RemovedDimensions.IsEmpty()
            || !patch._ReplacedDimensions.IsEmpty()
            || patch._PlaneChange.is_some()
            || !patch._LayerChanges.IsEmpty()
            || !patch._GroupChanges.IsEmpty()
            || patch._UnitsChange.is_some()
        {
            doc.Touch();
        }

        Ok(SketchChangeSet::New(affected.IntoBuff(),
                                dirty_bounds,
                                doc.Revision()))
    }
}

//-------------------------------------------------------------------------------------------------
