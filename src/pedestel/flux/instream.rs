//-- instream.rs -----------------------------------------------------------------------------------------------------------------------
use crate::silo::Arr;
use std::io::Read;
use std::{ cmp, fs, io, path::Path };

// Indexed byte input over borrowed data or an owned cache backed by a reader.

//---------------------------------------------------------------------------------------------------------------------------------

/// Indexed byte-input contract used by parsers over fixed or cached storage.
pub trait IStream {
    fn  Size( &self) -> u32;
    fn  At( &mut self, offset: u32) -> u8;

    // Read the byte range at the requested offset
    fn  BytesAt( &mut self, offset: u32, count: u32) -> Arr< '_, u8>;
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Borrowed immutable byte stream with no owned input allocation.
pub struct FixedStream< 'a> {
    _Arr: Arr< 'a, u8>,
}
impl< 'a> From<Arr<'a, u8>> for FixedStream< 'a> {
    // Convert the source value into the destination representation
    fn  from( arr: Arr< 'a, u8>) -> Self {
        Self { _Arr: arr }
    }
}
impl< 'a> From<&'a str> for FixedStream< 'a> {
    // Convert the source value into the destination representation
    fn  from( strVal: &'a str) -> Self {
        Self::from( crate::silo::arr::Arr::from( strVal.as_bytes()))
    }
}
impl< 'a> IStream for FixedStream<'a>
{
    fn  Size( &self) -> u32
    {
        self._Arr.Size()
    }
    fn  At( &mut self, offset: u32) -> u8
    {
        if offset < self.Size() {
            *self._Arr.Get( offset).unwrap()
        } else {
            0
        }
    }

    // Read the byte range at the requested offset
    fn  BytesAt( &mut self, offset: u32, count: u32) -> Arr< '_, u8> {
        let     sz = self.Size();
        let     start = offset;
        if offset < sz {
            let     end = cmp::min( start.saturating_add( count), sz);
            self._Arr.Slice( offset, end - start)
        } else {
            crate::silo::arr::Arr::Empty()
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Owns a reader and its indexed byte cache for incremental parsing.
pub struct BuffStream< R: Read>
{
    _Inner: R,
    _Buff: crate::silo::stash::Stash< u8>,
}
impl< R: Read> From< R> for BuffStream< R> {
    // Convert the source value into the destination representation
    fn  from( inner: R) -> Self
    {
        Self {
            _Inner: inner,
            _Buff: crate::silo::stash::Stash::WithCapacity( 4096),
        }
    }
}
impl TryFrom< &Path> for BuffStream< fs::File> {
    type Error = io::Error;

    // Validate and convert the source value
    fn  try_from( path: &Path) -> io::Result< Self>
    {
        let     file = fs::File::open( path)?;
        Ok( Self::from( file))
    }
}
impl TryFrom< &str> for BuffStream< fs::File> {
    type Error = io::Error;

    // Validate and convert the source value
    fn  try_from( path: &str) -> io::Result< Self>
    {
        let     file = fs::File::open( path)?;
        Ok( Self::from( file))
    }
}
impl BuffStream< fs::File>
{
    // Construct from file
    pub fn  FromFile< P: AsRef< Path>>( path: P) -> io::Result< Self>
    {
        Self::try_from( path.as_ref())
    }

    // Construct from path
    pub fn  FromPath( path: &Path) -> io::Result< Self>
    {
        Self::try_from( path)
    }

    // Construct from file handle
    pub fn  FromFileHandle( file: fs::File) -> io::Result< Self>
    {
        Ok( Self::from( file))
    }
}
impl BuffStream< io::Stdin>
{
    // Construct from stdin
    pub fn  FromStdin() -> io::Result< Self>
    {
        Ok( Self::from( io::stdin()))
    }
}
impl< R: Read> BuffStream< R>
{
    /// Read a byte, with end of input represented by `Ok(None)`.
    pub fn  ReadAt( &mut self, offset: u32) -> io::Result< Option< u8>>
    {
        let     end = offset.checked_add( 1)
                            .ok_or_else( || io::Error::new( io::ErrorKind::InvalidInput, "Byte offset exceeds stream range"))?;
        self.EnsureCached( end)?;
        return Ok( self._Buff.Arr().Get( offset).copied());
    }

    /// Read up to `count` bytes. A short successful view means end of input.
    pub fn  ReadBytesAt( &mut self, offset: u32, count: u32) -> io::Result< Arr< '_, u8>>
    {
        if count == 0
        {
            return Ok( Arr::Empty());
        }
        let     end = offset.checked_add( count)
                            .ok_or_else( || io::Error::new( io::ErrorKind::InvalidInput, "Byte range exceeds stream range"))?;
        self.EnsureCached( end)?;
        return Ok( self._Buff.Arr().Slice( offset, count));
    }

    // Ensure cached
    pub fn  EnsureCached( &mut self, required: u32) -> io::Result< ()>
    {
        if self._Buff.Size() >= required
        {
            return Ok( ());
        }
        let     mut chunk = [0u8; 4096];
        while self._Buff.Size() < required
        {
            if self.ReadChunk( &mut chunk)? == 0
            {
                break;
            }
        }
        return Ok( ());
    }

    // Read all
    pub fn  ReadAll( &mut self) -> io::Result< ()>
    {
        let     mut chunk = [0u8; 65536];
        while self.ReadChunk( &mut chunk)? != 0 {}
        return Ok( ());
    }

    // Read a bounded chunk of leaf content
    fn  ReadChunk( &mut self, chunk: &mut [u8]) -> io::Result< u32>
    {
        let     readBytes = loop
        {
            match self._Inner.read( chunk)
            {
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                result => break result? as u32,
            }
        };
        if readBytes != 0
        {
            let     currSize = self._Buff.Size();
            let     newSize  = currSize.checked_add( readBytes)
                                       .ok_or_else( || io::Error::new( io::ErrorKind::InvalidData, "Input exceeds stream range"))?;
            self._Buff.Resize( newSize, |_| 0u8);
            self._Buff.MutArr().Slice( currSize, readBytes)
                               .CopyFrom( Arr::from( &chunk[..readBytes as usize]));
        }
        return Ok( readBytes);
    }
}
impl< R: Read> IStream for BuffStream< R> {
    fn  Size( &self) -> u32
    {
        self._Buff.Size()
    }

    // Read the byte at the requested input offset
    fn  At( &mut self, offset: u32) -> u8
    {
        let     _ = self.EnsureCached( offset.saturating_add( 1));
        if offset < self.Size() {
            *self._Buff.Arr().Get( offset).unwrap()
        } else {
            0
        }
    }

    // Read the byte range at the requested offset
    fn  BytesAt( &mut self, offset: u32, count: u32) -> Arr< '_, u8> {
        let     _ = self.EnsureCached( offset.saturating_add( count));
        let     sz = self.Size();
        let     start = offset;
        if offset < sz {
            let     end = cmp::min( start.saturating_add( count), sz);
            self._Buff.Arr().Slice( offset, end - start)
        } else {
            crate::silo::arr::Arr::Empty()
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
