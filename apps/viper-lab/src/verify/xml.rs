//! An XML document as a tree of elements, read with quick-xml: enough for AMD's
//! machine-readable ISA specification, which has no namespaces, mixed content or DTD.

use anyhow::{Context, Result, bail};
use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};

#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The trimmed text of the child `name`, empty when there is none.
    pub fn text_of(&self, name: &str) -> &str {
        self.child(name).map_or("", |c| c.text.trim())
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The node at the end of `path`, a child name at each step.
    pub fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |node, name| node.child(name))
    }
}

/// The root element of `text`.
pub fn parse(text: &str) -> Result<Node> {
    let mut reader = Reader::from_str(text);
    let mut stack = vec![Node::default()];
    loop {
        let event = reader
            .read_event()
            .with_context(|| format!("XML at byte {}", reader.buffer_position()))?;
        match event {
            Event::Start(e) => stack.push(element(&e)?),
            Event::Empty(e) => top(&mut stack).children.push(element(&e)?),
            Event::End(_) => {
                let done = stack.pop().filter(|_| !stack.is_empty());
                let Some(done) = done else {
                    bail!("an end tag without its start")
                };
                top(&mut stack).children.push(done);
            }
            Event::Text(t) => top(&mut stack).text.push_str(&t.xml10_content()),
            Event::CData(t) => top(&mut stack).text.push_str(&t),
            Event::GeneralRef(r) => {
                let resolved = match r.resolve_char_ref()? {
                    Some(c) => c.to_string(),
                    None => resolve_predefined_entity(&r).unwrap_or_default().to_owned(),
                };
                top(&mut stack).text.push_str(&resolved);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let [mut document] =
        <[Node; 1]>::try_from(stack).map_err(|_| anyhow::anyhow!("unclosed elements"))?;
    document.children.pop().context("no root element")
}

fn top(stack: &mut [Node]) -> &mut Node {
    stack.last_mut().expect("the document node")
}

fn element(e: &BytesStart) -> Result<Node> {
    let mut attrs = Vec::new();
    for a in e.attributes() {
        let a = a?;
        let value = a.normalized_value(quick_xml::XmlVersion::Implicit1_0)?;
        attrs.push((a.key.as_ref().to_owned(), value.into_owned()));
    }
    Ok(Node {
        name: e.name().as_ref().to_owned(),
        attrs,
        ..Node::default()
    })
}
