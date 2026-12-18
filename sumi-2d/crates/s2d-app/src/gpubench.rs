//! `SUMI_BENCH=archivo.dxf cargo test --release -p s2d-app bench_gpu -- --ignored --nocapture`: un dibujo grande en la
//! GPU sin ventana (el adaptador real, que Xvfb no puede dar): la primera subida, un cuadro del dibujo entero y de
//! una décima parte, y la subida tras mover una entidad.

use std::time::Instant;

use egui_wgpu::wgpu;
use glam::DVec2;
use s2d_render::{DrawCall, PartIn, Renderer, View};

use crate::doc::Doc;

// Las partes a subir: un trozo (chunk) del dibujo por parte, con su versión como clave.
fn parts(c: &s2d_core::chunks::Chunked) -> Vec<PartIn<'_>> {
    c.chunks.iter().map(|k| PartIn { key: k.version * 2, lo: k.lo, hi: k.hi, shapes: &k.shapes }).collect()
}

#[test]
#[ignore]
fn bench_gpu() {
    let Some(path) = std::env::var_os("SUMI_BENCH") else { return };
    let mut doc = Doc::new(s2d_dxf::read_dxf(std::path::Path::new(&path)).unwrap().drawing, None);
    let block = doc.model_block();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let rs = pollster::block_on(egui_wgpu::RenderState::create(&egui_wgpu::WgpuConfiguration::default(), &instance, None, egui_wgpu::RendererOptions::default())).unwrap();
    let info = rs.adapter.get_info();
    eprintln!("adapter: {} ({:?}, {:?}), largest buffer {} MB", info.name, info.backend, info.device_type, rs.device.limits().max_buffer_size >> 20);
    let mut r = Renderer::new(&rs);
    let wait = |rs: &egui_wgpu::RenderState| {
        let _ = rs.device.poll(wgpu::PollType::wait_indefinitely());
    };
    let t = Instant::now();
    let p = parts(doc.chunks(&block));
    let chunked = t.elapsed();
    let t = Instant::now();
    let n = r.set_parts(&rs, 0, &p, None);
    wait(&rs);
    let upload = t.elapsed();
    let (lo, hi) = doc.bounds(&block).unwrap();
    let size = [1600u32, 1000];
    let full = DVec2::new(size[0] as f64, size[1] as f64);
    let mut frame = |view: View, label: &str| {
        let calls = [DrawCall { mesh: 0, view, clip: None, paper: false, px_per_mm: 0.0 }];
        // dos veces: el primer cuadro también crea el destino
        for i in 0..2 {
            let t = Instant::now();
            r.draw(&rs, &calls, size, [0, 0, 0]);
            wait(&rs);
            if i == 1 {
                eprintln!("frame of {label}: {:.1?}", t.elapsed());
            }
            // una vista apenas desplazada, para que el cuadro se dibuje de nuevo
            let mut v = view;
            v.center.x += 1e-9;
            let calls2 = [DrawCall { mesh: 0, view: v, clip: None, paper: false, px_per_mm: 0.0 }];
            r.draw(&rs, &calls2, size, [0, 0, 0]);
            wait(&rs);
        }
    };
    let all = View::fit(lo, hi, full);
    frame(all, "the whole drawing");
    frame(View { center: all.center, zoom: all.zoom * 10.0 }, "a tenth of it");
    frame(View { center: all.center, zoom: all.zoom * 100.0 }, "a hundredth");
    // una entidad movida: un trozo se arma y se sube otra vez
    let h = *doc.drawing.blocks[&block].entities.keys().nth(doc.drawing.blocks[&block].entities.len() / 2).unwrap();
    doc.selection = [h].into();
    let t = Instant::now();
    doc.modify_selection("Move", |e| s2d_core::transform::transform(e, &s2d_core::transform::Similarity::translation(DVec2::new(1.0, 1.0))));
    let p = parts(doc.chunks(&block));
    let m = r.set_parts(&rs, 0, &p, None);
    wait(&rs);
    eprintln!("first: {} chunks in {chunked:.2?}, uploaded ({n}) in {upload:.2?}; one entity moved: {m} chunk built and uploaded in {:.2?}", p.len(), t.elapsed());
}

/// Un RAY (dibujado de 1e6 unidades de largo) en la GPU real: ¿se dibuja donde está y nada en otro lado?
#[test]
#[ignore]
fn ray_on_the_gpu() {
    use s2d_core::geometry::{Shapes, Stroke};
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let rs = pollster::block_on(egui_wgpu::RenderState::create(&egui_wgpu::WgpuConfiguration::default(), &instance, None, egui_wgpu::RendererOptions::default())).unwrap();
    eprintln!("adapter: {:?}", rs.adapter.get_info().name);
    let mut r = Renderer::new(&rs);
    let d = DVec2::new(2.0, -1.0).normalize();
    let shapes = Shapes { strokes: vec![Stroke { points: vec![DVec2::ZERO, d * 1e6], rgb: [255; 3], owner: s2d_core::Handle(1), width: 0.25, pen: 0.0 }], ..Default::default() };
    r.set_parts(&rs, 0, &[PartIn { key: 1, lo: DVec2::new(0.0, -5e5), hi: DVec2::new(9e5, 0.0), shapes: &shapes }], None);
    for zoom in [3.3, 0.01, 1000.0] {
        let view = View { center: d * 50.0, zoom };
        r.draw(&rs, &[DrawCall { mesh: 0, view, clip: None, paper: false, px_per_mm: 4.0 }], [400, 300], [0, 0, 0]);
        let (_, px) = r.pixels(&rs).unwrap();
        let lit: Vec<(i32, i32)> = (0..300).flat_map(|y| (0..400).map(move |x| (x, y))).filter(|(x, y)| px[((y * 400 + x) * 4) as usize] > 100).collect();
        // dónde debería estar el rayo: a 2 px de su recta
        let on = |(x, y): (i32, i32)| {
            let w = view.center + DVec2::new(x as f64 - 200.0, 150.0 - y as f64) / zoom;
            let t = w.dot(d);
            t > -2.0 / zoom && (w - d * t.max(0.0)).length() * zoom < 2.0
        };
        let off = lit.iter().filter(|p| !on(**p)).count();
        eprintln!("zoom {zoom}: {} pixels lit, {off} off the ray", lit.len());
        assert!(lit.len() > 100 && off == 0);
    }
}
