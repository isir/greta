//! What a client sends to Greta: FML requests and cancels, with the rules of the Python client
//! (`clients/python/greta_client`), which the Cancelable FML Receiver relies on.

use crate::messages::{MessageError, Topics};

/// A request id Greta handles correctly: not empty, no `_` (Greta appends `_<number>` to it), no whitespace, and
/// neither `stop` nor `renew` in any case (special branches of the Behavior Realizer).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestId(String);

impl RequestId {
    /// Checks `id` against the rules above.
    pub fn new(id: &str) -> Result<Self, MessageError> {
        if id.is_empty() || id.contains('_') || id.chars().any(char::is_whitespace) {
            return Err(MessageError::Invalid(format!(
                "request id {id:?}: empty, '_' or whitespace"
            )));
        }
        let low = id.to_lowercase();
        if low.contains("stop") || low.contains("renew") {
            return Err(MessageError::Invalid(format!(
                "request id {id:?}: Greta treats 'stop' and 'renew' specially"
            )));
        }
        Ok(RequestId(id.to_string()))
    }

    /// The id as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A message to publish: destination (`/topic/<name>`), headers and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    /// `/topic/<name>`.
    pub destination: String,
    /// Headers besides `destination`.
    pub headers: Vec<(String, String)>,
    /// Body. Unless `headers` holds a `content-length` (binary), ActiveMQ delivers it as a JMS TextMessage.
    pub body: Vec<u8>,
}

/// `fml` with the `id` attribute of its root element set to `id` (added, or replaced where it is), as the Python
/// client's `set_fml_id` does. The root element is the first tag not starting with `<?` or `<!`.
pub fn set_fml_id(fml: &str, id: &RequestId) -> Result<String, MessageError> {
    let (start, end) =
        root_tag(fml).ok_or_else(|| MessageError::Invalid("no root element in FML".into()))?;
    let tag = &fml[start..end];
    let id = id.as_str();
    let new_tag = match id_attribute(tag) {
        Some((from, to)) => format!("{}id=\"{id}\"{}", &tag[..from], &tag[to..]),
        None => {
            let cut = tag.len() - if tag.ends_with("/>") { 2 } else { 1 };
            format!("{} id=\"{id}\"{}", &tag[..cut], &tag[cut..])
        }
    };
    Ok(format!("{}{new_tag}{}", &fml[..start], &fml[end..]))
}

/// Byte range of the first tag not starting with `<?` or `<!`, `>` included.
fn root_tag(fml: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(offset) = fml[from..].find('<') {
        let lt = from + offset;
        if matches!(fml.as_bytes().get(lt + 1), Some(b'?' | b'!')) {
            from = lt + 1;
            continue;
        }
        let gt = lt + fml[lt..].find('>')?;
        return Some((lt, gt + 1));
    }
    None
}

/// Byte range, inside `tag`, of the first `id = "..."` (or `'...'`) attribute preceded by whitespace, from `id`
/// to the closing quote included. The value may not span lines, as in the Python client's regular expression.
fn id_attribute(tag: &str) -> Option<(usize, usize)> {
    tag.char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .find_map(|(i, c)| {
            let from = i + c.len_utf8();
            let rest = tag[from..].strip_prefix("id")?.trim_start();
            let rest = rest.strip_prefix('=')?.trim_start();
            let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
            let value = &rest[1..];
            let close = value.find(quote)?;
            if value[..close].contains('\n') {
                return None;
            }
            let to = tag.len() - value.len() + close + 1;
            Some((from, to))
        })
}

/// The FML request: root `id` and `content-id` header both set to `id`.
pub fn fml_request(topics: &Topics, id: &RequestId, fml: &str) -> Result<Outgoing, MessageError> {
    Ok(Outgoing {
        destination: format!("/topic/{}", topics.fml),
        headers: vec![("content-id".into(), id.as_str().into())],
        body: set_fml_id(fml, id)?.into_bytes(),
    })
}

