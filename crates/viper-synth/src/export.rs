//! Rules of the registry as the translator's table: `crates/larp-shader/src/emit/synth_rules.rs`,
//! which `LARP_SYNTH_RULES` turns on by family. A selection (a rule id and the family it is
//! switched under, a line each) names the rules; each must be a proved rule of the registry
//! over every input, whose source is the whole semantics of a console instruction
//! ([`CONSOLE`]) and whose target the translator can emit ([`steps`]). The text is made from
//! the registry and the selection alone: removing a line removes the rule from the translator.

use std::collections::BTreeMap;

use anyhow::{Result, anyhow, bail, ensure};

use crate::expr::{Expr, parse, vars};
use crate::op::Op;
use crate::registry::{Rule, latest};
use crate::ty::Ty;

/// A console instruction's semantics in the engine's language, its sources `src0, src1...`
/// named in that order.
pub struct Console {
    pub opcodes: &'static [&'static str],
    pub vars: &'static str,
    pub spec: &'static str,
}

const fn console(opcodes: &'static [&'static str], vars: &'static str, spec: &'static str) -> Console {
    Console { opcodes, vars, spec }
}

/// The instructions a rule can replace the lowering of.
pub const CONSOLE: &[Console] = &[
    console(&["v_bfe_u32"], "x:i32 o:i32 w:i32", "(console.bfe_u32 x o w)"),
    console(&["v_bfe_i32"], "x:i32 o:i32 w:i32", "(console.bfe_i32 x o w)"),
    console(&["v_mul_u32_u24"], "a:i32 b:i32", "(console.mul_u32_u24 a b)"),
    console(&["v_mul_i32_i24"], "a:i32 b:i32", "(console.mul_i32_i24 a b)"),
    console(&["v_mad_u32_u24"], "a:i32 b:i32 c:i32", "(add (console.mul_u32_u24 a b) c)"),
    console(
        &["v_med3_i32"],
        "a:i32 b:i32 c:i32",
        "(select (icmp.sgt (select (icmp.slt a b) a b) (select (icmp.slt (select (icmp.sgt a b) a b) c) \
         (select (icmp.sgt a b) a b) c)) (select (icmp.slt a b) a b) (select (icmp.slt (select (icmp.sgt \
         a b) a b) c) (select (icmp.sgt a b) a b) c))",
    ),
    console(
        &["v_bfm_b32", "s_bfm_b32"],
        "a:i32 b:i32",
        "(console.shl (sub (console.shl 1:i32 a) 1:i32) b)",
    ),
];

/// One step of a target, as the translator emits it: postfix, over the instruction's sources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Src(usize),
    K(u32),
    /// An LLVM integer operation, by the name of `bitcode::Bin`.
    Op(&'static str),
    /// A `dx.op` and how many operands it takes.
    Dx(u32, usize),
}

impl Step {
    fn rust(&self) -> String {
        match self {
            Step::Src(k) => format!("Src({k})"),
            Step::K(x) if *x < 4096 => format!("K({x})"),
            Step::K(x) => format!("K({x:#x})"),
            Step::Op(op) => format!("Op(Bin::{op})"),
            Step::Dx(opcode, n) => format!("Dx({opcode}, {n})"),
        }
    }
}

/// `(id, family)` of each line of a selection; `#` starts a comment.
pub fn selection(text: &str) -> Result<Vec<(String, String)>> {
    let lines = text.lines().map(|l| l.split('#').next().unwrap_or("").trim());
    lines
        .enumerate()
        .filter(|(_, l)| !l.is_empty())
        .map(|(n, l)| {
            let mut words = l.split_whitespace();
            match (words.next(), words.next(), words.next()) {
                (Some(id), Some(family), None) if family_name(family) => Ok((id.to_owned(), family.to_owned())),
                _ => Err(anyhow!("selection line {}: `{l}` is not `<rule id> <family>`", n + 1)),
            }
        })
        .collect()
}

fn family_name(f: &str) -> bool {
    !f.is_empty() && f != "all" && f != "off" && f.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A rule of the selection as the translator holds it.
struct Exported<'a> {
    rule: &'a Rule,
    family: &'a str,
    opcodes: &'static [&'static str],
    operands: Vec<String>,
    steps: Vec<Step>,
}

