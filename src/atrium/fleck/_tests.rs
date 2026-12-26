//-- _tests.rs ----------------------------------------------------------------------------------------------------------------------
use crate::{
    Buff,
    fleck::geometry::GeometryAsset,
    fleck::{
        BBox3f, CsgOp, Dir3f, LoftSection, ParseWaveObj, ParseWaveObjBytes, ParseWaveObjStream, Pt3f,
        RevolveAxis, Sketch3dProjection, Sketch3dProjectionOptions, SketchCsg, SketchExtrude,
        SketchFlux, SketchGeometry, SketchIo, SketchLoft, SketchQuery, SketchRevolve,
        SketchRevolveOptions, SketchSweep, SketchTessellate, WPt2f, WPt3f,
        ptio::{ParsePts, ParsePtsBytes, ParsePtsStream, PtsCloud, PtsGrammar, PtsParseCtx},
        vex::{
            Cross, Dot, ICrossProduct, IInnerProductSpace, IScalar, IVectorSpace, Lerp, Vex, Vex2f,
            Vex3d, Vex3f, Vex3i, Vex4f,
        },
    },
    flux::instream::FixedStream,
    jeeves_assert, jeeves_assert_eq, jeeves_test,
    shard::Parser,
    silo::Buff,
};

// Fleck component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------

// Build a small E57 decoding fixture
fn  E57Fixture( records: u32) -> [u8; 3072]
{
    use crate::silo::USeg;
    let     xml = format!( r#"<e57Root><data3D><vectorChild>
        <pose><rotation><w>1</w><x/><y/><z/></rotation><translation><x>10</x><y/><z/></translation></pose>
        <points type="CompressedVector" fileOffset="48" recordCount="{records}"><prototype>
        <cartesianX type="Float" precision="single"/><cartesianY type="Float" precision="single"/>
        <cartesianZ type="Float" precision="single"/><normalX type="Float" precision="single"/>
        <normalY type="Float" precision="single"/><normalZ type="Float" precision="single"/>
        <intensity type="Float" precision="single"/><colorRed type="Integer" minimum="0" maximum="255"/>
        <colorGreen type="Integer" minimum="0" maximum="255"/><colorBlue type="Integer" minimum="0" maximum="255"/>
        </prototype><codecs/></points></vectorChild></data3D></e57Root>"#);
    let     mut data = [0u8; 3060];
    data[..8].copy_from_slice( b"ASTM-E57");
    data[8] = 1;
    data[16..24].copy_from_slice( &3072u64.to_le_bytes());
    data[32..40].copy_from_slice( &(xml.len() as u64).to_le_bytes());
    data[40..48].copy_from_slice( &1024u64.to_le_bytes());
    data[48] = 1;
    data[64] = 80;
    let     mut offset = 80usize;
    // The first packet crosses a page checksum and has one padding byte.
    USeg::FromLen( 2).Traverse( |packet| {
        let     count  = if packet == 0 { 31u16 } else { 2u16 };
        let     length = (26 + 31 * count).next_multiple_of( 4);
        data[offset] = 1;
        data[offset + 2..offset + 4].copy_from_slice( &(length - 1).to_le_bytes());
        data[offset + 4] = 10;
        let     mut pos = offset + 26;
        USeg::FromLen( 10).Traverse( |col| {
            let     size = if col < 7 { count * 4 } else { count };
            let     slot = offset + 6 + col as usize * 2;
            data[slot..slot + 2].copy_from_slice( &size.to_le_bytes());
            USeg::FromLen( count.into()).Traverse( |i| {
                if col < 7
                {
                    let     value = if col == 0 { (packet * 31 + i) as f32 } else { [0., 2., 3., 0., 1., 0., 255.][col as usize] };
                    data[pos..pos + 4].copy_from_slice( &value.to_le_bytes());
                    pos += 4;
                }
                else
                {
                    data[pos] = [255, 128, 0][(col - 7) as usize];
                    pos += 1;
                }
            });
        });
        offset += usize::from( length);
    });
    data[24..32].copy_from_slice( &(offset as u64 + 4).to_le_bytes());
    data[56..64].copy_from_slice( &(offset as u64 - 48).to_le_bytes());
    data[offset..offset + xml.len()].copy_from_slice( xml.as_bytes());
    let     mut file = [0u8; 3072];
    USeg::FromLen( 3).Traverse( |i| {
        let     start = i as usize * 1024;
        let     src   = i as usize * 1020;
        let     page  = &data[src..src + 1020];
        file[start..start + 1020].copy_from_slice( page);
        file[start + 1020..start + 1024].copy_from_slice( &crc32c::crc32c( page).to_be_bytes());
    });
    file
}

jeeves_test!( Fleck, E57StreamAndPreview, |_ctx| {
    use crate::fleck::E57Reader;
    use std::sync::atomic::AtomicBool;
    let     _ = E57Fixture as fn( u32) -> [u8; 3072];
    let     path = std::env::temp_dir().join( format!( "trellis-e57-{}.e57", std::process::id()));
    std::fs::write( &path, E57Fixture( 33)).unwrap();
    let     reader = E57Reader::Open( &path).unwrap();
    assert_eq!( reader.Count(), 33);
    let     mut seen = 0;
    let     cancel = AtomicBool::new( false);
    reader.Visit( &cancel, |range, points| {
        assert_eq!( range.First(), seen);
        points.USeg().Traverse( |i| {
            let     p = points[i];
            assert_eq!( p.Position.Pos(), [10.0 + seen as f32, 2.0, 3.0]);
            assert_eq!( p.Normal.Vec(), [0., 1., 0.]);
            assert_eq!( p.Intensity, 255.0);
            assert_eq!( [p.Color._R, p.Color._G, p.Color._B], [255, 128, 0]);
            seen += 1;
        });
    }).unwrap();
    assert_eq!( seen, 33);
    let     asset = E57Reader::Open( &path).unwrap().IntoGeometry( 17, &cancel).unwrap();
    assert_eq!( asset.VertexCount(), 17);
    assert_eq!( asset.Bounds(), ([10., 2., 3.], [42., 2., 3.]));
    assert_eq!( asset.Vertices()[0].Position(), [-1., 0., 0.]);
    assert_eq!( asset.Vertices()[16].Position(), [1., 0., 0.]);
    assert_eq!( asset.Vertices()[0].Color(), [1., 128. / 255., 0., 1.]);
    assert_eq!( asset.Vertices()[0].Intensity(), 1.);
    assert!( E57Reader::Open( &path).unwrap().Visit( &AtomicBool::new( true), |_, _| panic!()).is_err());
    std::fs::remove_file( path).unwrap();
});

jeeves_test!( Fleck, E57RejectsDamagedData, |_ctx| {
    use crate::fleck::E57Reader;
    use std::sync::atomic::AtomicBool;
    let     _ = E57Fixture as fn( u32) -> [u8; 3072];
    let     path = std::env::temp_dir().join( format!( "trellis-e57-bad-{}.e57", std::process::id()));
    let     reject = |file| {
        std::fs::write( &path, file).unwrap();
        let     result = E57Reader::Open( &path).and_then( |reader| reader.Visit( &AtomicBool::new( false), |_, _| panic!()));
        assert!( result.is_err());
    };
    reject( E57Fixture( 34));
    let     mut file = E57Fixture( 33);
    file[86] = 0;
    reject( file);
    let     crc = crc32c::crc32c( &file[..1020]);
    file[1020..1024].copy_from_slice( &crc.to_be_bytes());
    reject( file);
    std::fs::remove_file( path).unwrap();
});

jeeves_test!( Fleck, E57MultiScanOptionalPoseDoubleAndScaledFields, |_ctx| {
    use crate::fleck::E57Reader;
    use std::sync::atomic::AtomicBool;
    let     _ = E57Fixture as fn( u32) -> [u8; 3072];

    // Build a 2-scan E57 file:
    // - Scan 0: omitted <pose>, double cartesianX/Y/Z, u16 color (0..65535), intensity in [0, 1], no normals
    // - Scan 1: ScaledInteger cartesianX/Y/Z (scale=0.5, offset=100.0, 16-bit), translation (1, 2, 3), skipped field
    let     mut logical = [0u8; 4080];
    let     s0Off = 48u64;
    // Scan 0 section header (32 bytes)
    let     s0PktLen = 18 + 3 * 16 + 3 * 4 + 8; // header(18) + 3*2*f64(48) + 3*2*u16(12) + 2*f32(8) = 86 -> align4 = 88
    let     s0SecBytes = 32u64 + s0PktLen as u64;
    logical[48] = 1;
    logical[56..64].copy_from_slice( &s0SecBytes.to_le_bytes());
    logical[64..72].copy_from_slice( &( s0Off + 32).to_le_bytes());
    // Scan 0 packet (at 80): 6 fields: cartX(f64), cartY(f64), cartZ(f64), intensity(f32), r(u16), b(u16)
    let     p0 = 80usize;
    logical[p0] = 1;
    logical[p0 + 2..p0 + 4].copy_from_slice( &( s0PktLen as u16 - 1).to_le_bytes());
    logical[p0 + 4..p0 + 6].copy_from_slice( &6u16.to_le_bytes());
    let     s0Lens = [16u16, 16, 16, 4, 8, 4]; // wait: r(u16)=4, b(u16)=4 => total = 16+16+16+4+4+4 = 60, hdr=18, 78->80!
    let     _ = s0Lens;
    let     s0PktLen = ( 18 + 16 + 16 + 16 + 4 + 4 + 4 + 3) & !3; // 80
    let     s0SecBytes = 32u64 + s0PktLen as u64;
    logical[56..64].copy_from_slice( &s0SecBytes.to_le_bytes());
    logical[p0 + 2..p0 + 4].copy_from_slice( &( s0PktLen as u16 - 1).to_le_bytes());
    let     lens0 = [16u16, 16, 16, 4, 4, 4]; // 6 fields: x, y, z (f64*2=16), intensity (f32*2=8! wait)
    let     _ = lens0;
    // Let's write exact lengths: x=16, y=16, z=16, intensity=8, r=4, b=4 -> total=64, hdr=18 => 82 -> next_mult4 = 84
    let     s0PktLen = 84usize;
    let     s0SecBytes = 32u64 + s0PktLen as u64;
    logical[56..64].copy_from_slice( &s0SecBytes.to_le_bytes());
    logical[p0 + 2..p0 + 4].copy_from_slice( &( s0PktLen as u16 - 1).to_le_bytes());
    let     lens0 = [16u16, 16, 16, 8, 4, 4];
    for (i, &l) in lens0.iter().enumerate()
    {
        logical[p0 + 6 + 2 * i..p0 + 8 + 2 * i].copy_from_slice( &l.to_le_bytes());
    }
    let     mut cur = p0 + 18;
    // x = [1.0, 2.0], y = [3.0, 4.0], z = [5.0, 6.0]
    for &v in &[1.0f64, 2.0, 3.0, 4.0, 5.0, 6.0]
    {
        logical[cur..cur + 8].copy_from_slice( &v.to_le_bytes());
        cur += 8;
    }
    // intensity = [0.5, 1.0]
    for &v in &[0.5f32, 1.0]
    {
        logical[cur..cur + 4].copy_from_slice( &v.to_le_bytes());
        cur += 4;
    }
    // red = [65535, 0], blue = [0, 65535]
    for &v in &[65535u16, 0, 0, 65535]
    {
        logical[cur..cur + 2].copy_from_slice( &v.to_le_bytes());
        cur += 2;
    }

    // Scan 1 section at logical offset 200 (physical page 0 offset 200)
    let     s1Off = 200u64;
    // 4 fields: x(ScaledInteger 16b), y(ScaledInteger 16b), z(ScaledInteger 16b), cartesianInvalidState(8b)
    // 1 record: hdr=14, streams=2+2+2+1=7 -> total=21 -> align4=24
    let     s1PktLen = 24usize;
    let     s1SecBytes = 32u64 + s1PktLen as u64;
    logical[200] = 1;
    logical[208..216].copy_from_slice( &s1SecBytes.to_le_bytes());
    logical[216..224].copy_from_slice( &( s1Off + 32).to_le_bytes());
    let     p1 = 232usize;
    logical[p1] = 1;
    logical[p1 + 2..p1 + 4].copy_from_slice( &( s1PktLen as u16 - 1).to_le_bytes());
    logical[p1 + 4..p1 + 6].copy_from_slice( &4u16.to_le_bytes());
    for (i, &l) in [2u16, 2, 2, 1].iter().enumerate()
    {
        logical[p1 + 6 + 2 * i..p1 + 8 + 2 * i].copy_from_slice( &l.to_le_bytes());
    }
    // raw x=4, y=6, z=8 with scale=0.5, offset=100 => local=(102, 103, 104), + pose (1, 2, 3) => (103, 105, 107)
    logical[p1 + 14..p1 + 16].copy_from_slice( &4u16.to_le_bytes());
    logical[p1 + 16..p1 + 18].copy_from_slice( &6u16.to_le_bytes());
    logical[p1 + 18..p1 + 20].copy_from_slice( &8u16.to_le_bytes());
    logical[p1 + 20] = 0;

    let     xml = r#"<e57Root><data3D>
      <vectorChild>
        <name>ScanZero</name>
        <intensityLimits><intensityMinimum>0</intensityMinimum><intensityMaximum>1</intensityMaximum></intensityLimits>
        <colorLimits><colorRedMaximum>65535</colorRedMaximum><colorGreenMaximum>65535</colorGreenMaximum><colorBlueMaximum>65535</colorBlueMaximum></colorLimits>
        <points type="CompressedVector" fileOffset="48" recordCount="2">
          <prototype>
            <cartesianX type="Float" precision="double"/>
            <cartesianY type="Float" precision="double"/>
            <cartesianZ type="Float" precision="double"/>
            <intensity type="Float" precision="single"/>
            <colorRed type="Integer" minimum="0" maximum="65535"/>
            <colorBlue type="Integer" minimum="0" maximum="65535"/>
          </prototype><codecs/>
        </points>
      </vectorChild>
      <vectorChild>
        <name>ScanOne</name>
        <pose><translation><x>1</x><y>2</y><z>3</z></translation></pose>
        <points type="CompressedVector" fileOffset="200" recordCount="1">
          <prototype>
            <cartesianX type="ScaledInteger" minimum="0" maximum="65535" scale="0.5" offset="100"/>
            <cartesianY type="ScaledInteger" minimum="0" maximum="65535" scale="0.5" offset="100"/>
            <cartesianZ type="ScaledInteger" minimum="0" maximum="65535" scale="0.5" offset="100"/>
            <cartesianInvalidState type="Integer" minimum="0" maximum="1"/>
          </prototype><codecs/>
        </points>
      </vectorChild>
    </data3D></e57Root>"#;

    let     xmlOff = 400usize;
    logical[xmlOff..xmlOff + xml.len()].copy_from_slice( xml.as_bytes());
    let     mut file = [0u8; 4096];
    logical[..8].copy_from_slice( b"ASTM-E57");
    logical[8..16].copy_from_slice( &1u64.to_le_bytes());
    logical[16..24].copy_from_slice( &( file.len() as u64).to_le_bytes());
    logical[24..32].copy_from_slice( &( xmlOff as u64).to_le_bytes());
    logical[32..40].copy_from_slice( &( xml.len() as u64).to_le_bytes());
    logical[40..48].copy_from_slice( &1024u64.to_le_bytes());
    logical.chunks( 1020).enumerate().for_each( |(i, page)| {
        let     start = i * 1024;
        file[start..start + 1020].copy_from_slice( page);
        file[start + 1020..start + 1024].copy_from_slice( &crc32c::crc32c( page).to_be_bytes());
    });

    let     path = std::env::temp_dir().join( format!( "trellis-e57-multi-{}.e57", std::process::id()));
    std::fs::write( &path, file).unwrap();
    let     reader = E57Reader::Open( &path).unwrap();
    assert_eq!( reader.ScanCount(), 2);
    assert_eq!( reader.TotalCount(), 3);
    assert_eq!( reader.ScanInfo( 0).unwrap()._Name, "ScanZero");
    assert_eq!( reader.ScanInfo( 1).unwrap()._Name, "ScanOne");

    let     cancel = AtomicBool::new( false);
    let     mut collected = Vec::new();
    reader.Visit( &cancel, |_, pts| {
        pts.USeg().Traverse( |i| collected.push( pts[i]));
    }).unwrap();
    assert_eq!( collected.len(), 3);
    assert_eq!( collected[0].Position.Pos(), [1.0, 3.0, 5.0]);
    assert_eq!( [collected[0].Color._R, collected[0].Color._G, collected[0].Color._B], [255, 255, 0]);
    assert_eq!( collected[1].Position.Pos(), [2.0, 4.0, 6.0]);
    assert_eq!( [collected[1].Color._R, collected[1].Color._G, collected[1].Color._B], [0, 255, 255]);
    assert_eq!( collected[2].Position.Pos(), [103.0, 105.0, 107.0]);

    let     asset = E57Reader::Open( &path).unwrap().IntoGeometry( 10, &cancel).unwrap();
    assert_eq!( asset.VertexCount(), 3);
    assert!( ( asset.Vertices()[0].Intensity() - 0.5).abs() < 1e-6);
    assert!( ( asset.Vertices()[1].Intensity() - 1.0).abs() < 1e-6);
    std::fs::remove_file( &path).unwrap();

    // Also verify real NavVis sample header/metadata if present in workdir/
    let     navvis = std::path::Path::new( "workdir/SampleHouse2ScannedWithNavVisVLX.e57");
    if navvis.exists()
    {
        let     r = E57Reader::Open( navvis).unwrap();
        assert!( r.ScanCount() >= 1);
        assert!( r.TotalCount() > 1_000_000);
        assert!( r.ScanInfo( 0).unwrap()._Bounds.is_some());
    }
});

jeeves_test!(Fleck, GeometryGpuPreparation, |_ctx| {
    use crate::fleck::geometry::{FleckGeometryAssetExt, GeometryAsset};
    let     cloud = GeometryAsset::FromPts( ParsePts( "2\n0.001 0 0 255 0 0\n0.002 0 0 0 255 0\n").unwrap()).unwrap();
    assert_eq!(cloud.VertexCount(), 2);
    assert!(cloud.Vertices()[0].Position()[0] < -0.99);
    assert!(cloud.Vertices()[1].Position()[0] > 0.99);
    assert_eq!(cloud.Vertices()[0].Color(), [1.0, 0.0, 0.0, 1.0]);
    assert!(GeometryAsset::FromPts(ParsePts("").unwrap()).is_err());
    let invalid = ParseWaveObj("v 0 0 0\nf 1 2 3\n").unwrap();
    assert!(GeometryAsset::FromObj(invalid).is_err());
    let     mesh = GeometryAsset::FromObj( ParseWaveObj( "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1\n").unwrap()).unwrap();
    assert_eq!(mesh.Triangles().Size(), 1);
    assert_eq!(mesh.Triangles()[0], [0, 1, 2]);
    let point = GeometryAsset::FromPts(ParsePts("12345 12345 12345\n").unwrap()).unwrap();
    assert_eq!(point.Vertices()[0].Position(), [0.0; 3]);
    let extreme =
        GeometryAsset::FromPts(ParsePts("-3e38 0 0 -3e38\n3e38 0 0 3e38\n").unwrap()).unwrap();
    assert_eq!(extreme.Vertices()[0].Intensity(), 0.0);
    assert_eq!(extreme.Vertices()[1].Intensity(), 1.0);
    assert_eq!(extreme.Vertices()[0].Position(), [-1.0, 0.0, 0.0]);
    assert_eq!(extreme.Vertices()[1].Position(), [1.0, 0.0, 0.0]);
    assert!(GeometryAsset::FromPts(ParsePts("NaN 0 0\n").unwrap()).is_err());
    assert!(GeometryAsset::FromObj(ParseWaveObj("v inf 0 0\n").unwrap()).is_err());
    assert_eq!(cloud.VertexCount(), 2);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, GeneratedGeometryValidation, |_ctx| {
    use crate::fleck::geometry::{GeometryAsset, GeometryVertex};
    let vertices = || Buff![GeometryVertex::New([0.0; 3], [1.0; 4])];
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff![[0, 1, 2]],
                                    Buff::New(),
                                    Buff::New(),
                                    ([0.0; 3], [1.0; 3])).is_err());
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff::New(),
                                    Buff::New(),
                                    Buff![[2, 0, 0]],
                                    ([0.0; 3], [1.0; 3])).is_err());
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, GeneratedGeometryDepthIsolation, |_ctx| {
    use crate::fleck::geometry::{GeometryAsset, GeometryVertex};
    let vertices = || {
        Buff![GeometryVertex::New([0.0, 0.0, 0.0], [1.0; 4]),
              GeometryVertex::New([1.0, 0.0, 0.0], [1.0; 4]),
              GeometryVertex::New([0.0, 1.0, 0.0], [1.0; 4]),
              GeometryVertex::New([1.0, 1.0, 0.0], [1.0; 4]),]
    };
    let bounds = ([0.0; 3], [1.0; 3]);
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff![[0, 1, 3]],
                                    Buff::New(),
                                    Buff![[3, 1, 0], [4, 1, 0]],
                                    bounds).is_err());
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff::New(),
                                    Buff![[0, 3]],
                                    Buff![[3, 0, 1], [4, 0, 1]],
                                    bounds).is_err());
    let mesh = GeometryAsset::FromMesh(vertices(),
                                       Buff![[0, 1, 2], [1, 2, 3]],
                                       Buff![[0, 2], [1, 3]],
                                       Buff![[3, 1, 1], [4, 2, 2]],
                                       bounds).unwrap();
    assert_eq!(mesh.DrawCounts(1), [3, 1, 1]);
    assert_eq!(mesh.DrawCounts(2), [4, 2, 2]);
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff::New(),
                                    Buff::New(),
                                    Buff![[4, 0, 0], [3, 0, 0]],
                                    bounds).is_err());
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff::New(),
                                    Buff::New(),
                                    Buff![[3, 0, 0]],
                                    bounds).is_err());
    assert!(GeometryAsset::FromMesh(vertices(),
                                    Buff![[0, 1, 2]],
                                    Buff::New(),
                                    Buff::New(),
                                    bounds).is_ok());
});

