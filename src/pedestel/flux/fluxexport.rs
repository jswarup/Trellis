//-- fluxexport.rs -----------------------------------------------------------------------------------------------------------------------
use super::JsonOutStream;
use std::fmt;
use u64;

// Borrowed export descriptors and source/sink contracts for structured values.

type ObjExp< 'a> = Box< dyn FnMut( &mut String, &mut FieldExp< 'a>) -> bool + 'a>;
pub enum FieldExp< 'a> {
    Null,
    Str( &'a str),
    String( String),
    U64( u64),
    F64( f64),
    Bool( bool),
    Arr( Box< dyn FnMut( &mut FieldExp< 'a>) -> bool + 'a>),
    Obj( ObjExp< 'a>),
    FluxSource( &'a dyn IFluxExportSource),
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Consumes borrowed field descriptors to serialize structured values.
pub trait IFluxExportSink {
    // Serialize the supplied Flux field descriptor
    fn  DispatchFieldExp( &mut self, field: FieldExp);
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Exposes a value as a borrowed field descriptor for an export sink.
pub trait IFluxExportSource {
    // Expose fields to the Flux export sink
    fn  FetchFieldExp< 'a>(&'a self, _field: &mut FieldExp< 'a>) {}
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< T: IFluxExportSource + ?Sized> IFluxExportSource for &T {
    // Expose fields to the Flux export sink
    fn  FetchFieldExp< 'a>(&'a self, field: &mut FieldExp< 'a>) {
        ( **self).FetchFieldExp( field);
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< 'a> fmt::Display for dyn IFluxExportSource + 'a
{
    // Serialize the field source as compact JSON for display
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        let     mut output = String::new();
        {
            let     mut jsonStream = JsonOutStream::New( &mut output, false);
            jsonStream.DispatchFieldExp( FieldExp::FluxSource( self));
        }
        return write!( f, "{}", output);
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

impl< 'a> fmt::Debug for dyn IFluxExportSource + 'a
{
    // Serialize the field source as multiline JSON for debugging
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        let     mut output = String::new();
        {
            let     mut jsonStream = JsonOutStream::New( &mut output, true);
            jsonStream.DispatchFieldExp( FieldExp::FluxSource( self));
        }
        return write!( f, "{}", output);
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