/// The translator's table of the rules `selected` names, from the registry `records`.
pub fn export(records: &[Rule], selected: &[(String, String)]) -> Result<String> {
    let known = latest(records);
    let by_id: BTreeMap<&str, &Rule> = known.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut out = Vec::new();
    for (id, family) in selected {
        let rule = by_id.get(id.as_str()).ok_or_else(|| anyhow!("{id}: no such rule in the registry"))?;
        out.push(exported(rule, family).map_err(|why| anyhow!("{id}: {why}"))?);
    }
    let mut seen = BTreeMap::new();
    for e in &out {
        for op in e.opcodes {
            if let Some(other) = seen.insert(*op, e.rule.id.as_str()) {
                bail!("{} and {other} both replace {op}: no order between them", e.rule.id);
            }
        }
    }
    out.sort_by(|a, b| (a.family, a.opcodes[0], &a.rule.id).cmp(&(b.family, b.opcodes[0], &b.rule.id)));
    Ok(text(&out))
}

fn exported<'a>(rule: &'a Rule, family: &'a str) -> Result<Exported<'a>> {
    ensure!(rule.kind == "rule" && rule.status == "proved", "a {} record, {}: only proved rules", rule.kind, rule.status);
    ensure!(rule.pre.is_none(), "holds under {}: the translator establishes no facts", rule.domain);
    ensure!(
        rule.result == Ty::I32 && rule.vars.iter().all(|v| v.ty == Ty::I32),
        "not over 32-bit integers"
    );
    let target = rule.target.as_deref().ok_or_else(|| anyhow!("no target"))?;
    let source = parse(&rule.source, &rule.vars).map_err(|e| anyhow!(e))?;
    let (instruction, map) = CONSOLE
        .iter()
        .find_map(|c| operands(&source, c, rule.vars.len()).map(|m| (c, m)))
        .ok_or_else(|| anyhow!("{} is no console instruction's semantics", rule.source))?;
    let mut steps = Vec::new();
    compile(&parse(target, &rule.vars).map_err(|e| anyhow!(e))?, &map, &mut steps)?;
    let mut operands = vec![String::new(); map.len()];
    for (k, &src) in map.iter().enumerate() {
        operands[src] = rule.vars[k].name.clone();
    }
    Ok(Exported { rule, family, opcodes: instruction.opcodes, operands, steps })
}

/// The source operand each of the rule's variables is, where `source` is `c`'s semantics.
fn operands(source: &Expr, c: &Console, n: usize) -> Option<Vec<usize>> {
    let spec_vars = vars(c.vars);
    let spec = parse(c.spec, &spec_vars).expect("a console semantics that reads");
    let mut map = vec![None; n];
    if n != spec_vars.len() || !unify(source, &spec, &mut map) {
        return None;
    }
    let map: Vec<usize> = map.into_iter().collect::<Option<_>>()?;
    let mut seen = map.clone();
    seen.sort_unstable();
    seen.dedup();
    (seen.len() == n).then_some(map)
}

fn unify(rule: &Expr, spec: &Expr, map: &mut [Option<usize>]) -> bool {
    match (rule, spec) {
        (Expr::Var(r), Expr::Var(s)) => *map[*r].get_or_insert(*s) == *s,
        (Expr::Const(t, x), Expr::Const(u, y)) => t == u && x == y,
        (Expr::App(o, t, a), Expr::App(p, u, b)) => {
            o == p && t == u && a.len() == b.len() && a.iter().zip(b).all(|(x, y)| unify(x, y, map))
        }
        _ => false,
    }
}

/// `e` as postfix steps; the engine writes `ubfe`, `ibfe` and `bfi` (value, offset, width[,
/// base]), DXIL takes (width, offset, value[, base]).
fn compile(e: &Expr, map: &[usize], out: &mut Vec<Step>) -> Result<()> {
    let (op, args) = match e {
        Expr::Var(k) => {
            out.push(Step::Src(map[*k]));
            return Ok(());
        }
        Expr::Const(Ty::I32, x) => {
            out.push(Step::K(*x as u32));
            return Ok(());
        }
        Expr::App(op, Ty::I32, args) => (*op, args),
        _ => bail!("{e:?} is not a 32-bit integer"),
    };
    let order: &[usize] = match op {
        Op::Ubfe | Op::Ibfe => &[2, 1, 0],
        Op::Bfi => &[2, 1, 0, 3],
        _ => &[0, 1, 2],
    };
    for &k in order.iter().take(args.len()) {
        compile(&args[k], map, out)?;
    }
    out.push(step(op)?);
    Ok(())
}

