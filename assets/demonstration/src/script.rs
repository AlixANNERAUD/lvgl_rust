//! The scripted pointer: one position and button state for each frame.

/// The state of the pointer during one frame.
#[derive(Clone, Copy)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
    pub down: bool,
    /// False until the pointer first moves: the indicator is hidden.
    pub visible: bool,
}

/// The points of the screen that the script touches.
pub struct Controls {
    pub switch: (i32, i32),
    pub slider_from: (i32, i32),
    pub slider_to: (i32, i32),
    pub arc_from: (i32, i32),
    pub arc_via: (i32, i32),
    pub arc_to: (i32, i32),
    pub button: (i32, i32),
}

/// Where the pointer rests before and after the sequence.
const REST: (i32, i32) = (410, 300);

pub struct Script {
    steps: Vec<Pointer>,
    current: Pointer,
}

impl Script {
    /// The sequence of the demonstration: tap the switch, drag the slider,
    /// drag the arc, press the button.
    pub fn demonstration(controls: &Controls) -> Vec<Pointer> {
        let mut script = Script {
            steps: Vec::new(),
            current: Pointer {
                x: REST.0,
                y: REST.1,
                down: false,
                visible: false,
            },
        };
        script.hold(12);
        script.travel(controls.switch, 12);
        script.tap(4);
        script.hold(12);

        script.travel(controls.slider_from, 10);
        script.press(2);
        script.travel(controls.slider_to, 22);
        script.release(1);
        script.hold(8);

        script.travel(controls.arc_from, 12);
        script.press(2);
        script.travel(controls.arc_via, 10);
        script.travel(controls.arc_to, 10);
        script.release(1);
        script.hold(8);

        script.travel(controls.button, 12);
        script.tap(4);
        // Read the result, then leave the way the pointer came.
        script.hold(24);
        script.travel(REST, 10);
        script.hold(10);
        script.steps
    }

    fn hold(&mut self, frames: u32) {
        for _ in 0..frames {
            self.steps.push(self.current);
        }
    }

    /// Moves in a straight line, slowly at both ends (smoothstep).
    fn travel(&mut self, to: (i32, i32), frames: u32) {
        let from = (self.current.x, self.current.y);
        self.current.visible = true;
        for frame in 1..=frames {
            let t = frame as f64 / frames as f64;
            let eased = t * t * (3.0 - 2.0 * t);
            self.current.x = from.0 + ((to.0 - from.0) as f64 * eased).round() as i32;
            self.current.y = from.1 + ((to.1 - from.1) as f64 * eased).round() as i32;
            self.steps.push(self.current);
        }
    }

    fn press(&mut self, frames: u32) {
        self.current.down = true;
        self.hold(frames);
    }

    fn release(&mut self, frames: u32) {
        self.current.down = false;
        self.hold(frames);
    }

    fn tap(&mut self, frames: u32) {
        self.press(frames);
        self.release(1);
    }
}