/// The cancel of request `id`: body and `content-id` header both set to it.
pub fn cancel_request(topics: &Topics, id: &RequestId) -> Outgoing {
    Outgoing {
        destination: format!("/topic/{}", topics.cancel),
        headers: vec![("content-id".into(), id.as_str().into())],
        body: id.as_str().as_bytes().to_vec(),
    }
}

/// A command of the conversation, such as `start`, for `greta-core`.
pub fn conversation_request(topics: &Topics, command: &str) -> Outgoing {
    Outgoing {
        destination: format!("/topic/{}", topics.conversation),
        headers: Vec::new(),
        body: command.as_bytes().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rid(id: &str) -> RequestId {
        RequestId::new(id).unwrap()
    }

    #[test]
    fn accepts_ordinary_request_ids() {
        assert_eq!(rid("gc-607d88cc3611").as_str(), "gc-607d88cc3611");
        assert_eq!(rid("fx03").as_str(), "fx03");
    }

    #[test]
    fn refuses_the_ids_greta_mishandles() {
        for bad in ["", "a_b", "a b", "a\tb", "py-stop", "RENEW-1", "Stopped"] {
            assert!(RequestId::new(bad).is_err(), "{bad:?} accepted");
        }
    }

    #[test]
    fn adds_the_id_to_a_root_without_one() {
        let out = set_fml_id(
            "<?xml version=\"1.0\"?>\n<fml-apml>\n<bml/></fml-apml>",
            &rid("R"),
        )
        .unwrap();
        assert_eq!(
            out,
            "<?xml version=\"1.0\"?>\n<fml-apml id=\"R\">\n<bml/></fml-apml>"
        );
    }

    #[test]
    fn replaces_an_existing_id_where_it_is() {
        let out = set_fml_id(
            "<fml-apml id=\"old\" composition=\"replace\"><bml/></fml-apml>",
            &rid("R"),
        )
        .unwrap();
        assert_eq!(
            out,
            "<fml-apml id=\"R\" composition=\"replace\"><bml/></fml-apml>"
        );
    }

    #[test]
    fn skips_comments_and_keeps_the_whitespace_before_id() {
        let out = set_fml_id("<!-- c --><fml-apml\n  id='old'>", &rid("R")).unwrap();
        assert_eq!(out, "<!-- c --><fml-apml\n  id=\"R\">");
    }

    #[test]
    fn keeps_the_ids_of_child_elements() {
        let out = set_fml_id("<fml-apml><bml id=\"b1\"/></fml-apml>", &rid("R")).unwrap();
        assert_eq!(out, "<fml-apml id=\"R\"><bml id=\"b1\"/></fml-apml>");
    }

    #[test]
    fn adds_the_id_to_an_empty_root_element() {
        assert_eq!(
            set_fml_id("<fml-apml/>", &rid("R")).unwrap(),
            "<fml-apml id=\"R\"/>"
        );
    }

    #[test]
    fn does_not_take_an_attribute_ending_in_id_for_the_id() {
        assert_eq!(
            set_fml_id("<fml-apml bml-id=\"b\">", &rid("R")).unwrap(),
            "<fml-apml bml-id=\"b\" id=\"R\">"
        );
    }

    #[test]
    fn fml_without_an_element_is_an_error() {
        assert!(set_fml_id("<?xml version=\"1.0\"?> text", &rid("R")).is_err());
    }

    #[test]
    fn fml_request_targets_the_fml_topic_with_the_request_id() {
        let out = fml_request(&Topics::default(), &rid("fx03"), "<fml-apml/>").unwrap();
        assert_eq!(
            out,
            Outgoing {
                destination: "/topic/greta.input.FML".into(),
                headers: vec![("content-id".into(), "fx03".into())],
                body: b"<fml-apml id=\"fx03\"/>".to_vec(),
            }
        );
    }

    #[test]
    fn cancel_request_names_the_request_in_body_and_header() {
        let out = cancel_request(&Topics::default(), &rid("fx11"));
        assert_eq!(
            out,
            Outgoing {
                destination: "/topic/greta.input.cancel".into(),
                headers: vec![("content-id".into(), "fx11".into())],
                body: b"fx11".to_vec(),
            }
        );
    }
}