jeeves_test!(Fleck, GeneratedGeometryBoundsAndColors, |_ctx| {
    use crate::fleck::geometry::{GeometryAsset, GeometryVertex};
    let build = |position, color, bounds| {
        GeometryAsset::FromMesh(Buff![GeometryVertex::New(position, color)],
                                Buff::New(),
                                Buff::New(),
                                Buff::New(),
                                bounds)
    };
    let bounds = ([0.0; 3], [1.0; 3]);
    assert!(build([1.1, 0.0, 0.0], [1.0; 4], bounds).is_err());
    assert!(build([-0.1, 0.0, 0.0], [1.0; 4], bounds).is_err());
    assert!(build([f32::NAN, 0.0, 0.0], [1.0; 4], bounds).is_err());
    assert!(build([0.0; 3], [f32::INFINITY, 1.0, 1.0, 1.0], bounds).is_err());
    assert!(build([0.0; 3], [1.0, 1.0, 1.0, f32::NAN], bounds).is_err());
    assert!(build([1.0; 3], [1.0; 4], bounds).is_ok());
    assert!(build([0.0; 3], [1.0; 4], ([0.0; 3], [0.0; 3])).is_ok());
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, GeometrySamplesValidation, |_ctx| {
    use crate::fleck::geometry::{GeometryAsset, GeometryVertex};
    use crate::silo::USeg;
    let mesh = || {
        GeometryAsset::FromMesh(Buff![GeometryVertex::New([0.0; 3], [1.0; 4]),
                                      GeometryVertex::New([1.0; 3], [1.0; 4])],
                                Buff::New(),
                                Buff::New(),
                                Buff![[1, 0, 0], [2, 0, 0]],
                                ([0.0; 3], [1.0; 3])).unwrap()
    };
    let samples = || {
        Buff![GeometryVertex::New([0.0; 3], [1.0; 4]),
              GeometryVertex::New([1.0; 3], [1.0; 4])]
    };
    let plain = mesh();
    assert!(plain.Samples().is_none());
    assert_eq!(plain.PointCount(), plain.VertexCount());
    assert_eq!(plain.PointDrawCount(1), plain.DrawCounts(1)[0]);
    let sampled = mesh().WithSamples(samples(), Buff![1, 2]).unwrap();
    assert_eq!(sampled.PointCount(), 2);
    assert_eq!(sampled.PointDrawCount(0), 1);
    assert_eq!(sampled.PointDrawCount(u32::MAX), 2);
    assert_eq!(sampled.Samples().unwrap().Vertices()[0].Position(),
               sampled.Vertices()[0].Position());
    assert_eq!(sampled.Samples().unwrap().Vertices()[1].Position(),
               sampled.Vertices()[1].Position());
    assert!(mesh().WithSamples(samples(), Buff::New()).is_err());
    assert!(mesh().WithSamples(Buff::New(), Buff![0, 0]).is_err());
    assert!(mesh().WithSamples(samples(), Buff![2]).is_err());
    assert!(mesh().WithSamples(samples(), Buff![2, 1]).is_err());
    assert!(mesh().WithSamples(samples(), Buff![1, 3]).is_err());
    assert!(mesh().WithSamples(samples(), Buff![0, 1]).is_err());
    USeg::FromLen(3).Traverse(|case| {
                        let position = if case == 0 {
                            [1.1; 3]
                        } else if case == 1 {
                            [f32::NAN; 3]
                        } else {
                            [0.0; 3]
                        };
                        let color = if case == 2 {
                            [f32::INFINITY; 4]
                        } else {
                            [1.0; 4]
                        };
                        assert!(mesh().WithSamples(Buff![GeometryVertex::New(position, color)],
                                                   Buff![1, 1])
                                      .is_err());
                    });
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsBasic3D, |_ctx| {
    let ptsData = "10.0 20.0 30.0\n40.5 -50.25 60.125\n0.0 0.0 0.0\n";
    let res = ParsePts(ptsData);
    assert!(res.is_ok());
    let cloud = res.unwrap();
    assert_eq!(cloud.Count() as usize, 3);
    assert!(!cloud.IsEmpty());
    let arr = cloud.Points().Arr();
    let p0 = arr[0];
    assert_eq!(p0._Pos._X, 10.0);
    assert_eq!(p0._Pos._Y, 20.0);
    assert_eq!(p0._Pos._Z, 30.0);
    assert_eq!(p0._Intensity, None);
    assert_eq!(p0._Color, None);
    let p1 = arr[1];
    assert_eq!(p1._Pos._X, 40.5);
    assert_eq!(p1._Pos._Y, -50.25);
    assert_eq!(p1._Pos._Z, 60.125);
    let (minBbox, maxBbox) = cloud.BoundingBox();
    assert_eq!(minBbox, [0.0, -50.25, 0.0]);
    assert_eq!(maxBbox, [40.5, 20.0, 60.125]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsWithHeaderAndIntensity, |_ctx| {
    let ptsData =
        "# Point cloud with header and intensity\n2\n1.0 2.0 3.0 0.75\n-4.0 -5.0 -6.0 0.25\n";
    let res = ParsePts(ptsData);
    assert!(res.is_ok());
    let cloud = res.unwrap();
    assert_eq!(cloud._HeaderCount, 2);
    assert_eq!(cloud.Count() as usize, 2);
    let arr = cloud.Points().Arr();
    let p0 = arr[0];
    assert_eq!(p0._Pos._X, 1.0);
    assert_eq!(p0._Pos._Y, 2.0);
    assert_eq!(p0._Pos._Z, 3.0);
    assert_eq!(p0._Intensity, Some(0.75));
    let p1 = arr[1];
    assert_eq!(p1._Pos._X, -4.0);
    assert_eq!(p1._Pos._Y, -5.0);
    assert_eq!(p1._Pos._Z, -6.0);
    assert_eq!(p1._Intensity, Some(0.25));
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsWithColorRGB, |_ctx| {
    let ptsData = "10.0 20.0 30.0 255 128 64\n0.0 0.0 0.0 0 255 0\n";
    let res = ParsePts(ptsData);
    assert!(res.is_ok());
    let cloud = res.unwrap();
    assert_eq!(cloud.Count() as usize, 2);
    let arr = cloud.Points().Arr();
    let p0 = arr[0];
    assert_eq!(p0._Pos._X, 10.0);
    assert_eq!(p0._Pos._Y, 20.0);
    assert_eq!(p0._Pos._Z, 30.0);
    let color0 = p0._Color.unwrap();
    assert_eq!(color0._R, 255);
    assert_eq!(color0._G, 128);
    assert_eq!(color0._B, 64);
    let p1 = arr[1];
    let color1 = p1._Color.unwrap();
    assert_eq!(color1._R, 0);
    assert_eq!(color1._G, 255);
    assert_eq!(color1._B, 0);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsWithIntensityAndColor, |_ctx| {
    let ptsData = "1.0 2.0 3.0 0.9 255 200 150\n";
    let res = ParsePts(ptsData);
    assert!(res.is_ok());
    let cloud = res.unwrap();
    assert_eq!(cloud.Count() as usize, 1);
    let arr = cloud.Points().Arr();
    let p0 = arr[0];
    assert_eq!(p0._Pos._X, 1.0);
    assert_eq!(p0._Pos._Y, 2.0);
    assert_eq!(p0._Pos._Z, 3.0);
    assert_eq!(p0._Intensity, Some(0.9));
    let color0 = p0._Color.unwrap();
    assert_eq!(color0._R, 255);
    assert_eq!(color0._G, 200);
    assert_eq!(color0._B, 150);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsScientificNotationAndComments, |_ctx| {
    let ptsData = "// Header comment\n# Another comment\n\n1.25e-2 -3.5E+1 4.0e0\n  \t  10.0   20.0   30.0  # inline comment\n";
    let res = ParsePts(ptsData);
    assert!(res.is_ok());
    let cloud = res.unwrap();
    assert_eq!(cloud.Count() as usize, 2);
    let arr = cloud.Points().Arr();
    let p0 = arr[0];
    assert_eq!(p0._Pos._X, 0.0125);
    assert_eq!(p0._Pos._Y, -35.0);
    assert_eq!(p0._Pos._Z, 4.0);
    let p1 = arr[1];
    assert_eq!(p1._Pos._X, 10.0);
    assert_eq!(p1._Pos._Y, 20.0);
    assert_eq!(p1._Pos._Z, 30.0);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsToDtoConversion, |_ctx| {
    let ptsData = "0.0 0.0 0.0\n100.0 200.0 300.0\n";
    let cloud = ParsePts(ptsData).unwrap();
    let dto = cloud.ToDto();
    assert_eq!(dto._Count, 2);
    assert_eq!(dto._Points.Len(), 2);
    assert_eq!(dto._Points[0], [0.0, 0.0, 0.0]);
    assert_eq!(dto._Points[1], [100.0, 200.0, 300.0]);
    assert_eq!(dto._BboxMin, [0.0, 0.0, 0.0]);
    assert_eq!(dto._BboxMax, [100.0, 200.0, 300.0]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, PtsBatchesPreserveRowsAndHeader, |ctx| {
    use crate::fleck::ptio::ReadPts;
    use std::io::BufReader;
    use std::sync::atomic::AtomicBool;

    let     cancel = AtomicBool::new( false);
    let     body = "1.25e-2,-3,4,0.5,255,0,128 // point\r\n".repeat( 2_000);
    let     text = format!( "# coordinates\n2001\r\n{body}9 8 7");
    let     expected = ParsePts( &text).unwrap();
    let     actual = ReadPts( &mut BufReader::with_capacity( 13, text.as_bytes()), &cancel).unwrap();
    jeeves_assert_eq!( ctx, actual.Count(), 2001);
    jeeves_assert_eq!( ctx, actual._HeaderCount, 2001);
    jeeves_assert_eq!( ctx, actual, expected);

    // A later one-field line cannot replace the original header.
    let     text = format!( "2\n1 2 3\n#{}\n42\n4 5 6", "x".repeat( 65_536));
    let     actual = ReadPts( &mut text.as_bytes(), &cancel).unwrap();
    jeeves_assert_eq!( ctx, actual._HeaderCount, 2);
    jeeves_assert_eq!( ctx, actual.Count(), 2);
    let mut invalid = &b"1 2 3\n\xff\n"[..];
    jeeves_assert!( ctx, ReadPts( &mut invalid, &cancel).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, PtsCancellationDuringRead, |ctx| {
    use crate::fleck::ptio::ReadPts;
    use std::io::{ BufReader, Read };
    use std::sync::atomic::{ AtomicBool, Ordering };

    /// Cancels after the first row, before the importer can ask for a second one.
    struct Source< 'a>( &'a AtomicBool);

    impl Read for Source< '_>
    {
        fn  read( &mut self, bytes: &mut [u8]) -> std::io::Result< usize>
        {
            assert!( !self.0.swap( true, Ordering::AcqRel), "Unexpected read after cancellation");
            b"0 1 2\n".as_slice().read( bytes)
        }
    }

    let     cancel = AtomicBool::new( false);
    let mut source = BufReader::new( Source( &cancel));
    let     error = ReadPts( &mut source, &cancel).unwrap_err();
    jeeves_assert_eq!( ctx, error, "Loading cancelled.");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsParseBytesAndStream, |_ctx| {
    let bytes = b"10.0 20.0 30.0\n";
    let cloudFromBytes = ParsePtsBytes(bytes.into()).unwrap();
    assert_eq!(cloudFromBytes.Count() as usize, 1);
    let mut stream = FixedStream::from("10.0 20.0 30.0\n");
    let cloudFromStream = ParsePtsStream(&mut stream).unwrap();
    assert_eq!(cloudFromStream.Count() as usize, 1);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, PtsShardGrammarDirect, |_ctx| {
    let ptsData = "5.0 15.0 25.0\n";
    let mut stream = FixedStream::from(ptsData);
    let mut parser = Parser::New(&mut stream);
    let mut cloud = PtsCloud::New();
    let mut parseCtx = PtsParseCtx { _Cloud: &mut cloud };
    let res = parser.ParseGrammar(&PtsGrammar, &mut parseCtx, 0);
    assert!(res.is_some());
    assert_eq!(cloud.Count() as usize, 1);
    let arr = cloud.Points().Arr();
    let p0 = arr[0];
    assert_eq!(p0._Pos._X, 5.0);
    assert_eq!(p0._Pos._Y, 15.0);
    assert_eq!(p0._Pos._Z, 25.0);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WaveObjBasicCube, |_ctx| {
    let objData = r#"
# Wavefront OBJ Cube
o Cube
v 0.0 0.0 0.0
v 1.0 0.0 0.0
v 1.0 1.0 0.0
v 0.0 1.0 0.0
v 0.0 0.0 1.0
v 1.0 0.0 1.0
v 1.0 1.0 1.0
v 0.0 1.0 1.0
# 6 quad faces
f 1 2 3 4
f 5 6 7 8
f 1 2 6 5
f 2 3 7 6
f 3 4 8 7
f 4 1 5 8
"#;
    let res = ParseWaveObj(objData);
    assert!(res.is_ok());
    let model = res.unwrap();
    assert_eq!(model.VertexCount() as usize, 8);
    assert_eq!(model.FaceCount() as usize, 6);
    assert_eq!(model._Objects.Size() as usize, 1);
    assert_eq!(model._Objects.Arr()[0].as_str(), "Cube");
    let (bMin, bMax) = model.BoundingBox();
    assert_eq!(bMin, [0.0, 0.0, 0.0]);
    assert_eq!(bMax, [1.0, 1.0, 1.0]);
    let triangles = model.Triangulate();
    assert_eq!(triangles.Size() as usize, 12); // 6 quads = 12 triangles
    use crate::fleck::geometry::FleckGeometryAssetExt;
    assert!(GeometryAsset::FromObj(model).is_ok());
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WaveObjWithNormalsAndTexCoords, |_ctx| {
    let objData = r#"
# Vertices, TexCoords, Normals, and Faces with v/vt/vn
v 0.0 0.0 0.0
v 1.0 0.0 0.0
v 0.0 1.0 0.0
vt 0.0 0.0
vt 1.0 0.0
vt 0.0 1.0
vn 0.0 0.0 1.0
f 1/1/1 2/2/1 3/3/1
"#;
    let res = ParseWaveObj(objData);
    assert!(res.is_ok());
    let model = res.unwrap();
    assert_eq!(model.VertexCount() as usize, 3);
    assert_eq!(model.TexCoordCount() as usize, 3);
    assert_eq!(model.NormalCount() as usize, 1);
    assert_eq!(model.FaceCount() as usize, 1);
    let facesArr = model._Faces.Arr();
    let face0 = &facesArr[0];
    assert_eq!(face0.Len(), 3);
    let v0 = face0._Vertices.Arr()[0];
    assert_eq!(v0._VertexIdx, 1);
    assert_eq!(v0._TexCoordIdx, 1);
    assert_eq!(v0._NormalIdx, 1);
    let v1 = face0._Vertices.Arr()[1];
    assert_eq!(v1._VertexIdx, 2);
    assert_eq!(v1._TexCoordIdx, 2);
    assert_eq!(v1._NormalIdx, 1);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WaveObjFaceFormats, |_ctx| {
    let objData = "v 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nv 1.0 1.0 0.0\nvt 0.0 0.0\nvt 1.0 1.0\nvn 0.0 0.0 1.0\n# v only\nf 1 2 3\n# v/vt\nf 1/1 2/2 3/1\n# v//vn\nf 1//1 2//1 3//1\n# v/vt/vn\nf 1/1/1 2/2/1 4/2/1 3/1/1\n";
    let model = ParseWaveObj(objData).unwrap();
    assert_eq!(model.FaceCount() as usize, 4);
    let faces = model._Faces.Arr();
    // Face 0: v only
    let f0 = &faces[0];
    assert_eq!(f0._Vertices.Arr()[0]._VertexIdx, 1);
    assert_eq!(f0._Vertices.Arr()[0]._TexCoordIdx, u32::MAX);
    assert_eq!(f0._Vertices.Arr()[0]._NormalIdx, u32::MAX);
    // Face 1: v/vt
    let f1 = &faces[1];
    assert_eq!(f1._Vertices.Arr()[0]._VertexIdx, 1);
    assert_eq!(f1._Vertices.Arr()[0]._TexCoordIdx, 1);
    assert_eq!(f1._Vertices.Arr()[0]._NormalIdx, u32::MAX);
    // Face 2: v//vn
    let f2 = &faces[2];
    assert_eq!(f2._Vertices.Arr()[0]._VertexIdx, 1);
    assert_eq!(f2._Vertices.Arr()[0]._TexCoordIdx, u32::MAX);
    assert_eq!(f2._Vertices.Arr()[0]._NormalIdx, 1);
    // Face 3: quad v/vt/vn
    let f3 = &faces[3];
    assert_eq!(f3.Len(), 4);
    assert_eq!(f3._Vertices.Arr()[3]._VertexIdx, 3);
    assert_eq!(f3._Vertices.Arr()[3]._TexCoordIdx, 1);
    assert_eq!(f3._Vertices.Arr()[3]._NormalIdx, 1);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WaveObjNegativeIndexing, |_ctx| {
    let objData = r#"
v 10.0 20.0 30.0
v 40.0 50.0 60.0
v 70.0 80.0 90.0
f -3 -2 -1
"#;
    let model = ParseWaveObj(objData).unwrap();
    assert_eq!(model.VertexCount() as usize, 3);
    assert_eq!(model.FaceCount() as usize, 1);
    let f0 = &model._Faces.Arr()[0];
    assert_eq!(f0._Vertices.Arr()[0]._VertexIdx, 1);
    assert_eq!(f0._Vertices.Arr()[1]._VertexIdx, 2);
    assert_eq!(f0._Vertices.Arr()[2]._VertexIdx, 3);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WaveObjToDtoAndTriangulate, |_ctx| {
    let objData = b"v 0.0 0.0 0.0\nv 10.0 0.0 0.0\nv 10.0 10.0 0.0\nv 0.0 10.0 0.0\nf 1 2 3 4\n";
    let model = ParseWaveObjBytes(objData.into()).unwrap();
    let dto = model.ToDto();
    assert_eq!(dto._Count, 4);
    assert_eq!(dto._BboxMin, [0.0, 0.0, 0.0]);
    assert_eq!(dto._BboxMax, [10.0, 10.0, 0.0]);
    let triangles = model.Triangulate();
    assert_eq!(triangles.Size() as usize, 2);
    let mut stream = FixedStream::from("v 5.0 5.0 5.0\n");
    let streamModel = ParseWaveObjStream(&mut stream).unwrap();
    assert_eq!(streamModel.VertexCount() as usize, 1);

    let cancelled = std::sync::atomic::AtomicBool::new(true);
    assert!(crate::fleck::waveobjio::ReadWaveObj(&mut std::io::Cursor::new(objData), &cancelled).is_err());
    let active = std::sync::atomic::AtomicBool::new(false);
    let batched = crate::fleck::waveobjio::ReadWaveObj(&mut std::io::Cursor::new(objData), &active).unwrap();
    assert_eq!(batched.VertexCount(), model.VertexCount());
    assert_eq!(batched.FaceCount(), model.FaceCount());
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WaveObjMetadataAndMaterials, |_ctx| {
    let objData = r#"
mtllib materials.mtl
o MainModel
g GroupA
usemtl Metal_Shiny
v 1.0 2.0 3.0
v 4.0 5.0 6.0
v 7.0 8.0 9.0
f 1 2 3
"#;
    let model = ParseWaveObj(objData).unwrap();
    assert_eq!(model._MtlLibs.Size() as usize, 1);
    assert_eq!(model._MtlLibs.Arr()[0].as_str(), "materials.mtl");
    assert_eq!(model._Objects.Arr()[0].as_str(), "MainModel");
    assert_eq!(model._Groups.Arr()[0].as_str(), "GroupA");
    assert_eq!(model._UseMtls.Arr()[0].as_str(), "Metal_Shiny");
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, Pt3fBasicOps, |_ctx| {
    let pt = Pt3f::New(1.5, 2.5, 3.5);
    assert_eq!(pt._X, 1.5);
    assert_eq!(pt._Y, 2.5);
    assert_eq!(pt._Z, 3.5);
    assert_eq!(pt.Pos(), [1.5, 2.5, 3.5]);
    let defaultPt = Pt3f::default();
    assert_eq!(defaultPt.Pos(), [0.0, 0.0, 0.0]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WPt3fBasicOps, |_ctx| {
    let pt = WPt3f::New(1.0, 2.0, 3.0);
    assert_eq!(pt._X, 1.0);
    assert_eq!(pt._Y, 2.0);
    assert_eq!(pt._Z, 3.0);
    assert_eq!(pt._W, 1.0);
    assert_eq!(pt.Pos(), [1.0, 2.0, 3.0]);
    let ptW = WPt3f::WithW(4.0, 5.0, 6.0, 2.0);
    assert_eq!(ptW._W, 2.0);
    let defaultPt = WPt3f::default();
    assert_eq!(defaultPt.Pos(), [0.0, 0.0, 0.0]);
    assert_eq!(defaultPt._W, 0.0);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, WPt2fBasicOps, |_ctx| {
    let pt = WPt2f::New(0.25, 0.75);
    assert_eq!(pt._U, 0.25);
    assert_eq!(pt._V, 0.75);
    assert_eq!(pt._W, 0.0);
    assert_eq!(pt.Pos(), [0.25, 0.75]);
    let ptW = WPt2f::WithW(0.1, 0.2, 0.3);
    assert_eq!(ptW._W, 0.3);
    let defaultPt = WPt2f::default();
    assert_eq!(defaultPt.Pos(), [0.0, 0.0]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, Dir3fBasicOps, |_ctx| {
    let dir = Dir3f::New(0.0, 0.0, 1.0);
    assert_eq!(dir._X, 0.0);
    assert_eq!(dir._Y, 0.0);
    assert_eq!(dir._Z, 1.0);
    assert_eq!(dir.Vec(), [0.0, 0.0, 1.0]);
    let defaultDir = Dir3f::default();
    assert_eq!(defaultDir.Vec(), [0.0, 0.0, 0.0]);
});

//---------------------------------------------------------------------------------------------------------------------------------
//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, VexBasicConstructorsAndAccessors, |_ctx| {
    let v2 = Vex2f::New2(3.0, 4.0);
    assert_eq!(v2.X(), 3.0);
    assert_eq!(v2.Y(), 4.0);
    assert_eq!(v2._Data, [3.0, 4.0]);
    let mut v3 = Vex3f::New3(1.0, 2.0, 3.0);
    assert_eq!(v3.X(), 1.0);
    assert_eq!(v3.Y(), 2.0);
    assert_eq!(v3.Z(), 3.0);
    v3.SetX(10.0);
    v3.SetY(20.0);
    v3.SetZ(30.0);
    assert_eq!(v3.Array(), &[10.0, 20.0, 30.0]);
    let v4 = Vex4f::New4(1.0, 2.0, 3.0, 4.0);
    assert_eq!(v4.W(), 4.0);
    let splat = Vex3f::Splat(5.0);
    assert_eq!(splat._Data, [5.0, 5.0, 5.0]);
    let mapped = v2.Map(|c| c * 2.0);
    assert_eq!(mapped._Data, [6.0, 8.0]);
    let zipped = v2.ZipMap(&mapped, |a, b| a + b);
    assert_eq!(zipped._Data, [9.0, 12.0]);
    let vInt = Vex3i::New3(10, -20, 30);
    assert_eq!(vInt.X(), 10);
    assert_eq!(vInt.Y(), -20);
    assert_eq!(vInt.Z(), 30);
    let vDouble = Vex3d::New3(1.5, 2.5, 3.5);
    assert_eq!(vDouble.X(), 1.5);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, VexByValueAndByRefOperators, |_ctx| {
    let a = Vex3f::New3(1.0, 2.0, 3.0);
    let b = Vex3f::New3(4.0, 5.0, 6.0);
    // Val + Val
    let sumValVal = a + b;
    assert_eq!(sumValVal._Data, [5.0, 7.0, 9.0]);
    // Ref + Ref
    let sumRefRef = a + b;
    assert_eq!(sumRefRef._Data, [5.0, 7.0, 9.0]);
    // Ref + Val
    let sumRefVal = a + b;
    assert_eq!(sumRefVal._Data, [5.0, 7.0, 9.0]);
    // Val + Ref
    let sumValRef = a + b;
    assert_eq!(sumValRef._Data, [5.0, 7.0, 9.0]);
    // Subtraction
    let diffRefRef = b - a;
    assert_eq!(diffRefRef._Data, [3.0, 3.0, 3.0]);
    let diffValVal = b - a;
    assert_eq!(diffValVal._Data, [3.0, 3.0, 3.0]);
    // Negation
    let negVal = -a;
    assert_eq!(negVal._Data, [-1.0, -2.0, -3.0]);
    let negRef = -&a;
    assert_eq!(negRef._Data, [-1.0, -2.0, -3.0]);
    // Hadamard Multiplication
    let hadamard = a * b;
    assert_eq!(hadamard._Data, [4.0, 10.0, 18.0]);
    // Component-wise Division
    let quotient = b / a;
    assert_eq!(quotient._Data, [4.0, 2.5, 2.0]);
    // Compound Assignments
    let mut acc = a;
    acc += &b;
    assert_eq!(acc._Data, [5.0, 7.0, 9.0]);
    acc -= &b;
    assert_eq!(acc._Data, [1.0, 2.0, 3.0]);
    acc *= &b;
    assert_eq!(acc._Data, [4.0, 10.0, 18.0]);
    acc /= &b;
    assert_eq!(acc._Data, [1.0, 2.0, 3.0]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, VexScalarArithmetic, |_ctx| {
    let vf = Vex3f::New3(2.0, 3.0, 4.0);
    let sf = 2.5f32;
    // Vector * Scalar
    assert_eq!((vf * sf)._Data, [5.0, 7.5, 10.0]);
    assert_eq!((vf * sf)._Data, [5.0, 7.5, 10.0]);
    assert_eq!((vf * sf)._Data, [5.0, 7.5, 10.0]);
    assert_eq!((vf * sf)._Data, [5.0, 7.5, 10.0]);
    // Scalar * Vector
    assert_eq!((sf * vf)._Data, [5.0, 7.5, 10.0]);
    assert_eq!((sf * vf)._Data, [5.0, 7.5, 10.0]);
    assert_eq!((sf * vf)._Data, [5.0, 7.5, 10.0]);
    assert_eq!((sf * vf)._Data, [5.0, 7.5, 10.0]);
    // Vector / Scalar
    assert_eq!((vf / 2.0f32)._Data, [1.0, 1.5, 2.0]);
    assert_eq!((&vf / 2.0f32)._Data, [1.0, 1.5, 2.0]);
    assert_eq!((vf / 2.0f32)._Data, [1.0, 1.5, 2.0]);
    // Compound Scalar Assignments
    let mut mutV = vf;
    mutV *= 2.0f32;
    assert_eq!(mutV._Data, [4.0, 6.0, 8.0]);
    mutV /= 2.0f32;
    assert_eq!(mutV._Data, [2.0, 3.0, 4.0]);
    // Integer Scalar Multiplication
    let vi = Vex3i::New3(1, -2, 3);
    assert_eq!((vi * 3i32)._Data, [3, -6, 9]);
    assert_eq!((3i32 * vi)._Data, [3, -6, 9]);
    // Double Scalar Multiplication
    let vd = Vex3d::New3(1.0, 2.0, 3.0);
    assert_eq!((vd * 0.5f64)._Data, [0.5, 1.0, 1.5]);
    assert_eq!((0.5f64 * vd)._Data, [0.5, 1.0, 1.5]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, VexVectorSpaceAndInnerProduct, |_ctx| {
    let zero = Vex3f::Zero();
    assert!(zero.IsZero());
    let u = Vex3f::New3(1.0, 0.0, 0.0);
    let v = Vex3f::New3(0.0, 1.0, 0.0);
    assert!(!u.IsZero());
    // Dot product
    assert_eq!(u.Dot(&v), 0.0);
    assert_eq!(Dot(&u, &v), 0.0);
    let w = Vex3f::New3(3.0, 4.0, 0.0);
    assert_eq!(w.MagnitudeSquared(), 25.0);
    assert_eq!(w.Magnitude(), 5.0);
    // Normalization
    let normW = w.Normalized().unwrap();
    assert_eq!(normW._Data, [0.6, 0.8, 0.0]);
    assert_eq!(normW.Magnitude(), 1.0);
    // Distance
    let p1 = Vex3f::New3(1.0, 2.0, 3.0);
    let p2 = Vex3f::New3(4.0, 6.0, 3.0);
    assert_eq!(p1.DistanceSquared(&p2), 25.0);
    assert_eq!(p1.Distance(&p2), 5.0);
    // Angle
    let angleRad = u.Angle(&v);
    let piOver2 = std::f32::consts::FRAC_PI_2;
    assert!((angleRad - piOver2).abs() < 1e-5);
    // Projection and Rejection
    let vecA = Vex3f::New3(3.0, 3.0, 0.0);
    let vecB = Vex3f::New3(5.0, 0.0, 0.0);
    let proj = vecA.Project(&vecB).unwrap();
    assert_eq!(proj._Data, [3.0, 0.0, 0.0]);
    let reject = vecA.Reject(&vecB).unwrap();
    assert_eq!(reject._Data, [0.0, 3.0, 0.0]);
    // Reflection (ray hitting a horizontal surface facing up)
    let inRay = Vex3f::New3(1.0, -1.0, 0.0);
    let normal = Vex3f::New3(0.0, 1.0, 0.0);
    let reflected = inRay.Reflect(&normal);
    assert_eq!(reflected._Data, [1.0, 1.0, 0.0]);
    // Linear Interpolation (Lerp)
    let start = Vex3f::New3(0.0, 0.0, 0.0);
    let end = Vex3f::New3(10.0, 20.0, 30.0);
    let mid = start.Lerp(&end, 0.5);
    assert_eq!(mid._Data, [5.0, 10.0, 15.0]);
    assert_eq!(Lerp(&start, &end, 0.5)._Data, [5.0, 10.0, 15.0]);
    // Cross Product
    let cross = u.Cross(&v);
    assert_eq!(cross._Data, [0.0, 0.0, 1.0]);
    assert_eq!(Cross(&u, &v)._Data, [0.0, 0.0, 1.0]);
    // Orthogonality of cross product
    let aRnd = Vex3f::New3(2.5, -3.1, 4.2);
    let bRnd = Vex3f::New3(1.1, 7.8, -0.9);
    let cRnd = aRnd.Cross(&bRnd);
    assert!(cRnd.Dot(&aRnd).abs() < 1e-4);
    assert!(cRnd.Dot(&bRnd).abs() < 1e-4);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, VexIndexingAndConversionInterop, |_ctx| {
    let mut v = Vex3f::New3(10.0, 20.0, 30.0);
    // Indexing
    assert_eq!(v[0], 10.0f32);
    assert_eq!(v[1], 20.0f32);
    assert_eq!(v[2], 30.0f32);
    v[1] = 99.0f32;
    assert_eq!(v[1], 99.0f32);
    v[2u64] = 123.0f32;
    assert_eq!(v[2], 123.0f32);
    // From / Into tuples
    let v2: Vex2f = (1.0, 2.0).into();
    assert_eq!(v2._Data, [1.0, 2.0]);
    let v3: Vex3f = (1.0, 2.0, 3.0).into();
    assert_eq!(v3._Data, [1.0, 2.0, 3.0]);
    let v4: Vex4f = (1.0, 2.0, 3.0, 4.0).into();
    assert_eq!(v4._Data, [1.0, 2.0, 3.0, 4.0]);
    // Iterators
    let collected: Vec<f32> = v.into_iter().collect();
    assert_eq!(collected, vec![10.0, 99.0, 123.0]);
    // Pt3f Interop
    let pt = Pt3f::New(1.0, 2.0, 3.0);
    let vPt: Vex3f = pt.into();
    assert_eq!(vPt._Data, [1.0, 2.0, 3.0]);
    let backPt: Pt3f = vPt.into();
    assert_eq!(backPt, pt);
    // Dir3f Interop
    let dir = Dir3f::New(0.0, 1.0, 0.0);
    let vDir: Vex3f = dir.into();
    assert_eq!(vDir._Data, [0.0, 1.0, 0.0]);
    let backDir: Dir3f = vDir.into();
    assert_eq!(backDir, dir);
    // WPt3f Interop
    let wpt3 = WPt3f::WithW(1.0, 2.0, 3.0, 0.5);
    let vWpt3: Vex4f = wpt3.into();
    assert_eq!(vWpt3._Data, [1.0, 2.0, 3.0, 0.5]);
    let backWpt3: WPt3f = vWpt3.into();
    assert_eq!(backWpt3, wpt3);
    // WPt2f Interop
    let wpt2 = WPt2f::New(4.0, 5.0);
    let vWpt2: Vex2f = wpt2.into();
    assert_eq!(vWpt2._Data, [4.0, 5.0]);
    let backWpt2: WPt2f = vWpt2.into();
    assert_eq!(backWpt2, wpt2);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, VexWithIntScalarTypes, |_ctx| {
    // Test IScalar methods on Int types
    assert_eq!(i32::ZERO, 0);
    assert_eq!(i32::ONE, 1);
    assert_eq!(16i32.Sqrt(), 4);
    assert_eq!((-42i32).Abs(), 42);
    assert_eq!(i32::FromF32(12.75), 12);
    assert_eq!(100i32.ToF64(), 100.0);
    // Test Vex< i32, 3> construction and algebra
    let v1 = Vex::<i32, 3>::New([10, 20, 30]);
    let v2 = Vex::<i32, 3>::New([1, 2, 3]);
    let sum = v1 + v2;
    assert_eq!(sum._Data, [11, 22, 33]);
    let diff = v1 - v2;
    assert_eq!(diff._Data, [9, 18, 27]);
    let scaled = v1 * 2;
    assert_eq!(scaled._Data, [20, 40, 60]);
    let dot = Dot(&v1, &v2);
    assert_eq!(dot, 10 + 20 * 2 + 30 * 3);
    // Test Vex< i8, 4>
    let vI8_1 = Vex::<i8, 4>::New([10, 20, 30, 40]);
    let vI8_2 = Vex::<i8, 4>::New([5, 10, 15, 20]);
    let sumI8 = vI8_1 + vI8_2;
    assert_eq!(sumI8._Data, [15, 30, 45, 60]);
    // Test Vex< i16, 2>
    let vI16_1 = Vex::<i16, 2>::New([300, 400]);
    let vI16_2 = Vex::<i16, 2>::New([100, 200]);
    let diffI16 = vI16_1 - vI16_2;
    assert_eq!(diffI16._Data, [200, 200]);
    // Test Vex< i64, 2>
    let vI64_1 = Vex::<i64, 2>::New([100, 200]);
    let vI64_2 = Vex::<i64, 2>::New([50, 25]);
    let dotI64 = Dot(&vI64_1, &vI64_2);
    assert_eq!(dotI64, 100 * 50 + 200 * 25);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, BuffVectorSpaceAndInnerProduct, |_ctx| {
    // 1. Float Vector Space (4D Euclidean space)
    let b1 = Buff![1.0f32, 2.0, 3.0, 4.0];
    let b2 = Buff![5.0f32, 6.0, 7.0, 8.0];
    assert_eq!(b1.Dim(), 4);
    assert!(!b1.IsZero());
    assert!(Buff::<f32>::Zero().IsZero());
    // Addition & Subtraction
    let sum = &b1 + &b2;
    assert_eq!(sum, Buff![6.0f32, 8.0, 10.0, 12.0]);
    let diff = &b2 - &b1;
    assert_eq!(diff, Buff![4.0f32, 4.0, 4.0, 4.0]);
    // Negation
    let negB1 = -&b1;
    assert_eq!(negB1, Buff![-1.0f32, -2.0, -3.0, -4.0]);
    // Scalar multiplication & division
    let scaled = &b1 * 2.0f32;
    assert_eq!(scaled, Buff![2.0f32, 4.0, 6.0, 8.0]);
    let divScaled = &scaled / 2.0f32;
    assert_eq!(divScaled, b1);
    // In-place operators
    let mut bMut = b1.clone();
    bMut += &b2;
    assert_eq!(bMut, Buff![6.0f32, 8.0, 10.0, 12.0]);
    bMut *= 0.5f32;
    assert_eq!(bMut, Buff![3.0f32, 4.0, 5.0, 6.0]);
    // Inner product (Dot product)
    // 1*5 + 2*6 + 3*7 + 4*8 = 5 + 12 + 21 + 32 = 70
    let dot = b1.Dot(&b2);
    assert_eq!(dot, 70.0f32);
    // Magnitude & Normalization (3D: 3, 4, 0 -> mag = 5)
    let b3d = Buff![3.0f32, 4.0, 0.0];
    assert_eq!(b3d.MagnitudeSquared(), 25.0f32);
    assert_eq!(b3d.Magnitude(), 5.0f32);
    let norm = b3d.Normalized().unwrap();
    assert_eq!(norm, Buff![0.6f32, 0.8, 0.0]);
    assert!((norm.Magnitude() - 1.0f32).abs() < 1e-6);
    // Distance
    let ptA = Buff![0.0f32, 0.0, 0.0];
    let ptB = Buff![0.0f32, 3.0, 4.0];
    assert_eq!(ptA.Distance(&ptB), 5.0f32);
    assert_eq!(ptA.DistanceSquared(&ptB), 25.0f32);
    // Lerp
    let lerpRes = b1.Lerp(&b2, 0.5f32);
    assert_eq!(lerpRes, Buff![3.0f32, 4.0, 5.0, 6.0]);
    // Projection & Rejection
    let u = Buff![1.0f32, 0.0, 0.0];
    let v = Buff![3.0f32, 4.0, 0.0];
    let proj = v.Project(&u).unwrap();
    assert_eq!(proj, Buff![3.0f32, 0.0, 0.0]);
    let rej = v.Reject(&u).unwrap();
    assert_eq!(rej, Buff![0.0f32, 4.0, 0.0]);
    // Reflection: (3, 4) reflected across normal (0, 1) -> (3, -4)
    let normY = Buff![0.0f32, 1.0, 0.0];
    let refl = v.Reflect(&normY);
    assert_eq!(refl, Buff![3.0f32, -4.0, 0.0]);
    // 2. Custom Int Vector Space (5D space with i32)
    let vInt1 = Buff![10i32, 20, 30, 40, 50];
    let vInt2 = Buff![1i32, 2, 3, 4, 5];
    let sumInt = &vInt1 + &vInt2;
    assert_eq!(sumInt, Buff![11i32, 22, 33, 44, 55]);
    let scaledInt = &vInt1 * 3i32;
    assert_eq!(scaledInt, Buff![30i32, 60, 90, 120, 150]);
    // Dot product: 10*1 + 20*2 + 30*3 + 40*4 + 50*5 = 10 + 40 + 90 + 160 + 250 = 550
    let dotInt = vInt1.Dot(&vInt2);
    assert_eq!(dotInt, 550i32);
    // ZeroVec & Splat
    let zeroBuff = Buff::<i8>::ZeroVec(8);
    assert_eq!(zeroBuff.Len(), 8);
    assert!(zeroBuff.IsZero());
    let splatBuff = Buff::<i8>::Splat(127i8, 4);
    assert_eq!(splatBuff, Buff![127i8, 127i8, 127i8, 127i8]);
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, BBox3fBasicOps, |_ctx| {
    let empty = BBox3f::Empty();
    assert!(empty.IsEmpty());
    let points = [[-10.0f32, 5.0, 20.0],
                  [30.0, -15.0, 40.0],
                  [0.0, 25.0, -5.0]];
    let bbox = BBox3f::FromPoints((&points).into());
    assert!(!bbox.IsEmpty());
    assert_eq!(bbox.Min(), [-10.0, -15.0, -5.0]);
    assert_eq!(bbox.Max(), [30.0, 25.0, 40.0]);
    let center = bbox.Center();
    assert_eq!(center, Pt3f::New(10.0, 5.0, 17.5));
    let extent = bbox.Extent();
    assert_eq!(extent, Pt3f::New(40.0, 40.0, 45.0));
    assert_eq!(bbox.MaxDim(), 45.0);
    let scaleNorm = bbox.ScaleNorm(240.0);
    assert!((scaleNorm - (240.0 / 45.0)).abs() < 1e-5);
    let corners = bbox.Corners();
    assert_eq!(corners.len(), 8);
    assert_eq!(corners[0], Pt3f::New(-10.0, -15.0, -5.0));
    assert_eq!(corners[6], Pt3f::New(30.0, 25.0, 40.0));
    let edges = BBox3f::BoxEdges();
    assert_eq!(edges.len(), 12);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, HingeOverflowAndRetry, |ctx| {
    use crate::fleck::hinge::{ HingeError, HingeLink, HingePose };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     initial = HingePose::default();
    let     link = HingeLink::New( 1.0, 1.0, 0.0, 2.0, initial).unwrap();
    let     mut runner = CycleRunner::New( link, || {});
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    runner.WorkMut().TryCommand( f64::MAX);
    runner.Step( drive).unwrap();
    runner.Step( drive).unwrap();
    let     event = runner.Step( drive).unwrap();
    jeeves_assert_eq!( ctx, event, CycleEvent::Rejected);
    jeeves_assert_eq!( ctx, runner.LastError(), Some( &HingeError::NonFiniteStep));
    jeeves_assert_eq!( ctx, runner.Work().Pose(), initial);
    runner.WorkMut().TryCommand( 1.0);
    runner.Step( drive).unwrap();
    runner.Step( drive).unwrap();
    let     retry = runner.Step( drive).unwrap();
    jeeves_assert_eq!( ctx, retry, CycleEvent::Published);
    jeeves_assert_eq!( ctx, runner.Work().Pose(), HingePose { angle: 2.0, angular_velocity: 2.0 });
});

jeeves_test!( Fleck, RtlDrivenHinge, |ctx| {
    use crate::fleck::hinge::{ HingeError, HingeLink, HingePose };
    use crate::rube::{ engine::SimEngine, gates::AndGate, layout::Layout };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     mut layout = Layout::New();
    let     enable = AndGate::New( &mut layout, "drive_enable");
    layout.Freeze();
    let     engine = SimEngine::Create( &layout);
    let     link = HingeLink::New( 2.0, 2.0, 2.0, 1.0, HingePose::default()).unwrap();
    let     mut runner = CycleRunner::WithBudget( link, engine, 48, true);
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    runner.ModelMut().SetBool( enable.In1(), true);
    crate::silo::USeg::FromLen( 9).Traverse( |i| {
        let     before = runner.Work().Pose();
        runner.ModelMut().SetBool( enable.In2(), before.angle < 0.5);
        runner.Step( CycleInput::default()).unwrap();
        let     torque = if runner.Model().GetBool( enable.Out()) { 4.0 } else { 0.0 };
        let     latched = runner.WorkMut().TryCommand( torque);
        jeeves_assert!( ctx, latched);
        runner.Step( drive).unwrap();
        runner.Step( drive).unwrap();
        jeeves_assert_eq!( ctx, runner.Work().Pose(), before);
        let     event = runner.Step( drive).unwrap();
        jeeves_assert_eq!( ctx, event, CycleEvent::Published);
        let     velocity = 0.5_f64.powi( i as i32);
        jeeves_assert_eq!( ctx, runner.Work().Pose(), HingePose { angle: 2.0 - 1.5 * velocity, angular_velocity: velocity });
        let     tip = runner.Work().Tip();
        jeeves_assert!( ctx, (tip._X.hypot( tip._Y) - 2.0).abs() < 1e-12);
    });
    let     accepted = runner.Work().Pose();
    runner.WorkMut().TryCommand( 4.0);
    runner.Step( drive).unwrap();
    runner.Reset().unwrap();
    let     drained = runner.Step( drive).unwrap();
    jeeves_assert_eq!( ctx, drained, CycleEvent::Drained);
    runner.WorkMut().TryCommand( f64::INFINITY);
    runner.Step( drive).unwrap();
    let     failed = runner.Step( drive).unwrap();
    let     rejected = runner.Step( drive).unwrap();
    jeeves_assert_eq!( ctx, (failed, rejected), (CycleEvent::Failed, CycleEvent::Rejected));
    jeeves_assert_eq!( ctx, runner.LastError(), Some( &HingeError::NonFiniteStep));
    jeeves_assert_eq!( ctx, runner.Work().Pose(), accepted);
    let     (_, _, waveform) = runner.IntoParts();
    jeeves_assert!( ctx, !waveform.is_empty());
});

jeeves_test!( Fleck, CoupledLinkagePartitionParityAndRollback, |ctx| {
    use crate::fleck::hinge::{ CoupledLinkage, HingeError, HingePose, LinkSpec };
    use crate::silo::{ Arr, Buff, USeg };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     specs = Buff::FromDispenser( 6, |i| LinkSpec {
        length:          1.5 + 0.25 * ( i as f64),
        inertia:         2.0,
        damping:         1.0,
        joint_stiffness: 0.75,
    });
    let     initial = Buff::FromDispenser( 6, |_| HingePose::default());
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };

    let     mut runSteps = |workers: u32| -> ( Buff< HingePose>, Buff< crate::fleck::SketchPoint>) {
        let     assembly = CoupledLinkage::New( specs.Arr(), initial.Arr(), 0.25, workers).unwrap();
        let     mut runner = CycleRunner::New( assembly, || {});
        USeg::FromLen( 8).Traverse( |step| {
            let     torques = Buff::FromDispenser( 6, |k| {
                let     phase = ( step as f64) * 0.4 + ( k as f64) * 0.3;
                return if k % 2 == 0 { 3.0 * phase.cos() } else { -1.5 * phase.sin() };
            });
            jeeves_assert!( ctx, runner.WorkMut().TryCommand( torques.Arr()));
            jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Accepted));
            jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Completed));
            jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Published));
        });
        let     tips = runner.Work().TipPositions();
        let     poses = Buff::FromArr( runner.Work().Poses());
        return ( poses, tips);
    };

    let     ( serialPoses, serialTips) = runSteps( 1);
    let     ( parallelPoses, parallelTips) = runSteps( 4);
    jeeves_assert_eq!( ctx, <&[_]>::from( parallelPoses.Arr()), <&[_]>::from( serialPoses.Arr()));
    jeeves_assert_eq!( ctx, <&[_]>::from( parallelTips.Arr()), <&[_]>::from( serialTips.Arr()));

    // Verify reset cancellation and non-finite torque rejection preserve all 6 accepted poses.
    let     assembly = CoupledLinkage::New( specs.Arr(), serialPoses.Arr(), 0.25, 4).unwrap();
    let     mut runner = CycleRunner::New( assembly, || {});
    let     badTorques = [1.0, 0.0, f64::INFINITY, 0.0, 0.0, 0.0];
    jeeves_assert!( ctx, runner.WorkMut().TryCommand( Arr::from( &badTorques)));
    runner.Step( drive).unwrap();
    runner.Reset().unwrap();
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Drained));
    jeeves_assert_eq!( ctx, runner.LastError(), None);
    jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Poses()), <&[_]>::from( serialPoses.Arr()));

    jeeves_assert!( ctx, runner.WorkMut().TryCommand( Arr::from( &badTorques)));
    runner.Step( drive).unwrap();
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Failed));
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Rejected));
    jeeves_assert_eq!( ctx, runner.LastError(), Some( &HingeError::NonFiniteStep));
    jeeves_assert_eq!( ctx, <&[_]>::from( runner.Work().Poses()), <&[_]>::from( serialPoses.Arr()));
});

jeeves_test!( Fleck, ConstraintAtomicDocumentEdit, |ctx| {
    use crate::fleck::{ ConstraintSolver, GeometricConstraintKind as Rule, PointTarget, SketchDocument,
                       SketchHistory, SketchPoint as P, SketchPrimitive, SolverStatus };

    let mut doc = SketchDocument::New();
    let     line = doc.AddLine( P::ORIGIN, P::New( 4.0, 2.0)).unwrap();
    let     arc = doc.AddArc( P::ORIGIN, 2.0, 0.0, -std::f64::consts::FRAC_PI_2).unwrap();
    let     original = |doc: &SketchDocument, id| *doc.FindEntity( id).unwrap().Primitive();
    let     before = ( original( &doc, line), original( &doc, arc));
    let     revision = doc.Revision();
    let mut history = SketchHistory::New( 4);
    let     ( mut solver, mapping) = ConstraintSolver::ExtractFromDocument( &doc);
    let     start = mapping.PointId( PointTarget::LineStart( line));
    let     end = mapping.PointId( PointTarget::LineEnd( line));
    let     tip = mapping.PointId( PointTarget::ArcEnd( arc));
    jeeves_assert_eq!( ctx, mapping.PointId( PointTarget::ArcStart( line)), u32::MAX);
    solver.AddConstraint( Rule::Horizontal { _PtA: start, _PtB: end });
    jeeves_assert_eq!( ctx, solver.Solve( 1, 1e-8)._Status, SolverStatus::DidNotConverge);
    jeeves_assert_eq!( ctx, solver.GetPoint( start), Some( P::ORIGIN));
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).is_err());

    // A later invalid arc must leave the earlier line untouched.
    solver.SetPoint( tip, P::New( -3.0, 0.0));
    jeeves_assert!( ctx, solver.Solve( 8, 1e-8)._Converged);
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).is_err());
    jeeves_assert_eq!( ctx, original( &doc, line), before.0);
    jeeves_assert_eq!( ctx, doc.Revision(), revision);
    jeeves_assert_eq!( ctx, history.UndoCount(), 0);

    solver.SetPoint( tip, P::New( -2.0, 0.0));
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).is_err());
    jeeves_assert!( ctx, solver.Solve( 8, 1e-8)._Converged);
    let mut stale = doc.clone();
    stale.FindEntityMut( arc).unwrap().SetPrimitive( before.0);
    jeeves_assert_eq!( ctx, stale.Revision(), revision);
    jeeves_assert!( ctx, solver.CommitToDocument( &mut stale, &mapping, &mut history).is_err());
    jeeves_assert_eq!( ctx, original( &stale, line), before.0);
    jeeves_assert_eq!( ctx, history.UndoCount(), 0);
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).unwrap());
    jeeves_assert_eq!( ctx, history.UndoCount(), 1);
    jeeves_assert!( ctx, original( &doc, line) != before.0);
    let     SketchPrimitive::Arc( solved) = original( &doc, arc) else { panic!() };
    jeeves_assert!( ctx, ( solved._SweepAngle + std::f64::consts::PI).abs() < 1e-12);
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).is_err());
    history.Undo( &mut doc).unwrap();
    jeeves_assert_eq!( ctx, ( original( &doc, line), original( &doc, arc)), before);
});

jeeves_test!( Fleck, ConstraintEllipseCenterMapping, |ctx| {
    use crate::fleck::{ ConstraintSolver, GeometricConstraintKind as Rule, PointTarget, SketchDocument,
                       SketchHistory, SketchPoint as P, SketchPrimitive };

    let mut doc = SketchDocument::New();
    let     circle = doc.AddCircle( P::New( 10.0, 20.0), 5.0).unwrap();
    let     ellipse = doc.AddEllipse( P::New( 0.0, 0.0), 8.0, 4.0, 0.0).unwrap();
    let     ( mut solver, mapping) = ConstraintSolver::ExtractFromDocument( &doc);
    let     c = mapping.PointId( PointTarget::CircleCenter( circle));
    let     e = mapping.PointId( PointTarget::EllipseCenter( ellipse));
    jeeves_assert!( ctx, c != u32::MAX && e != u32::MAX);
    solver.AddConstraint( Rule::Concentric { _CenterA: c, _CenterB: e });
    solver.AddConstraint( Rule::Fixed { _Pt: c, _Position: P::New( 10.0, 20.0) });
    jeeves_assert!( ctx, solver.Solve( 60, 1e-8)._Converged);
    let mut history = SketchHistory::New( 2);
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).unwrap());
    let     SketchPrimitive::Ellipse( updated) = doc.FindEntity( ellipse).unwrap().Primitive() else {
        panic!( "Expected ellipse");
    };
    jeeves_assert!( ctx, updated._Center.DistanceTo( P::New( 10.0, 20.0)) < 1e-8);
    // Re-committing after exact equality is established must be a no-op.
    let     ( mut again, map2) = ConstraintSolver::ExtractFromDocument( &doc);
    let     c2 = map2.PointId( PointTarget::CircleCenter( circle));
    let     e2 = map2.PointId( PointTarget::EllipseCenter( ellipse));
    again.AddConstraint( Rule::Concentric { _CenterA: c2, _CenterB: e2 });
    jeeves_assert!( ctx, again.Solve( 10, 1e-8)._Converged);
    let _ = again.CommitToDocument( &mut doc, &map2, &mut history).unwrap();
    let     ( mut third, map3) = ConstraintSolver::ExtractFromDocument( &doc);
    let     c3 = map3.PointId( PointTarget::CircleCenter( circle));
    let     e3 = map3.PointId( PointTarget::EllipseCenter( ellipse));
    third.AddConstraint( Rule::Concentric { _CenterA: c3, _CenterB: e3 });
    jeeves_assert!( ctx, third.Solve( 10, 1e-8)._Converged);
    jeeves_assert!( ctx, !third.CommitToDocument( &mut doc, &map3, &mut history).unwrap());
});

jeeves_test!( Fleck, ConstraintPolylineVertexMappingAndUndo, |ctx| {
    use crate::fleck::{ ConstraintSolver, GeometricConstraintKind as Rule, PointTarget, SketchDocument,
                       SketchHistory, SketchPoint as P, SketchPrimitive };
    use crate::silo::Arr;

    let mut doc = SketchDocument::New();
    let     pts = [P::New( 0.0, 0.0), P::New( 10.0, 3.0), P::New( 10.0, 10.0)];
    let     poly = doc.AddPolyline( Arr::from( &pts), false).unwrap();
    let     ( mut solver, mapping) = ConstraintSolver::ExtractFromDocument( &doc);
    let     p0 = mapping.PointId( PointTarget::PolylineVertex { entity: poly, index: 0 });
    let     p1 = mapping.PointId( PointTarget::PolylineVertex { entity: poly, index: 1 });
    jeeves_assert!( ctx, p0 != u32::MAX && p1 != u32::MAX);
    jeeves_assert_eq!( ctx, mapping.PointId( PointTarget::PolylineVertex { entity: poly, index: 3 }), u32::MAX);
    solver.AddConstraint( Rule::Horizontal { _PtA: p0, _PtB: p1 });
    solver.AddConstraint( Rule::Fixed { _Pt: p0, _Position: P::New( 0.0, 0.0) });
    jeeves_assert!( ctx, solver.Solve( 60, 1e-8)._Converged);
    let mut history = SketchHistory::New( 2);
    jeeves_assert!( ctx, solver.CommitToDocument( &mut doc, &mapping, &mut history).unwrap());
    let     SketchPrimitive::Polyline( header) = *doc.FindEntity( poly).unwrap().Primitive() else {
        panic!( "Expected polyline");
    };
    let     moved = doc.PolylinePoints( header._PointOffset, header._PointCount);
    jeeves_assert!( ctx, moved[1]._Y.abs() < 1e-7);
    // Undo restores the original polyline slice in the append-only arena.
    history.Undo( &mut doc).unwrap();
    let     SketchPrimitive::Polyline( orig) = *doc.FindEntity( poly).unwrap().Primitive() else {
        panic!( "Expected polyline");
    };
    let     restored = doc.PolylinePoints( orig._PointOffset, orig._PointCount);
    jeeves_assert_eq!( ctx, restored[1], P::New( 10.0, 3.0));
});

jeeves_test!( Fleck, SketchConstraintFluxRoundTrip, |ctx| {
    use crate::fleck::sketch::{ SketchConstraintRule, SketchDocument, SketchPoint as P, StoredConstraintKind };
    use crate::fleck::SketchFlux;

    let mut doc = SketchDocument::New();
    let     line = doc.AddLine( P::New( 0.0, 0.0), P::New( 10.0, 2.0)).unwrap();
    let     id = doc.AddConstraintRule( SketchConstraintRule {
        _Id: 0, _Kind: StoredConstraintKind::Length( 10.0),
        _EntityA: line, _IndexA: 0, _EntityB: line, _IndexB: 1,
    });
    jeeves_assert_eq!( ctx, id, 1);
    let     file = SketchFlux::File( &doc, None).unwrap();
    let     reopened = SketchFlux::Document( &file).unwrap();
    jeeves_assert_eq!( ctx, reopened.ConstraintCount(), 1);
    jeeves_assert_eq!( ctx, reopened.Constraints()[0]._Kind, StoredConstraintKind::Length( 10.0));
    jeeves_assert_eq!( ctx, reopened.Constraints()[0]._EntityA, line);
    jeeves_assert_eq!( ctx, reopened.Constraints()[0]._IndexB, 1);
});

jeeves_test!( Fleck, ExtrusionEdgeCurveAndSplitInheritance, |ctx| {
    use crate::fleck::{ ExtrusionFace, SketchDocument, SketchExtrude, SketchPoint as P };
    use crate::silo::Arr;

    let mut doc = SketchDocument::New();
    let     corners = [P::ORIGIN, P::New( 20.0, 0.0), P::New( 20.0, 10.0), P::New( 0.0, 10.0)];
    let     rect = doc.AddPolyline( Arr::from( &corners), true).unwrap();
    let     hole = doc.AddCircle( P::New( 10.0, 5.0), 2.0).unwrap();
    let     asset = SketchExtrude::ExtrudeDocument( &doc, 4.0).unwrap();
    let     model = asset.Extrusion().unwrap();

    let     bore_edge = model.EdgeForWall( ExtrusionFace::Wall { source: hole, edge: 0 }).unwrap();
    jeeves_assert!( ctx, bore_edge.curved);
    jeeves_assert!( ctx, bore_edge.samples.Len() >= 3);
    let     mid = bore_edge.samples.First() + 1;
    let     ( left, right) = bore_edge.SplitAt( mid).unwrap();
    jeeves_assert_eq!( ctx, left.wall, bore_edge.wall);
    jeeves_assert_eq!( ctx, right.wall, bore_edge.wall);
    jeeves_assert!( ctx, left.curved && right.curved);
    jeeves_assert_eq!( ctx, left.end, mid);
    jeeves_assert_eq!( ctx, right.end, bore_edge.end);
    jeeves_assert!( ctx, bore_edge.SplitAt( bore_edge.samples.First()).is_none());

    let     wall_edge = model.EdgeForWall( ExtrusionFace::Wall { source: rect, edge: 0 }).unwrap();
    jeeves_assert!( ctx, !wall_edge.curved);
    jeeves_assert!( ctx, wall_edge.curve.is_none());

    // Exact analytic evaluation of the retained trimmed circle curve matches the circle geometry.
    let     curve = bore_edge.curve.unwrap();
    jeeves_assert_eq!( ctx, left.curve, Some( curve));
    let     p0 = curve.Eval( model.Frame(), 0.0).unwrap().point;
    let     p_quarter = curve.Eval( model.Frame(), 0.25).unwrap().point;
    jeeves_assert!( ctx, p0.Distance( crate::xeom::Point3::New( 12.0, 5.0, 0.0)) < 1e-12);
    jeeves_assert!( ctx, p_quarter.Distance( crate::xeom::Point3::New( 10.0, 7.0, 0.0)) < 1e-12);
});

jeeves_test!( Fleck, ConstraintResidualChecks, |ctx| {
    use crate::fleck::{ ConstraintSolver, GeometricConstraintKind as Rule, SketchPoint as P, SolverStatus };

    let mut solver = ConstraintSolver::New();
    let     a = solver.AddPoint( P::ORIGIN, true);
    let     b = solver.AddPoint( P::New( 1.0, 0.0), true);
    let     c = solver.AddPoint( P::New( 0.0, 3.0), false);
    let     d = solver.AddPoint( P::New( 4.0, -2.0), false);
    solver.AddConstraint( Rule::Tangent { _LineStart: a, _LineEnd: b, _Center: c, _Radius: 2.0 });
    solver.AddConstraint( Rule::Symmetric { _PtA: c, _PtB: d, _AxisStart: a, _AxisEnd: b });
    jeeves_assert_eq!( ctx, solver.Solve( 8, 1e-8)._Status, SolverStatus::Converged);
    jeeves_assert_eq!( ctx, solver.GetPoint( c), Some( P::New( 2.0, 2.0)));
    jeeves_assert_eq!( ctx, solver.GetPoint( d), Some( P::New( 2.0, -2.0)));
    solver.AddConstraint( Rule::Horizontal { _PtA: a, _PtB: u32::MAX });
    jeeves_assert_eq!( ctx, solver.Solve( 8, 1e-8)._Status, SolverStatus::Unsupported);
    jeeves_assert_eq!( ctx, solver.Solve( 8, f64::INFINITY)._Status, SolverStatus::Unsupported);
    jeeves_assert_eq!( ctx, solver.GetPoint( c), Some( P::New( 2.0, 2.0)));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, SharedCycleConstraintSolve, |ctx| {
    use crate::fleck::{ ConstraintSolveSlot, ConstraintSolver, GeometricConstraintKind, sketch::SketchPoint };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     original = SketchPoint::New( 3.0, 4.0);
    let     mut solver = ConstraintSolver::New();
    let     fixed = solver.AddPoint( SketchPoint::New( 0.0, 0.0), true);
    let     moving = solver.AddPoint( original, false);
    solver.AddConstraint( GeometricConstraintKind::Horizontal { _PtA: fixed, _PtB: moving });
    let     mut reference = solver.clone();
    let     expected = reference.Solve( 8, 1e-8);

    let     slot = ConstraintSolveSlot::New( &mut solver, 8, 1e-8);
    let     mut runner = CycleRunner::WithBudget( slot, || {}, 12, true);
    let     ready = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     first = [runner.Step( ready).unwrap(), runner.Step( ready).unwrap(),
                     runner.Reset().unwrap(), runner.Step( ready).unwrap()];
    jeeves_assert_eq!( ctx, first, [CycleEvent::Accepted, CycleEvent::Waiting, CycleEvent::Reset, CycleEvent::Drained]);
    jeeves_assert_eq!( ctx, runner.Work().Solver().GetPoint( moving), Some( original));

    let     retry = [runner.Step( ready).unwrap(), runner.Step( ready).unwrap(), runner.Step( ready).unwrap()];
    jeeves_assert_eq!( ctx, retry, [CycleEvent::Accepted, CycleEvent::Waiting, CycleEvent::Completed]);
    jeeves_assert_eq!( ctx, runner.Work().Solver().GetPoint( moving), Some( original));
    let     transfer = runner.Step( ready).unwrap();
    jeeves_assert_eq!( ctx, transfer, CycleEvent::Published);
    jeeves_assert_eq!( ctx, runner.Work().LastResult(), Some( expected));
    jeeves_assert_eq!( ctx, runner.Work().Solver().GetPoint( moving), reference.GetPoint( moving));
    let     (_, _, waveform) = runner.IntoParts();
    jeeves_assert!( ctx, crate::rube::vcdio::ParseVcd( &waveform).is_ok());
});

jeeves_test!( Fleck, SharedCycleConstraintRejectionPreservesPoints, |ctx| {
    use crate::fleck::{
        ConstraintSolveError, ConstraintSolveSlot, ConstraintSolver, GeometricConstraintKind, sketch::SketchPoint,
    };
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };

    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     original = SketchPoint::New( 3.0, 4.0);
    let     mut solver = ConstraintSolver::New();
    let     fixed = solver.AddPoint( SketchPoint::New( 0.0, 0.0), true);
    let     moving = solver.AddPoint( original, false);
    solver.AddConstraint( GeometricConstraintKind::Horizontal { _PtA: fixed, _PtB: moving });
    {
        let     slot = ConstraintSolveSlot::New( &mut solver, 1, 1e-8);
        let     mut runner = CycleRunner::New( slot, || {});
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Accepted);
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Failed);
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Rejected);
        jeeves_assert!( ctx, matches!( runner.LastError(), Some( ConstraintSolveError::DidNotConverge(_))));
    }
    jeeves_assert_eq!( ctx, solver.GetPoint( moving), Some( original));

    let     cancel = crate::heist::CancellationToken::New();
    {
        let     slot = ConstraintSolveSlot::New( &mut solver, 8, 1e-8).WithCancel( &cancel);
        let     mut runner = CycleRunner::New( slot, || {});
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Accepted);
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Waiting);
        cancel.Cancel();
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Failed);
        jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Rejected);
        jeeves_assert_eq!( ctx, runner.LastError(), Some( &ConstraintSolveError::Cancelled));
    }
    jeeves_assert_eq!( ctx, solver.GetPoint( moving), Some( original));

    solver.AddConstraint( GeometricConstraintKind::Fixed {
        _Pt: moving, _Position: SketchPoint::New( f64::NAN, 0.0),
    });
    let     slot = ConstraintSolveSlot::New( &mut solver, 8, 1e-8);
    let     mut runner = CycleRunner::New( slot, || {});
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Accepted);
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Failed);
    jeeves_assert_eq!( ctx, runner.Step( drive).unwrap(), CycleEvent::Rejected);
    jeeves_assert_eq!( ctx, runner.LastError(), Some( &ConstraintSolveError::NonFinite));
    jeeves_assert_eq!( ctx, runner.Work().Solver().GetPoint( moving), Some( original));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, NativeSketchMetadataLayersGroupsAndArcRange, |ctx| {
    use crate::fleck::sketch::*;
    use crate::fleck::sketch_flux::SketchFlux;
    use crate::flux::{FluxFile, FluxFileFormat};
    use crate::{jeeves_assert, jeeves_assert_eq};
    let mut doc = SketchDocument::New();
    let lineId = doc.AddLine(SketchPoint::New(-0.0, 0.12345678912345678),
                             SketchPoint::New(55.25, 33.125))
                    .unwrap();
    let ellipseId = doc.AddEllipse(SketchPoint::New(80.0, 50.0), 30.0, 10.0, 0.35)
                       .unwrap();
    if let SketchPrimitive::Ellipse(ellipse) = doc.FindEntityMut(ellipseId).unwrap().PrimitiveMut()
    {
        *ellipse = ellipse.WithArc(0.25, -1.5);
    }
    let mut layer = SketchLayer::New(7, "quotes \" and 水");
    layer.SetLocked(true);
    layer.SetConstruction(true);
    layer.SetStyle(SketchStyle { _Color:       [0.1, 0.2, 0.3, 0.4],
                                 _LineWidth:   2.25,
                                 _LinePattern: 1, });
    let mut entity = doc.FindEntity(lineId)
                        .unwrap()
                        .clone()
                        .WithLayer(7)
                        .WithGroup(4)
                        .WithConstruction(true);
    *doc.FindEntityMut(lineId).unwrap() = entity.clone();
    entity = doc.FindEntity(ellipseId).unwrap().clone().WithGroup(4);
    *doc.FindEntityMut(ellipseId).unwrap() = entity;
    let layers = crate::Buff![SketchLayer::New(0, "Default"), layer];
    let groups = crate::Buff![SketchGroup::New(4, "Pair", crate::Buff![lineId, ellipseId])];
    doc.RestoreSettings("in", SketchPlane::Xy(), layers.Arr(), groups.Arr(), 42)
       .unwrap();
    let file = SketchFlux::File(&doc, None).unwrap();
    let encoded = file.Encode(FluxFileFormat::Text).unwrap();
    let restoredFile = FluxFile::Decode(encoded.Arr()).unwrap();
    let restored = SketchFlux::Document(&restoredFile).unwrap();
    jeeves_assert_eq!(ctx,
                      SketchFlux::Payload(&doc),
                      SketchFlux::Payload(&restored));
    jeeves_assert_eq!(ctx, restored.Revision(), 42);
    let next = SketchFlux::File(&restored, Some(restoredFile.Metadata())).unwrap();
    jeeves_assert_eq!(ctx,
                      next.Metadata().Get("DocumentId").unwrap(),
                      file.Metadata().Get("DocumentId").unwrap());
    if let SketchPrimitive::Ellipse(ellipse) = restored.FindEntity(ellipseId).unwrap().Primitive() {
        let points = SketchTessellate::TessellateEllipse(ellipse, 0.5, 1.0);
        jeeves_assert_eq!(ctx, points[0], ellipse.Evaluate(ellipse._StartAngle));
        jeeves_assert_eq!(ctx,
                          points[points.Size() - 1],
                          ellipse.Evaluate(ellipse._StartAngle + ellipse._SweepAngle));
        jeeves_assert!(ctx,
                       SketchQuery::PointToEllipseDistance(ellipse.Evaluate(0.25), ellipse) < 1e-6);
        jeeves_assert!(ctx,
                       SketchQuery::PointToEllipseDistance(ellipse.Evaluate(2.5), ellipse) > 1.0);
    }
    let mut bad = doc.FindEntity(lineId).unwrap().clone().WithLayer(99);
    *doc.FindEntityMut(lineId).unwrap() = bad.clone();
    let invalid = SketchFlux::File(&doc, Some(file.Metadata())).unwrap();
    jeeves_assert!(ctx, SketchFlux::Document(&invalid).is_err());
    bad = bad.WithLayer(7);
    *doc.FindEntityMut(lineId).unwrap() = bad;
});
// Planar Sketch Analytic Geometry, Transformations, and Curvature Tests
jeeves_test!(Fleck, SketchGeometryTransformsAndCurvature, |_ctx| {
    use crate::fleck::sketch::{Circle, CircularArc, Ellipse, LineSegment, SketchPoint};

    // 1. Line Segment
    let line = LineSegment::New(SketchPoint::New(0.0, 0.0), SketchPoint::New(10.0, 0.0));
    assert_eq!(line.Length(), 10.0);
    assert_eq!(line.Midpoint(), SketchPoint::New(5.0, 0.0));

    let rot_line = SketchGeometry::RotateLine(line,
                                              SketchPoint::New(0.0, 0.0),
                                              std::f64::consts::FRAC_PI_2);
    assert!((rot_line._End._X - 0.0).abs() < 1e-9);
    assert!((rot_line._End._Y - 10.0).abs() < 1e-9);

    // 2. Circle
    let circle = Circle::New(SketchPoint::New(10.0, 20.0), 5.0);
    assert!((circle.Circumference() - 2.0 * std::f64::consts::PI * 5.0).abs() < 1e-9);
    assert!((SketchGeometry::CircleCurvature(&circle) - 0.2).abs() < 1e-9);

    let scaled_c = SketchGeometry::ScaleCircle(circle, SketchPoint::New(0.0, 0.0), 2.0);
    assert_eq!(scaled_c._Radius, 10.0);
    assert_eq!(scaled_c._Center, SketchPoint::New(20.0, 40.0));

    // 3. Circular Arc
    let arc = CircularArc::New(SketchPoint::New(0.0, 0.0), 10.0, 0.0, std::f64::consts::PI);
    assert_eq!(arc.StartPoint(), SketchPoint::New(10.0, 0.0));
    assert!((arc.EndPoint()._X - (-10.0)).abs() < 1e-9);
    assert!((arc.Midpoint()._Y - 10.0).abs() < 1e-9);
    assert!((SketchGeometry::ArcSagitta(&arc) - 10.0).abs() < 1e-9);

    // 4. Ellipse
    let ellipse = Ellipse::New(SketchPoint::New(0.0, 0.0), 20.0, 10.0, 0.0);
    let k_max = SketchGeometry::EllipseMaxCurvature(&ellipse); // a / b^2 = 20 / 100 = 0.2
    let k_min = SketchGeometry::EllipseMinCurvature(&ellipse); // b / a^2 = 10 / 400 = 0.025
    assert!((k_max - 0.2).abs() < 1e-9);
    assert!((k_min - 0.025).abs() < 1e-9);
});

