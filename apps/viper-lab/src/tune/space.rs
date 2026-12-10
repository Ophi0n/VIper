//! The search space: every switch the translator reads (`larp_shader::SWITCHES`)
//! with its role and domain, whether each value translates the console's bits
//! exactly, the dependencies between switches, and the points (an assignment of a
//! value to each searched switch) they make. A point is named by the translator's own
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

const EXACT_FORMS: &[&str] = &["default", "or", "minabs"];

const H1: &str = "proved in the model; DXIL's Ubfe, Ibfe and Bfi as D3D11 defines them (H1)";

/// Every switch of `larp_shader::SWITCHES`, in its order.
pub const SWITCHES: [Switch; 26] = [
    Switch {
        name: "LARP_AMD_WIDEN",
        role: Role::Lever,
        per_program: true,
        values: &[
            exact("default", "the translator's list"),
            exact("off", "under the widening's hypothesis"),
            exact(
                "all",
                "under the widening's hypothesis; for one program, its own hash",
            ),
        ],
        why: "console wave64 compute programs widened on AMD",
    },
    kept(
        "LARP_BVH_FENCES",
        Role::Workaround,
        "fences of the BVH builder's atomics: a fault's workaround",
    ),
    kept(
        "LARP_DEFER_DISCARDS",
        Role::Workaround,
        "one exit for a pixel program's discards: a fault's workaround",
    ),
    lever(
        "LARP_FAST_LEGACY_MUL",
        &[
            exact("0", ""),
            inexact(
                "1",
                "the plain product: a zero factor's sign and infinities differ",
            ),
            inexact(
                "guarded",
                "plain where no factor comes from an operation that makes infinities",
            ),
        ],
        "the legacy product without its zero test",
    ),
    lever(
        "LARP_FMA_FORM",
        &[
            exact(
                "fmad",
                "exact where the driver fuses, which the owner's did not",
            ),
            inexact("fast", "fast-math flags: the driver may contract"),
            inexact("split", "two roundings"),
            exact("exact", "one rounding, through f64"),
        ],
        "the form of a console fused multiply-add",
    ),
    lever(
        "LARP_HALF_ROUND",
        &[
            exact("bits", ""),
            exact("add", "the same half for every input on a D3D12 host (z3)"),
        ],
        "the form of a conversion to an f16 to nearest even where no native one is used",
    ),
    kept(
        "LARP_HEAP_FIRST_LANE",
        Role::Workaround,
        "heap indices read as one value on AMD: a fault's workaround",
    ),
    kept(
        "LARP_HEAP_NONUNIFORM",
        Role::Workaround,
        "heap indices marked non-uniform: a driver crash's workaround",
    ),
    lever(
        "LARP_JOIN_EDGES",
        &[exact("1", ""), exact("0", "")],
        "empty edge blocks left out of the module",
    ),
    kept(
        "LARP_LANE32",
        Role::Workaround,
        "a wave32 pixel program's lane number below 32 on host waves of 64: a fix to measure",
    ),
    kept(
        "LARP_LEGACY_FMA",
        Role::Workaround,
        "GFX10.1's or GFX10.3's reading of the legacy multiply-adds: semantics, no lever",
    ),
    lever(
        "LARP_LEGACY_MUL_FORM",
        &[
            exact("default", "the host's form: minabs, or on RDNA 4"),
            exact("or", ""),
            exact("minabs", ""),
            inexact("masked", "-0 where the console gives +0"),
            inexact("fast", "fast-math flags"),
        ],
        "the zero test of the legacy product",
    ),
    lever(
        "LARP_LEGACY_MUL_PROOFS",
        &[
            exact("0", ""),
            exact("1", "zero tests proved unneeded left out"),
        ],
        "proofs that a legacy product needs no zero test",
    ),
    lever(
        "LARP_LOOP_EXIT",
        &[
            exact("1", ""),
            exact("0", "differs for a lane stopped by the iteration limit"),
        ],
        "a loop's latch leaves through the loop's exit",
    ),
    kept(
        "LARP_LOOP_REPORT",
        Role::Diagnostic,
        "the diagnostics build's loop report",
    ),
    kept(
        "LARP_MAD64_CARRY",
        Role::Workaround,
        "the carry of v_mad_u64_u32 compared on dwords: a driver fault's workaround",
    ),
    kept(
        "LARP_MESH_COUNTS",
        Role::Workaround,
        "mesh output counts: a format choice",
    ),
    kept(
        "LARP_MESH_EDGE_FLAGS",
        Role::Workaround,
        "mesh edge flags: a format choice",
    ),
    kept(
        "LARP_NATIVE_HALF_OPS",
        Role::Host,
        "what the host's half-float probe said",
    ),
    kept(
        "LARP_NO_LIVE_QUADS",
        Role::Workaround,
        "killed lanes leaving at the kill: a fault's workaround",
    ),
    kept(
        "LARP_OMOD",
        Role::Workaround,
        "the output modifier as RDNA 2 applies it under the title's MODE: semantics, no lever",
    ),
    lever(
        "LARP_SCALAR_MEMORY",
        &[
            exact("0", ""),
            inexact(
                "1",
                "exact only once directory entries cannot change under a list",
            ),
        ],
        "the title's memory read by scalar loads",
    ),
    kept(
        "LARP_SHADER_LOOP_LIMIT",
        Role::Diagnostic,
        "the diagnostics build's iteration limit",
    ),
    kept(
        "LARP_SHADER_OPT",
        Role::Diagnostic,
        "cleanup passes, all on: they isolate a fault, they are no lever",
    ),
    lever(
        "LARP_SYNTH_RULES",
        &[
            exact("off", ""),
            exact("bfe", H1),
            exact("bfm", H1),
            exact("mad24", ""),
            exact("med3", ""),
            exact("mul24", H1),
            exact("all", H1),
        ],
        "integer instructions lowered by VIper-Synth's proved rules, by family",
    ),
    lever(
        "LARP_WAVE_FLOW",
        &[
            exact("off", ""),
            exact("proven", "under a theorem not yet proved"),
        ],
        "lane-mask branches proven alike for any wave taken by the whole wave",
    ),
];