/// The step that emits `op` after its operands.
fn step(op: Op) -> Result<Step> {
    let bin = |name| Ok(Step::Op(name));
    match op {
        Op::Add => bin("Add"),
        Op::Sub => bin("Sub"),
        Op::Mul => bin("Mul"),
        Op::And => bin("And"),
        Op::Or => bin("Or"),
        Op::Xor => bin("Xor"),
        Op::Shl => bin("Shl"),
        Op::LShr => bin("LShr"),
        Op::AShr => bin("AShr"),
        Op::SMax | Op::SMin | Op::UMax | Op::UMin => Ok(Step::Dx(op.dx_op().expect("a dx.op"), 2)),
        Op::UMad | Op::Ubfe | Op::Ibfe => Ok(Step::Dx(op.dx_op().expect("a dx.op"), 3)),
        Op::Bfi => Ok(Step::Dx(op.dx_op().expect("a dx.op"), 4)),
        _ => bail!("{op} is not emitted by the translator's rules"),
    }
}

/// What the rule assumes beyond its proof: the DXIL definitions it reads (H1), the console's
/// hypotheses the registry records.
fn assumptions(rule: &Rule) -> Vec<String> {
    let target = rule.target.as_deref().unwrap_or("");
    let ops = parse(target, &rule.vars).map(|e| e.ops()).unwrap_or_default();
    let h1 = [(Op::Ubfe, "Ubfe"), (Op::Ibfe, "Ibfe"), (Op::Bfi, "Bfi")]
        .into_iter()
        .filter(|(op, _)| ops.contains(op))
        .map(|(_, name)| format!("H1: DXIL {name} is D3D11's {} (DXIL.rst)", name.to_lowercase()));
    h1.chain(rule.assumptions.console.iter().cloned()).collect()
}

fn quoted(s: &str) -> String {
    format!("{s:?}")
}

fn strings(items: &[String]) -> Vec<String> {
    items.iter().map(|s| quoted(s)).collect()
}

fn field(name: &str, value: &str) -> String {
    format!("        {name}: {value},\n")
}

/// A slice field as rustfmt lays it out: on one line where the slice is at most 60 columns
/// (`array_width`), else an item a line.
fn slice_field(name: &str, items: &[String]) -> String {
    let slice = format!("[{}]", items.join(", "));
    if slice.len() <= 60 {
        return field(name, &format!("&{slice}"));
    }
    let each: String = items.iter().map(|i| format!("            {i},\n")).collect();
    format!("        {name}: &[\n{each}        ],\n")
}

/// The `use` lines of the steps `rules` take.
fn imports(rules: &[Exported]) -> String {
    let steps: Vec<&Step> = rules.iter().flat_map(|e| &e.steps).collect();
    let kinds = [
        ("Dx", steps.iter().any(|s| matches!(s, Step::Dx(..)))),
        ("K", steps.iter().any(|s| matches!(s, Step::K(_)))),
        ("Op", steps.iter().any(|s| matches!(s, Step::Op(_)))),
        ("Src", steps.iter().any(|s| matches!(s, Step::Src(_)))),
    ];
    let used: Vec<&str> = kinds.iter().filter(|k| k.1).map(|k| k.0).collect();
    let mut s = String::from("use super::Rule;\n");
    match used.as_slice() {
        [] => {}
        [one] => s += &format!("use super::Step::{one};\n"),
        many => s += &format!("use super::Step::{{{}}};\n", many.join(", ")),
    }
    if kinds[2].1 {
        s += "use crate::emit::bitcode::Bin;\n";
    }
    s
}

fn text(rules: &[Exported]) -> String {
    let mut families: Vec<&str> = rules.iter().map(|e| e.family).collect();
    families.dedup();
    let mut s = String::from(
        "//! Generated by `viper-lab synth export` from docs/viper/nuit/synth/rules.jsonl and\n\
         //! docs/viper/nuit/synth/selection.txt: do not edit. Each rule is proved in the\n\
         //! engine's model; `vir::synth_rules` proves the DXIL it makes against the table.\n\n",
    );
    s += &imports(rules);
    s += "\n";
    let names: Vec<String> = families.iter().map(|f| quoted(f)).collect();
    s += &format!("pub const FAMILIES: &[&str] = &[{}];\n\n", names.join(", "));
    s += "pub const RULES: &[Rule] = &[\n";
    for e in rules {
        s += &rule_text(e);
    }
    s += "];\n";
    s
}

