//! How sumi-e's Models tab moves its camera: the same as sumi-designer's (`sumi_render::nav`), with the click kept for
//! the tools, which sumi-designer has no use for:
//! - A drag always moves the view, whatever the tool: left orbits, Ctrl + left turns the view where the camera
//!   stands, right or middle pans. A click that hardly moved is not a drag: it is the tool's (left: a point or a
//!   selection; right: Enter, or the last tool again).
//! - The wheel moves the camera toward the cursor and back; arrows, PageUp / PageDown and (when no command is being
//!   typed) W A S D move it while held (`sumi_render::nav`).

use sumi_render::camera::Orbit;
use sumi_render::nav::{self, Eye};

/// `MouseNav.Threshold`: pixels (Manhattan) a press must move to be a drag.
pub const THRESHOLD: f32 = 4.0;

/// A press that may become a drag of the view.
#[derive(Debug, Default)]
pub struct MouseNav {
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
    /// A button is pressed in the view: any may become a drag.
    pub fn press(&mut self, pos: egui::Pos2) {
        self.dragging = false;
        self.start = pos;
        self.last = pos;
        self.armed = true;
    }

    /// The mouse moved: true if it is dragging the view (the tool doesn't hear of it).
    pub fn moved(&mut self, pos: egui::Pos2) -> bool {
        if !self.armed {
            return false;
        }
        if (pos.x - self.start.x).abs() + (pos.y - self.start.y).abs() > THRESHOLD {
            self.dragging = true;
        }
        self.dragging
    }

    /// Released: true if it was a drag (the click doesn't count).
    pub fn release(&mut self) -> bool {
        let dragged = self.dragging;
        self.armed = false;
        self.dragging = false;
        dragged
    }

    /// One frame of the mouse over the view (`resp`): presses, drags and releases. What happened: the camera moved,
    /// and a click (a press in the view released without dragging it), which is the tool's.
    pub fn frame(&mut self, cam: &mut Orbit, ui: &egui::Ui, resp: &egui::Response) -> Events {
        let (pressed, released, down, pos, ctrl) = ui.input(|i| {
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
                i.modifiers.command,
            )
        });
        let mut ev = Events::default();
        let Some(pos) = pos else { return ev };
        if (pressed.left || pressed.right || pressed.middle) && resp.hovered() {
            self.press(pos);
            self.held = Some(pressed);
        }
        if self.armed && pos != self.last && self.moved(pos) {
            let (dx, dy) = ((pos.x - self.last.x) as f64, (pos.y - self.last.y) as f64);
            let h = resp.rect.height() as f64;
            if down.left && !down.right && !down.middle {
                if ctrl {
                    cam.look(dx, dy);
                } else {
                    cam.rotate(dx, dy);
                }
            } else {
                cam.pan(dx, dy, h);
            }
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

/// The wheel over the view: toward the cursor and back. True if the camera moved.
pub fn wheel(cam: &mut Orbit, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect, vp: glam::DMat4) -> bool {
    nav::wheel(Eye::Orbit(cam), ui, resp, rect, vp)
}

/// The keys held that move the camera; `letters` false while a command is being typed or a tool waits for one.
pub fn keys(cam: &mut Orbit, ctx: &egui::Context, rect: egui::Rect, vp: glam::DMat4, letters: bool) -> bool {
    nav::keys_with(Eye::Orbit(cam), ctx, rect, vp, letters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_that_hardly_moved_is_the_tools_and_a_drag_is_the_views() {
        let mut m = MouseNav::default();
        let p = |x, y| egui::pos2(x, y);
        m.press(p(100.0, 100.0));
        assert!(!m.moved(p(102.0, 101.0)) && !m.release(), "a click that hardly moved is still a click");
        m.press(p(100.0, 100.0));
        assert!(m.moved(p(120.0, 100.0)) && m.release(), "dragged: the view moves and the click does not count");
        assert!(!m.moved(p(500.0, 0.0)), "nothing pressed, nothing dragged");
    }
}
