//! The role, domain and fidelity of LarpCity translator options. The search
//! space combines supported performance settings and leaves host and workaround
//! settings fixed. A point is named by the translator's own
//! canonical settings (`emit::Options::digest`): two spellings of one setting are one
//! point.

use crate::strategy::Strategy;
use crate::translate::{self, Variant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A strategy of the translator that may change the card's time: searched.
    Lever,
    /// A workaround of a driver fault or a format choice: kept at its default.
    Workaround,
    /// What the host told the translator: kept.
    Host,
    /// A debugging switch: kept.
    Diagnostic,
}

#[derive(Debug)]
pub struct Value {
    pub text: &'static str,
    /// The translation keeps the console's bits (under the caveat of `note`, if any).
    pub exact: bool,
    pub note: &'static str,
}

#[derive(Debug)]
pub struct Switch {
    pub name: &'static str,
    pub role: Role,
    /// The game can take a value for some programs alone (a list of hashes).
    pub per_program: bool,
    /// The first is the default, written by leaving the variable unset.
    pub values: &'static [Value],
    pub why: &'static str,
}

const fn exact(text: &'static str, note: &'static str) -> Value {
    Value {
        text,
        exact: true,
        note,
    }
}

const fn inexact(text: &'static str, note: &'static str) -> Value {
    Value {
        text,
        exact: false,
        note,
    }
}

const DEFAULT_ONLY: &[Value] = &[exact("default", "")];

const fn kept(name: &'static str, role: Role, why: &'static str) -> Switch {
    Switch {
        name,
        role,
        per_program: false,
        values: DEFAULT_ONLY,
        why,
    }
}

const fn lever(name: &'static str, values: &'static [Value], why: &'static str) -> Switch {
    Switch {
        name,
        role: Role::Lever,
        per_program: false,
        values,
        why,
    }
}

/// LarpCity options with enough information to classify their safe use.
pub const SWITCHES: [Switch; 14] = [
    kept("LARP_BVH_FENCES", Role::Workaround, "keeps UAV atomics coherent"),
    kept("LARP_COHERENT_VIEWS", Role::Workaround, "keeps views coherent where required"),
    kept("LARP_DEFER_DISCARDS", Role::Workaround, "works around a shader compiler fault"),
    kept("LARP_HEAP_FIRST_LANE", Role::Workaround, "works around an AMD pixel shader compiler fault"),
    kept("LARP_HOST_FLOAT", Role::Host, "uses the host's supported float optimizations"),
    kept("LARP_HOST_WAVE", Role::Host, "uses the selected device wave size"),
    lever(
        "LARP_JOIN_EDGES",
        &[exact("0", ""), exact("1", "")],
        "removes empty edge blocks",
    ),
    lever(
        "LARP_LOOP_EXIT",
        &[exact("0", ""), inexact("1", "differs when a lane reaches the iteration limit")],
        "a loop latch leaves through the loop's exit",
    ),
    kept("LARP_LOOP_REPORT", Role::Diagnostic, "reports loops that reach the iteration limit"),
    kept("LARP_MESH_EDGE_FLAGS", Role::Workaround, "controls mesh output format"),
    kept("LARP_NO_LIVE_QUADS", Role::Workaround, "works around killed-lane driver faults"),
    kept("LARP_PS_KEEP_WATERFALL", Role::Workaround, "preserves the pixel shader resource loop"),
    kept("LARP_SHADER_LOOP_LIMIT", Role::Diagnostic, "sets the iteration limit in diagnostic builds"),
    lever(
        "LARP_SHADER_OPT",
        &[
            exact("127", "upstream defaults"),
            exact("0", "no clean-up passes"),
            exact("255", "enable handle hoisting"),
            exact("639", "enable guarded load reuse"),
            exact("767", "enable both opt-in passes"),
        ],
        "shader clean-up passes",
    ),
];

fn default_of(name: &str) -> &'static str {
    SWITCHES
        .iter()
        .find(|s| s.name == name)
        .map_or("default", |s| s.values[0].text)
}

#[derive(Debug)]
pub struct Dim {
    pub switch: &'static Switch,
    pub values: Vec<&'static Value>,
}

/// A value index for each dimension; all zeros is `base`.
pub type Point = Vec<usize>;

