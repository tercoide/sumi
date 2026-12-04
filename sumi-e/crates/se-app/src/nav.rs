//! How sumi-e's Models tab moves its camera: Gambas sumi-e's `MouseNav` (which button moves the view) and
//! `glCamera` (how it moves). sumi-designer has its own (its `nav`); only the camera's data (`Orbit`) is shared.
//! - Selecting: left on nothing + drag orbits, right on nothing + drag pans; on an entity no button navigates.
//! - With a tool: the left button is the tool's; right + drag pans (right without moving is Enter).
//! - Orbit mode (F5): left + drag orbits and right + drag pans, over anything.
//! - Middle + drag always pans; left and right together dolly with the vertical drag.
//! - A click that hardly moved is still a click: the drag starts past `THRESHOLD` pixels.
//! - The wheel zooms: the distance to the target shrinks 10 % a notch (`glCamera.Zoom`).

use glam::DVec3;
use sumi_render::camera::Orbit;

/// `MouseNav.Threshold`: pixels (Manhattan) a press must move to be a drag.
pub const THRESHOLD: f32 = 4.0;
/// `glCamera.OrbitSpeed`: degrees per pixel.
const ORBIT_SPEED: f64 = 0.4;
/// `glCamera.PanSpeed`.
const PAN_SPEED: f64 = 1.0;
/// `glCamera.ZoomSpeed`: fraction of the distance per wheel notch.
const ZOOM_SPEED: f64 = 0.1;
const MIN_PITCH: f64 = -89.0;
const MAX_PITCH: f64 = 89.0;
const MIN_DISTANCE: f64 = 0.01;

/// `MouseNav`'s state: a press that may become a drag of the view.
#[derive(Debug, Default)]
pub struct MouseNav {
    /// Orbit mode (`MouseNav.Orbit`): the tool waits while the view moves.
    pub orbit: bool,
    armed: bool,
    dragging: bool,
    start: egui::Pos2,
    last: egui::Pos2,
    /// The buttons of a press in the view, until they are let go.
    held: Option<Buttons>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Buttons {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
}

impl MouseNav {
    /// A button is pressed (`MouseNav.Press`). `selecting`: the tool is the selection; `on_something`: an
    /// entity, a grip or a selection box half made is under the mouse. True if this press may navigate.
    pub fn press(&mut self, b: Buttons, selecting: bool, on_something: bool, pos: egui::Pos2) -> bool {
        self.dragging = false;
        self.start = pos;
        self.last = pos;
        self.armed = if b.middle {
            true
        } else if self.orbit {
            b.left || b.right
        } else if selecting {
            (b.left || b.right) && !on_something
        } else {
            b.right
        };
        self.armed
    }

    /// The mouse moved (`MouseNav.Moved`): true if it is dragging the view (the tool doesn't hear of it).
    pub fn moved(&mut self, pos: egui::Pos2) -> bool {
        if !self.armed {
            return false;
        }
        if (pos.x - self.start.x).abs() + (pos.y - self.start.y).abs() > THRESHOLD {
            self.dragging = true;
        }
        self.dragging
    }

    /// Released (`MouseNav.Release`): true if it was a drag (the click doesn't count).
    pub fn release(&mut self) -> bool {
        let dragged = self.dragging;
        self.armed = false;
        self.dragging = false;
        dragged
    }