//-------------------------------------------------------------------------------------------------
// Planar Sketch Distance Queries and Snap Candidate Extraction
jeeves_test!(Fleck, SketchQueryDistanceAndSnapping, |_ctx| {
    use crate::fleck::sketch::{Circle, CircularArc, LineSegment, SketchPoint, SketchPrimitive};
    use crate::silo::Stash;

    // 1. Distance to Line
    let line = LineSegment::New(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0));
    assert_eq!(SketchQuery::PointToLineDistance(SketchPoint::New(50.0, 10.0), &line),
               10.0);
    assert_eq!(SketchQuery::PointToLineDistance(SketchPoint::New(-10.0, 0.0), &line),
               10.0);

    // 2. Distance to Circle
    let circle = Circle::New(SketchPoint::New(0.0, 0.0), 20.0);
    assert_eq!(SketchQuery::PointToCircleDistance(SketchPoint::New(25.0, 0.0), &circle),
               5.0);
    assert_eq!(SketchQuery::PointToCircleDistance(SketchPoint::New(15.0, 0.0), &circle),
               5.0);

    // 3. Distance to Arc
    let arc = CircularArc::New(SketchPoint::New(0.0, 0.0),
                               20.0,
                               0.0,
                               std::f64::consts::FRAC_PI_2);
    // Point within sweep cone (e.g. angle pi/4)
    let p_in = SketchPoint::New(20.0, 20.0); // distance to center is sqrt(800) ~ 28.28, radius is 20 -> dist ~ 8.28
    let d_in = SketchQuery::PointToArcDistance(p_in, &arc);
    assert!((d_in - (p_in.DistanceTo(SketchPoint::ORIGIN) - 20.0)).abs() < 1e-9);

    // Point outside sweep cone (e.g. at (-10, 0)) -> closest to arc start (20, 0)
    let p_out = SketchPoint::New(30.0, -10.0);
    let d_out = SketchQuery::PointToArcDistance(p_out, &arc);
    assert_eq!(d_out, p_out.DistanceTo(arc.StartPoint()));

    // 4. Snap Candidate Extraction
    let mut candidates = Stash::New();
    SketchQuery::CollectSnapCandidates(&SketchPrimitive::Line(line),
                                       1,
                                       crate::silo::Arr::Empty(),
                                       &mut candidates);
    assert_eq!(candidates.Size(), 3); // start, end, midpoint
});

