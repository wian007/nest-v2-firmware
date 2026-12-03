// What to switch: heating, cooling, the fan, the reversing valve of a heat pump and second stages,
// from the mode, the targets, the room and the equipment there is (docs/hvac.md). Pure logic: the
// main loop feeds it the room temperature once a second and sends the outputs to the backplate.
//
// Conventional system: W1 heat stage 1, W2 heat stage 2, Y1 cool stage 1, Y2 cool stage 2, G fan
// (on with cooling; a furnace runs its own fan while it heats).
// Heat pump (an O/B wire): Y1/Y2 are the compressor for heating and cooling, O/B chooses the
// direction (O: energized for cooling, B: energized for heating), W1/W2 are auxiliary heat; G
// runs with the compressor.
// The EU backplate has one output only, the Heat Link, which is "heat stage 1".
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Off,
    Heat,
    Cool,
    /// heat below the heat target, cool above the cool target
    Auto,
}
impl Mode {
    pub fn parse(s: &str) -> Mode {
        match s {
            "heat" => Mode::Heat,
            "cool" => Mode::Cool,
            "auto" | "heat_cool" => Mode::Auto,
            _ => Mode::Off,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Heat => "heat",
            Mode::Cool => "cool",
            Mode::Auto => "auto",
        }
    }
}

/// What is connected (from the wires the backplate reports, or the EU Heat Link).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Equipment {
    pub heat1: bool,
    pub heat2: bool,
    pub cool1: bool,
    pub cool2: bool,
    pub fan: bool,
    /// an O/B wire: a heat pump
    pub ob: bool,
}
impl Equipment {
    /// The EU backplate with the Heat Link: heating, one stage.
    pub const HEAT_LINK: Equipment = Equipment { heat1: true, heat2: false, cool1: false, cool2: false, fan: false, ob: false };
    /// From MSG_WIRES (0x0004, 13 bytes): bit 0 of a byte is "the wire is there"; the byte index
    /// is also the circuit of 0x82 (docs/hvac.md): W1 0, Y1 1, G 2, O/B 3, W2 4, Y2 7.
    pub fn from_wires(w: &[u8]) -> Equipment {
        let has = |i: usize| w.get(i).map(|b| b & 1 != 0).unwrap_or(false);
        Equipment { heat1: has(0), cool1: has(1), fan: has(2), ob: has(3), heat2: has(4), cool2: has(7) }
    }
    /// Only W1 (the EU Heat Link, or a furnace without anything else): the plain heating control.
    pub fn heat_only(&self) -> bool {
        *self == Equipment::HEAT_LINK || (!self.cool1 && !self.fan && !self.ob && !self.heat2 && !self.cool2)
    }
    pub fn can_heat(&self) -> bool {
        self.heat1 || (self.ob && self.cool1)
    }
    pub fn can_cool(&self) -> bool {
        self.cool1
    }
    /// The modes this equipment allows.
    pub fn modes(&self) -> Vec<Mode> {
        let mut m = vec![Mode::Off];
        if self.can_heat() {
            m.push(Mode::Heat);
        }
        if self.can_cool() {
            m.push(Mode::Cool);
        }
        if self.can_heat() && self.can_cool() {
            m.push(Mode::Auto);
        }
        m
    }
}

/// The settings of the control (from /var/lib/j49/thermostat).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// heat target (also the target of mode heat), cool target
    pub heat_to: f32,
    pub cool_to: f32,
    /// fan always on (otherwise: with cooling, and with the compressor of a heat pump)
    pub fan_on: bool,
    /// the reversing valve is energized for heating (B) instead of for cooling (O)
    pub ob_heat: bool,
    pub hysteresis: f32,
    /// a second stage starts after the first ran this long and the room is still this far off,
    /// or at once when it is `stage2_now` off
    pub stage2_after: Duration,
    pub stage2_delta: f32,
    pub stage2_now: f32,
    /// a compressor (cooling, or a heat pump) stays off at least this long
    pub compressor_off: Duration,
}
impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: Mode::Off,
            heat_to: 20.0,
            cool_to: 24.0,
            fan_on: false,
            ob_heat: false,
            hysteresis: 0.3,
            stage2_after: Duration::from_secs(600),
            stage2_delta: 1.0,
            stage2_now: 2.0,
            compressor_off: Duration::from_secs(300),
        }
    }
}
/// The smallest distance between the heat and the cool target in mode auto.
pub const AUTO_GAP: f32 = 1.5;

