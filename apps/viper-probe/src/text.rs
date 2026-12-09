//! The text the runner reads and writes: hexadecimal dwords in rows, the cases of a
//! dumped container, and the few JSON values of a result file.

/// A text file's characters, whoever wrote it: Windows PowerShell's `>` writes UTF-16
/// with a byte-order mark, everything else here UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(utf16) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = utf16
            .chunks_exact(2)
            .map(|u| u16::from_le_bytes([u[0], u[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned()
}

/// One hexadecimal dword, with or without `0x`.
pub fn dword(word: &str) -> Result<u32, String> {
    let digits = word
        .strip_prefix("0x")
        .or_else(|| word.strip_prefix("0X"))
        .unwrap_or(word);
    u32::from_str_radix(digits, 16).map_err(|_| format!("`{word}` is no hexadecimal dword"))
}

/// The hexadecimal dwords of `text`, separated by blanks, commas or line ends.
pub fn dwords(text: &str) -> Result<Vec<u32>, String> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(dword)
        .collect()
}

/// `dwords` as hexadecimal, `per_row` to a line.
pub fn rows(dwords: &[u32], per_row: usize) -> String {
    dwords
        .chunks(per_row.max(1))
        .map(|row| {
            row.iter()
                .map(|d| format!("{d:08x}"))
                .collect::<Vec<_>>()
                .join(" ")
                + "\n"
        })
        .collect()
}

/// One dispatch of a dumped container (`VIR_EMIT_DUMP`): the constants of `b0`, the
/// dwords of `t0`, and what the console interpreter stores to `u0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub constants: [u32; 4],
    pub input: Vec<u32>,
    pub expect: Vec<u32>,
}

/// The cases of a `vir-<program>.cases.txt`: a `case` line opens one, then `constants`,
/// `input` and `expect` each hold hexadecimal dwords.
pub fn cases(text: &str) -> Result<Vec<Case>, String> {
    let mut all: Vec<Case> = Vec::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let (key, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        if key == "case" {
            all.push(Case {
                constants: [0; 4],
                input: Vec::new(),
                expect: Vec::new(),
            });
            continue;
        }
        let case = all
            .last_mut()
            .ok_or(format!("line {}: `{key}` before any `case`", n + 1))?;
        let values = dwords(rest).map_err(|e| format!("line {}: {e}", n + 1))?;
        match key {
            "constants" => {
                case.constants = values
                    .try_into()
                    .map_err(|_| format!("line {}: four constants are expected", n + 1))?
            }
            "input" => case.input = values,
            "expect" => case.expect = values,
            _ => {
                return Err(format!(
                    "line {}: `{key}` is no line of a cases file",
                    n + 1
                ));
            }
        }
    }
    if all.is_empty() {
        return Err("no `case` line".to_owned());
    }
    Ok(all)
}

impl Case {
    /// Whether `got` is what the console stores; `Err` is the first dword that differs,
    /// by its thread and register: the proof of concept's programs store `v8` to `v11`
    /// of 64 threads, a register after the other.
    pub fn stored(&self, got: &[u32]) -> Result<(), String> {
        let differ: Vec<usize> = (0..self.expect.len())
            .filter(|&at| got.get(at) != Some(&self.expect[at]))
            .collect();
        let Some(&at) = differ.first() else {
            return Ok(());
        };
        let got = got
            .get(at)
            .map_or("nothing".to_owned(), |x| format!("{x:#010x}"));
        Err(format!(
            "thread {}, v{}: the console stores {:#010x}, the adapter {got} ({} of {} dwords differ)",
            at % 64,
            8 + at / 64,
            self.expect[at],
            differ.len(),
            self.expect.len()
        ))
    }
}

/// A JSON string.
pub fn json(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out + "\""
}

/// A JSON array of what `items` are, each already JSON.
pub fn json_list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(", "))
}

