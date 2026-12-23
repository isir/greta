//! Small helpers to read Greta's data files the way `DefaultXMLTree` does.

use std::path::Path;

use roxmltree::{Document, Node};

use crate::fml::{elements, named};

/// Reads `path` as text; errors name the file.
pub(crate) fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// Reads the XML at `path` as text: UTF-8, or ISO-8859-1 when it says so. Errors name the file.
pub(crate) fn read_declared(path: &Path) -> Result<String, String> {
    let error = |why: String| format!("cannot read {}: {why}", path.display());
    let bytes = std::fs::read(path).map_err(|e| error(e.to_string()))?;
    let declaration = bytes.split(|byte| *byte == b'>').next().unwrap_or_default();
    let declaration = String::from_utf8_lossy(declaration).to_lowercase();
    if declaration.contains("iso-8859-1") {
        return Ok(bytes.into_iter().map(char::from).collect());
    }
    String::from_utf8(bytes).map_err(|e| error(e.to_string()))
}

/// Reads the document at `path` with `content`; errors name the file.
pub(crate) fn parse<T>(path: &Path, content: fn(Node) -> Result<T, String>) -> Result<T, String> {
    let text = read(path)?;
    Document::parse(&text)
        .map_err(|e| e.to_string())
        .and_then(|document| content(document.root_element()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// `XMLTree.findNodeCalled(name)`: the first child element of that name, case ignored.
pub(crate) fn first_child<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> Option<Node<'a, 'input>> {
    elements(node).find(|child| named(*child, name))
}

/// The first text child, as `findNodeCalled(XML.TEXT_NODE_NAME)` gives it.
pub(crate) fn first_text<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.children()
        .find(|child| child.is_text())
        .and_then(|child| child.text())
}

/// `XMLTree.getAttributeNumber` when the attribute is present (`Double.parseDouble` ignores surrounding whitespace).
pub(crate) fn number(node: Node, name: &str) -> Result<Option<f64>, String> {
    node.attribute(name)
        .map(|text| {
            text.trim().parse().map_err(|_| {
                format!(
                    "attribute {name} of <{}> is not a number: {text:?}",
                    node.tag_name().name()
                )
            })
        })
        .transpose()
}