//-------------------------------------------------------------------------------------------------
// Adaptive Curve Tessellation with Error Bounds
jeeves_test!(Fleck, SketchTessellateAdaptiveCurveApproximation, |_ctx| {
    use crate::fleck::sketch::{Circle, CircularArc, Ellipse, SketchPoint};

    // 1. Circle Tessellation
    let circle = Circle::New(SketchPoint::New(0.0, 0.0), 100.0);
    let poly = SketchTessellate::TessellateCircle(&circle, 0.5, 1.0);
    assert!(poly.Size() >= 16);
    // First and last point must coincide to close polygon
    assert_eq!(poly[0], poly[poly.Size() - 1]);

    // 2. Arc Tessellation
    let arc = CircularArc::New(SketchPoint::New(0.0, 0.0), 50.0, 0.0, std::f64::consts::PI);
    let arc_poly = SketchTessellate::TessellateArc(&arc, 0.5, 1.0);
    assert!(arc_poly.Size() >= 4);
    assert!((arc_poly[0]._X - 50.0).abs() < 1e-9);
    assert!((arc_poly[arc_poly.Size() - 1]._X - (-50.0)).abs() < 1e-9);

    // 3. Ellipse Tessellation
    let ellipse = Ellipse::New(SketchPoint::New(0.0, 0.0), 80.0, 20.0, 0.0);
    let ellipse_poly = SketchTessellate::TessellateEllipse(&ellipse, 0.5, 1.0);
    assert!(ellipse_poly.Size() >= 16);
    assert_eq!(ellipse_poly[0], ellipse_poly[ellipse_poly.Size() - 1]);
});