fn rule_text(e: &Exported) -> String {
    let r = e.rule;
    let opcodes: Vec<String> = e.opcodes.iter().map(|o| (*o).to_owned()).collect();
    let steps: Vec<String> = e.steps.iter().map(Step::rust).collect();
    let proved: Vec<String> = r.verification.iter().filter(|c| c.verdict == "proved").map(|c| c.model.clone()).collect();
    let p = &r.provenance;
    let provenance = format!("{}, semantics {}, {}, {}", p.engine, p.semantics, p.date, r.solver);
    let body = [
        field("id", &quoted(&r.id)),
        field("family", &quoted(e.family)),
        field("problem", &quoted(&r.problem)),
        slice_field("opcodes", &strings(&opcodes)),
        slice_field("operands", &strings(&e.operands)),
        field("source", &quoted(&r.source)),
        field("target", &quoted(r.target.as_deref().unwrap_or(""))),
        slice_field("steps", &steps),
        field("domain", &quoted(&r.domain)),
        slice_field("assumptions", &strings(&assumptions(r))),
        slice_field("proved", &strings(&proved)),
        field("provenance", &quoted(&provenance)),
    ]
    .concat();
    format!("    Rule {{\n{body}    }},\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::load;

    fn root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn registry() -> Vec<Rule> {
        load(&root().join("docs/viper/nuit/synth/rules.jsonl")).expect("the registry")
    }

    fn selected() -> Vec<(String, String)> {
        let text = std::fs::read_to_string(root().join("docs/viper/nuit/synth/selection.txt")).expect("the selection");
        selection(&text).expect("a selection")
    }

    /// The table the translator compiles is what the registry and the selection give now:
    /// a rule taken out of the selection (or a registry record that changed) fails here
    /// until `viper-lab synth export` writes the table again.
    #[test]
    fn the_translators_rules_are_a_fresh_export() {
        let fresh = export(&registry(), &selected()).expect("an export");
        let committed = std::fs::read_to_string(root().join("crates/larp-shader/src/emit/synth_rules.rs")).expect("the table");
        assert!(committed == fresh, "crates/larp-shader/src/emit/synth_rules.rs is not the export of the registry and the selection: run `viper-lab synth export`");
    }

    #[test]
    fn a_rule_left_out_of_the_selection_leaves_the_table() {
        let all = selected();
        let fewer: Vec<(String, String)> = all.iter().skip(1).cloned().collect();
        let text = export(&registry(), &fewer).expect("an export");
        assert!(!text.contains(&format!("{:?}", all[0].0)));
        assert!(export(&registry(), &[]).expect("an export").contains("pub const RULES: &[Rule] = &[\n];"));
    }

    #[test]
    fn only_proved_rules_over_every_input_of_an_instruction_are_taken() {
        let registry = registry();
        let refused = |id: &str| export(&registry, &[(id.to_owned(), "x".to_owned())]).unwrap_err().to_string();
        assert!(refused("r-cd727a3dd4a16128").contains("baseline"), "a baseline");
        assert!(refused("r-298419891f67ce24").contains("establishes no facts"), "a rule under a precondition");
        assert!(refused("r-b442c90f7384ffaf").contains("no console instruction"), "a rule of one constant operand");
        assert!(refused("r-nothing").contains("no such rule"));
        let twice = [("r-748a5004485e2094".to_owned(), "a".to_owned()), ("r-748a5004485e2094".to_owned(), "b".to_owned())];
        assert!(export(&registry, &twice).unwrap_err().to_string().contains("no order"));
    }

    #[test]
    fn operands_follow_the_instruction_and_dxil_takes_its_own_order() {
        let registry = registry();
        let one = |id: &str| export(&registry, &[(id.to_owned(), "f".to_owned())]).expect("an export");
        assert!(one("r-748a5004485e2094").contains("steps: &[Src(2), Src(1), Src(0), Dx(52, 3)],"));
        assert!(one("r-ae1116dad96e3a7c").contains("steps: &[Src(0), Src(1), K(0xffffffff), K(0), Dx(53, 4)],"));
        assert!(one("r-ae1116dad96e3a7c").contains("opcodes: &[\"v_bfm_b32\", \"s_bfm_b32\"],"));
        assert!(one("r-73c114154e2f38d9").contains("assumptions: &[\"H1: DXIL Ibfe is D3D11's ibfe (DXIL.rst)\"],"));
    }

    #[test]
    fn a_selection_is_an_id_and_a_family_a_line() {
        let text = "# a comment\nr-1 bfe\n\n  r-2   mul24  # why\n";
        assert_eq!(selection(text).expect("a selection"), [("r-1".into(), "bfe".into()), ("r-2".into(), "mul24".into())]);
        for bad in ["r-1", "r-1 Bfe", "r-1 all", "r-1 bfe extra", "r-1 b+c"] {
            assert!(selection(bad).is_err(), "{bad}");
        }
    }
}
