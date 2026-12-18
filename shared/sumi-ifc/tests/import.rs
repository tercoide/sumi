//! Un archivo IFC4 chico en milímetros, escrito a mano: un muro con una puerta y un hueco (extrusiones, como la Design
//! Transfer View de Revit), un muro como triángulos (como la Reference View de IFC4 / IFC4.3), una losa en L en el piso superior
//! y una columna.

use sumi_file::data::ElementData;
use sumi_file::Entity;

const IFC: &str = r"ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('ViewDefinition [ReferenceView]'),'2;1');
FILE_NAME('t.ifc','2025-01-01T00:00:00',(''),(''),'hand','hand','');
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCPROJECT('0p',$,'P',$,$,$,$,(#20),#10);
#10=IFCUNITASSIGNMENT((#11,#12));
#11=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#12=IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.);
#20=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#21,$);
#21=IFCAXIS2PLACEMENT3D(#22,$,$);
#22=IFCCARTESIANPOINT((0.,0.,0.));
#30=IFCBUILDINGSTOREY('0s',$,'Ground',$,$,#31,$,$,.ELEMENT.,0.);
#31=IFCLOCALPLACEMENT($,#21);
#32=IFCBUILDINGSTOREY('0t',$,'First',$,$,#33,$,$,.ELEMENT.,3000.);
#33=IFCLOCALPLACEMENT($,#34);
#34=IFCAXIS2PLACEMENT3D(#35,$,$);
#35=IFCCARTESIANPOINT((0.,0.,3000.));
#40=IFCWALL('0w',$,'W1',$,'Basic Wall:Generic 200:123',#41,#42,$,$);
#41=IFCLOCALPLACEMENT(#31,#21);
#42=IFCPRODUCTDEFINITIONSHAPE($,$,(#43,#44));
#43=IFCSHAPEREPRESENTATION(#20,'Axis','Curve2D',(#45));
#45=IFCPOLYLINE((#46,#47));
#46=IFCCARTESIANPOINT((0.,0.));
#47=IFCCARTESIANPOINT((5000.,0.));
#44=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#48));
#48=IFCEXTRUDEDAREASOLID(#49,#21,#52,3000.);
#49=IFCRECTANGLEPROFILEDEF(.AREA.,$,#50,5000.,200.);
#50=IFCAXIS2PLACEMENT2D(#51,$);
#51=IFCCARTESIANPOINT((2500.,0.));
#52=IFCDIRECTION((0.,0.,1.));
#60=IFCOPENINGELEMENT('0o',$,'O',$,$,#41,#61,$,.OPENING.);
#61=IFCPRODUCTDEFINITIONSHAPE($,$,(#62));
#62=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#63));
#63=IFCEXTRUDEDAREASOLID(#64,#21,#52,2100.);
#64=IFCRECTANGLEPROFILEDEF(.AREA.,$,#65,900.,400.);
#65=IFCAXIS2PLACEMENT2D(#66,$);
#66=IFCCARTESIANPOINT((1450.,0.));
#67=IFCRELVOIDSELEMENT('0v',$,$,$,#40,#60);
#70=IFCDOOR('0d',$,'D1',$,'Single:900x2100',#41,#71,$,2100.,900.,$,$,$);
#71=IFCPRODUCTDEFINITIONSHAPE($,$,(#72));
#72=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#73));
#73=IFCEXTRUDEDAREASOLID(#74,#21,#52,2100.);
#74=IFCRECTANGLEPROFILEDEF(.AREA.,$,#65,900.,50.);
#75=IFCRELFILLSELEMENT('0f',$,$,$,#60,#70);
#80=IFCOPENINGELEMENT('0p2',$,'O2',$,$,#41,#81,$,.OPENING.);
#81=IFCPRODUCTDEFINITIONSHAPE($,$,(#83));
#83=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#84));
#84=IFCEXTRUDEDAREASOLID(#85,#86,#52,1200.);
#85=IFCRECTANGLEPROFILEDEF(.AREA.,$,#87,1200.,400.);
#87=IFCAXIS2PLACEMENT2D(#88,$);
#88=IFCCARTESIANPOINT((3500.,0.));
#86=IFCAXIS2PLACEMENT3D(#89,$,$);
#89=IFCCARTESIANPOINT((0.,0.,900.));
#90=IFCRELVOIDSELEMENT('0v2',$,$,$,#40,#80);
#100=IFCSLAB('0sl',$,'S1',$,$,#101,#102,$,.FLOOR.);
#101=IFCLOCALPLACEMENT(#33,#103);
#103=IFCAXIS2PLACEMENT3D(#104,$,$);
#104=IFCCARTESIANPOINT((0.,0.,-200.));
#102=IFCPRODUCTDEFINITIONSHAPE($,$,(#105));
#105=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#106));
#106=IFCEXTRUDEDAREASOLID(#107,#21,#52,200.);
#107=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#108);
#108=IFCPOLYLINE((#110,#111,#112,#113,#114,#115,#110));
#110=IFCCARTESIANPOINT((0.,0.));
#111=IFCCARTESIANPOINT((4000.,0.));
#112=IFCCARTESIANPOINT((4000.,2000.));
#113=IFCCARTESIANPOINT((2000.,2000.));
#114=IFCCARTESIANPOINT((2000.,4000.));
#115=IFCCARTESIANPOINT((0.,4000.));
#120=IFCMATERIAL('Concrete C25',$,$);
#250=IFCOPENINGELEMENT('0so',$,'Slab opening',$,$,#101,#251,$,.OPENING.);
#251=IFCPRODUCTDEFINITIONSHAPE($,$,(#252));
#252=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#253));
#253=IFCEXTRUDEDAREASOLID(#254,#21,#52,200.);
#254=IFCRECTANGLEPROFILEDEF(.AREA.,$,#255,500.,500.);
#255=IFCAXIS2PLACEMENT2D(#256,$);
#256=IFCCARTESIANPOINT((750.,750.));
#257=IFCRELVOIDSELEMENT('0sv',$,$,$,#100,#250);
#121=IFCRELASSOCIATESMATERIAL('0m',$,$,$,(#100),#120);
#122=IFCMATERIAL('Plaster',$,$);
#123=IFCMATERIAL('Brick',$,$);
#124=IFCMATERIALLAYER(#122,20.,$,$,$,$,$);
#125=IFCMATERIALLAYER(#123,180.,$,$,$,$,$);
#126=IFCMATERIALLAYERSET((#124,#125),'Brick 180 + plaster',$);
#127=IFCMATERIALLAYERSETUSAGE(#126,.AXIS2.,.POSITIVE.,-100.,$);
#128=IFCRELASSOCIATESMATERIAL('0m2',$,$,$,(#40),#127);
#200=IFCWALL('0cw',$,'Curved',$,$,#41,#201,$,$);
#201=IFCPRODUCTDEFINITIONSHAPE($,$,(#202,#203));
#202=IFCSHAPEREPRESENTATION(#20,'Axis','Curve2D',(#204));
#204=IFCTRIMMEDCURVE(#205,(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE(1.5707963267948966)),.T.,.PARAMETER.);
#205=IFCCIRCLE(#206,5000.);
#206=IFCAXIS2PLACEMENT2D(#207,$);
#207=IFCCARTESIANPOINT((20000.,0.));
#203=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#208));
#208=IFCEXTRUDEDAREASOLID(#209,#21,#52,2800.);
#209=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#210);
#210=IFCINDEXEDPOLYCURVE(#211,(IFCARCINDEX((1,2,3)),IFCLINEINDEX((3,4)),IFCARCINDEX((4,5,6)),IFCLINEINDEX((6,1))),$);
#211=IFCCARTESIANPOINTLIST2D(((25100.,0.),(23606.25,3606.25),(20000.,5100.),(20000.,4900.),(23464.82,3464.82),(24900.,0.)),$);
#220=IFCSLAB('0rs',$,'Roof slope',$,$,#221,#222,$,.ROOF.);
#221=IFCLOCALPLACEMENT(#31,#223);
#223=IFCAXIS2PLACEMENT3D(#224,#225,#226);
#224=IFCCARTESIANPOINT((0.,-10000.,3000.));
#225=IFCDIRECTION((0.,-0.5,0.8660254037844386));
#226=IFCDIRECTION((1.,0.,0.));
#222=IFCPRODUCTDEFINITIONSHAPE($,$,(#227));
#227=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#228));
#228=IFCEXTRUDEDAREASOLID(#229,#21,#52,200.);
#229=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4000.,3000.);
#230=IFCSPACE('0sp',$,'101',$,$,#31,#231,'Kitchen',.ELEMENT.,.INTERNAL.,$);
#231=IFCPRODUCTDEFINITIONSHAPE($,$,(#232));
#232=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#233));
#233=IFCEXTRUDEDAREASOLID(#234,#21,#52,2500.);
#234=IFCRECTANGLEPROFILEDEF(.AREA.,$,#235,5000.,5000.);
#235=IFCAXIS2PLACEMENT2D(#236,$);
#236=IFCCARTESIANPOINT((2500.,2500.));
#130=IFCRELCONTAINEDINSPATIALSTRUCTURE('0c',$,$,$,(#40,#70,#140,#160,#200,#220,#230,#240),#30);
#240=IFCCOLUMN('0tc',$,'C2',$,$,#161,#241,$,$);
#241=IFCPRODUCTDEFINITIONSHAPE($,$,(#242));
#242=IFCSHAPEREPRESENTATION(#20,'Body','Tessellation',(#243));
#243=IFCTRIANGULATEDFACESET(#244,$,.T.,((1,3,2),(1,4,3),(5,6,7),(5,7,8),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,4,8),(3,8,7),(4,1,5),(4,5,8)),$);
#244=IFCCARTESIANPOINTLIST3D(((8000.,0.,0.),(8300.,0.,0.),(8300.,400.,0.),(8000.,400.,0.),(8000.,0.,3000.),(8300.,0.,3000.),(8300.,400.,3000.),(8000.,400.,3000.)),$);
#131=IFCRELCONTAINEDINSPATIALSTRUCTURE('0c2',$,$,$,(#100),#32);
#140=IFCCOLUMN('0col',$,'C1',$,$,#141,#142,$,$);
#141=IFCLOCALPLACEMENT(#31,#143);
#143=IFCAXIS2PLACEMENT3D(#144,$,$);
#144=IFCCARTESIANPOINT((6000.,0.,0.));
#142=IFCPRODUCTDEFINITIONSHAPE($,$,(#145));
#145=IFCSHAPEREPRESENTATION(#20,'Body','SweptSolid',(#146));
#146=IFCEXTRUDEDAREASOLID(#147,#21,#52,3000.);
#147=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,300.,400.);
#150=IFCCARTESIANPOINTLIST3D(((-100.,1000.,0.),(100.,1000.,0.),(100.,4000.,0.),(-100.,4000.,0.),(-100.,1000.,2500.),(100.,1000.,2500.),(100.,4000.,2500.),(-100.,4000.,2500.)),$);
#160=IFCWALL('0w2',$,'W2',$,$,#161,#162,$,$);
#161=IFCLOCALPLACEMENT(#31,#21);
#162=IFCPRODUCTDEFINITIONSHAPE($,$,(#163));
#163=IFCSHAPEREPRESENTATION(#20,'Body','Tessellation',(#164));
#164=IFCTRIANGULATEDFACESET(#150,$,.T.,((1,3,2),(1,4,3),(5,6,7),(5,7,8),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,4,8),(3,8,7),(4,1,5),(4,5,8)),$);
ENDSEC;
END-ISO-10303-21;
";

fn near(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

#[test]
fn walls_openings_slab_column() {
    let (p, r) = sumi_ifc::import(IFC.as_bytes()).unwrap();
    // el muro curvo: 9 rectos, de 10 grados cada uno
    assert_eq!((r.storeys, r.walls, r.openings, r.columns, r.meshes, r.curved), (2, 11, 3, 2, 0, 1), "{:?}", r.lines());
    assert_eq!(r.unit, 0.001);

    let levels: Vec<(&str, f64)> = p.levels.iter().map(|l| (l.name.as_str(), l.elevation)).collect();
    assert_eq!(levels, vec![("Ground", 0.0), ("First", 3.0)]);

    let es: Vec<&Entity> = p.models[0].entities.iter().collect();
    let walls: Vec<&&Entity> = es.iter().filter(|e| e.entity == "WALL").collect();

    // el extruido: sobre su eje, de 3 m de alto, su puerta (desde su tipo) y su hueco vacío
    // sus 20 mm de revoque en -y del archivo (el lado A de sumi): la línea en el medio del ladrillo, 1 cm hacia +y
    let w1 = walls.iter().find(|e| near(&e.pts, &[0.0, 0.0, -0.01, 5.0, 0.0, -0.01])).expect("wall 1");
    let Some(ElementData::Wall(d)) = w1.element() else { panic!() };
    assert_eq!(d.height, 3.0);
    assert_eq!(d.type_name, "Generic 200");
    assert_eq!(d.openings, "900x2100;1;0|Hole;2.9;0.9");
    let t = p.wall_types.iter().find(|t| t.name == "Generic 200").unwrap();
    assert_eq!((t.thickness, t.material.as_str(), t.finish_a.as_str(), t.finish_b.as_str()), (0.18, "Brick", "Plaster 20 mm", ""));
    let coat = p.coats.iter().find(|c| c["Name"] == "Plaster 20 mm").unwrap();
    assert_eq!((coat["Thickness"].as_f64(), coat["Kind"].as_str()), (Some(0.02), Some("render")));
    let door = p.opening_types.iter().find(|o| o["Name"] == "900x2100").unwrap();
    assert_eq!((door["Kind"].as_str(), door["Width"].as_f64(), door["Height"].as_f64()), (Some("door"), Some(0.9), Some(2.1)));
    let hole = p.opening_types.iter().find(|o| o["Name"] == "Hole").unwrap();
    assert_eq!((hole["Kind"].as_str(), hole["Sill"].as_f64()), (Some("hole"), Some(0.9)));

    // los triángulos: su línea por su medio, a lo largo de +y del archivo (-z en sumi), de 2,5 m de alto
    // el curvo: cuerdas sobre el círculo de radio 5 alrededor de (20, 0), de (25, 0) a (20, 5) del archivo
    let arc: Vec<&&&Entity> = walls.iter().filter(|e| e.pts[0] > 19.0).collect();
    assert_eq!(arc.len(), 9);
    for w in &arc {
        for q in w.points() {
            let r = ((q[0] - 20.0).powi(2) + q[2].powi(2)).sqrt();
            assert!((r - 5.0).abs() < 1e-3, "{r}");
        }
        let Some(ElementData::Wall(d)) = w.element() else { panic!() };
        assert_eq!(d.height, 2.8);
    }
    let ends: Vec<[f64; 3]> = arc.iter().flat_map(|w| w.points()).collect();
    assert!(ends.iter().any(|q| near(q, &[25.0, 0.0, 0.0])) && ends.iter().any(|q| near(q, &[20.0, 0.0, -5.0])));

    let w2 = walls.iter().find(|e| e.pts[0].abs() < 1e-6 && e.pts[3].abs() < 1e-6).expect("wall 2");
    let z: Vec<f64> = vec![w2.pts[2], w2.pts[5]];
    assert!(z.contains(&-1.0) && z.contains(&-4.0), "{:?}", w2.pts);
    let Some(ElementData::Wall(d)) = w2.element() else { panic!() };
    assert_eq!(d.height, 2.5);

    // la L menos su abertura de 0,5 x 0,5: rectángulos que suman sus 11,75 m2, sus topes en el piso superior, de su
    // hormigón
    // el inclinado: una pieza, 30 grados, 20 cm de espesor
    let roof = es.iter().filter(|e| e.entity == "SLAB" && e.pts.chunks(3).any(|q| q[1] > 3.5)).collect::<Vec<_>>();
    assert_eq!(roof.len(), 1);
    let ys: Vec<f64> = roof[0].points().map(|q| q[1]).collect();
    let rise = ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
    assert!((rise - 1.5).abs() < 1e-6, "{rise}");
    let Some(ElementData::Slab(s)) = roof[0].element() else { panic!() };
    assert_eq!(s.thickness, 0.2);

    // el espacio: un local de los dos muros a lo largo de sus lados, una cocina, su rótulo en su medio
    assert_eq!(p.rooms.len(), 1);
    let room = &p.rooms[0];
    assert_eq!((room.name.as_str(), room.usage.as_str(), room.members.len()), ("Kitchen", "kitchen", 2));
    assert_eq!(room.extra["Label"], serde_json::json!([2.5, 0.0, -2.5]));

    let slabs: Vec<&&Entity> = es.iter().filter(|e| e.entity == "SLAB" && e.pts.chunks(3).all(|q| (q[1] - 3.0).abs() < 1e-6)).collect();
    assert!(slabs.len() >= 2);
    let area: f64 = slabs
        .iter()
        .map(|e| {
            let q: Vec<[f64; 3]> = e.points().collect();
            let d = |a: [f64; 3], b: [f64; 3]| ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            assert!(q.iter().all(|p| (p[1] - 3.0).abs() < 1e-6));
            d(q[0], q[1]) * d(q[1], q[2])
        })
        .sum();
    assert!((area - 11.75).abs() < 1e-6, "{area}");
    let Some(ElementData::Slab(s)) = slabs[0].element() else { panic!() };
    assert_eq!((s.thickness, s.material.as_str()), (0.2, "Concrete C25"));
    assert!(!s.node1.is_empty() && !s.node4.is_empty());
    let m = p.materials.iter().find(|m| m.name == "Concrete C25").unwrap();
    assert_eq!(m.category, "concrete");

    // la columna: su sección, parada desde el suelo hasta el piso superior
    // la de triángulos: una de 30 x 40 parada 3 m, su 40 a lo largo de la y del archivo (z de sumi), donde corre la x de una sección
    // sin girar
    let t = es.iter().find(|e| e.entity == "COLUMN" && e.pts[0] > 7.0).expect("column in triangles");
    assert!(near(&t.pts, &[8.15, 0.0, -0.2, 8.15, 3.0, -0.2]), "{:?}", t.pts);
    let Some(ElementData::Member(d)) = t.element() else { panic!() };
    let s = p.sections.iter().find(|s| s.name == d.section).unwrap();
    assert_eq!((s.shape.as_str(), s.b, s.h), ("rect", 0.4, 0.3));
    assert!(d.rotation.abs() < 1e-6 || (d.rotation.abs() - 180.0).abs() < 1e-6, "{}", d.rotation);

    let c = es.iter().find(|e| e.entity == "COLUMN" && e.pts[0] < 7.0).unwrap();
    assert!(near(&c.pts, &[6.0, 0.0, 0.0, 6.0, 3.0, 0.0]), "{:?}", c.pts);
    let Some(ElementData::Member(d)) = c.element() else { panic!() };
    assert_eq!(d.section, "R30x40");
    let s = p.sections.iter().find(|s| s.name == "R30x40").unwrap();
    assert_eq!((s.shape.as_str(), s.b, s.h), ("rect", 0.3, 0.4));

    // se guarda y se lee de vuelta como un proyecto
    let text = serde_json::to_string(&p).unwrap();
    let back: sumi_file::Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.models[0].entities.len(), p.models[0].entities.len());
}

#[test]
fn not_ifc() {
    assert!(sumi_ifc::import(b"{\"format\": \"designer-e\"}").is_err());
}

/// Ida y vuelta por IFC: lo que sumi hizo del archivo vuelve igual.
#[test]
fn export_and_back() {
    let (p, _) = sumi_ifc::import(IFC.as_bytes()).unwrap();
    let (text, x) = sumi_ifc::export::export(&p, "t.ifc", sumi_ifc::export::Schema::Ifc4);
    assert_eq!((x.storeys, x.walls, x.openings, x.spaces), (2, 11, 2, 1), "{x:?}");
    let (q, r) = sumi_ifc::import(text.as_bytes()).unwrap();
    assert_eq!(
        (r.storeys, r.walls, r.openings, r.columns, r.rooms, r.meshes),
        (2, 11, 2, 2, 1, 0),
        "{:?}",
        r.lines()
    );
    let levels = |p: &sumi_file::Project| p.levels.iter().map(|l| (l.name.clone(), l.elevation)).collect::<Vec<_>>();
    assert_eq!(levels(&p), levels(&q));
    // el muro revocado: misma línea, tipo, acabados y aberturas
    let wall = |p: &sumi_file::Project| {
        p.models[0].entities.iter().find(|e| e.entity == "WALL" && near(&e.pts, &[0.0, 0.0, -0.01, 5.0, 0.0, -0.01])).cloned()
    };
    let (a, b) = (wall(&p).unwrap(), wall(&q).expect("the wall back"));
    let (Some(ElementData::Wall(da)), Some(ElementData::Wall(db))) = (a.element(), b.element()) else { panic!() };
    assert_eq!((da.type_name.as_str(), da.openings.as_str(), da.height), (db.type_name.as_str(), db.openings.as_str(), db.height));
    let t = q.wall_types.iter().find(|t| t.name == db.type_name).unwrap();
    assert_eq!((t.thickness, t.material.as_str(), t.finish_a.as_str(), t.finish_b.as_str()), (0.18, "Brick", "Plaster 20 mm", ""));
    // un GlobalId válido (hecho, pues "0w" no lo es), conservado al exportarlo otra vez
    let g = b.extra["ifc"]["guid"].as_str().unwrap().to_string();
    assert_eq!(g.len(), 22);
    assert!(a.extra["ifc"]["guid"] == "0w");
    let (again, _) = sumi_ifc::export::export(&q, "t.ifc", sumi_ifc::export::Schema::Ifc4);
    assert!(again.contains(&format!("IFCWALL('{g}'")));
    // losas: la misma área a la misma altura, la inclinada también
    let area = |p: &sumi_file::Project| -> f64 {
        p.models[0]
            .entities
            .iter()
            .filter(|e| e.entity == "SLAB")
            .map(|e| {
                let q: Vec<[f64; 3]> = e.points().collect();
                let d = |a: [f64; 3], b: [f64; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
                d(q[0], q[1]) * d(q[1], q[2])
            })
            .sum()
    };
    assert!((area(&p) - area(&q)).abs() < 1e-3, "{} {}", area(&p), area(&q));
    // las columnas: mismas secciones, mismos lugares
    let cols = |p: &sumi_file::Project| {
        let mut v: Vec<(String, Vec<f64>)> = p.models[0]
            .entities
            .iter()
            .filter(|e| e.entity == "COLUMN")
            .map(|e| {
                let Some(ElementData::Member(d)) = e.element() else { panic!() };
                let s = p.sections.iter().find(|s| s.name == d.section).unwrap();
                (format!("{} {} {}", s.shape, s.b.min(s.h), s.b.max(s.h)), e.pts.iter().map(|x| (x * 1000.0).round()).collect())
            })
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.partial_cmp(&b.1).unwrap()));
        v
    };
    assert_eq!(cols(&p), cols(&q));
    // el local, con sus muros
    assert_eq!((q.rooms[0].name.as_str(), q.rooms[0].members.len()), ("Kitchen", 2));
}

/// IFC4.3: su encabezado y listas de puntos; leído de vuelta igual. Conjuntos de propiedades y cantidades sobre lo que describen.
#[test]
fn ifc4x3_and_property_sets() {
    use sumi_ifc::export::{export, Schema};
    let (p, _) = sumi_ifc::import(IFC.as_bytes()).unwrap();
    let (t4, _) = export(&p, "t.ifc", Schema::Ifc4);
    let (t43, _) = export(&p, "t.ifc", Schema::Ifc4x3);
    assert!(t4.contains("FILE_SCHEMA(('IFC4'))") && t43.contains("FILE_SCHEMA(('IFC4X3_ADD2'))"));
    assert!(t43.contains("IFCCARTESIANPOINTLIST3D((") && t43.lines().filter(|l| l.contains("IFCCARTESIANPOINTLIST3D")).all(|l| l.ends_with(",$);")));
    let (q, r) = sumi_ifc::import(t43.as_bytes()).unwrap();
    assert_eq!(r.schema, "IFC4X3_ADD2");
    assert_eq!((r.walls, r.openings, r.columns, r.rooms), (11, 2, 2, 1));
    assert_eq!(q.levels.len(), 2);

    // los conjuntos, cada uno atado a su elemento
    let f = sumi_ifc::step::parse(t4.as_bytes()).unwrap();
    let sets: std::collections::HashMap<String, Vec<(String, String)>> = f
        .ents
        .values()
        .filter(|e| e.ty == "IFCRELDEFINESBYPROPERTIES")
        .flat_map(|rel| {
            let def = f.at(rel.a(5)).unwrap();
            let name = def.a(2).as_str().unwrap_or("").to_string();
            rel.a(4).refs().into_iter().map(move |o| (o, name.clone()))
        })
        .fold(std::collections::HashMap::new(), |mut m, (o, n)| {
            let class = f.get(o).unwrap().ty.clone();
            m.entry(class).or_insert_with(Vec::new).push((n, String::new()));
            m
        });
    let has = |class: &str, set: &str| sets.get(class).is_some_and(|v| v.iter().any(|x| x.0 == set));
    for (class, set) in [
        ("IFCWALL", "Pset_WallCommon"),
        ("IFCWALL", "Qto_WallBaseQuantities"),
        ("IFCWALL", "sumi-designer"),
        ("IFCSLAB", "Pset_SlabCommon"),
        ("IFCSLAB", "Qto_SlabBaseQuantities"),
        ("IFCCOLUMN", "Pset_ColumnCommon"),
        ("IFCDOOR", "Pset_DoorCommon"),
        ("IFCSPACE", "Pset_SpaceCommon"),
    ] {
        assert!(has(class, set), "{class} {set}");
    }
    // el largo y espesor del muro revocado en sus cantidades
    let wall = f.ents.values().find(|e| e.ty == "IFCWALL" && e.a(4).as_str() == Some("Generic 200")).unwrap();
    let wid = f.ents.iter().find(|(_, e)| std::ptr::eq(*e, wall)).map(|(i, _)| *i).unwrap();
    let q = f
        .ents
        .values()
        .filter(|e| e.ty == "IFCRELDEFINESBYPROPERTIES" && e.a(4).refs().contains(&wid))
        .filter_map(|e| f.at(e.a(5)))
        .find(|d| d.ty == "IFCELEMENTQUANTITY")
        .unwrap();
    let value = |name: &str| {
        q.a(5).refs().into_iter().filter_map(|r| f.get(r)).find(|x| x.a(0).as_str() == Some(name)).and_then(|x| x.a(3).as_f64())
    };
    assert_eq!((value("Length"), value("Width"), value("Height")), (Some(5.0), Some(0.2), Some(3.0)));
}

/// Un muro de corte ida y vuelta: otra vez un SHEARWALL, mismo lugar y datos, en su parte (la del panel de Partes).
#[test]
fn shear_wall_and_parts_back() {
    use sumi_file::data::ShearWallData;
    use sumi_ifc::export::{export, Schema};
    let (mut p, _) = sumi_ifc::import(IFC.as_bytes()).unwrap();
    let mut sw = Entity {
        entity: "SHEARWALL".into(),
        id: "9001".into(),
        layer: "Structure/Shear walls".into(),
        linetype: "CONTINUOUS".into(),
        visible: true,
        pts: vec![30.0, 0.0, 0.0, 33.0, 0.0, 0.0, 33.0, 3.0, 0.0, 30.0, 3.0, 0.0],
        ..Default::default()
    };
    sw.set_element(&ElementData::ShearWall(ShearWallData {
        material: "Concrete C25".into(),
        level: "Ground".into(),
        thickness: 0.25,
        height: 3.0,
        length: 3.0,
        ..Default::default()
    }));
    p.models[0].entities.push(sw);
    // un muro en una parte propia
    let w = p.models[0].entities.iter_mut().find(|e| e.entity == "WALL").unwrap();
    w.layer = "Walling/Partitions".into();
    for schema in [Schema::Ifc4, Schema::Ifc4x3] {
        let (text, _) = export(&p, "t.ifc", schema);
        let (q, r) = sumi_ifc::import(text.as_bytes()).unwrap();
        assert_eq!(r.shear_walls, 1, "{:?}", r.lines());
        let back = q.models[0].entities.iter().find(|e| e.entity == "SHEARWALL").expect("the shear wall");
        assert_eq!(back.layer, "Structure/Shear walls");
        let mut a: Vec<[f64; 3]> = back.points().collect();
        a.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let mut b = vec![[30.0, 0.0, 0.0], [30.0, 3.0, 0.0], [33.0, 0.0, 0.0], [33.0, 3.0, 0.0]];
        b.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert!(a.iter().zip(&b).all(|(x, y)| near(x, y)), "{a:?}");
        let Some(ElementData::ShearWall(d)) = back.element() else { panic!() };
        assert_eq!((d.material.as_str(), d.level.as_str(), d.thickness, d.height, d.length), ("Concrete C25", "Ground", 0.25, 3.0, 3.0));
        assert!(q.models[0].entities.iter().any(|e| e.entity == "WALL" && e.layer == "Walling/Partitions"));
        assert!(r.restored.is_some());
        // sin los conjuntos propios de sumi (como lo dejaría otro programa): igual un muro de corte, desde su SHEAR
        let foreign = text.replace("'sumi-designer'", "'someone-else'");
        let (q, r) = sumi_ifc::import(foreign.as_bytes()).unwrap();
        assert!(r.restored.is_none());
        assert_eq!(r.shear_walls, 1, "{:?}", r.lines());
        let back = q.models[0].entities.iter().find(|e| e.entity == "SHEARWALL").unwrap();
        let Some(ElementData::ShearWall(d)) = back.element() else { panic!() };
        assert_eq!((d.thickness, d.height, d.length), (0.25, 3.0, 3.0));
    }
}