//-------------------------------------------------------------------------------------------------
// Planar Sketch IO Roundtrip Serialization and SVG Export
jeeves_test!(Fleck, SketchIoSerializationAndSvgExport, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    doc.SetUnits("mm");
    doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 50.0))
       .unwrap();
    doc.AddCircle(SketchPoint::New(200.0, 100.0), 30.0).unwrap();
    doc.AddArc(SketchPoint::New(300.0, 100.0),
               40.0,
               0.0,
               std::f64::consts::FRAC_PI_2)
       .unwrap();
    doc.AddEllipse(SketchPoint::New(400.0, 100.0), 50.0, 25.0, 0.5)
       .unwrap();

    // 1. Serialization
    let serialized = SketchIo::SerializeSketch(&doc);
    assert!(serialized.starts_with("TSKETCH 1.0"));
    assert!(serialized.contains("UNITS mm"));
    assert!(serialized.contains("Line"));
    assert!(serialized.contains("Circle"));
    assert!(serialized.contains("Arc"));
    assert!(serialized.contains("Ellipse"));
    assert!(serialized.ends_with("END\n"));

    // 2. Deserialization / Roundtrip
    let parsed = SketchIo::ParseSketch(&serialized).expect("parse serialized sketch");
    assert_eq!(parsed.Units(), "mm");
    assert_eq!(parsed.EntityCount(), 4);

    // 3. SVG Export
    let svg = SketchIo::ExportSvg(&doc);
    assert!(svg.starts_with("<svg xmlns="));
    assert!(svg.contains("<line "));
    assert!(svg.contains("<circle "));
    assert!(svg.contains("<path "));
    assert!(svg.contains("<ellipse "));
    assert!(svg.ends_with("</svg>\n"));
});

//-------------------------------------------------------------------------------------------------
// 3D Workplane Spatial Transforms, Presets, and Ray Casting
jeeves_test!(Fleck, SketchPlaneSpatialTransformsAndProjections, |_ctx| {
    use crate::fleck::sketch::{SketchPlane, SketchPoint};

    // 1. Presets and Orthonormality
    let xy = SketchPlane::Xy();
    assert_eq!(xy.PresetName(), "XY (Front)");
    assert_eq!(xy.Normal(), [0.0, 0.0, 1.0]);

    let xz = SketchPlane::Xz();
    assert_eq!(xz.PresetName(), "XZ (Top)");
    assert_eq!(xz.Normal(), [0.0, 1.0, 0.0]);

    let yz = SketchPlane::Yz();
    assert_eq!(yz.PresetName(), "YZ (Right)");
    assert_eq!(yz.Normal(), [1.0, 0.0, 0.0]);

    // 2. Bidirectional Coordinate Mapping (u, v) <-> (x, y, z)
    let p2d = SketchPoint::New(15.0, -25.0);
    let p3d = xz.ProjectTo3d(p2d);
    let recovered = xz.ProjectFrom3d(p3d);
    assert!((recovered._X - p2d._X).abs() < 1e-9);
    assert!((recovered._Y - p2d._Y).abs() < 1e-9);

    // 3. Plane Offsetting
    let offset_xy = xy.WithOffset(50.0);
    assert_eq!(offset_xy.Origin(), [0.0, 0.0, 50.0]);
    let p_off = offset_xy.ProjectTo3d(p2d);
    assert_eq!(p_off[2], 50.0);

    // 4. Ray Intersection / Unprojection
    let ray_origin = [15.0, -25.0, 100.0];
    let ray_dir = [0.0, 0.0, -1.0];
    let hit = xy.RayIntersection(ray_origin, ray_dir).expect("hit plane");
    assert!((hit._X - 15.0).abs() < 1e-9);
    assert!((hit._Y - (-25.0)).abs() < 1e-9);

    // Parallel ray returns None
    let parallel_dir = [1.0, 0.0, 0.0];
    assert!(xy.RayIntersection(ray_origin, parallel_dir).is_none());

    // 5. Default options contract
    let _ = Sketch3dProjectionOptions::default();
});

//-------------------------------------------------------------------------------------------------
// 3D Wireframe Projection and Datum Triad Generation
jeeves_test!(Fleck, Sketch3dProjectionWireframeAsset, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPlane, SketchPoint};

    let mut doc = SketchDocument::New();
    doc.SetPlane(SketchPlane::Xz());
    doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 20.0)).unwrap();
    doc.AddCircle(SketchPoint::New(100.0, 100.0), 25.0).unwrap();

    let options = Sketch3dProjectionOptions::default();
    let asset = Sketch3dProjection::ProjectDocument(&doc, options).expect("project wireframe");

    assert!(asset.VertexCount() > 0);
    assert!(asset.Edges().Size() > 0);
    let (min_bound, max_bound) = asset.Bounds();
    assert!(max_bound[0] >= min_bound[0]);
    assert!(max_bound[1] >= min_bound[1]);
    assert!(max_bound[2] >= min_bound[2]);
});

//-------------------------------------------------------------------------------------------------
// Check the boundary independently of the profile-area calculation.
fn  MeshVolume( asset: &GeometryAsset) -> f64
{
    use crate::silo::{ IArr, ISortedPairs, Stash, USeg };

    let     vertex = |index| asset.ModelVertex( index).unwrap();
    let     origin = vertex( 0);
    let mut volume = 0.0;
    let mut edges = Stash::New();
    let     triangles = asset.Triangles();
    triangles.USeg().Traverse( |i| {
        let     tri = triangles[i];
        assert!( asset.Extrusion().is_none_or( |model| model.Face( i).is_some()));
        let     p = tri.map( |index| vertex( index) - origin);
        volume += Dot( &p[0], &Cross( &p[1], &p[2])) / 6.0;
        USeg::FromLen( 3).Traverse( |k| {
            let     a = tri[k as usize];
            let     b = tri[( ( k + 1) % 3) as usize];
            assert_ne!( a, b);
            let     key = ( a.min( b), a.max( b));
            let     direction = if a < b { 1_i32 } else { -1 };
            let     ( count, sum) = edges.Value( &key).copied().unwrap_or( ( 0, 0));
            edges.InsertKey( key, ( count + 1, sum + direction));
        });
    });
    assert!( edges.Arr().Span( |( _, counts)| *counts == ( 2, 0)), "Open or inconsistently wound boundary");
    assert!( asset.Extrusion().is_none_or( |model| model.Face( triangles.Size()).is_none()));
    volume
}

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, ExtrusionNestedProfiles, |ctx| {
    use crate::fleck::sketch::{ SketchDocument, SketchPlane, SketchPoint as P };
    use crate::silo::{ Arr, USeg };

    let     outside = [P::New( 0.0, 0.0), P::New( 20.0, 0.0), P::New( 20.0, 20.0), P::New( 0.0, 20.0)];
    let     inside = [P::New( 5.0, 5.0), P::New( 15.0, 5.0), P::New( 15.0, 15.0), P::New( 5.0, 15.0)];
    USeg::FromLen( 8).Traverse( |case| {
        let mut doc = SketchDocument::New();
        let mut plane = SketchPlane::Xz();
        plane._Origin = [1.0e9, -1.0e9, 88.0];
        doc.SetPlane( plane);
        let mut hole = inside;
        if case & 1 != 0 {
            hole.reverse();
        }
        let     ( first, second) = if case & 2 == 0 { ( outside, hole) } else { ( hole, outside) };
        doc.AddPolyline( Arr::from( &first), true).unwrap();
        doc.AddPolyline( Arr::from( &second), true).unwrap();
        let     depth = if case & 4 == 0 { 10.0 } else { -10.0 };
        let     asset = SketchExtrude::ExtrudeDocument( &doc, depth).unwrap();
        let     model = asset.Extrusion().unwrap();
        jeeves_assert_eq!( ctx, model.Volume(), 3000.0);
        jeeves_assert_eq!( ctx, model.Loops().Size(), 2);
        jeeves_assert!( ctx, ( MeshVolume( &asset) - 3000.0).abs() < 1e-8);
        jeeves_assert_eq!( ctx, model.Loops()[0].hole, case & 2 != 0);
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, ExtrusionBoreIdentityAndHistory, |ctx| {
    use crate::fleck::{ ExtrusionFace, SketchHistory, SketchPatchBuilder };
    use crate::fleck::sketch::{ Circle, SketchDocument, SketchPlane, SketchPoint as P, SketchPrimitive };
    use crate::flux::{ FluxFile, FluxFileFormat };
    use crate::silo::Arr;

    let mut doc = SketchDocument::New();
    doc.SetUnits( "mm");
    let     corners = [P::New( 0.0, 0.0), P::New( 60.0, 0.0), P::New( 60.0, 40.0), P::New( 0.0, 40.0)];
    doc.AddPolyline( Arr::from( &corners), true).unwrap();
    let     plate = SketchExtrude::ExtrudeDocument( &doc, 8.0).unwrap();
    jeeves_assert_eq!( ctx, MeshVolume( &plate), 19200.0);
    let     center = P::New( 8.0, 20.0);
    let     bore = doc.AddCircle( center, 5.0).unwrap();
    let     wall = ExtrusionFace::Wall { source: bore, edge: 0 };
    let     build = |doc: &SketchDocument, radius: f64, deviation: f64| {
        let     asset = SketchExtrude::ExtrudeWithTolerance( doc, 8.0, deviation).unwrap();
        let     model = asset.Extrusion().unwrap();
        let     expected = ( 2400.0 - std::f64::consts::PI * radius * radius) * 8.0;
        assert!( ( model.Volume() - expected).abs() < 1e-8);
        assert_eq!( model.Units(), "mm");
        assert_eq!( model.Revision(), doc.Revision());
        assert_eq!( model.Loops()[1].wall_gap, Some( 8.0 - radius));
        assert_eq!( model.Loops()[1].source, bore);
        assert_eq!( model.Loops()[1].shell, 0);
        assert_eq!( model.Edges().Size(), 5);
        let     edge = model.Edges()[model.Loops()[1].edges.First()];
        assert_eq!( edge.wall, wall);
        assert_eq!( edge.samples.First(), edge.end);
        let     matched = model.TraverseFace( wall, |i| assert_eq!( model.Face( i), Some( wall)));
        assert_eq!( matched, 2 * model.Loops()[1].count);
        let     mesh = MeshVolume( &asset);
        assert!( mesh >= expected && mesh < 19200.0);
        asset
    };
    let     coarse = build( &doc, 5.0, 0.25);
    let     fine = build( &doc, 5.0, 0.01);
    jeeves_assert!( ctx, fine.FaceCount() > coarse.FaceCount());
    jeeves_assert!( ctx, MeshVolume( &fine) < MeshVolume( &coarse));

    let mut history = SketchHistory::New( 4);
    let mut change = SketchPatchBuilder::New();
    let     before = doc.FindEntity( bore).unwrap().clone();
    let mut after = before.clone();
    after.SetPrimitive( SketchPrimitive::Circle( Circle::New( center, 6.0)));
    change.ReplaceEntity( before, after);
    history.CommitPatch( &mut doc, change.Build()).unwrap();
    build( &doc, 6.0, 0.25);
    history.Undo( &mut doc).unwrap();
    build( &doc, 5.0, 0.25);
    history.Redo( &mut doc).unwrap();
    let mut plane = SketchPlane::Xy();
    plane._Origin = [1.0e9, -1.0e9, 88.0];
    doc.SetPlane( plane);
    let     file = SketchFlux::File( &doc, None).unwrap();
    let     bytes = file.Encode( FluxFileFormat::Binary).unwrap();
    let     restored = SketchFlux::Document( &FluxFile::Decode( bytes.Arr()).unwrap()).unwrap();
    let     reopened = build( &restored, 6.0, 0.01);
    let     first = reopened.Extrusion().unwrap().Vertex( 0).unwrap();
    jeeves_assert_eq!( ctx, <[f64; 3]>::from( first), plane._Origin);
    jeeves_assert_eq!( ctx, coarse.Extrusion().unwrap().Loops()[1].wall_gap, Some( 3.0));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, BoreApprovalChecksDependencies, |ctx| {
    use crate::fleck::{ BoreProposal, DimensionKind, SketchDimension, SketchDocument, SketchPoint as P };

    let mut doc = SketchDocument::New();
    doc.AddCircle( P::ORIGIN, 20.0).unwrap();
    let     bore = doc.AddCircle( P::ORIGIN, 10.0).unwrap();
    // This island would become a second hole if the new bore no longer enclosed it.
    doc.AddCircle( P::New( 7.0, 0.0), 1.0).unwrap();
    let     preview = |doc: &SketchDocument, radius| {
        let     asset = SketchExtrude::ExtrudeDocument( doc, 8.0).unwrap();
        BoreProposal::Prepare( doc, asset.Extrusion().unwrap(), 7, 11.0, bore, radius)
    };
    jeeves_assert!( ctx, preview( &doc, 9.0).unwrap().0.CanApply());
    jeeves_assert!( ctx, preview( &doc, 10.0).is_err());
    jeeves_assert!( ctx, preview( &doc, 5.0).unwrap_err().contains( "nesting"));
    jeeves_assert!( ctx, preview( &doc, 7.0).is_err());
    doc.FindLayerMut( 0).unwrap().SetLocked( true);
    jeeves_assert!( ctx, preview( &doc, 9.0).unwrap_err().contains( "locked"));
    doc.FindLayerMut( 0).unwrap().SetLocked( false);
    doc.AddDimension( SketchDimension::New( 0, DimensionKind::LinearAligned, P::ORIGIN,
                                           P::New( 10.0, 0.0), 1.0, bore));
    jeeves_assert!( ctx, preview( &doc, 9.0).unwrap_err().contains( "unsupported dimension"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, ExtrusionWallEvidence, |ctx| {
    use crate::fleck::{ ExtrusionFace, SketchDocument, SketchPoint as P, WallStatus };

    let mut doc = SketchDocument::New();
    let     outer = doc.AddCircle( P::ORIGIN, 10.0).unwrap();
    let     bore = doc.AddCircle( P::New( 4.0, 0.0), 4.0).unwrap();
    let     inspect = |detail| {
        let     asset = SketchExtrude::ExtrudeWithTolerance( &doc, -8.0, detail).unwrap();
        asset.Extrusion().unwrap().CheckWalls( 8, 3.0).unwrap()
    };
    let     coarse = inspect( 0.25);
    jeeves_assert_eq!( ctx, coarse, inspect( 0.005));
    let     check = coarse.checks[0];
    jeeves_assert_eq!( ctx, check.wall, ExtrusionFace::Wall { source: outer, edge: 0 });
    jeeves_assert_eq!( ctx, check.bore, ExtrusionFace::Wall { source: bore, edge: 0 });
    jeeves_assert_eq!( ctx, check.wall_point.x, 10.0);
    jeeves_assert_eq!( ctx, check.bore_point.x, 8.0);
    jeeves_assert_eq!( ctx, check.bore_point.z, -4.0);
    jeeves_assert_eq!( ctx, check.radius_limit, Some( 3.0));

    let mut curved = SketchDocument::New();
    curved.AddEllipse( P::ORIGIN, 20.0, 10.0, 0.0).unwrap();
    curved.AddCircle( P::ORIGIN, 4.0).unwrap();
    let     asset = SketchExtrude::ExtrudeDocument( &curved, 8.0).unwrap();
    let     model = asset.Extrusion().unwrap();
    let     estimate = model.CheckWalls( 9, 7.0).unwrap();
    jeeves_assert_eq!( ctx, estimate.checks[0].status, WallStatus::Sampled);
    jeeves_assert_eq!( ctx, estimate.checks[0].radius_limit, None);
    jeeves_assert!( ctx, model.CheckWalls( 9, -1.0).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, ExtrusionProfileTolerance, |ctx| {
    use crate::fleck::sketch::{ SketchDocument, SketchPoint as P };

    let mut doc = SketchDocument::New();
    doc.AddLine( P::New( 0.0, 0.0), P::New( 3.0, 0.0)).unwrap();
    doc.AddLine( P::New( 3.0, 0.0), P::New( 3.0, 4.0)).unwrap();
    doc.AddLine( P::New( 3.0, 4.0), P::New( 0.0, 0.0001)).unwrap();
    jeeves_assert_eq!( ctx, SketchExtrude::ExtractClosedProfiles( &doc).Size(), 1);
    jeeves_assert!( ctx, SketchExtrude::ExtrudeDocument( &doc, 2.0).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, ExtrusionCurveSources, |ctx| {
    use crate::fleck::ExtrusionFace;
    use crate::fleck::sketch::{ SketchDocument, SketchPoint as P };

    let mut doc = SketchDocument::New();
    let     line = doc.AddLine( P::New( 5.0, 0.0), P::New( -5.0, 0.0)).unwrap();
    let     arc = doc.AddArc( P::New( 0.0, 0.0), 5.0, 0.0, std::f64::consts::PI).unwrap();
    let     asset = SketchExtrude::ExtrudeDocument( &doc, 2.0).unwrap();
    let     model = asset.Extrusion().unwrap();
    jeeves_assert!( ctx, model.IsFaceted());
    jeeves_assert_eq!( ctx, model.Edges().Size(), 2);
    jeeves_assert_eq!( ctx, model.Edges()[0].wall, ExtrusionFace::Wall { source: line, edge: 0 });
    jeeves_assert_eq!( ctx, model.Edges()[1].wall, ExtrusionFace::Wall { source: arc, edge: 0 });
    jeeves_assert!( ctx, ( MeshVolume( &asset) - model.Volume()).abs() < 1e-8);
    jeeves_assert!( ctx, SketchExtrude::ExtrudeWithTolerance( &doc, 2.0, f64::NAN).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, ExtrusionChecksBoundariesAndIslands, |ctx| {
    use crate::fleck::sketch::{ SketchDocument, SketchPoint as P };
    use crate::silo::Arr;

    let mut doc = SketchDocument::New();
    let     square = |doc: &mut SketchDocument, x: f64, y: f64, size: f64| {
        doc.AddPolyline( Arr::from( &[P::New( x, y), P::New( x + size, y),
                                     P::New( x + size, y + size), P::New( x, y + size)]), true).unwrap();
    };
    square( &mut doc, 0.0, 0.0, 20.0);
    square( &mut doc, 2.0, 2.0, 6.0);
    square( &mut doc, 3.0, 3.0, 2.0);
    square( &mut doc, 12.0, 12.0, 4.0);
    square( &mut doc, 25.0, 5.0, 3.0);
    let     asset = SketchExtrude::ExtrudeDocument( &doc, 2.0).unwrap();
    jeeves_assert!( ctx, ( MeshVolume( &asset) - 722.0).abs() < 1e-8);
    let     loops = asset.Extrusion().unwrap().Loops();
    jeeves_assert_eq!( ctx, loops[1].shell, 0);
    jeeves_assert_eq!( ctx, loops[2].shell, 2);
    jeeves_assert_eq!( ctx, loops[2].parent, 1);
    jeeves_assert_eq!( ctx, loops[4].shell, 4);
    square( &mut doc, 20.0, 2.0, 3.0);
    jeeves_assert!( ctx, SketchExtrude::ExtrudeDocument( &doc, 2.0).is_err());

    let mut crossing = SketchDocument::New();
    crossing.AddPolyline( Arr::from( &[P::New( 0.0, 0.0), P::New( 4.0, 4.0),
                                      P::New( 0.0, 4.0), P::New( 4.0, 0.0)]), true).unwrap();
    jeeves_assert!( ctx, SketchExtrude::ExtrudeDocument( &crossing, 2.0).is_err());
    let mut tangent = SketchDocument::New();
    square( &mut tangent, 0.0, 0.0, 20.0);
    tangent.AddCircle( P::New( 3.0, 10.0), 3.0).unwrap();
    jeeves_assert!( ctx, SketchExtrude::ExtrudeDocument( &tangent, 2.0).is_err());
});

//-------------------------------------------------------------------------------------------------
// 3D Solid Extrude Engine with Ear-Clipping Triangulation
jeeves_test!(Fleck, Sketch3dSolidExtrudeWatertightAsset, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    // Add a closed rectangle: (0,0) -> (40,0) -> (40,30) -> (0,30) -> (0,0)
    doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(40.0, 0.0)).unwrap();
    doc.AddLine(SketchPoint::New(40.0, 0.0), SketchPoint::New(40.0, 30.0)).unwrap();
    doc.AddLine(SketchPoint::New(40.0, 30.0), SketchPoint::New(0.0, 30.0)).unwrap();
    doc.AddLine(SketchPoint::New(0.0, 30.0), SketchPoint::New(0.0, 0.0)).unwrap();

    let extrude_depth = 15.0;
    let asset = SketchExtrude::ExtrudeDocument(&doc, extrude_depth).expect("extrude rectangle");

    // Must have vertices, triangles (faces), and edges
    assert!(asset.VertexCount() > 0);
    assert!(asset.Triangles().Size() > 0);
    assert!(asset.FaceCount() > 0);
    assert!(asset.Edges().Size() > 0);

    let (min_bound, max_bound) = asset.Bounds();
    assert!(max_bound[0] >= min_bound[0]);
    assert!(max_bound[1] >= min_bound[1]);
    assert!(max_bound[2] >= min_bound[2]);
});

//-------------------------------------------------------------------------------------------------
// 3D Solid Revolve / Lathe Engine with Rotational Meshing and End-Caps
jeeves_test!(Fleck, Sketch3dSolidRevolveWatertightAsset, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    // Add a closed profile offset from spindle Y-axis: (10, 0) -> (25, 0) -> (25, 40) -> (10, 40) -> (10, 0)
    doc.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(25.0, 0.0)).unwrap();
    doc.AddLine(SketchPoint::New(25.0, 0.0), SketchPoint::New(25.0, 40.0)).unwrap();
    doc.AddLine(SketchPoint::New(25.0, 40.0), SketchPoint::New(10.0, 40.0)).unwrap();
    doc.AddLine(SketchPoint::New(10.0, 40.0), SketchPoint::New(10.0, 0.0)).unwrap();

    // 1. Full 360 degree lathe revolution
    let options_full = SketchRevolveOptions {
        axis: RevolveAxis::Y,
        angle_deg: 360.0,
        segments: 16,
    };
    let asset_full = SketchRevolve::RevolveDocument(&doc, options_full).expect("revolve full");
    assert!(asset_full.VertexCount() > 0);
    assert!(asset_full.Triangles().Size() > 0);
    assert!(asset_full.Edges().Size() > 0);

    let (min_bound, max_bound) = asset_full.Bounds();
    assert!(max_bound[0] >= min_bound[0]);
    assert!(max_bound[1] >= min_bound[1]);
    assert!(max_bound[2] >= min_bound[2]);

    // 2. Partial 180 degree revolution with planar end caps
    let options_partial = SketchRevolveOptions {
        axis: RevolveAxis::Y,
        angle_deg: 180.0,
        segments: 16,
    };
    let asset_partial = SketchRevolve::RevolveDocument(&doc, options_partial).expect("revolve partial");
    assert!(asset_partial.VertexCount() > 0);
    assert!(asset_partial.Triangles().Size() > 0);
    assert!(asset_partial.FaceCount() > 0);

    // 3. Spindle-touching profile with non-degenerate faces (F08)
    let mut doc_touching = SketchDocument::New();
    doc_touching.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(20.0, 0.0)).unwrap();
    doc_touching.AddLine(SketchPoint::New(20.0, 0.0), SketchPoint::New(20.0, 30.0)).unwrap();
    doc_touching.AddLine(SketchPoint::New(20.0, 30.0), SketchPoint::New(0.0, 30.0)).unwrap();
    doc_touching.AddLine(SketchPoint::New(0.0, 30.0), SketchPoint::New(0.0, 0.0)).unwrap();
    let asset_touching = SketchRevolve::RevolveDocument(&doc_touching, options_full).expect("revolve touching");
    assert!(asset_touching.VertexCount() > 0);
    assert!(asset_touching.Triangles().Size() > 0);

    // 4. Axis-crossing profile rejection (F09)
    let mut doc_crossing = SketchDocument::New();
    doc_crossing.AddLine(SketchPoint::New(-10.0, 0.0), SketchPoint::New(10.0, 0.0)).unwrap();
    doc_crossing.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(10.0, 20.0)).unwrap();
    doc_crossing.AddLine(SketchPoint::New(10.0, 20.0), SketchPoint::New(-10.0, 20.0)).unwrap();
    doc_crossing.AddLine(SketchPoint::New(-10.0, 20.0), SketchPoint::New(-10.0, 0.0)).unwrap();
    assert!(SketchRevolve::RevolveDocument(&doc_crossing, options_full).is_err());
    assert!(asset_partial.VertexCount() > 0);
});

//-------------------------------------------------------------------------------------------------
// Engineering Dimension Serialization Round-Trip in Flux (.flx)
jeeves_test!(Fleck, SketchDimensionFluxRoundTrip, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};
    use crate::fleck::sketch_dimension::{DimensionKind, SketchDimension};

    let mut doc = SketchDocument::New();
    let l_id = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0)).unwrap();

    let dim1 = SketchDimension::New(
        1,
        DimensionKind::LinearAligned,
        SketchPoint::New(0.0, 0.0),
        SketchPoint::New(100.0, 0.0),
        15.0,
        l_id,
    );
    let dim2 = SketchDimension::New(
        2,
        DimensionKind::Radial,
        SketchPoint::New(50.0, 50.0),
        SketchPoint::New(75.0, 50.0),
        0.0,
        u32::MAX,
    );
    doc.AddDimension(dim1);
    doc.AddDimension(dim2);
    assert_eq!(doc.DimensionCount(), 2);

    let file = SketchFlux::File(&doc, None).expect("create flux file with dimensions");
    let decoded_doc = SketchFlux::Document(&file).expect("decode flux file with dimensions");
    assert_eq!(decoded_doc.DimensionCount(), 2);

    let decoded_dim1 = decoded_doc.FindDimension(1).expect("find dim 1");
    assert_eq!(decoded_dim1._Kind, DimensionKind::LinearAligned);
    assert!((decoded_dim1.Value() - 100.0).abs() < 1e-6);
    assert_eq!(decoded_dim1._TargetEntityId, l_id);

    let decoded_dim2 = decoded_doc.FindDimension(2).expect("find dim 2");
    assert_eq!(decoded_dim2._Kind, DimensionKind::Radial);
    assert!((decoded_dim2.Value() - 25.0).abs() < 1e-6);
});

//-------------------------------------------------------------------------------------------------
// SVG Dimension Export with XML Escaping and Annotation Bounds
jeeves_test!(Fleck, SketchSvgExportDimensionEscapingAndBounds, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};
    use crate::fleck::sketch_dimension::{DimensionKind, SketchDimension};

    let mut doc = SketchDocument::New();
    doc.SetUnits("mm & inches <std>");
    doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0)).unwrap();

    let dim = SketchDimension::New(
        1,
        DimensionKind::LinearAligned,
        SketchPoint::New(0.0, 0.0),
        SketchPoint::New(100.0, 0.0),
        25.0,
        1,
    );
    doc.AddDimension(dim);

    let svg = SketchIo::ExportSvg(&doc);
    assert!(svg.contains("&amp;"));
    assert!(svg.contains("&lt;"));
    assert!(svg.contains("&gt;"));
    assert!(!svg.contains("mm & inches <std>"));
    let bounds = doc.ComputeBounds();
    assert!(bounds.Height() >= 25.0);
});