/// The outputs, as logical switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Outputs {
    pub heat1: bool,
    pub heat2: bool,
    pub cool1: bool,
    pub cool2: bool,
    pub fan: bool,
    pub ob: bool,
}

impl Outputs {
    /// The circuits of 0x82 with their state, in the order one pass switches them on (off goes
    /// first, then O/B; docs/hvac.md): fan, stage 1, stage 2.
    pub fn circuits(&self) -> [(u8, bool); 6] {
        [(3, self.ob), (2, self.fan), (1, self.cool1), (0, self.heat1), (7, self.cool2), (4, self.heat2)]
    }
}

/// What the control is doing, for the display and Home Assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    Idle,
    Heating,
    Cooling,
    Fan,
    Off,
}
impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Action::Idle => "idle",
            Action::Heating => "heating",
            Action::Cooling => "cooling",
            Action::Fan => "fan",
            Action::Off => "off",
        }
    }
}

/// The state the control keeps between seconds.
#[derive(Clone, Debug, Default)]
pub struct Control {
    /// what is called for: 1 heat, -1 cool, 0 nothing; and since how long (seconds)
    pub call: i8,
    pub call_for: Duration,
    /// a second stage runs
    pub stage2: bool,
    /// seconds since the compressor stopped (None: it did not run since the start)
    pub compressor_idle: Option<Duration>,
    /// the reversing valve keeps its last position while nothing is called for
    pub ob: bool,
}

impl Control {
    /// One step of `dt`. `room`: the room temperature, None without a sensor.
    pub fn step(&mut self, s: &Settings, eq: &Equipment, room: Option<f32>, dt: Duration) -> (Outputs, Action, &'static str) {
        let compressor_ran = self.call != 0 && self.uses_compressor(eq);
        let Some(room) = room else {
            self.stop(compressor_ran);
            return (self.outputs(s, eq, false), Action::Idle, "no temperature");
        };
        let h = s.hysteresis;
        let (heat_ok, cool_ok) = match s.mode {
            Mode::Off => (false, false),
            Mode::Heat => (eq.can_heat(), false),
            Mode::Cool => (false, eq.can_cool()),
            Mode::Auto => (eq.can_heat(), eq.can_cool()),
        };
        // the cool target in mode auto is at least AUTO_GAP above the heat target
        let cool_to = if s.mode == Mode::Auto { s.cool_to.max(s.heat_to + AUTO_GAP) } else { s.cool_to };
        let mut want: i8 = match self.call {
            1 if heat_ok && room < s.heat_to + h => 1,
            -1 if cool_ok && room > cool_to - h => -1,
            _ if heat_ok && room <= s.heat_to - h => 1,
            _ if cool_ok && room >= cool_to + h => -1,
            _ => 0,
        };
        let mut reason = match want {
            1 => "below the heat target",
            -1 => "above the cool target",
            _ if s.mode == Mode::Off => "mode off",
            _ => "within the band",
        };
        // never straight from heating to cooling or back: first everything off
        if want != 0 && self.call != 0 && want != self.call {
            want = 0;
            reason = "changing over";
        }
        // a compressor that stopped stays off for a while
        let needs_compressor = want == -1 || (want == 1 && eq.ob && eq.cool1);
        if needs_compressor && self.call == 0 {
            if let Some(idle) = self.compressor_idle {
                if idle < s.compressor_off {
                    want = 0;
                    reason = "waiting (compressor protection)";
                }
            }
        }
        if want != self.call {
            if self.call != 0 {
                self.stop(compressor_ran);
            }
            self.call = want;
            self.call_for = Duration::ZERO;
            if want != 0 && self.uses_compressor(eq) {
                self.compressor_idle = None;
            }
        } else {
            self.call_for += dt;
        }
        if self.call == 0 {
            if let Some(idle) = self.compressor_idle.as_mut() {
                *idle += dt;
            }
        }
        // second stage
        let off_by = match self.call {
            1 => s.heat_to - room,
            -1 => room - cool_to,
            _ => 0.0,
        };
        let has2 = match self.call {
            1 => eq.heat2 || (eq.ob && eq.cool1 && (eq.cool2 || eq.heat1)),
            -1 => eq.cool2,
            _ => false,
        };
        if !has2 || self.call == 0 {
            self.stage2 = false;
        } else if !self.stage2 && (off_by >= s.stage2_now || (self.call_for >= s.stage2_after && off_by >= s.stage2_delta)) {
            self.stage2 = true;
        } else if self.stage2 && off_by < h {
            self.stage2 = false;
        }
        let action = match self.call {
            1 => Action::Heating,
            -1 => Action::Cooling,
            _ if s.mode == Mode::Off => Action::Off,
            _ if s.fan_on && eq.fan => Action::Fan,
            _ => Action::Idle,
        };
        (self.outputs(s, eq, true), action, reason)
    }

