//! La vista 3D de la suite, compartida por sumi-designer y sumi-e (sacada de `sumi-designer/sumi-app`, una sola copia
//! para ambos): `render` dibuja mallas con texturas, sombras, oclusión ambiental, y tintes de selección y resaltado en
//! una textura que muestra egui; `camera` tiene las cámaras orbital, de planta y de recorrido y el rayo de selección.

pub mod camera;
pub mod nav;
pub mod render;
pub mod view;
