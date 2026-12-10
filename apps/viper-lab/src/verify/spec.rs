//! AMD's machine-readable ISA specification of RDNA 2 as `viper.amdisa/1`: the XML's
//! encodings, data formats, groups and instructions, each encoding of an instruction once
//! with the conditions it is chosen under (a literal, an NSA address form), the rest of the
//! XML (the operand types' value lists) left out. Derived by `viper-lab verify import` from
//! the file `scripts/verify/fetch-amd-isa.sh` fetches; MIT, AMD's notice kept in `source`.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::xml::{self, Node};

pub const SCHEMA: &str = "viper.amdisa/1";

/// Where the XML comes from, as `scripts/verify/fetch-amd-isa.sh` pins it.
pub const URL: &str = "https://gpuopen.com/download/AMD_GPU_MR_ISA_XML_2026_08_06.zip";
pub const ARCHIVE_SHA256: &str = "82404f1126761b7877595b622afa7e1f311f2f41e89a3abe9aaf8ad045c082e2";
pub const FILE: &str = "amdgpu_isa_rdna2.xml";
pub const FILE_SHA256: &str = "d671ecbc36543674ab59e9b2feffd56718fd2137e7ad913c314f2e2508b9f4f7";

const MIT: &str = "Permission is hereby granted, free of charge, to any person obtaining a copy of this \
software and associated documentation files (the \"Software\"), to deal in the Software without restriction, \
including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or \
sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the \
following conditions: The above copyright notice and this permission notice shall be included in all copies or \
substantial portions of the Software. THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS \
OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND \
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER \
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE \
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub schema: String,
    pub source: Source,
    pub encodings: Vec<EncodingDef>,
    pub data_formats: Vec<DataFormat>,
    pub groups: Vec<Group>,
    pub instructions: Vec<InstructionDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub architecture: String,
    pub url: String,
    pub archive_sha256: String,
    pub file: String,
    pub file_sha256: String,
    /// Of the file read by the import.
    pub file_blake3: String,
    pub copyright: String,
    pub license: String,
    pub license_text: String,
    pub sensitivity: String,
    pub release_date: String,
    pub schema_version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EncodingDef {
    pub name: String,
    pub order: i32,
    pub bits: u32,
    /// The identifier mask and an identifier with its OP field cleared, in hexadecimal,
    /// the most significant digit first (bit 0 is bit 0 of the first dword).
    pub mask: String,
    pub identifier: String,
    pub conditions: Vec<String>,
    pub fields: Vec<Field>,
    pub description: String,
}