    /// One frame of the mouse over the view (`resp`): presses, drags and releases, as fModels' MouseDown /
    /// MouseMove / MouseUp do with `MouseNav` and `glCamera`. `selecting` and `on_something` as `press` takes
    /// them. What happened: the camera moved, and a click (a press in the view released without dragging it),
    /// which is the tool's.
    pub fn frame(&mut self, cam: &mut Orbit, ui: &egui::Ui, resp: &egui::Response, selecting: bool, on_something: bool) -> Events {
        let (pressed, released, down, pos) = ui.input(|i| {
            let p = &i.pointer;
            let which = |f: &dyn Fn(egui::PointerButton) -> bool| Buttons {
                left: f(egui::PointerButton::Primary),
                right: f(egui::PointerButton::Secondary),
                middle: f(egui::PointerButton::Middle),
            };
            (
                which(&|b| p.button_pressed(b)),
                p.any_released(),
                which(&|b| p.button_down(b)),
                p.latest_pos(),
            )
        });
        let mut ev = Events::default();
        let Some(pos) = pos else { return ev };
        if (pressed.left || pressed.right || pressed.middle) && resp.hovered() {
            self.press(pressed, selecting, on_something, pos);
            self.held = Some(pressed);
        }
        if self.armed && pos != self.last && self.moved(pos) {
            // glCamera.MouseMove: from where the mouse was last
            let (dx, dy) = ((pos.x - self.last.x) as f64, (pos.y - self.last.y) as f64);
            mouse_move(cam, down, dx, dy);
            self.last = pos;
            ev.moved = true;
        }
        if released && !(down.left || down.right || down.middle) {
            let dragged = self.release();
            if let Some(b) = self.held.take() {
                if !dragged {
                    ev.click = Some((b, pos));
                }
            }
        }
        ev
    }
}

/// What the mouse did in a frame.
#[derive(Debug, Default, Clone, Copy)]
pub struct Events {
    /// The camera moved.
    pub moved: bool,
    /// A click: the buttons pressed, and where it was let go.
    pub click: Option<(Buttons, egui::Pos2)>,
}

/// `glCamera.MouseMove`: what a drag of (dx, dy) pixels does with the buttons held.
pub fn mouse_move(cam: &mut Orbit, b: Buttons, dx: f64, dy: f64) {
    if b.left && !b.right {
        orbit(cam, dx * ORBIT_SPEED, dy * ORBIT_SPEED);
    } else if b.right && !b.left {
        pan(cam, dx, dy);
    } else if b.middle {
        pan(cam, dx, dy);
    } else if b.left && b.right {
        zoom(cam, -dy * 0.05);
    }
}

/// `glCamera.Orbit`: degrees around the vertical and up, the pitch within +-89.
pub fn orbit(cam: &mut Orbit, d_yaw: f64, d_pitch: f64) {
    cam.yaw += d_yaw.to_radians();
    cam.pitch = (cam.pitch + d_pitch.to_radians()).clamp(MIN_PITCH.to_radians(), MAX_PITCH.to_radians());
}

/// `glCamera.Pan`: the target along the screen's right and up, scaled by the distance.
pub fn pan(cam: &mut Orbit, dx: f64, dy: f64) {
    let scale = cam.distance * PAN_SPEED * 0.002;
    let right = DVec3::new(cam.yaw.cos(), 0.0, -cam.yaw.sin());
    let view = (cam.target - cam.eye()).normalize_or_zero();
    let up = right.cross(view).normalize_or_zero();
    cam.target += -right * dx * scale + up * dy * scale;
}

/// `glCamera.Zoom`: positive is in.
pub fn zoom(cam: &mut Orbit, delta: f64) {
    cam.distance = (cam.distance * (1.0 - delta * ZOOM_SPEED)).max(MIN_DISTANCE);
}

/// Wheel notches in this frame (Gambas' `Mouse.Delta`, + forward): a line is one, 40 points one, a page ten.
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

/// The wheel over the view (`glCamera.MouseWheel`). True if the camera moved.
pub fn wheel(cam: &mut Orbit, ui: &egui::Ui, resp: &egui::Response) -> bool {
    if !resp.hovered() {
        return false;
    }
    let n = ui.input(|i| wheel_notches(&i.events));
    if n == 0.0 {
        return false;
    }
    zoom(cam, n);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(left: bool, right: bool, middle: bool) -> Buttons {
        Buttons { left, right, middle }
    }

    const O: egui::Pos2 = egui::pos2(0.0, 0.0);

    /// Gambas sumi-e's smoke test of `MouseNav` (`Tests/SmokeTest.module`), case by case.
    #[test]
    fn mouse_nav_as_gambas() {
        let mut m = MouseNav::default();
        let p = |x, y| egui::pos2(x, y);
        assert!(m.press(b(true, false, false), true, false, p(100.0, 100.0)), "selecting: left on nothing can orbit");
        assert!(!m.moved(p(102.0, 101.0)) && !m.release(), "a click that hardly moved is still a click");
        m.press(b(true, false, false), true, false, p(100.0, 100.0));
        assert!(m.moved(p(120.0, 100.0)) && m.release(), "dragged: the view moves and the click does not count");
        assert!(m.press(b(false, true, false), true, false, O), "selecting: right on nothing can pan");
        m.release();
        assert!(!m.press(b(true, false, false), true, true, O) && !m.moved(p(50.0, 50.0)) && !m.release(), "left on an entity selects");
        assert!(!m.press(b(false, true, false), true, true, O) && !m.moved(p(50.0, 50.0)) && !m.release(), "right on an entity repeats the tool");
        assert!(!m.press(b(true, false, false), false, false, O), "with a tool the left button is the tool's");
        m.release();
        assert!(m.press(b(false, true, false), false, true, O) && !m.release(), "with a tool, right without moving is Enter");
        m.press(b(false, true, false), false, true, O);
        assert!(m.moved(p(30.0, 0.0)) && m.release(), "and dragged it pans");
        assert!(m.press(b(false, false, true), true, true, O), "the middle button always pans");
        m.release();
        m.orbit = true;
        assert!(m.press(b(true, false, false), false, true, O) && m.moved(p(40.0, 0.0)) && m.release(), "orbit mode: left drag, even on an entity");
        assert!(m.press(b(false, true, false), false, true, O) && m.moved(p(40.0, 0.0)) && m.release(), "and right drag pans");
    }

    #[test]
    fn camera_moves_as_gl_camera() {
        let mut c = Orbit { target: DVec3::ZERO, yaw: 45f64.to_radians(), pitch: 20f64.to_radians(), distance: 100.0, ..Default::default() };
        zoom(&mut c, 1.0);
        assert!((c.distance - 90.0).abs() < 1e-9);
        orbit(&mut c, 10.0, 200.0);
        assert!((c.yaw.to_degrees() - 55.0).abs() < 1e-9 && (c.pitch.to_degrees() - 89.0).abs() < 1e-9);
        // a pan to the right moves the target to the camera's left (the scene follows the mouse)
        let mut c = Orbit { target: DVec3::ZERO, yaw: 0.0, pitch: 0.0, distance: 100.0, ..Default::default() };
        pan(&mut c, 10.0, 0.0);
        assert!((c.target - DVec3::new(-2.0, 0.0, 0.0)).length() < 1e-9);
        pan(&mut c, 0.0, 10.0);
        assert!((c.target.y - 2.0).abs() < 1e-9, "{:?}", c.target);
    }
}
