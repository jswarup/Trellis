// tensor.rs --------------------------------------------------------------------------------------
use crate::fresco::{ ShapeError, TensorShape };
use crate::labyrinth::error::{ LabyrinthError, LabyrinthErrorKind };
use crate::silo::Arr;

// Validated row-major tensor layouts and bounded CPU tensor math operations.

//-------------------------------------------------------------------------------------------------

pub const K_F32_BYTE_WIDTH: u32 = size_of::< f32>() as u32;

//-------------------------------------------------------------------------------------------------

/// Validated contiguous row-major `f32` tensor layout descriptor.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct TensorDesc
{
    _Shape:     TensorShape,
    _ByteCount: u32,
}

impl TensorDesc
{
    // Construct from shape
    pub fn  FromShape( shape: TensorShape) -> Result< Self, LabyrinthError>
    {
        let     dims = shape.DimsArray();
        let     dims = Arr::from( &dims);
        let     rank = shape.Rank();
        if rank > dims.Len()
        {
            return Err( ShapeError::RankOverflow( rank as usize).into());
        }
        return Self::FromCheckedShape( TensorShape::FromArr( dims.Slice( 0, rank))?);
    }

    // Construct from checked shape
    fn  FromCheckedShape( shape: TensorShape) -> Result< Self, LabyrinthError>
    {
        return Ok( Self {
            _Shape:     shape,
            _ByteCount: CheckedF32Bytes( shape.TotalElements())?,
        });
    }

    // Construct a vector-shaped value
    pub fn  Vector( len: u32) -> Result< Self, LabyrinthError>
    {
        return Self::FromCheckedShape( TensorShape::Vector( len)?);
    }

    // Construct a matrix layout
    pub fn  Matrix( rows: u32, cols: u32) -> Result< Self, LabyrinthError>
    {
        return Self::FromCheckedShape( TensorShape::Matrix( rows, cols)?);
    }

    #[inline]
    pub fn  Shape( &self) -> &TensorShape
    {
        return &self._Shape;
    }

    #[inline]
    pub fn  ElementCount( &self) -> u32
    {
        return self._ByteCount / K_F32_BYTE_WIDTH;
    }

    #[inline]
    pub fn  ByteCount( &self) -> u32
    {
        return self._ByteCount;
    }

    // Validate elements
    pub fn  ValidateElements( &self, actual: u32, label: &'static str) -> Result< (), LabyrinthError>
    {
        let     expected = self.ElementCount();
        if actual != expected
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::ElementCountMismatch,
                format!(
                    "{} element count mismatch: expected {}, got {}",
                    label, expected, actual
                ),
            ));
        }
        return Ok( ());
    }

    // Validate min bytes
    pub fn  ValidateMinBytes( &self, availableBytes: usize, label: &'static str) -> Result< (), LabyrinthError>
    {
        let     needed = self._ByteCount as usize;
        if availableBytes < needed
        {
            return Err( LabyrinthError::New(
                LabyrinthErrorKind::BufferTooSmall,
                format!(
                    "{} buffer too small: need {} bytes, got {}",
                    label, needed, availableBytes
                ),
            ));
        }
        return Ok( ());
    }
}

//-------------------------------------------------------------------------------------------------

// Checked f32 bytes
pub fn  CheckedF32Bytes( elements: u32) -> Result< u32, LabyrinthError>
{
    return elements.checked_mul( K_F32_BYTE_WIDTH).ok_or_else( || {
        LabyrinthError::New(
            LabyrinthErrorKind::ByteSizeOverflow,
            format!( "Byte size for {} f32 elements overflows u32 capacity", elements),
        )
    });
}

//-------------------------------------------------------------------------------------------------

// Validate finite f32
pub fn  ValidateFiniteF32( values: Arr< '_, f32>, label: &'static str) -> Result< (), LabyrinthError>
{
    let     mut badIndex = u32::MAX;
    values.USeg().Span( |idx| {
        if !values[idx].is_finite()
        {
            badIndex = idx;
            return false;
        }
        return true;
    });
    if badIndex != u32::MAX
    {
        return Err( LabyrinthError::New(
            LabyrinthErrorKind::NonFiniteValue,
            format!( "Non-finite f32 value in {} at index {}", label, badIndex),
        ));
    }
    return Ok( ());
}

//-------------------------------------------------------------------------------------------------