/// A field of an encoding: its parts, the low bits of the value first, each `[offset, bits]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub ranges: Vec<[u32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataFormat {
    pub name: String,
    pub kind: String,
    pub bits: u32,
    pub components: u32,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstructionDef {
    pub name: String,
    pub description: String,
    /// The XML's flags that hold: `branch`, `conditional_branch`, `indirect_branch`,
    /// `program_terminator`, `immediately_executed`.
    pub flags: Vec<String>,
    pub group: String,
    pub subgroups: Vec<String>,
    pub encodings: Vec<InstEncoding>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstEncoding {
    pub encoding: String,
    pub conditions: Vec<String>,
    pub opcode: u32,
    /// The operands under the first condition.
    pub operands: Vec<OperandDef>,
}

/// An operand; a flag that is false and a field that is absent are left out of the JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperandDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub kind: String,
    pub format: String,
    pub bits: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub input: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub output: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub implicit: bool,
    /// Present in the machine word (`IsBinaryMicrocodeRequired`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub binary: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// The specification in AMD's XML `text`.
pub fn import(text: &str) -> Result<Spec> {
    let root = xml::parse(text)?;
    if root.name != "Spec" {
        bail!("the root element is <{}>, not <Spec>", root.name);
    }
    let doc = root.child("Document").context("no <Document>")?;
    let isa = root.child("ISA").context("no <ISA>")?;
    let list = |name: &str| {
        isa.child(name)
            .map(|n| n.children.as_slice())
            .unwrap_or_default()
    };
    Ok(Spec {
        schema: SCHEMA.to_owned(),
        source: Source {
            architecture: isa
                .at(&["Architecture", "ArchitectureName"])
                .map_or("", |n| n.text.trim())
                .to_owned(),
            url: URL.to_owned(),
            archive_sha256: ARCHIVE_SHA256.to_owned(),
            file: FILE.to_owned(),
            file_sha256: FILE_SHA256.to_owned(),
            file_blake3: blake3::hash(text.as_bytes()).to_hex().to_string(),
            copyright: doc.text_of("Copyright").to_owned(),
            license: doc.text_of("License").to_owned(),
            license_text: MIT.to_owned(),
            sensitivity: doc.text_of("Sensitivity").to_owned(),
            release_date: doc.text_of("ReleaseDate").to_owned(),
            schema_version: doc.text_of("SchemaVersion").to_owned(),
        },
        encodings: list("Encodings")
            .iter()
            .map(encoding)
            .collect::<Result<_>>()?,
        data_formats: list("DataFormats")
            .iter()
            .map(data_format)
            .collect::<Result<_>>()?,
        groups: list("FunctionalGroups").iter().map(group).collect(),
        instructions: list("Instructions")
            .iter()
            .map(instruction)
            .collect::<Result<_>>()?,
    })
}

fn number<T: std::str::FromStr>(node: &Node, name: &str) -> Result<T> {
    let text = node.text_of(name);
    text.parse()
        .ok()
        .with_context(|| format!("<{name}> `{text}` is not a number"))
}

fn encoding(e: &Node) -> Result<EncodingDef> {
    let name = e.text_of("EncodingName").to_owned();
    let bits: u32 = number(e, "BitCount")?;
    let fields: Vec<Field> = e
        .at(&["MicrocodeFormat", "BitMap"])
        .map_or(Ok(Vec::new()), |m| m.children("Field").map(field).collect())?;
    let binary =
        |text: &str| binary_hex(text, bits).with_context(|| format!("{name}: a binary identifier"));
    let first = e
        .at(&["EncodingIdentifiers", "EncodingIdentifier"])
        .map_or("0", |n| n.text.trim());
    let op = fields
        .iter()
        .find(|f| f.name == "OP")
        .map_or(Vec::new(), |f| f.ranges.clone());
    let conditions = e.child("EncodingConditions").map_or(Vec::new(), |c| {
        c.children("EncodingCondition")
            .map(|c| c.text_of("ConditionName").to_owned())
            .collect()
    });
    Ok(EncodingDef {
        order: e
            .attr("Order")
            .unwrap_or("0")
            .parse()
            .context("an encoding's Order")?,
        bits,
        mask: binary(e.text_of("EncodingIdentifierMask"))?,
        identifier: clear(&binary(first)?, &op),
        conditions,
        fields,
        description: e.text_of("Description").to_owned(),
        name,
    })
}

fn field(f: &Node) -> Result<Field> {
    let mut ranges: Vec<(u32, [u32; 2])> = Vec::new();
    for r in f
        .child("BitLayout")
        .into_iter()
        .flat_map(|l| l.children("Range"))
    {
        let order = r
            .attr("Order")
            .unwrap_or("0")
            .parse()
            .context("a range's Order")?;
        ranges.push((order, [number(r, "BitOffset")?, number(r, "BitCount")?]));
    }
    ranges.sort_by_key(|r| r.0);
    Ok(Field {
        name: f.text_of("FieldName").to_owned(),
        ranges: ranges.into_iter().map(|r| r.1).collect(),
    })
}

/// A binary string of `bits` digits, the most significant first, as hexadecimal.
fn binary_hex(text: &str, bits: u32) -> Result<String> {
    if text.len() != bits as usize || !text.bytes().all(|b| b == b'0' || b == b'1') {
        bail!("`{text}` is not {bits} binary digits");
    }
    let digits: Vec<u8> = text.bytes().map(|b| b - b'0').collect();
    Ok(digits
        .chunks(4)
        .map(|c| format!("{:x}", c.iter().fold(0, |n, &d| n << 1 | d)))
        .collect())
}

/// `hex` with the bits of `ranges` cleared.
fn clear(hex: &str, ranges: &[[u32; 2]]) -> String {
    let mut words = super::bits::words_of_hex(hex);
    for &[offset, bits] in ranges {
        super::bits::put(&mut words, offset, bits, 0);
    }
    super::bits::hex_of_words(&words, hex.len() as u32 * 4)
}

fn data_format(f: &Node) -> Result<DataFormat> {
    Ok(DataFormat {
        name: f.text_of("DataFormatName").to_owned(),
        kind: f.text_of("DataType").to_owned(),
        bits: number(f, "BitCount")?,
        components: number(f, "ComponentCount")?,
        description: f.text_of("Description").to_owned(),
    })
}

fn group(g: &Node) -> Group {
    Group {
        name: g.text_of("Name").to_owned(),
        description: g.text_of("Description").to_owned(),
    }
}

const FLAGS: [(&str, &str); 5] = [
    ("IsBranch", "branch"),
    ("IsConditionalBranch", "conditional_branch"),
    ("IsIndirectBranch", "indirect_branch"),
    ("IsProgramTerminator", "program_terminator"),
    ("IsImmediatelyExecuted", "immediately_executed"),
];

fn instruction(i: &Node) -> Result<InstructionDef> {
    let name = i.text_of("InstructionName").to_owned();
    let flags = i.child("InstructionFlags");
    let holds = |tag: &str| flags.is_some_and(|f| f.text_of(tag).eq_ignore_ascii_case("true"));
    let group = i.at(&["FunctionalGroups", "FunctionalGroup"]);
    let subgroups = group
        .and_then(|g| g.child("FunctionalSubgroups"))
        .map_or(Vec::new(), |s| {
            s.children("Subgroup")
                .map(|s| s.text.trim().to_owned())
                .collect()
        });
    let mut encodings: Vec<InstEncoding> = Vec::new();
    for e in i
        .child("InstructionEncodings")
        .into_iter()
        .flat_map(|e| e.children("InstructionEncoding"))
    {
        let (encoding, opcode) = (
            e.text_of("EncodingName"),
            number(e, "Opcode").with_context(|| name.clone())?,
        );
        let condition = e.text_of("EncodingCondition").to_owned();
        if let Some(seen) = encodings
            .iter_mut()
            .find(|s| s.encoding == encoding && s.opcode == opcode)
        {
            seen.conditions.push(condition);
            continue;
        }
        let operands = e.child("Operands").map_or(Ok(Vec::new()), |o| {
            o.children("Operand").map(operand).collect()
        })?;
        encodings.push(InstEncoding {
            encoding: encoding.to_owned(),
            conditions: vec![condition],
            opcode,
            operands,
        });
    }
    Ok(InstructionDef {
        description: i.text_of("Description").to_owned(),
        flags: FLAGS
            .iter()
            .filter(|(tag, _)| holds(tag))
            .map(|(_, flag)| (*flag).to_owned())
            .collect(),
        group: group.map_or("", |g| g.text_of("Name")).to_owned(),
        subgroups: subgroups
            .into_iter()
            .filter(|s| s != "NOT_ASSIGNED")
            .collect(),
        encodings,
        name,
    })
}

fn operand(o: &Node) -> Result<OperandDef> {
    let yes = |name: &str| o.attr(name).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let field = o.text_of("FieldName");
    Ok(OperandDef {
        field: (!field.is_empty()).then(|| field.to_owned()),
        kind: o.text_of("OperandType").to_owned(),
        format: o.text_of("DataFormatName").to_owned(),
        bits: number(o, "OperandSize")?,
        input: yes("Input"),
        output: yes("Output"),
        implicit: yes("IsImplicit"),
        binary: yes("IsBinaryMicrocodeRequired"),
    })
}

/// `items` as a JSON array, one a line.
pub fn lines<T: Serialize>(items: &[T]) -> Result<String> {
    let lines: Vec<String> = items
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<_, _>>()?;
    Ok(format!("[\n{}\n]", lines.join(",\n")))
}

/// `fields` as a JSON object, each value already JSON.
pub fn object(fields: &[(&str, String)]) -> String {
    let body: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("\"{k}\": {v}"))
        .collect();
    format!("{{\n{}\n}}\n", body.join(",\n"))
}

