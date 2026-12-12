//! Translation strategies: a name for a set of environment switches the
//! translator (or the lab's host model, `translate.rs`) reads.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strategy {
    pub name: String,
    pub env: Vec<(String, String)>,
}

/// The strategies every lab has. `base` is the translator as it runs.
const BUILT_IN: &str = "\
base:
opt-0: LARP_SHADER_OPT=0
join-edges: LARP_JOIN_EDGES=1
loop-exit: LARP_LOOP_EXIT=1
handle-hoist: LARP_SHADER_OPT=255
guarded-load-reuse: LARP_SHADER_OPT=639
wave32: LARP_HOST_MAX_WAVE=32
";

/// Strategies as text: a line `name: KEY=VALUE KEY=VALUE` each, `#` to
/// the end of a line a comment.
pub fn parse(text: &str) -> Result<Vec<Strategy>> {
    let mut strategies = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, switches)) = line.split_once(':') else {
            bail!("line {}: expected `name: KEY=VALUE ...`", n + 1);
        };
        let name = name.trim();
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if name.is_empty() || !name.chars().all(plain) {
            bail!(
                "line {}: a strategy's name is letters, digits, `-` and `_`",
                n + 1
            );
        }
        let mut env = Vec::new();
        for switch in switches.split_whitespace() {
            let Some((key, value)) = switch.split_once('=') else {
                bail!("line {}: `{switch}` is not KEY=VALUE", n + 1);
            };
            env.push((key.to_owned(), value.to_owned()));
        }
        strategies.push(Strategy {
            name: name.to_owned(),
            env,
        });
    }
    Ok(strategies)
}

/// The strategies `names` ask for: from `file` first, then the built-in ones.
pub fn resolve(names: &[String], file: Option<&Path>) -> Result<Vec<Strategy>> {
    let mut known = match file {
        Some(file) => {
            let text = std::fs::read_to_string(file)
                .with_context(|| format!("reading {}", file.display()))?;
            parse(&text).with_context(|| format!("in {}", file.display()))?
        }
        None => Vec::new(),
    };
    known.extend(parse(BUILT_IN)?);
    names
        .iter()
        .map(|name| {
            let found = known.iter().find(|s| s.name == *name).cloned();
            let strategy = found.with_context(|| {
                let all: Vec<&str> = known.iter().map(|s| s.name.as_str()).collect();
                format!("no strategy `{name}` (known: {})", all.join(", "))
            })?;
            for (key, _) in &strategy.env {
                let host = crate::translate::HOST.iter().any(|(name, _)| name == key);
                ensure!(host || crate::translate::switches().any(|name| name == key),
                    "strategy `{}` names unsupported setting `{key}`", strategy.name);
            }
            Ok(strategy)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_strategies_read() {
        let base = resolve(&["base".into(), "join-edges".into()], None).unwrap();
        assert_eq!(
            base[0],
            Strategy {
                name: "base".into(),
                env: vec![]
            }
        );
        assert_eq!(base[1].env, [("LARP_JOIN_EDGES".into(), "1".into())]);
        // Each variable a built-in strategy sets is a switch the translator reads or a
        // field of the lab's host model.
        for (key, _) in parse(BUILT_IN).unwrap().iter().flat_map(|s| &s.env) {
            let host = crate::translate::HOST.iter().any(|(name, _)| name == key);
            assert!(larp_shader::SWITCHES.contains(&key.as_str()) || host, "{key}");
        }
    }

    #[test]
    fn a_file_names_its_own_and_comes_first() {
        let text = "# mine\n\nlimit: LARP_SHADER_LOOP_LIMIT=0x100 LAB_HOST_RDNA2=0 # low\nbase: LARP_SHADER_OPT=3\n";
        let parsed = parse(text).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed[0].env[0],
            ("LARP_SHADER_LOOP_LIMIT".to_owned(), "0x100".to_owned())
        );
        assert_eq!(parsed[0].env.len(), 2);
        let file =
            std::env::temp_dir().join(format!("viper-lab-strategies-{}.txt", std::process::id()));
        std::fs::write(&file, text).unwrap();
        let resolved = resolve(&["base".into(), "opt-0".into()], Some(&file)).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            resolved[0].env,
            [("LARP_SHADER_OPT".to_owned(), "3".to_owned())]
        );
        assert_eq!(
            resolved[1].env,
            [("LARP_SHADER_OPT".to_owned(), "0".to_owned())]
        );
    }

    #[test]
    fn what_does_not_read_is_refused() {
        for text in ["base", "a b: X=1", ": X=1", "x: LARP_SHADER_OPT"] {
            assert!(parse(text).is_err(), "{text:?}");
        }
        assert!(resolve(&["nope".into()], None).is_err());
    }
}