    fn uses_compressor(&self, eq: &Equipment) -> bool {
        self.call == -1 || (self.call == 1 && eq.ob && eq.cool1)
    }
    fn stop(&mut self, compressor_ran: bool) {
        if compressor_ran {
            self.compressor_idle = Some(Duration::ZERO);
        }
        self.call = 0;
        self.call_for = Duration::ZERO;
        self.stage2 = false;
    }

    fn outputs(&mut self, s: &Settings, eq: &Equipment, sensor: bool) -> Outputs {
        let mut o = Outputs::default();
        let heat_pump = eq.ob && eq.cool1;
        match self.call {
            1 if heat_pump => {
                // the compressor heats; the second stage is Y2 when there is one, else aux heat
                o.cool1 = true;
                o.cool2 = self.stage2 && eq.cool2;
                o.heat1 = self.stage2 && !eq.cool2 && eq.heat1;
                self.ob = s.ob_heat; // B energized for heat, O not
            }
            1 => {
                o.heat1 = eq.heat1;
                o.heat2 = self.stage2 && eq.heat2;
            }
            -1 => {
                o.cool1 = eq.cool1;
                o.cool2 = self.stage2 && eq.cool2;
                if heat_pump {
                    self.ob = !s.ob_heat; // O energized for cool
                }
            }
            _ => {}
        }
        o.ob = eq.ob && self.ob;
        // the fan: always on when asked (with a sensor or not), else with the compressor/cooling
        o.fan = eq.fan && (s.fan_on || o.cool1);
        let _ = sensor;
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const US: Equipment = Equipment { heat1: true, heat2: true, cool1: true, cool2: true, fan: true, ob: false };
    const HP: Equipment = Equipment { heat1: true, heat2: false, cool1: true, cool2: false, fan: true, ob: true };
    fn run(c: &mut Control, s: &Settings, eq: &Equipment, room: f32, secs: u64) -> (Outputs, Action, &'static str) {
        let mut last = c.step(s, eq, Some(room), Duration::from_secs(1));
        for _ in 1..secs {
            last = c.step(s, eq, Some(room), Duration::from_secs(1));
        }
        last
    }
    #[test]
    fn wires() {
        // EU Heat Link: W1, C, Rh
        let eu = Equipment::from_wires(&[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        assert!(eu.heat_only() && eu.heat1);
        let us = Equipment::from_wires(&[1, 1, 1, 0, 1, 0, 0, 1, 1, 1, 1, 0, 0]);
        assert_eq!(us, Equipment { heat1: true, cool1: true, fan: true, ob: false, heat2: true, cool2: true });
        assert!(!us.heat_only());
        assert!(Equipment::from_wires(&[0x81, 0, 0, 0]).heat1); // bit 7: a blown fuse, still there
    }
    #[test]
    fn modes_follow_the_equipment() {
        assert_eq!(Equipment::HEAT_LINK.modes(), vec![Mode::Off, Mode::Heat]);
        assert_eq!(US.modes(), vec![Mode::Off, Mode::Heat, Mode::Cool, Mode::Auto]);
        assert!(HP.can_heat() && HP.can_cool());
    }
    #[test]
    fn heat_link_heats_as_before() {
        let s = Settings { mode: Mode::Heat, heat_to: 20.0, ..Default::default() };
        let mut c = Control::default();
        let (o, a, _) = run(&mut c, &s, &Equipment::HEAT_LINK, 19.0, 1);
        assert!(o.heat1 && !o.cool1 && !o.fan && a == Action::Heating);
        let (o, _, _) = run(&mut c, &s, &Equipment::HEAT_LINK, 20.1, 1); // inside the band: on
        assert!(o.heat1);
        let (o, _, _) = run(&mut c, &s, &Equipment::HEAT_LINK, 20.4, 1);
        assert!(!o.heat1);
    }
    #[test]
    fn cooling_with_the_fan_and_compressor_protection() {
        let s = Settings { mode: Mode::Cool, cool_to: 24.0, ..Default::default() };
        let mut c = Control::default();
        let (o, a, _) = run(&mut c, &s, &US, 25.0, 1);
        assert!(o.cool1 && o.fan && !o.heat1 && a == Action::Cooling);
        let (o, _, _) = run(&mut c, &s, &US, 23.5, 1); // cool enough: off
        assert!(!o.cool1 && !o.fan);
        let (o, _, r) = run(&mut c, &s, &US, 25.0, 60); // warm again within 5 minutes: wait
        assert!(!o.cool1 && r == "waiting (compressor protection)");
        let (o, _, _) = run(&mut c, &s, &US, 25.0, 300);
        assert!(o.cool1);
    }
    #[test]
    fn second_stage() {
        let s = Settings { mode: Mode::Heat, heat_to: 21.0, ..Default::default() };
        let mut c = Control::default();
        let (o, _, _) = run(&mut c, &s, &US, 20.5, 1);
        assert!(o.heat1 && !o.heat2);
        let (o, _, _) = run(&mut c, &s, &US, 19.9, 601); // 1.1 off after 10 minutes
        assert!(o.heat2);
        let mut c = Control::default();
        let (o, _, _) = run(&mut c, &s, &US, 18.5, 1); // 2.5 off: at once
        assert!(o.heat1 && o.heat2);
    }
    #[test]
    fn auto_never_both_and_keeps_a_gap() {
        let s = Settings { mode: Mode::Auto, heat_to: 21.0, cool_to: 21.5, ..Default::default() };
        let mut c = Control::default();
        let (o, _, _) = run(&mut c, &s, &US, 22.0, 1); // cool target is 22.5 (gap): nothing
        assert!(!o.cool1 && !o.heat1);
        let (o, _, _) = run(&mut c, &s, &US, 23.0, 1);
        assert!(o.cool1);
        let (o, _, r) = run(&mut c, &s, &US, 20.0, 1); // suddenly cold: first off
        assert!(!o.cool1 && !o.heat1 && r == "changing over");
        let (o, _, _) = run(&mut c, &s, &US, 20.0, 1);
        assert!(o.heat1 && !o.cool1);
    }
    #[test]
    fn heat_pump_reversing_valve() {
        // O: energized for cooling
        let s = Settings { mode: Mode::Heat, heat_to: 21.0, ..Default::default() };
        let mut c = Control::default();
        let (o, _, _) = run(&mut c, &s, &HP, 20.0, 1);
        assert!(o.cool1 && o.fan && !o.ob && !o.heat1); // compressor heats, O off
        let (o, _, _) = run(&mut c, &s, &HP, 18.5, 1); // far off: aux heat (W1) as second stage
        assert!(o.cool1 && o.heat1);
        let s = Settings { mode: Mode::Cool, cool_to: 24.0, ..Default::default() };
        let mut c = Control::default();
        let (o, _, _) = run(&mut c, &s, &HP, 25.0, 1);
        assert!(o.cool1 && o.ob); // O energized for cooling
        // B: energized for heating
        let s = Settings { mode: Mode::Heat, heat_to: 21.0, ob_heat: true, ..Default::default() };
        let mut c = Control::default();
        let (o, _, _) = run(&mut c, &s, &HP, 20.0, 1);
        assert!(o.cool1 && o.ob);
    }
    #[test]
    fn fan_on_and_no_sensor() {
        let s = Settings { mode: Mode::Cool, fan_on: true, ..Default::default() };
        let mut c = Control::default();
        let (o, a, _) = run(&mut c, &s, &US, 22.0, 1);
        assert!(o.fan && !o.cool1 && a == Action::Fan);
        let (o, a, r) = c.step(&s, &US, None, Duration::from_secs(1));
        assert!(!o.cool1 && o.fan && a == Action::Idle && r == "no temperature");
    }
}