/// `(switch, value, other, values)`: `switch` at `value` (`*`: any but its default)
/// needs `other` at one of `values`. A switch the code never reads under the other's
/// value would only repeat a point.
pub const NEEDS: [(&str, &str, &str, &[&str]); 4] = [
    (
        "LARP_LEGACY_MUL_FORM",
        "*",
        "LARP_FAST_LEGACY_MUL",
        &["0", "guarded"],
    ),
    (
        "LARP_LEGACY_MUL_PROOFS",
        "*",
        "LARP_FAST_LEGACY_MUL",
        &["0", "guarded"],
    ),
    (
        "LARP_LEGACY_MUL_PROOFS",
        "*",
        "LARP_LEGACY_MUL_FORM",
        EXACT_FORMS,
    ),
    (
        "LARP_FAST_LEGACY_MUL",
        "guarded",
        "LARP_LEGACY_MUL_FORM",
        EXACT_FORMS,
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
    /// The space of the exact values (with `inexact`, of every value) on a host that
    /// is AMD (`amd`) or not.
    pub fn new(inexact: bool, amd: bool) -> Space {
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
                _ if switch.name == "LARP_AMD_WIDEN" && !amd => Some("acts on an AMD host only"),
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
        space.points = space
            .product()
            .into_iter()
            .filter(|p| space.valid(p))
            .collect();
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

    pub fn valid(&self, point: &Point) -> bool {
        NEEDS.iter().all(|(switch, value, other, allowed)| {
            let at = self.value(point, switch);
            let applies = if *value == "*" {
                at != default_of(switch)
            } else {
                at == *value
            };
            !applies || allowed.contains(&self.value(point, other))
        })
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

/// Whether the host model of `shell` is AMD (`LAB_HOST_AMD`, AMD unless told).
pub fn host_is_amd(shell: &dyn Fn(&str) -> Option<String>) -> bool {
    let empty = Strategy {
        name: String::new(),
        env: Vec::new(),
    };
    let vars = translate::strategy_vars(&empty, shell);
    translate::variant(None, &vars)
        .options
        .settings()
        .contains(&("host.amd", "1".to_owned()))
}
