//! `SUMI_BENCH=file.dxf cargo test --release -p s2d-app bench_gpu -- --ignored --nocapture`: a big drawing on
//! the GPU without a window (the real adapter, which Xvfb can't give): the first upload, a frame of the whole
//! drawing and of a tenth of it, and the upload after one entity moved.

use std::time::Instant;

use egui_wgpu::wgpu;
use glam::DVec2;
use s2d_render::{DrawCall, PartIn, Renderer, View};

use crate::doc::Doc;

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
    let n = r.set_parts(&rs, 0, &p, None, None);
    wait(&rs);
    let upload = t.elapsed();
    let (lo, hi) = doc.bounds(&block).unwrap();
    let size = [1600u32, 1000];
    let full = DVec2::new(size[0] as f64, size[1] as f64);
    let mut frame = |view: View, label: &str| {
        let calls = [DrawCall { mesh: 0, view, clip: None, paper: false, px_per_mm: 0.0 }];
        // twice: the first frame also makes the target
        for i in 0..2 {
            let t = Instant::now();
            r.draw(&rs, &calls, size, [0, 0, 0]);
            wait(&rs);
            if i == 1 {
                eprintln!("frame of {label}: {:.1?}", t.elapsed());
            }
            // a view a hair off, so that the frame is drawn again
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
    // one entity moved: one chunk built and uploaded again
    let h = *doc.drawing.blocks[&block].entities.keys().nth(doc.drawing.blocks[&block].entities.len() / 2).unwrap();
    doc.selection = [h].into();
    let t = Instant::now();
    doc.modify_selection("Move", |e| s2d_core::transform::transform(e, &s2d_core::transform::Similarity::translation(DVec2::new(1.0, 1.0))));
    let p = parts(doc.chunks(&block));
    let m = r.set_parts(&rs, 0, &p, None, None);
    wait(&rs);
    eprintln!("first: {} chunks in {chunked:.2?}, uploaded ({n}) in {upload:.2?}; one entity moved: {m} chunk built and uploaded in {:.2?}", p.len(), t.elapsed());
}
