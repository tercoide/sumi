//! Cómo las pestañas de Modelos de la suite mueven la cámara (sumi-designer y sumi-e lo comparten).
//! - Arrastre: el izquierdo orbita alrededor del objetivo, Ctrl (Cmd en macOS) + izquierdo gira la vista donde está la
//!   cámara, cualquier otro botón desplaza; caminando (una cámara [`Walk`]), cualquier arrastre mira alrededor.
//! - Rueda: la cámara se mueve hacia el cursor o se aleja (lo que está bajo el cursor sigue bajo él), 0,2 m por muesca,
//!   Mayús 4 muescas, así atraviesa paredes; caminando, camina.
//! - Teclas: las flechas vuelan adelante / atrás y de lado, RePág / AvPág arriba y abajo; W / S sostenidas se mueven
//!   hacia el cursor (derecho adelante fuera de la vista) y hacia atrás, A / D de lado, 3 m/s; Mayús es 3 veces más
//!   rápido; no con Ctrl o Alt sostenidas (esos son comandos). Caminando: las flechas o W / S caminan, A / D dan un
//!   paso al costado, Izquierda / Derecha giran.

use glam::{DMat4, DVec3};

use crate::camera::{self, Orbit, Walk};

/// La cámara que se mueve.
pub enum Eye<'a> {
    Orbit(&'a mut Orbit),
    Walk(&'a mut Walk),
}

/// Un punto del rectángulo de la vista en coordenadas de dispositivo normalizadas (-1..1, y arriba).
pub fn ndc(rect: egui::Rect, pos: egui::Pos2) -> (f64, f64) {
    (
        ((pos.x - rect.left()) / rect.width() * 2.0 - 1.0) as f64,
        (1.0 - (pos.y - rect.top()) / rect.height() * 2.0) as f64,
    )
}

/// Muescas de la rueda en este cuadro, de los eventos propios de la rueda (no el desplazamiento suavizado, que Mayús
/// puede girar de lado): una línea es una, 40 puntos una, una página diez.
pub fn wheel_notches(events: &[egui::Event]) -> f64 {
    let mut n = 0.0;
    for e in events {
        if let egui::Event::MouseWheel { unit, delta, .. } = e {
            let d = if delta.y.abs() >= delta.x.abs() { delta.y } else { delta.x } as f64;
            n += match unit {
                egui::MouseWheelUnit::Line => d,
                egui::MouseWheelUnit::Point => d / 40.0,
                egui::MouseWheelUnit::Page => d * 10.0,
            };
        }
    }
    n
}

/// Un arrastre sobre la vista (`resp`, la respuesta de la vista). Verdadero si la cámara se movió.
pub fn drag(eye: Eye, ui: &egui::Ui, resp: &egui::Response) -> bool {
    if !resp.dragged() {
        return false;
    }
    let d = resp.drag_delta();
    let (dx, dy) = (d.x as f64, d.y as f64);
    if dx == 0.0 && dy == 0.0 {
        return false;
    }
    let primary = resp.dragged_by(egui::PointerButton::Primary);
    match eye {
        Eye::Walk(w) => w.look(dx, dy),
        Eye::Orbit(o) if primary && ui.input(|i| i.modifiers.command) => o.look(dx, dy),
        Eye::Orbit(o) if primary => o.rotate(dx, dy),
        Eye::Orbit(o) => o.pan(dx, dy, resp.rect.height() as f64),
    }
    true
}

/// La rueda sobre la vista; `vp` es la proyección por la vista, `rect` dónde se muestra. Verdadero si la cámara se
/// movió.
pub fn wheel(eye: Eye, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect, vp: DMat4) -> bool {
    if !resp.hovered() {
        return false;
    }
    match eye {
        Eye::Orbit(o) => {
            let notches = ui.input(|i| wheel_notches(&i.events));
            let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else { return false };
            if notches == 0.0 {
                return false;
            }
            let (nx, ny) = ndc(rect, pos);
            let (_, dir) = camera::ray(vp, nx, ny);
            let n = notches * if ui.input(|i| i.modifiers.shift) { 4.0 } else { 1.0 };
            o.dolly(dir, 0.2 * n);
            true
        }
        Eye::Walk(w) => {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y) as f64;
            if scroll == 0.0 {
                return false;
            }
            w.walk(scroll * 0.004, 0.0);
            true
        }
    }
}

/// Las teclas que mueven la cámara mientras se sostienen; llamar cada cuadro en que se muestra la vista. Verdadero si
/// se movió (pedir otro cuadro: el movimiento sigue mientras la tecla está abajo).
pub fn keys(eye: Eye, ctx: &egui::Context, rect: egui::Rect, vp: DMat4) -> bool {
    keys_with(eye, ctx, rect, vp, true)
}

/// Como [`keys`]; `letters` falso deja W A S D (y las del recorrido) en paz, para un programa que escribe comandos.
pub fn keys_with(eye: Eye, ctx: &egui::Context, rect: egui::Rect, vp: DMat4, letters: bool) -> bool {
    let l = if letters { 1.0 } else { 0.0 };
    let k = |i: &egui::InputState, a: egui::Key, b: egui::Key| (i.key_down(a) as i32 - i.key_down(b) as i32) as f64;
    match eye {
        Eye::Walk(w) => {
            let (dt, fwd, side, turn) = ctx.input(|i| {
                let dt = i.stable_dt.min(0.1) as f64 * if i.modifiers.shift { 3.0 } else { 1.0 };
                let fwd = (((i.key_down(egui::Key::ArrowUp) || (letters && i.key_down(egui::Key::W))) as i32)
                    - ((i.key_down(egui::Key::ArrowDown) || (letters && i.key_down(egui::Key::S))) as i32)) as f64;
                (dt, fwd, l * k(i, egui::Key::D, egui::Key::A), k(i, egui::Key::ArrowRight, egui::Key::ArrowLeft))
            });
            if fwd == 0.0 && side == 0.0 && turn == 0.0 {
                return false;
            }
            let step = 1.4 * dt;
            w.walk(fwd * step, side * step);
            w.yaw += turn * dt * 1.2;
            true
        }
        Eye::Orbit(o) => {
            let (dt, fwd, side, rise, ws, ad, pointer) = ctx.input(|i| {
                let on = if !i.modifiers.command && !i.modifiers.alt { 1.0 } else { 0.0 };
                (
                    i.stable_dt.min(0.1) as f64 * if i.modifiers.shift { 3.0 } else { 1.0 },
                    on * k(i, egui::Key::ArrowUp, egui::Key::ArrowDown),
                    on * k(i, egui::Key::ArrowRight, egui::Key::ArrowLeft),
                    on * k(i, egui::Key::PageUp, egui::Key::PageDown),
                    on * l * k(i, egui::Key::W, egui::Key::S),
                    on * l * k(i, egui::Key::D, egui::Key::A),
                    i.pointer.hover_pos().filter(|p| rect.contains(*p)),
                )
            });
            let mut moved = false;
            if fwd != 0.0 || side != 0.0 || rise != 0.0 {
                let step = o.fly_speed() * dt;
                o.fly(fwd * step, side * step, rise * step);
                moved = true;
            }
            if ws != 0.0 || ad != 0.0 {
                let ahead = (o.target - o.eye()).normalize_or_zero();
                let toward = pointer.map(|p| {
                    let (nx, ny) = ndc(rect, p);
                    camera::ray(vp, nx, ny).1
                });
                let step = 3.0 * dt;
                o.dolly(toward.unwrap_or(ahead), ws * step);
                o.dolly(ahead.cross(DVec3::Y), ad * step);
                moved = true;
            }
            moved
        }
    }
}