#[derive(Debug)]
pub struct Space {
    pub dims: Vec<Dim>,
    /// Every valid point, `base` first.
    pub points: Vec<Point>,
    pub inexact: bool,
    /// The switches kept at their default, and why.
    pub kept: Vec<(&'static str, &'static str)>,
}

impl Space {
    /// The space of the exact values (all values with `inexact`).
    pub fn new(inexact: bool) -> Space {
        let mut dims = Vec::new();
        let mut kept = Vec::new();
        for switch in &SWITCHES {
            let values: Vec<&Value> = switch
                .values
                .iter()
                .enumerate()
                .filter(|(n, v)| *n == 0 || v.exact || inexact)
                .map(|(_, v)| v)
                .collect();
            let left = match () {
                _ if switch.role != Role::Lever => Some(switch.why),
                _ if values.len() < 2 => Some("inexact values only: the study apart (--inexact)"),
                _ => None,
            };
            match left {
                Some(why) => kept.push((switch.name, why)),
                None => dims.push(Dim { switch, values }),
            }
        }
        let mut space = Space {
            dims,
            points: Vec::new(),
            inexact,
            kept,
        };
        space.points = space.product();
        space
    }

    fn product(&self) -> Vec<Point> {
        let mut points = vec![Vec::new()];
        for dim in &self.dims {
            points = points
                .into_iter()
                .flat_map(|p| (0..dim.values.len()).map(move |v| [p.as_slice(), &[v]].concat()))
                .collect();
        }
        points
    }

    /// The text of switch `name` at `point`: its default where it is not searched.
    pub fn value(&self, point: &Point, name: &str) -> &'static str {
        let dim = self.dims.iter().position(|d| d.switch.name == name);
        match dim {
            Some(d) => self.dims[d].values[point[d]].text,
            None => default_of(name),
        }
    }

    /// The dimensions `point` moves from their default.
    pub fn changed(&self, point: &Point) -> Vec<usize> {
        (0..self.dims.len()).filter(|&d| point[d] != 0).collect()
    }

    /// The variables `point` sets: its values but the defaults.
    pub fn env(&self, point: &Point) -> Vec<(String, String)> {
        self.changed(point)
            .into_iter()
            .map(|d| {
                let dim = &self.dims[d];
                (
                    dim.switch.name.to_owned(),
                    dim.values[point[d]].text.to_owned(),
                )
            })
            .collect()
    }

    /// `base`, or the variables `point` sets as `KEY=VALUE` by spaces.
    pub fn label(&self, point: &Point) -> String {
        let env = self.env(point);
        if env.is_empty() {
            return "base".to_owned();
        }
        let set: Vec<String> = env.iter().map(|(k, v)| format!("{k}={v}")).collect();
        set.join(" ")
    }

    pub fn exact(&self, point: &Point) -> bool {
        (0..self.dims.len()).all(|d| self.dims[d].values[point[d]].exact)
    }

    /// What to know of the values `point` takes.
    pub fn notes(&self, point: &Point) -> Vec<String> {
        self.changed(point)
            .into_iter()
            .map(|d| (self.dims[d].switch.name, self.dims[d].values[point[d]]))
            .filter(|(_, v)| !v.note.is_empty())
            .map(|(name, v)| format!("{name}={}: {}", v.text, v.note))
            .collect()
    }

    /// Whether the game can take `point` for one program alone: every switch it
    /// moves takes a list of programs.
    pub fn per_program(&self, point: &Point) -> bool {
        self.changed(point)
            .iter()
            .all(|&d| self.dims[d].switch.per_program)
    }

    /// The points that move one switch from its default, in the dimensions' order.
    pub fn singles(&self) -> Vec<usize> {
        (0..self.points.len())
            .filter(|&n| self.changed(&self.points[n]).len() == 1)
            .collect()
    }

    /// Each point as the translator takes it: its switches alone, and the host model
    /// and the lab's own variables `shell` gives (`translate::variant`).
    pub fn variants(&self, shell: &dyn Fn(&str) -> Option<String>) -> Vec<Variant> {
        self.points
            .iter()
            .map(|point| {
                let strategy = Strategy {
                    name: self.label(point),
                    env: self.env(point),
                };
                let vars = translate::strategy_vars(&strategy, shell);
                translate::variant(Some(&strategy.name), &vars)
            })
            .collect()
    }
}
