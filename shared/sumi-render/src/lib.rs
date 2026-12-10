//! The suite's 3D view, shared by sumi-designer and sumi-e (moved out of `sumi-designer/sumi-app`, one copy for
//! both): `render` draws meshes with textures, shadows, ambient occlusion, selection and hover tints into a
//! texture egui shows; `camera` holds the orbit, plan and walk cameras and the picking ray.

pub mod camera;
pub mod nav;
pub mod render;
pub mod view;