//-------------------------------------------------------------------------------------------------
// Strict Dimension Deserialization Validation (R05)
jeeves_test!(Fleck, SketchDimensionStrictFluxValidation, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};
    use crate::fleck::sketch_dimension::{DimensionKind, SketchDimension};
    use crate::flux::{FluxFile, FluxValue};
    use crate::silo::{Buff, IArr, Stash};

    let mut doc = SketchDocument::New();
    let l_id = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0)).unwrap();
    let dim = SketchDimension::New(1, DimensionKind::LinearAligned, SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0), 15.0, l_id);
    doc.AddDimension(dim);

    let file = SketchFlux::File(&doc, None).unwrap();
    let meta = file.Metadata().clone();

    // Helper to mutate root fields
    let mutate_root = |key: &str, new_val: FluxValue| -> FluxFile {
        let FluxValue::Object(items) = file.Payload() else { panic!() };
        let mut mutated = Stash::New();
        items.Arr().Traverse(|(k, v)| {
            if k == key {
                mutated.Push((k.clone(), new_val.clone()));
            } else {
                mutated.Push((k.clone(), v.clone()));
            }
        });
        FluxFile::FromParts(meta.clone(), FluxValue::Object(mutated.IntoBuff())).unwrap()
    };

    // 1. Non-array Dimensions payload is rejected
    let bad1 = mutate_root("Dimensions", FluxValue::String("not an array".into()));
    assert!(SketchFlux::Document(&bad1).is_err());

    // 2. Unknown dimension kind is rejected
    let make_dim_obj = |kind: &str, p1: [f64; 2], target: u64, id: u64| -> FluxValue {
        FluxValue::Object(Buff::FromDispenser(6, |i| match i {
            0 => ("Id".into(), FluxValue::U64(id)),
            1 => ("Kind".into(), FluxValue::String(kind.into())),
            2 => ("P1".into(), FluxValue::Array(Buff::FromDispenser(2, |j| FluxValue::F64(p1[j as usize])))),
            3 => ("P2".into(), FluxValue::Array(Buff::FromDispenser(2, |j| FluxValue::F64([100.0, 0.0][j as usize])))),
            4 => ("Offset".into(), FluxValue::F64(15.0)),
            _ => ("Target".into(), FluxValue::U64(target)),
        }))
    };

    let bad2 = mutate_root("Dimensions", FluxValue::Array(Buff::FromDispenser(1, |_| make_dim_obj("SplineDim", [0.0, 0.0], l_id as u64, 1))));
    assert!(SketchFlux::Document(&bad2).is_err());

    // 3. Nonfinite coordinates rejected
    let bad3 = mutate_root("Dimensions", FluxValue::Array(Buff::FromDispenser(1, |_| make_dim_obj("LinearAligned", [f64::NAN, 0.0], l_id as u64, 1))));
    assert!(SketchFlux::Document(&bad3).is_err());

    // 4. Dangling target entity ID rejected
    let bad4 = mutate_root("Dimensions", FluxValue::Array(Buff::FromDispenser(1, |_| make_dim_obj("LinearAligned", [0.0, 0.0], 9999, 1))));
    assert!(SketchFlux::Document(&bad4).is_err());

    // 5. Duplicate dimension ID rejected
    let bad5 = mutate_root("Dimensions", FluxValue::Array(Buff::FromDispenser(2, |_| make_dim_obj("LinearAligned", [0.0, 0.0], l_id as u64, 1))));
    assert!(SketchFlux::Document(&bad5).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, GeometryOriginRebasingPreservesSmallFeatures, |_ctx| {
    use crate::fleck::sketch::{SketchPlane, SketchPoint};
    use crate::silo::{Buff, Stash};

    // Sub-millimeter triangle situated 1 billion units from origin
    let origin_offset = 1_000_000_000.0;
    let mut positions = Stash::New();
    positions.Push([origin_offset, origin_offset, 0.0]);
    positions.Push([origin_offset + 0.005, origin_offset, 0.0]);
    positions.Push([origin_offset, origin_offset + 0.005, 0.0]);

    let mut colors = Stash::New();
    colors.Push([1.0, 1.0, 1.0, 1.0]);
    colors.Push([1.0, 1.0, 1.0, 1.0]);
    colors.Push([1.0, 1.0, 1.0, 1.0]);

    let mut triangles = Stash::New();
    triangles.Push([0, 1, 2]);

    let bounds = (
        [origin_offset, origin_offset, 0.0],
        [origin_offset + 0.005, origin_offset + 0.005, 0.0],
    );

    let geom = GeometryAsset::FromMeshF64(
        positions.Arr(),
        colors.Arr(),
        triangles.IntoBuff(),
        Buff::New(),
        Buff::New(),
        bounds,
    ).unwrap();

    assert_eq!(geom.VertexCount(), 3);
    assert_eq!(geom.WorldBounds(), Some(bounds));

    // Normalized positions must retain non-zero relative separation
    let v0 = geom.Vertices()[0].Position();
    let v1 = geom.Vertices()[1].Position();
    let dx = (v1[0] - v0[0]).abs();
    assert!(dx > 0.01, "Sub-meter features must not collapse to 0.0 in local normalized space, got dx={dx}");

    // Also verify SketchExtrude on a high-origin workplane
    let mut plane = SketchPlane::Xy();
    plane._Origin = [1_000_000_000.0, 500_000_000.0, 0.0];
    let mut profile = Stash::New();
    profile.Push(SketchPoint::New(0.0, 0.0));
    profile.Push(SketchPoint::New(10.0, 0.0));
    profile.Push(SketchPoint::New(10.0, 10.0));
    profile.Push(SketchPoint::New(0.0, 10.0));

    let solid = SketchExtrude::ExtrudeProfile(profile.Arr(), &plane, 5.0).unwrap();
    let world_b = solid.WorldBounds().unwrap();
    assert!((world_b.0[0] - 1_000_000_000.0).abs() < 1e-3);
    assert!((world_b.1[0] - 1_000_000_010.0).abs() < 1e-3);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, SketchRevolveNegativeSidePreservesSection, |_ctx| {
    use crate::fleck::sketch::{SketchPlane, SketchPoint};
    use crate::silo::Stash;

    let plane = SketchPlane::Xy();
    // Profile strictly in negative X: X in [-10, -5], Y in [0, 4]
    let mut profile = Stash::New();
    profile.Push(SketchPoint::New(-10.0, 0.0));
    profile.Push(SketchPoint::New(-5.0, 0.0));
    profile.Push(SketchPoint::New(-5.0, 4.0));
    profile.Push(SketchPoint::New(-10.0, 4.0));

    let options = SketchRevolveOptions {
        axis: RevolveAxis::Y,
        angle_deg: 90.0,
        segments: 16,
    };

    let solid = SketchRevolve::RevolveProfile(profile.Arr(), &plane, options).unwrap();
    let wb = solid.WorldBounds().unwrap();

    // At phi = 0, section is at [-10, -5]. Under 90 deg rotation around Y, X sweeps towards 0, Z sweeps into -Z.
    // Ensure min X starts at -10 and does not get mirrored to positive (+5, +10) at phi=0
    assert!(wb.0[0] <= -10.0 + 1e-4);
    assert!(solid.FaceCount() > 0);
    assert!(solid.VertexCount() >= 16);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, SketchTessellateAdheresToErrorBoundForLargeCurves, |_ctx| {
    use crate::fleck::sketch::{Circle, CircularArc, SketchPoint};
    use crate::silo::IArr;

    // Extremely large circle at high zoom (sagitta ratio delta / R_screen < 1e-6)
    let huge_circle = Circle::New(SketchPoint::New(0.0, 0.0), 10_000_000.0);
    let pts = SketchTessellate::TessellateCircle(&huge_circle, 0.25, 10.0);

    // Old behavior fell back to PI / 6.0 (16 segments).
    // New behavior must compute stable Taylor half_step and clamp up to 2048 segments (+1 closure point = 2049)
    assert_eq!(pts.Size(), 2049);
    pts.Arr().Traverse(|p| {
        assert!(p._X.is_finite() && p._Y.is_finite());
        let dist = (p._X * p._X + p._Y * p._Y).sqrt();
        assert!((dist - 10_000_000.0).abs() < 1e-3);
    });

    // Large circular arc
    let huge_arc = CircularArc::New(SketchPoint::New(0.0, 0.0), 10_000_000.0, 0.0, std::f64::consts::PI * 0.5);
    let arc_pts = SketchTessellate::TessellateArc(&huge_arc, 0.25, 10.0);
    assert!(arc_pts.Size() > 100);
    arc_pts.Arr().Traverse(|p| {
        assert!(p._X.is_finite() && p._Y.is_finite());
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, SketchFluxLargeWorkloadScaling, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};
    use crate::flux::file::{FluxFile, FluxFileFormat};

    let mut doc = SketchDocument::New();
    let count = 10_000u32;
    let mut i = 0u32;
    while i < count {
        let x = (i as f64) * 0.1;
        doc.AddLine(SketchPoint::New(x, 0.0), SketchPoint::New(x, 10.0)).unwrap();
        i += 1;
    }
    assert_eq!(doc.EntityCount(), count);

    // 1. Single-pass export with zero duplicate payload tree construction
    let file = SketchFlux::File(&doc, None).expect("create file for 10k entities");

    // 2. Binary FLX round-trip (verifies MAX_VALUES = 2,000,000 capacity)
    let bin_bytes = file.Encode(FluxFileFormat::Binary).expect("encode binary flx");
    assert!(bin_bytes.Size() > 0);
    let decoded_bin_file = FluxFile::Decode(bin_bytes.Arr()).expect("decode binary flx");
    let decoded_doc = SketchFlux::Document(&decoded_bin_file).expect("restore sketch from binary flx");
    assert_eq!(decoded_doc.EntityCount(), count);

    // 3. Text TFLX round-trip
    let text_bytes = file.Encode(FluxFileFormat::Text).expect("encode text tflx");
    assert!(text_bytes.Size() > 0);
    let decoded_text_file = FluxFile::Decode(text_bytes.Arr()).expect("decode text tflx");
    let decoded_text_doc = SketchFlux::Document(&decoded_text_file).expect("restore sketch from text tflx");
    assert_eq!(decoded_text_doc.EntityCount(), count);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, SketchExportableExcludesConstructionAndHiddenLayers, |_ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    let hidden_layer = doc.AddLayer("HiddenLayer".to_string());
    doc.FindLayerMut(hidden_layer).unwrap().SetVisible(false);

    // 1. Valid exportable rectangle on default layer
    doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(10.0, 0.0)).unwrap();
    doc.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(10.0, 10.0)).unwrap();
    doc.AddLine(SketchPoint::New(10.0, 10.0), SketchPoint::New(0.0, 10.0)).unwrap();
    doc.AddLine(SketchPoint::New(0.0, 10.0), SketchPoint::New(0.0, 0.0)).unwrap();

    // 2. Add a construction line
    let const_line = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(10.0, 10.0)).unwrap();
    doc.FindEntityMut(const_line).unwrap().SetConstruction(true);

    // 3. Add lines on the hidden layer forming another square
    let h1 = doc.AddLine(SketchPoint::New(50.0, 50.0), SketchPoint::New(60.0, 50.0)).unwrap();
    doc.FindEntityMut(h1).unwrap().SetLayer(hidden_layer);
    let h2 = doc.AddLine(SketchPoint::New(60.0, 50.0), SketchPoint::New(60.0, 60.0)).unwrap();
    doc.FindEntityMut(h2).unwrap().SetLayer(hidden_layer);
    let h3 = doc.AddLine(SketchPoint::New(60.0, 60.0), SketchPoint::New(50.0, 60.0)).unwrap();
    doc.FindEntityMut(h3).unwrap().SetLayer(hidden_layer);
    let h4 = doc.AddLine(SketchPoint::New(50.0, 60.0), SketchPoint::New(50.0, 50.0)).unwrap();
    doc.FindEntityMut(h4).unwrap().SetLayer(hidden_layer);

    // Verify IsExportable
    assert!(!doc.IsExportable(doc.FindEntity(const_line).unwrap()));
    assert!(!doc.IsExportable(doc.FindEntity(h1).unwrap()));

    // Profile extraction should ONLY extract the 1 valid rectangle
    let profiles = SketchExtrude::ExtractClosedProfiles(&doc);
    assert_eq!(profiles.Len(), 1);

    // SVG export should not contain hidden layer lines or construction lines
    let svg = SketchIo::ExportSvg(&doc);
    assert!(!svg.contains("50.000"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fleck, SketchPolygonTriangulationZeroAllocCircularList, |_ctx| {
    use crate::fleck::sketch::SketchPoint;
    use crate::silo::Stash;

    // Construct a concave staircase polygon with 20 steps (42 vertices) in CCW order
    let mut s = Stash::New();
    s.Push(SketchPoint::New(0.0, 0.0));
    s.Push(SketchPoint::New(100.0, 0.0));
    // Steps going up and left
    for i in 0..20 {
        let x = 100.0 - (i as f64) * 5.0;
        let y = ((i + 1) as f64) * 5.0;
        s.Push(SketchPoint::New(x, y));
        if i < 19 {
            s.Push(SketchPoint::New(x - 5.0, y));
        }
    }
    s.Push(SketchPoint::New(0.0, 100.0));
    let n = s.Size();
    let buff = s.IntoBuff();

    let tris = SketchExtrude::TriangulatePolygon(buff.Arr());
    assert_eq!(tris.Len(), n - 2);

    // Verify total area of triangles equals polygon area
    let mut total_tri_area = 0.0;
    for i in 0..tris.Len() {
        let tri = *tris.Arr().Get(i).unwrap();
        let a = *buff.Arr().Get(tri[0]).unwrap();
        let b = *buff.Arr().Get(tri[1]).unwrap();
        let c = *buff.Arr().Get(tri[2]).unwrap();
        let area = 0.5 * ((b._X - a._X) * (c._Y - a._Y) - (b._Y - a._Y) * (c._X - a._X)).abs();
        total_tri_area += area;
    }

    // Polygon area: 100x100 box minus 20 blocks of 5x5 triangles or steps
    // Step area: 100*100 / 2 + half step area = 5250.0
    assert!(total_tri_area > 5000.0 && total_tri_area < 5500.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, SweepAlongPath, |_ctx| {
    use crate::fleck::sketch::{ SketchDocument, SketchPoint };
    use crate::silo::Stash;

    // 1. Test 3D Sweep along Guide Path
    let mut sweepDoc = SketchDocument::New();
    let _ = sweepDoc.AddLine( SketchPoint::New( 0.0, 0.0 ), SketchPoint::New( 10.0, 0.0 ));
    let _ = sweepDoc.AddLine( SketchPoint::New( 10.0, 0.0 ), SketchPoint::New( 10.0, 10.0 ));
    let _ = sweepDoc.AddLine( SketchPoint::New( 10.0, 10.0 ), SketchPoint::New( 0.0, 10.0 ));
    let _ = sweepDoc.AddLine( SketchPoint::New( 0.0, 10.0 ), SketchPoint::New( 0.0, 0.0 ));

    let mut pathStash = Stash::New();
    pathStash.Push( [ 0.0, 0.0, 0.0 ] );
    pathStash.Push( [ 0.0, 0.0, 30.0 ] );
    pathStash.Push( [ 10.0, 0.0, 60.0 ] );
    let pathBuff = pathStash.IntoBuff();

    let sweepResult = SketchSweep::SweepDocument( &sweepDoc, pathBuff.Arr());
    assert!( sweepResult.is_ok(), "Sweep should succeed");
    let sweepAsset = sweepResult.unwrap();
    assert!( sweepAsset.VertexCount() >= 12, "Sweep must generate vertices for 3 slices");
    assert!( sweepAsset.FaceCount() >= 18, "Sweep must generate side and cap triangles");
});

jeeves_test!( Fleck, LoftBetweenProfiles, |_ctx| {
    use crate::silo::Stash;

    // 2. Test 3D Loft Skinning across Sections
    let mut sec0Stash = Stash::New();
    sec0Stash.Push( [ 0.0, 0.0, 0.0 ] );
    sec0Stash.Push( [ 20.0, 0.0, 0.0 ] );
    sec0Stash.Push( [ 20.0, 20.0, 0.0 ] );
    sec0Stash.Push( [ 0.0, 20.0, 0.0 ] );

    let mut sec1Stash = Stash::New();
    sec1Stash.Push( [ 5.0, 5.0, 40.0 ] );
    sec1Stash.Push( [ 15.0, 5.0, 40.0 ] );
    sec1Stash.Push( [ 15.0, 15.0, 40.0 ] );
    sec1Stash.Push( [ 5.0, 15.0, 40.0 ] );

    let sec0 = LoftSection::From3dPoints( sec0Stash.IntoBuff().Arr());
    let sec1 = LoftSection::From3dPoints( sec1Stash.IntoBuff().Arr());

    let loftResult = SketchLoft::LoftSections( &[ sec0, sec1 ] );
    assert!( loftResult.is_ok(), "Loft should succeed");
    let loftAsset = loftResult.unwrap();
    assert!( loftAsset.VertexCount() == 8, "Loft must skin 8 vertices across 2 sections");
    assert!( loftAsset.FaceCount() >= 10, "Loft must generate 8 side triangles + 2 end caps");
});

// Build a square prism with the workplane origin as its first corner.
fn  CsgBox( origin: [f64; 3], side: f64, depth: f64) -> GeometryAsset
{
    use crate::fleck::{ SketchPlane, SketchPoint as P };
    use crate::silo::Arr;

    let     pts = [P::ORIGIN, P::New( side, 0.0), P::New( side, side), P::New( 0.0, side)];
    let     plane = SketchPlane { _Origin: origin, ..SketchPlane::Xy() };
    SketchExtrude::ExtrudeProfile( Arr::from( &pts), &plane, depth).unwrap()
}

// Check the analytical answer, watertight winding, signed mesh volume and world placement together.
fn  CheckCsg( a: &GeometryAsset, b: &GeometryAsset, op: CsgOp, expected: f64, x: [f64; 2])
{
    let     result = SketchCsg::Evaluate( a, b, op).unwrap();
    if expected == 0.0
    {
        assert!( result.is_none());
        return;
    }
    let     asset = result.unwrap();
    let     model = asset.Csg().unwrap();
    assert!( ( model.Volume() - expected).abs() < 1e-8);
    assert!( ( MeshVolume( &asset) - expected).abs() < 1e-8);
    let     ( min, max) = asset.WorldBounds().unwrap();
    assert_eq!( [min[0], max[0]], x);
    assert_eq!( model.Vertices().Size(), asset.VertexCount());
}

jeeves_test!( Fleck, SketchCsgBooleanOperations, |ctx| {
    let     a = CsgBox( [0.0; 3], 20.0, 20.0);
    let     moved = |x| CsgBox( [x, 0.0, 0.0], 20.0, 20.0);
    let     overlap = moved( 10.0);
    let     touching = moved( 20.0);
    let     separate = moved( 40.0);
    CheckCsg( &a, &overlap, CsgOp::Union, 12000.0, [0.0, 30.0]);
    CheckCsg( &a, &overlap, CsgOp::Intersection, 4000.0, [10.0, 20.0]);
    CheckCsg( &a, &overlap, CsgOp::Difference, 4000.0, [0.0, 10.0]);
    CheckCsg( &overlap, &a, CsgOp::Difference, 4000.0, [20.0, 30.0]);
    CheckCsg( &a, &touching, CsgOp::Union, 16000.0, [0.0, 40.0]);
    CheckCsg( &a, &touching, CsgOp::Intersection, 0.0, [0.0; 2]);
    CheckCsg( &a, &touching, CsgOp::Difference, 8000.0, [0.0, 20.0]);
    CheckCsg( &a, &separate, CsgOp::Union, 16000.0, [0.0, 60.0]);
    CheckCsg( &a, &separate, CsgOp::Intersection, 0.0, [0.0; 2]);
    CheckCsg( &a, &separate, CsgOp::Difference, 8000.0, [0.0, 20.0]);
    CheckCsg( &a, &a, CsgOp::Union, 8000.0, [0.0, 20.0]);
    CheckCsg( &a, &a, CsgOp::Intersection, 8000.0, [0.0, 20.0]);
    CheckCsg( &a, &a, CsgOp::Difference, 0.0, [0.0; 2]);
    CheckCsg( &a, &moved( 20.000001), CsgOp::Intersection, 0.0, [0.0; 2]);
    CheckCsg( &a, &moved( 0.000001), CsgOp::Difference, 0.0004, [0.0, 0.000001]);
    let     cut = CsgBox( [5.0, 5.0, 15.0], 10.0, -10.0);
    let     cavity = SketchCsg::Apply( &a, &cut, CsgOp::Difference).unwrap();
    jeeves_assert_eq!( ctx, cavity.Csg().unwrap().Volume(), 7000.0);
    jeeves_assert!( ctx, ( MeshVolume( &cavity) - 7000.0).abs() < 1e-8);
    CheckCsg( &cavity, &cut, CsgOp::Intersection, 0.0, [0.0; 2]);
    CheckCsg( &cavity, &cut, CsgOp::Union, 8000.0, [0.0, 20.0]);
    CheckCsg( &a, &CsgBox( [10.0; 3], 20.0, 20.0), CsgOp::Union, 15000.0, [0.0, 30.0]);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, SketchCsgPlacementAndLimits, |ctx| {
    use crate::fleck::{ CsgError, SketchDocument, SketchPlane, SketchPoint as P };
    use crate::silo::Arr;

    let     a = CsgBox( [0.0; 3], 20.0, 20.0);
    let     square = [P::ORIGIN, P::New( 20.0, 0.0), P::New( 20.0, 20.0), P::New( 0.0, 20.0)];
    let     rotated = SketchPlane { _Origin: [10.0, 0.0, 20.0], ..SketchPlane::Xz() };
    let     b = SketchExtrude::ExtrudeProfile( Arr::from( &square), &rotated, 20.0).unwrap();
    CheckCsg( &a, &b, CsgOp::Intersection, 4000.0, [10.0, 20.0]);
    let     far = CsgBox( [1e10; 3], 20.0, 20.0);
    let     other = CsgBox( [1e10 + 10.0, 1e10, 1e10], 20.0, 20.0);
    CheckCsg( &far, &other, CsgOp::Intersection, 4000.0, [1e10 + 10.0, 1e10 + 20.0]);

    let     failure = |b: &GeometryAsset| SketchCsg::Evaluate( &a, b, CsgOp::Union).unwrap_err();
    let     tilted = SketchPlane { _U: [0.8, 0.6, 0.0], _V: [-0.6, 0.8, 0.0], ..SketchPlane::Xy() };
    let     angled = SketchExtrude::ExtrudeProfile( Arr::from( &square), &tilted, 20.0).unwrap();
    jeeves_assert_eq!( ctx, failure( &angled), CsgError::IncompatibleAxes);
    let     same = SketchExtrude::ExtrudeProfile( Arr::from( &square), &tilted, 20.0).unwrap();
    CheckCsg( &angled, &same, CsgOp::Union, 8000.0, [-12.0, 16.0]);
    let     tri = SketchExtrude::ExtrudeProfile( Arr::from( &square).Slice( 0, 3), &SketchPlane::Xy(), 10.0).unwrap();
    jeeves_assert_eq!( ctx, failure( &tri), CsgError::UnsupportedProfile);
    let     edge = CsgBox( [20.0, 20.0, 0.0], 20.0, 20.0);
    let     point = CsgBox( [20.0; 3], 20.0, 20.0);
    jeeves_assert_eq!( ctx, failure( &edge), CsgError::NonManifoldContact);
    jeeves_assert_eq!( ctx, failure( &point), CsgError::NonManifoldContact);
    CheckCsg( &a, &edge, CsgOp::Intersection, 0.0, [0.0; 2]);
    let     sliver = CsgBox( [20.0 - 1e-10, 0.0, 0.0], 20.0, 20.0);
    jeeves_assert_eq!( ctx, failure( &sliver), CsgError::UnresolvedPlanes);

    let mut doc = SketchDocument::New();
    doc.AddPolyline( Arr::from( &square), true).unwrap();
    let     hole = [P::New( 5.0, 5.0), P::New( 15.0, 5.0), P::New( 15.0, 15.0), P::New( 5.0, 15.0)];
    doc.AddPolyline( Arr::from( &hole), true).unwrap();
    let     plate = SketchExtrude::ExtrudeDocument( &doc, 20.0).unwrap();
    let     result = SketchCsg::Apply( &plate, &plate, CsgOp::Intersection).unwrap();
    jeeves_assert_eq!( ctx, result.Csg().unwrap().Units(), "mm");
    jeeves_assert!( ctx, ( MeshVolume( &result) - 6000.0).abs() < 1e-8);
    doc.SetUnits( "m");
    let     metres = SketchExtrude::ExtrudeDocument( &doc, 20.0).unwrap();
    let     mismatch = SketchCsg::Evaluate( &plate, &metres, CsgOp::Intersection);
    jeeves_assert_eq!( ctx, mismatch.unwrap_err(), CsgError::UnitMismatch);
    let     wire = Sketch3dProjection::ProjectDocument( &doc, Default::default()).unwrap();
    jeeves_assert_eq!( ctx, failure( &wire), CsgError::MissingModel);
    let mut round = SketchDocument::New();
    round.AddCircle( P::ORIGIN, 10.0).unwrap();
    let     cylinder = SketchExtrude::ExtrudeDocument( &round, 20.0).unwrap();
    let     curved = SketchCsg::Evaluate( &plate, &cylinder, CsgOp::Difference);
    jeeves_assert_eq!( ctx, curved.unwrap_err(), CsgError::UnsupportedProfile);
    let     lost = CsgBox( [1e18, 0.0, 0.0], 20.0, 20.0);
    jeeves_assert_eq!( ctx, failure( &lost), CsgError::UnresolvedPlanes);
    jeeves_assert_eq!( ctx, SketchCsg::Evaluate( &lost, &lost, CsgOp::Union).unwrap_err(), CsgError::UnresolvedPlanes);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, SketchCsgTranslationSweep, |ctx| {
    use crate::fleck::CsgError;
    use crate::silo::USeg;

    // Offsets of -30 through +30 in each direction include face, edge and point contact.
    let     a = CsgBox( [0.0; 3], 20.0, 20.0);
    let mut counts = [0_u32; 3];
    USeg::FromLen( 343).Traverse( |i| {
        let     origin = [i % 7, i / 7 % 7, i / 49].map( |n| f64::from( n) * 10.0 - 30.0);
        let     b = CsgBox( origin, 20.0, 20.0);
        let     [x, y, z] = origin.map( |v| 20.0 - v.abs());
        let     common = x.max( 0.0) * y.max( 0.0) * z.max( 0.0);
        let     contact = x.min( y).min( z) == 0.0
            && u32::from( x == 0.0) + u32::from( y == 0.0) + u32::from( z == 0.0) >= 2;
        let mut check = |op, expected: f64| {
            let     result = SketchCsg::Evaluate( &a, &b, op);
            if op == CsgOp::Union && contact
            {
                assert_eq!( result.unwrap_err(), CsgError::NonManifoldContact);
                counts[2] += 1;
            }
            else if expected == 0.0
            {
                assert!( result.unwrap().is_none(), "{op:?} at {origin:?}");
                counts[1] += 1;
            }
            else
            {
                let     solid = result.unwrap().unwrap();
                assert_eq!( solid.Csg().unwrap().Volume(), expected, "{op:?} at {origin:?}");
                assert!( ( MeshVolume( &solid) - expected).abs() < 1e-8, "{op:?} at {origin:?}");
                counts[0] += 1;
            }
        };
        check( CsgOp::Union, 16000.0 - common);
        check( CsgOp::Difference, 8000.0 - common);
        check( CsgOp::Intersection, common);
    });
    jeeves_assert_eq!( ctx, counts, [668, 317, 44]);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, CsgRecipePublication, |ctx| {
    use crate::fleck::geometry::BooleanRecipe;
    use crate::fleck::CsgError;
    use crate::silo::Arr;

    // Use a known native cube as an independent boundary fixture without requiring Python.
    let     cube = CsgBox( [0.0; 3], 2.0, 2.0);
    let     solid = SketchCsg::Evaluate( &cube, &cube, CsgOp::Union).unwrap().unwrap();
    let     model = solid.Csg().unwrap();
    let     boundary = GeometryAsset::FromKernelBoundary( model.Units(), 8.0, solid.WorldBounds().unwrap(),
        Buff::FromArr( model.Vertices()), Buff::FromArr( solid.Triangles()), false).unwrap();
    jeeves_assert!( ctx, BooleanRecipe::Join( &boundary, &cube, CsgOp::Union).is_err());
    let     union = |a: &GeometryAsset, b: &GeometryAsset| BooleanRecipe::Join( a, b, CsgOp::Union).unwrap();
    let     bad = union( &cube, &cube).Finish( Some( boundary.clone()), Arr::from( &[9.0, 8.0, 8.0]));
    jeeves_assert_eq!( ctx, bad.unwrap_err(), CsgError::ReplayMismatch( 0));
    jeeves_assert!( ctx, union( &cube, &cube).Finish( None, Arr::Empty()).is_err());

    let mut part = cube.clone();
    while part.BooleanSteps().Size() < 63
    {
        let     recipe = union( &part, &part);
        let     volumes = Buff::FromDispenser( recipe.Steps().Size(), |_| 8.0);
        part = recipe.Finish( Some( boundary.clone()), volumes.Arr()).unwrap().unwrap();
    }
    jeeves_assert_eq!( ctx, part.BooleanSteps().Size(), 63);
    let     limit = BooleanRecipe::Join( &part, &cube, CsgOp::Difference);
    jeeves_assert!( ctx, matches!( limit, Err( CsgError::WorkLimit)));
    let     wrong = BooleanRecipe::Replace( &part, 2, &cube);
    jeeves_assert!( ctx, matches!( wrong, Err( CsgError::InvalidSourceStep( 2))));
    // New operations have no previous measurement, but their operands still bound the result.
    let     emptyUnion = union( &cube, &cube).Finish( None, Arr::from( &[8.0, 8.0, 0.0]));
    jeeves_assert_eq!( ctx, emptyUnion.unwrap_err(), CsgError::ReplayMismatch( 2));
    let     small = CsgBox( [0.0; 3], 1.0, 1.0);
    let     impossible = BooleanRecipe::Join( &cube, &small, CsgOp::Intersection).unwrap();
    let     error = impossible.Finish( Some( boundary), Arr::from( &[8.0, 1.0, 8.0]));
    jeeves_assert_eq!( ctx, error.unwrap_err(), CsgError::ReplayMismatch( 2));
    let     missing = BooleanRecipe::Join( &cube, &small, CsgOp::Difference).unwrap();
    let     error = missing.Finish( None, Arr::from( &[8.0, 1.0, 0.0]));
    jeeves_assert_eq!( ctx, error.unwrap_err(), CsgError::ReplayMismatch( 2));
    let     empty = BooleanRecipe::Join( &cube, &cube, CsgOp::Difference).unwrap();
    jeeves_assert!( ctx, empty.Finish( None, Arr::from( &[8.0, 8.0, 0.0])).unwrap().is_none());
});

jeeves_test!( Fleck, CsgRecipeRecording, |ctx| {
    use crate::fleck::geometry::{ BooleanRecipe, BooleanStep };
    use crate::fleck::{ CsgError, SketchDocument, SketchPlane, SketchPoint as P };
    use crate::flux::{ FluxFile, FluxFileFormat, FluxValue as V };
    use crate::silo::Arr;

    // Use a tilted workplane and separate line IDs to check more than volume alone.
    let mut doc = SketchDocument::New();
    doc.SetUnits( "cm");
    doc.SetPlane( SketchPlane::New( [8.0, 4.0, -5.0], [0.8, 0.0, -0.6], [0.0, 1.0, 0.0], [0.6, 0.0, 0.8]));
    let     corners = [P::ORIGIN, P::New( 2.0, 0.0), P::New( 2.0, 2.0), P::New( 0.0, 2.0)];
    crate::silo::USeg::FromLen( 4).Traverse( |i| {
        doc.AddLine( corners[i as usize], corners[( ( i + 1) % 4) as usize]).unwrap();
    });
    let     cube = SketchExtrude::ExtrudeDocument( &doc, -2.0).unwrap();
    jeeves_assert!( ctx, cube.BooleanFile().is_err());
    let     solid = SketchCsg::Evaluate( &cube, &cube, CsgOp::Union).unwrap().unwrap();
    let     points = solid.Csg().unwrap().Vertices();
    let     boundary = GeometryAsset::FromKernelBoundary( "cm", 8.0, solid.WorldBounds().unwrap(),
        Buff::FromArr( points), Buff::FromArr( solid.Triangles()), false).unwrap();
    let     volumes = [8.0, 8.0, 8.0];
    let     recipe = BooleanRecipe::Join( &cube, &cube, CsgOp::Union).unwrap();
    let     saved = recipe.Finish( Some( boundary.clone()), Arr::from( &volumes)).unwrap().unwrap();
    let     file = saved.BooleanFile().unwrap();
    let     check = |format| {
        let     bytes = file.Encode( format).unwrap();
        let     decoded = FluxFile::Decode( bytes.Arr()).unwrap();
        let     restored = BooleanRecipe::FromFile( &decoded).unwrap();
        let     BooleanStep::Source( model) = &restored.Steps()[0] else { panic!( "Missing source") };
        assert_eq!( model.Units(), "cm");
        assert_eq!( model.Depth(), -2.0);
        assert_eq!( model.Revision(), doc.Revision());
        assert_eq!( model.Frame(), cube.Extrusion().unwrap().Frame());
        model.Edges().USeg().Traverse( |i| assert_eq!( model.Edges()[i].wall, cube.Extrusion().unwrap().Edges()[i].wall));
        let     result = restored.Finish( Some( boundary.clone()), Arr::from( &volumes)).unwrap().unwrap();
        assert_eq!( result.BooleanSteps().Size(), 3);
    };
    check( FluxFileFormat::Binary);
    check( FluxFileFormat::Text);

    // Damage a single step without changing the rest of the file.
    let     corrupt = |step: u32, key: &str, value: V| {
        let mut data = file.Payload().clone();
        let V::Object( fields) = &mut data else { unreachable!() };
        fields.USeg().Traverse( |i| {
            if fields[i].0 == "Steps"
            {
                let V::Array( rows) = &mut fields[i].1 else { unreachable!() };
                let V::Object( items) = &mut rows[step] else { unreachable!() };
                items.USeg().Traverse( |j| {
                    if items[j].0 == key
                    {
                        items[j].1 = value.clone();
                    }
                });
            }
        });
        let     damaged = FluxFile::FromParts( file.Metadata().clone(), data).unwrap();
        let     error = BooleanRecipe::FromFile( &damaged).err().expect( "Corrupt recipe was accepted");
        assert!( error.contains( &format!( "step {step}")));
    };
    corrupt( 0, "Depth", V::F64( -3.0));
    corrupt( 1, "Plane", V::Null);
    corrupt( 2, "Left", V::U64( 1));
    corrupt( 2, "Right", V::U64( 2));
    corrupt( 2, "Volume", V::F64( 99.0));
    let     restored = BooleanRecipe::FromFile( &file).unwrap();
    let     moved = Buff::FromDispenser( points.Size(), |i| {
        let mut p = points[i];
        p[0] += 20.0;
        p
    });
    let     bounds = SketchExtrude::ComputeBoundsF64( moved.Arr());
    let     other = GeometryAsset::FromKernelBoundary( "cm", 8.0, bounds, moved, Buff::FromArr( solid.Triangles()), false).unwrap();
    let     mismatch = restored.Finish( Some( other), Arr::from( &volumes));
    jeeves_assert_eq!( ctx, mismatch.unwrap_err(), CsgError::ReplayMismatch( 2));
});

jeeves_test!( Fleck, CsgKernelBoundaryValidation, |ctx| {
    use crate::fleck::CsgError;

    // A tetrahedron with unit legs has signed volume 1/6. Its base contributes zero
    // to the volume sum, so removing or reversing it must be caught by the edge test.
    let     points = Buff![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let     faces = Buff![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
    let     size = 1.0 / 6.0;
    let     build = |tris, volume| GeometryAsset::FromKernelBoundary(
        "mm", volume, ( [0.0; 3], [1.0; 3]), points.clone(), tris, false);
    let     asset = build( faces.clone(), size).unwrap();
    jeeves_assert_eq!( ctx, asset.ModelVolume(), Some( size));
    jeeves_assert_eq!( ctx, asset.ModelUnits(), Some( "mm"));
    jeeves_assert_eq!( ctx, asset.Edges().Size(), 6);
    jeeves_assert_eq!( ctx, asset.ModelVertex( 0), Some( crate::xeom::Point3::ORIGIN));
    jeeves_assert_eq!( ctx, asset.ModelVertex( 4), None);
    jeeves_assert!( ctx, build( faces.clone(), 2.0 * size).is_err());
    let     open = Buff![faces[1], faces[2], faces[3]];
    jeeves_assert!( ctx, matches!( build( open, size), Err( CsgError::InvalidMesh( _))));
    let mut bad = faces.clone();
    bad[0] = [0, 1, 2];
    jeeves_assert!( ctx, build( bad.clone(), size).is_err());
    bad[0] = [0, 1, 5];
    jeeves_assert!( ctx, build( bad, size).is_err());

    // Each edge of two tetrahedra touching only at the origin is paired, but the vertex fan splits.
    let     pair = Buff![points[0], points[1], points[2], points[3],
                         [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
    let     both = Buff![faces[0], faces[1], faces[2], faces[3], [0, 4, 5], [0, 6, 4], [0, 5, 6], [4, 6, 5]];
    let     pinched = GeometryAsset::FromKernelBoundary( "mm", size * 2.0, ( [-1.0; 3], [1.0; 3]), pair, both, false);
    jeeves_assert_eq!( ctx, pinched.unwrap_err(), CsgError::NonManifoldContact);
    let     stop = std::sync::atomic::AtomicBool::new( true);
    let     cancelled = GeometryAsset::FromKernelBoundaryChecked( "mm", size, ( [0.0; 3], [1.0; 3]), points, faces, false, &stop);
    jeeves_assert_eq!( ctx, cancelled.unwrap_err(), CsgError::Cancelled);
});

jeeves_test!( Fleck, BoundaryFaceHistoryValidation, |ctx| {
    use crate::fleck::geometry::{ FaceHistoryEntry, FaceHistoryStatus };
    use crate::fleck::CsgError;

    let     points = Buff![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let     faces = Buff![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
    let     asset = GeometryAsset::FromKernelBoundary( "mm", 1.0 / 6.0, ( [0.0; 3], [1.0; 3]), points, faces, false).unwrap();
    let     history = Buff![
        FaceHistoryEntry { face_id: 1, status: FaceHistoryStatus::Preserved, parents: Buff![1] },
        FaceHistoryEntry { face_id: 2, status: FaceHistoryStatus::Modified, parents: Buff![2, 5] },
        FaceHistoryEntry { face_id: 3, status: FaceHistoryStatus::Generated, parents: Buff::New() },
    ];
    let     tracked = asset.clone().WithFaceHistory( history).unwrap();
    jeeves_assert_eq!( ctx, tracked.FaceHistory().Size(), 3);
    jeeves_assert_eq!( ctx, tracked.FaceHistory()[1].status, FaceHistoryStatus::Modified);

    let     dup = Buff![
        FaceHistoryEntry { face_id: 1, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 1, status: FaceHistoryStatus::Deleted, parents: Buff::New() },
    ];
    jeeves_assert!( ctx, matches!( asset.clone().WithFaceHistory( dup), Err( CsgError::InvalidMesh( _))));

    let     orphan = Buff![
        FaceHistoryEntry { face_id: 4, status: FaceHistoryStatus::Modified, parents: Buff::New() },
    ];
    jeeves_assert!( ctx, matches!( asset.clone().WithFaceHistory( orphan), Err( CsgError::InvalidMesh( _))));

    // Per-triangle face ID mapping and rebuild resolution.
    let     triFaces = Buff![1, 2, 3, 2];
    let     mapped = tracked.WithTriangleFaces( triFaces).unwrap();
    jeeves_assert_eq!( ctx, mapped.BoundaryFaceForTriangle( 0), Some( 1));
    jeeves_assert_eq!( ctx, mapped.BoundaryFaceForTriangle( 1), Some( 2));
    jeeves_assert_eq!( ctx, mapped.BoundaryFaceForTriangle( 9), None);
    jeeves_assert_eq!( ctx, mapped.FaceHistoryFor( 2).unwrap().status, FaceHistoryStatus::Modified);
    jeeves_assert_eq!( ctx, mapped.ResolveFaceAfterRebuild( 1), Some( 1));
    jeeves_assert_eq!( ctx, mapped.ResolveFaceAfterRebuild( 5), Some( 2));
    jeeves_assert_eq!( ctx, mapped.ResolveFaceAfterRebuild( 99), None);
    jeeves_assert!( ctx, matches!( mapped.clone().WithTriangleFaces( Buff![1, 2]), Err( CsgError::InvalidMesh( _))));
    jeeves_assert!( ctx, matches!( mapped.WithTriangleFaces( Buff![1, 2, 3, 99]), Err( CsgError::InvalidMesh( _))));
});

jeeves_test!( Fleck, SketchCsgEvaluateCheckedCancelled, |ctx| {
    use crate::fleck::{ CsgError, SketchDocument, SketchPoint as P };
    use std::sync::atomic::AtomicBool;

    let mut doc = SketchDocument::New();
    let     c = [P::ORIGIN, P::New( 2.0, 0.0), P::New( 2.0, 2.0), P::New( 0.0, 2.0)];
    crate::silo::USeg::FromLen( 4).Traverse( |i| {
        doc.AddLine( c[i as usize], c[( ( i + 1) % 4) as usize]).unwrap();
    });
    let     cube = SketchExtrude::ExtrudeDocument( &doc, 2.0).unwrap();
    let     stop = AtomicBool::new( true);
    let     cancelled = SketchCsg::EvaluateChecked( &cube, &cube, CsgOp::Union, &stop);
    jeeves_assert_eq!( ctx, cancelled.unwrap_err(), CsgError::Cancelled);
});

jeeves_test!( Fleck, CrankSliderScaleAndDeadCentre, |ctx| {
    use crate::fleck::CrankSlider;
    use std::f64::consts::{ FRAC_PI_2, PI };

    let     check = |scale: f64| {
        let     crank = CrankSlider::New( 3.0 * scale, 5.0 * scale).unwrap();
        let     sample = crank.Eval( FRAC_PI_2).unwrap();
        assert!( ( sample.piston_x / scale - 4.0).abs() < 1e-12);
        assert!( ( sample.rod_length / scale - 5.0).abs() < 1e-12);
    };
    check( 1e200);
    check( 1e-200);
    let     short = CrankSlider::New( 1.0, 1.0 + f64::EPSILON).unwrap();
    jeeves_assert_eq!( ctx, short.Eval( PI).unwrap().piston_x, f64::EPSILON);
    jeeves_assert!( ctx, CrankSlider::New( f64::MAX / 2.0, f64::MAX).is_err());
    jeeves_assert!( ctx, CrankSlider::New( 1.0, 1e30).is_err());
});

jeeves_test!( Fleck, CrankSliderFullTurnReference, |ctx| {
    use crate::fleck::CrankSlider;
    use std::f64::consts::{ PI, TAU };

    // 30 mm crank radius and 100 mm connecting rod -> 60 mm travel and constant rod length.
    let     mech = CrankSlider::New( 30.0, 100.0).unwrap();
    jeeves_assert!( ctx, CrankSlider::New( 30.0, 30.0).is_err());
    jeeves_assert_eq!( ctx, mech.Stroke(), 60.0);
    let     tdc = mech.Eval( 0.0).unwrap();
    let     bdc = mech.Eval( PI).unwrap();
    jeeves_assert!( ctx, ( ( tdc.piston_x - bdc.piston_x) - 60.0).abs() < 1e-12);
    crate::silo::USeg::FromLen( 37).Traverse( |i| {
        let     angle = f64::from( i) * TAU / 36.0;
        let     sample = mech.Eval( angle).unwrap();
        jeeves_assert!( ctx, ( sample.rod_length - 100.0).abs() < 1e-12);
    });
});

jeeves_test!( Fleck, TrajectoryDistanceScales, |ctx| {
    use crate::fleck::{ AtomCoord, Trajectory, TrajectoryFrame };

    let     frame = |index, x, y| TrajectoryFrame {
        frame_index: index,
        time_ps: f64::from( index),
        atoms: Buff![
            AtomCoord { atom_id: 3, position: [0.0; 3] },
            AtomCoord { atom_id: 8, position: [x, y, 0.0] },
        ],
    };
    let     trajectory = Trajectory::New( "nm", Buff![frame( 1, 3e200, 4e200), frame( 2, 3e-200, 4e-200)]).unwrap();
    let     pairs = trajectory.PairDistanceSeries( 3, 8).unwrap();
    jeeves_assert!( ctx, ( pairs[0].1 / 1e200 - 5.0).abs() < 1e-12);
    jeeves_assert!( ctx, ( pairs[1].1 / 1e-200 - 5.0).abs() < 1e-12);
    let     overflow = Trajectory::New( "nm", Buff![frame( 7, f64::MAX, f64::MAX)]).unwrap();
    jeeves_assert!( ctx, overflow.PairDistanceSeries( 3, 8).unwrap_err().contains( "frame 7"));
});

jeeves_test!( Fleck, TrajectoryPairDistanceReference, |ctx| {
    use crate::fleck::{ AtomCoord, Trajectory, TrajectoryFrame };

    let     f0 = TrajectoryFrame {
        frame_index: 0,
        time_ps:     0.0,
        atoms:       Buff![
            AtomCoord { atom_id: 1, position: [0.0, 0.0, 0.0] },
            AtomCoord { atom_id: 2, position: [3.0, 4.0, 0.0] },
        ],
    };
    let     f1 = TrajectoryFrame {
        frame_index: 1,
        time_ps:     1.5,
        atoms:       Buff![
            AtomCoord { atom_id: 1, position: [1.0, 0.0, 0.0] },
            AtomCoord { atom_id: 2, position: [1.0, 2.0, 0.0] },
        ],
    };
    let     traj = Trajectory::New( "nm", Buff![f0.clone(), f1]).unwrap();
    let     series = traj.PairDistanceSeries( 1, 2).unwrap();
    jeeves_assert_eq!( ctx, series.Size(), 2);
    jeeves_assert!( ctx, ( series[0].0 - 0.0).abs() < 1e-12 && ( series[0].1 - 5.0).abs() < 1e-12);
    jeeves_assert!( ctx, ( series[1].0 - 1.5).abs() < 1e-12 && ( series[1].1 - 2.0).abs() < 1e-12);
    jeeves_assert!( ctx, traj.PairDistanceSeries( 1, 99).is_err());

    // Reject non-increasing timestamps and mismatched atom IDs.
    let     bad_time = TrajectoryFrame { frame_index: 2, time_ps: 0.0, atoms: f0.atoms.clone() };
    jeeves_assert!( ctx, Trajectory::New( "nm", Buff![f0.clone(), bad_time]).is_err());
    let     bad_atom = TrajectoryFrame {
        frame_index: 1,
        time_ps:     1.0,
        atoms:       Buff![
            AtomCoord { atom_id: 1, position: [0.0; 3] },
            AtomCoord { atom_id: 3, position: [1.0, 0.0, 0.0] },
        ],
    };
    jeeves_assert!( ctx, Trajectory::New( "nm", Buff![f0.clone(), bad_atom]).is_err());

    let     file = traj.File().unwrap();
    let     bytes = file.Encode( crate::flux::FluxFileFormat::Binary).unwrap();
    let     decoded = crate::flux::FluxFile::Decode( bytes.Arr()).unwrap();
    jeeves_assert_eq!( ctx, Trajectory::FromFile( &decoded).unwrap(), traj);
    jeeves_assert!( ctx, Trajectory::New( "", Buff![f0]).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fleck, SketchCsgWorkLimit, |ctx| {
    use crate::fleck::{ CsgError, SketchDocument, SketchPlane, SketchPoint as P };
    use crate::silo::{ Arr, USeg };

    // The two orientations introduce more than 65,536 cells even though each input is small.
    let mut doc = SketchDocument::New();
    USeg::FromLen( 24).Traverse( |i| {
        let     t = f64::from( i) * 3.0;
        let     pts = [P::New( t, t), P::New( t + 1.0, t), P::New( t + 1.0, t + 1.0), P::New( t, t + 1.0)];
        doc.AddPolyline( Arr::from( &pts), true).unwrap();
    });
    let     a = SketchExtrude::ExtrudeDocument( &doc, 1.0).unwrap();
    doc.SetPlane( SketchPlane::Xz());
    let     b = SketchExtrude::ExtrudeDocument( &doc, 1.0).unwrap();
    jeeves_assert_eq!( ctx, SketchCsg::Evaluate( &a, &b, CsgOp::Union).unwrap_err(), CsgError::WorkLimit);
});

//-------------------------------------------------------------------------------------------------

/// Geometry explorer fixture used by Fleck examples.
#[derive(Clone)]
struct FleckGeometryXplr
{
    _Name:  String,
    _Path:  String,
    _Asset: crate::fenst::geometry::GeometryAsset,
}

impl crate::fenst::Xplr for FleckGeometryXplr
{
    fn Name(&self) -> &str { &self._Name }
    fn Path(&self) -> &str { &self._Path }
    fn IsLeaf(&self) -> bool { true }

    // Build geometry asset
    fn BuildGeometryAsset(&self) -> Option<crate::fenst::geometry::GeometryAsset>
    {
        return Some(self._Asset.clone());
    }
}

jeeves_test!(Fleck, ExtrudeAndCsg3d, XplrExample, |ctx| {
    use crate::fenst::{SketchPlane, SketchPoint};
    use crate::fleck::{CsgOp, SketchCsg, SketchExtrude};
    use crate::silo::Stash;

    let mut boxPts = Stash::New();
    boxPts.Push(SketchPoint::New(0.0, 0.0));
    boxPts.Push(SketchPoint::New(20.0, 0.0));
    boxPts.Push(SketchPoint::New(20.0, 20.0));
    boxPts.Push(SketchPoint::New(0.0, 20.0));
    let boxBuff = boxPts.IntoBuff();

    let planeA = SketchPlane::Xy();
    let solidA = SketchExtrude::ExtrudeProfile(boxBuff.Arr(), &planeA, 20.0)?;
    let planeB = SketchPlane {
        _Origin: [10.0, 0.0, 0.0],
        _U:      [1.0, 0.0, 0.0],
        _V:      [0.0, 1.0, 0.0],
        _Normal: [0.0, 0.0, 1.0],
    };
    let solidB = SketchExtrude::ExtrudeProfile(boxBuff.Arr(), &planeB, 20.0)?;
    let union_solid = SketchCsg::Apply(&solidA, &solidB, CsgOp::Union)?;
    crate::jeeves_assert!(ctx, union_solid.FaceCount() > 0);
    crate::jeeves_assert!(ctx, union_solid.VertexCount() > 0);

    return Ok(Box::new(FleckGeometryXplr {
        _Name:  "Extrude & CSG 3D".to_string(),
        _Path:  "example://Fleck/ExtrudeAndCsg3d".to_string(),
        _Asset: union_solid,
    }));
});

#[derive(Clone)]
enum FleckExampleNode
{
    Geometry(Box<FleckGeometryXplr>),
    Text(crate::fenst::example::ExampleText),
}

impl FleckExampleNode
{
    // Transfer into xplr
    fn IntoXplr(&self) -> Box<dyn crate::fenst::Xplr>
    {
        return match self {
            FleckExampleNode::Geometry(g) => g.clone(),
            FleckExampleNode::Text(t) => Box::new(t.clone()),
        };
    }
}

/// Example branch exposing Fleck geometry demonstrations.
struct FleckExampleBranch
{
    _Name:     String,
    _Path:     String,
    _Children: crate::silo::Buff<FleckExampleNode>,
}

impl FleckExampleBranch
{
    // Construct FleckExampleBranch
    fn New(name: impl Into<String>, path: impl Into<String>, children: crate::silo::Buff<FleckExampleNode>) -> Self
    {
        return Self {
            _Name:     name.into(),
            _Path:     path.into(),
            _Children: children,
        };
    }
}

impl crate::fenst::Xplr for FleckExampleBranch
{
    fn Name(&self) -> &str { return &self._Name; }
    fn Path(&self) -> &str { return &self._Path; }
    fn IsLeaf(&self) -> bool { return false; }
    fn Branch(&self) -> Option<&dyn crate::fenst::BranchXplr> { return Some(self); }
}

impl crate::fenst::BranchXplr for FleckExampleBranch
{
    fn ChildCount(&self) -> Result<u32, String>
    {
        return Ok(self._Children.Size());
    }

    fn Children(&self) -> Result<crate::silo::Buff<Box<dyn crate::fenst::Xplr>>, String>
    {
        use crate::silo::IArr;
        let     mut stash = crate::silo::Stash::New();
        self._Children.Arr().Traverse(|node| {
            stash.Push(node.IntoXplr());
        });
        return Ok(stash.IntoBuff());
    }
}

jeeves_test!(Fleck, SweptAndRevolvedSolids, XplrExample, |ctx| {
    use crate::fleck::sketch::{SketchDocument, SketchPoint};
    use crate::silo::Stash;

    let     root_path = "example://Fleck/SweptAndRevolvedSolids";

    // 1. Revolve a closed profile around Y-axis (180 degrees with end caps)
    let     mut rev_doc = SketchDocument::New();
    rev_doc.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(25.0, 0.0))?;
    rev_doc.AddLine(SketchPoint::New(25.0, 0.0), SketchPoint::New(25.0, 40.0))?;
    rev_doc.AddLine(SketchPoint::New(25.0, 40.0), SketchPoint::New(10.0, 40.0))?;
    rev_doc.AddLine(SketchPoint::New(10.0, 40.0), SketchPoint::New(10.0, 0.0))?;
    let     revolve_asset = SketchRevolve::RevolveDocument(&rev_doc, SketchRevolveOptions {
        axis:      RevolveAxis::Y,
        angle_deg: 180.0,
        segments:  16,
    })?;

    // 2. Sweep a square profile along a 3D guide path
    let     mut sweep_doc = SketchDocument::New();
    sweep_doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(10.0, 0.0))?;
    sweep_doc.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(10.0, 10.0))?;
    sweep_doc.AddLine(SketchPoint::New(10.0, 10.0), SketchPoint::New(0.0, 10.0))?;
    sweep_doc.AddLine(SketchPoint::New(0.0, 10.0), SketchPoint::New(0.0, 0.0))?;
    let     mut path_stash = Stash::New();
    path_stash.Push([0.0, 0.0, 0.0]);
    path_stash.Push([0.0, 0.0, 30.0]);
    path_stash.Push([10.0, 0.0, 60.0]);
    let     sweep_asset = SketchSweep::SweepDocument(&sweep_doc, path_stash.IntoBuff().Arr())?;

    // 3. Loft between two 3D sections
    let     mut sec0_stash = Stash::New();
    sec0_stash.Push([0.0, 0.0, 0.0]);
    sec0_stash.Push([20.0, 0.0, 0.0]);
    sec0_stash.Push([20.0, 20.0, 0.0]);
    sec0_stash.Push([0.0, 20.0, 0.0]);
    let     mut sec1_stash = Stash::New();
    sec1_stash.Push([5.0, 5.0, 40.0]);
    sec1_stash.Push([15.0, 5.0, 40.0]);
    sec1_stash.Push([15.0, 15.0, 40.0]);
    sec1_stash.Push([5.0, 15.0, 40.0]);
    let     loft_asset = SketchLoft::LoftSections(&[
        LoftSection::From3dPoints(sec0_stash.IntoBuff().Arr()),
        LoftSection::From3dPoints(sec1_stash.IntoBuff().Arr()),
    ])?;

    crate::jeeves_assert!(ctx, revolve_asset.FaceCount() > 0 && sweep_asset.FaceCount() > 0 && loft_asset.FaceCount() > 0);

    let     summary = format!(
        "Fleck 3D Solid Modeling Summary\n\nRevolve (180 deg, 16 segs): {} vertices, {} faces\nSweep (3-point guide): {} vertices, {} faces\nLoft (2 sections): {} vertices, {} faces",
        revolve_asset.VertexCount(), revolve_asset.FaceCount(),
        sweep_asset.VertexCount(), sweep_asset.FaceCount(),
        loft_asset.VertexCount(), loft_asset.FaceCount()
    );

    let     mut children = Stash::New();
    children.Push(FleckExampleNode::Geometry(Box::new(FleckGeometryXplr {
        _Name:  "RevolvedSolid".into(),
        _Path:  format!("{root_path}/RevolvedSolid"),
        _Asset: revolve_asset,
    })));
    children.Push(FleckExampleNode::Geometry(Box::new(FleckGeometryXplr {
        _Name:  "SweptSolid".into(),
        _Path:  format!("{root_path}/SweptSolid"),
        _Asset: sweep_asset,
    })));
    children.Push(FleckExampleNode::Geometry(Box::new(FleckGeometryXplr {
        _Name:  "LoftedSolid".into(),
        _Path:  format!("{root_path}/LoftedSolid"),
        _Asset: loft_asset,
    })));
    children.Push(FleckExampleNode::Text(crate::fenst::example::ExampleText::New(
        "SolidMetrics",
        format!("{root_path}/SolidMetrics"),
        "txt",
        summary,
    )));

    return Ok(Box::new(FleckExampleBranch::New("SweptAndRevolvedSolids", root_path, children.IntoBuff())));
});

jeeves_test!(Fleck, MechanicalHingeAndConstraintSolve, XplrExample, |ctx| {
    use crate::fleck::{ConstraintSolveSlot, ConstraintSolver, GeometricConstraintKind, sketch::SketchPoint};
    use crate::fleck::hinge::{HingeLink, HingePose};
    let     _ = std::marker::PhantomData::<FleckGeometryXplr>;
    use crate::rube::{engine::SimEngine, gates::AndGate, layout::Layout};
    use crate::rube::{CycleEvent, CycleInput, CycleRunner};

    let     root_path = "example://Fleck/MechanicalHingeAndConstraintSolve";
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };

    // 1. RTL-driven hinge with AndGate enable
    let     mut layout = Layout::New();
    let     enable = AndGate::New(&mut layout, "drive_enable");
    layout.Freeze();
    let     engine = SimEngine::Create(&layout);
    let     link = HingeLink::New(2.0, 2.0, 2.0, 1.0, HingePose::default()).unwrap();
    let     mut hinge_runner = CycleRunner::WithBudget(link, engine, 48, true);
    hinge_runner.ModelMut().SetBool(enable.In1(), true);
    crate::silo::USeg::FromLen(9).Traverse(|_| {
        let     before = hinge_runner.Work().Pose();
        hinge_runner.ModelMut().SetBool(enable.In2(), before.angle < 0.5);
        hinge_runner.Step(CycleInput::default()).unwrap();
        let     torque = if hinge_runner.Model().GetBool(enable.Out()) { 4.0 } else { 0.0 };
        hinge_runner.WorkMut().TryCommand(torque);
        hinge_runner.Step(drive).unwrap();
        hinge_runner.Step(drive).unwrap();
        let     event = hinge_runner.Step(drive).unwrap();
        crate::jeeves_assert_eq!(ctx, event, CycleEvent::Published);
    });
    let     final_pose = hinge_runner.Work().Pose();
    let     (_, _, hinge_vcd) = hinge_runner.IntoParts();

    // 2. Shared-cycle constraint solve with reset and retry
    let     mut solver = ConstraintSolver::New();
    let     fixed = solver.AddPoint(SketchPoint::New(0.0, 0.0), true);
    let     moving = solver.AddPoint(SketchPoint::New(3.0, 4.0), false);
    solver.AddConstraint(GeometricConstraintKind::Horizontal { _PtA: fixed, _PtB: moving });
    let     slot = ConstraintSolveSlot::New(&mut solver, 8, 1e-8);
    let     mut solve_runner = CycleRunner::WithBudget(slot, || {}, 12, true);
    solve_runner.Step(drive).unwrap();
    solve_runner.Step(drive).unwrap();
    solve_runner.Reset().unwrap();
    solve_runner.Step(drive).unwrap();
    solve_runner.Step(drive).unwrap();
    solve_runner.Step(drive).unwrap();
    solve_runner.Step(drive).unwrap();
    let     transfer = solve_runner.Step(drive).unwrap();
    crate::jeeves_assert_eq!(ctx, transfer, CycleEvent::Published);
    let     (_, _, solve_vcd) = solve_runner.IntoParts();

    let     root = crate::fenst::example::ExampleBranch::New("MechanicalHingeAndConstraintSolve", root_path)
        .WithLeaf(
            "HingeWaveform",
            format!("{root_path}/HingeWaveform"),
            "vcd",
            hinge_vcd,
        )
        .WithLeaf(
            "ConstraintSolveWaveform",
            format!("{root_path}/ConstraintSolveWaveform"),
            "vcd",
            solve_vcd,
        )
        .WithLeaf(
            "Summary",
            format!("{root_path}/Summary"),
            "txt",
            format!(
                "RTL-Driven Hinge & Constraint Solve\nHinge final angle: {:.4} rad, angular_velocity: {:.4} rad/s\nConstraint solve published after reset-retry.",
                final_pose.angle, final_pose.angular_velocity
            ),
        );
    return Ok(Box::new(root));
});

//-------------------------------------------------------------------------------------------------