/// A JSON object of `fields`, each value already JSON.
pub fn json_object(fields: &[(&str, String)]) -> String {
    format!(
        "{{{}}}",
        fields
            .iter()
            .map(|(k, v)| format!("{}: {v}", json(k)))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// The adapter a result was read from, as every result file records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    /// The user-mode driver's version, where DXGI tells it.
    pub driver: Option<String>,
    pub dedicated_bytes: u64,
    pub software: bool,
    /// The highest shader model, as D3D12 numbers it (0x66 is 6.6).
    pub shader_model: u32,
    /// The fewest and the most lanes of a wave.
    pub wave_lanes: [u32; 2],
}

impl Adapter {
    pub fn line(&self) -> String {
        format!(
            "{} ({:04x}:{:04x}), driver {}, {} MiB dedicated, {}, shader model {}.{}, waves of {} to {} lanes",
            self.name,
            self.vendor,
            self.device,
            self.driver.as_deref().unwrap_or("unknown"),
            self.dedicated_bytes >> 20,
            if self.software {
                "software"
            } else {
                "hardware"
            },
            self.shader_model >> 4,
            self.shader_model & 15,
            self.wave_lanes[0],
            self.wave_lanes[1],
        )
    }

    pub fn json(&self) -> String {
        json_object(&[
            ("name", json(&self.name)),
            ("vendor", json(&format!("{:04x}", self.vendor))),
            ("device", json(&format!("{:04x}", self.device))),
            (
                "driver",
                self.driver.as_deref().map_or("null".to_owned(), json),
            ),
            ("dedicated_bytes", self.dedicated_bytes.to_string()),
            ("software", self.software.to_string()),
            (
                "shader_model",
                json(&format!(
                    "{}.{}",
                    self.shader_model >> 4,
                    self.shader_model & 15
                )),
            ),
            (
                "wave_lanes",
                json_list(self.wave_lanes.map(|n| n.to_string())),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_powershell_redirect_reads_as_the_same_text() {
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("probe 0 0x1\r\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode(&utf16), "probe 0 0x1\r\n");
        assert_eq!(decode(b"\xEF\xBB\xBFprobe"), "probe");
        assert_eq!(decode(b"probe"), "probe");
    }

    #[test]
    fn dwords_go_out_and_come_back() {
        let values = [0, 0x7FC0_0000, 0xDEAD_BEEF, 5, 6];
        let text = rows(&values, 2);
        assert_eq!(text, "00000000 7fc00000\ndeadbeef 00000005\n00000006\n");
        assert_eq!(dwords(&text), Ok(values.to_vec()));
        assert_eq!(dwords("0x10, 0XfF\n7"), Ok(vec![16, 255, 7]));
        assert!(dwords("12 zz").is_err_and(|e| e.contains("zz")));
        assert!(dwords("123456789").is_err());
    }

    #[test]
    fn cases_are_read_as_the_dump_writes_them() {
        let text = "case 0\nconstants 1 2 3 4\ninput 0a 0b\nexpect ff\ncase 1\nconstants 5 6 7 8\ninput\nexpect 1 2\n";
        let read = cases(text).expect("two cases");
        assert_eq!(
            read[0],
            Case {
                constants: [1, 2, 3, 4],
                input: vec![10, 11],
                expect: vec![255]
            }
        );
        assert_eq!(
            read[1],
            Case {
                constants: [5, 6, 7, 8],
                input: Vec::new(),
                expect: vec![1, 2]
            }
        );
        assert!(cases("constants 1 2 3 4\n").is_err_and(|e| e.contains("before any `case`")));
        assert!(cases("case 0\nconstants 1 2\n").is_err_and(|e| e.contains("four constants")));
        assert!(cases("case 0\noutput 1\n").is_err_and(|e| e.contains("output")));
        assert!(cases("").is_err());
    }

    #[test]
    fn a_store_that_differs_is_named_by_thread_and_register() {
        let case = Case {
            constants: [0; 4],
            input: Vec::new(),
            expect: (0..256).collect(),
        };
        assert_eq!(case.stored(&case.expect), Ok(()));
        let mut got = case.expect.clone();
        (got[64 + 3], got[200]) = (7, 9);
        assert_eq!(case.stored(&got), Err("thread 3, v9: the console stores 0x00000043, the adapter 0x00000007 (2 of 256 dwords differ)".to_owned()));
        assert!(
            case.stored(&got[..100]).is_err_and(
                |why| why.contains("the adapter 0x00000007") && why.contains("157 of 256")
            )
        );
        assert!(case.stored(&[]).is_err_and(|why| {
            why.starts_with("thread 0, v8: the console stores 0x00000000, the adapter nothing")
        }));
    }

    #[test]
    fn a_result_file_names_its_adapter() {
        let adapter = Adapter {
            name: "AMD \"RX\"\n".into(),
            vendor: 0x1002,
            device: 0x73DF,
            driver: None,
            dedicated_bytes: 12 << 30,
            software: false,
            shader_model: 0x66,
            wave_lanes: [32, 64],
        };
        assert_eq!(
            adapter.json(),
            r#"{"name": "AMD \"RX\"\u000a", "vendor": "1002", "device": "73df", "driver": null, "dedicated_bytes": 12884901888, "software": false, "shader_model": "6.6", "wave_lanes": [32, 64]}"#
        );
        assert!(adapter.line().contains("(1002:73df), driver unknown, 12288 MiB dedicated, hardware, shader model 6.6, waves of 32 to 64 lanes"));
    }
}