/// `spec` as JSON: one encoding, format, group or instruction a line, so that a newer
/// specification's changes read line by line.
pub fn write(spec: &Spec) -> Result<String> {
    Ok(object(&[
        ("schema", serde_json::to_string(&spec.schema)?),
        ("source", serde_json::to_string_pretty(&spec.source)?),
        ("encodings", lines(&spec.encodings)?),
        ("data_formats", lines(&spec.data_formats)?),
        ("groups", lines(&spec.groups)?),
        ("instructions", lines(&spec.instructions)?),
    ]))
}

/// `viper-lab verify import`: the XML at `xml` as `viper.amdisa/1` at `out`.
pub fn run_import(xml: &Path, out: &Path) -> Result<()> {
    let text =
        std::fs::read_to_string(xml).with_context(|| format!("reading {}", xml.display()))?;
    let spec = import(&text)?;
    if spec.source.architecture != "AMD RDNA 2" {
        bail!(
            "{} describes {}, not AMD RDNA 2",
            xml.display(),
            spec.source.architecture
        );
    }
    std::fs::write(out, write(&spec)?).with_context(|| format!("writing {}", out.display()))?;
    println!(
        "{} instructions, {} encodings, release {} (schema {}): wrote {}",
        spec.instructions.len(),
        spec.encodings.len(),
        spec.source.release_date,
        spec.source.schema_version,
        out.display()
    );
    Ok(())
}
