const MAX_FIELD_BYTES: usize = 4096;
const MAX_FIELDS: usize = 4096;
const MAX_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FormatIssue {
    Encoding,
    Malformed,
    TooDeep,
    TooManyFields,
    FieldTooLong,
}

pub(crate) enum Value {
    Text(String),
    Object(Object),
}

impl Value {
    pub(crate) fn text(&self) -> Result<&str, FormatIssue> {
        match self {
            Self::Text(text) => Ok(text),
            _ => Err(FormatIssue::Malformed),
        }
    }

    pub(crate) fn object(&self) -> Result<&Object, FormatIssue> {
        match self {
            Self::Object(object) => Ok(object),
            _ => Err(FormatIssue::Malformed),
        }
    }
}

pub(crate) struct Object(pub Vec<(String, Value)>);

impl Object {
    pub(crate) fn field(&self, key: &str) -> Result<&Value, FormatIssue> {
        let mut matches = self
            .0
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(key));
        let (_, value) = matches.next().ok_or(FormatIssue::Malformed)?;
        if matches.next().is_some() {
            return Err(FormatIssue::Malformed);
        }
        Ok(value)
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Object, FormatIssue> {
    let source = std::str::from_utf8(bytes).map_err(|_| FormatIssue::Encoding)?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut parser = Parser {
        rest: source,
        fields: 0,
    };
    parser.object(0)
}

struct Parser<'a> {
    rest: &'a str,
    fields: usize,
}

impl Parser<'_> {
    fn object(&mut self, depth: usize) -> Result<Object, FormatIssue> {
        if depth > MAX_DEPTH {
            return Err(FormatIssue::TooDeep);
        }
        let mut entries = Vec::new();
        loop {
            self.trivia();
            if self.rest.is_empty() {
                return if depth == 0 {
                    Ok(Object(entries))
                } else {
                    Err(FormatIssue::Malformed)
                };
            }
            if let Some(rest) = self.rest.strip_prefix('}') {
                if depth == 0 {
                    return Err(FormatIssue::Malformed);
                }
                self.rest = rest;
                return Ok(Object(entries));
            }
            self.fields += 1;
            if self.fields > MAX_FIELDS {
                return Err(FormatIssue::TooManyFields);
            }
            let key = self.word()?;
            self.trivia();
            let value = if let Some(rest) = self.rest.strip_prefix('{') {
                self.rest = rest;
                Value::Object(self.object(depth + 1)?)
            } else {
                Value::Text(self.word()?)
            };
            entries.push((key, value));
        }
    }

    fn trivia(&mut self) {
        loop {
            self.rest = self
                .rest
                .trim_start_matches(|ch: char| ch.is_ascii_whitespace());
            let Some(comment) = self.rest.strip_prefix("//") else {
                break;
            };
            self.rest = comment.split_once('\n').map_or("", |(_, rest)| rest);
        }
    }

    fn word(&mut self) -> Result<String, FormatIssue> {
        if let Some(rest) = self.rest.strip_prefix('"') {
            self.rest = rest;
            return self.quoted();
        }
        let end = self
            .rest
            .find(|ch: char| ch.is_ascii_whitespace() || matches!(ch, '{' | '}' | '"' | '\0'))
            .unwrap_or(self.rest.len());
        if end == 0 {
            return Err(FormatIssue::Malformed);
        }
        if end > MAX_FIELD_BYTES {
            return Err(FormatIssue::FieldTooLong);
        }
        let word = self.rest[..end].to_owned();
        self.rest = &self.rest[end..];
        Ok(word)
    }

    fn quoted(&mut self) -> Result<String, FormatIssue> {
        let mut value = String::new();
        loop {
            let ch = self.take_char()?;
            match ch {
                '"' => return Ok(value),
                '\0' => return Err(FormatIssue::Malformed),
                '\\' => match self.take_char()? {
                    '\\' => value.push('\\'),
                    '"' => value.push('"'),
                    '\0' => return Err(FormatIssue::Malformed),
                    other => {
                        value.push('\\');
                        value.push(other);
                    }
                },
                other => value.push(other),
            }
            if value.len() > MAX_FIELD_BYTES {
                return Err(FormatIssue::FieldTooLong);
            }
        }
    }

    fn take_char(&mut self) -> Result<char, FormatIssue> {
        let ch = self.rest.chars().next().ok_or(FormatIssue::Malformed)?;
        self.rest = &self.rest[ch.len_utf8()..];
        Ok(ch)
    }
}
