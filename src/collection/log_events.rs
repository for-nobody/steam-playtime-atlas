use std::ops::Range;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogRole {
    Previous,
    Current,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceLine {
    pub role: LogRole,
    /// Offsets in the source file, including the line terminator.
    pub bytes: Range<u64>,
    /// One-based line number within this generation.
    pub number: u64,
}

/// Steam's clock fields at one-second precision, with no verified UTC offset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalTimestamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl LocalTimestamp {
    pub(crate) fn is_valid(self) -> bool {
        let year = self.year;
        let leap_year =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let days_in_month = match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 28 + u8::from(leap_year),
            _ => return false,
        };
        (1..=9999).contains(&year)
            && (1..=days_in_month).contains(&self.day)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum AppIdentity {
    Steam(u32),
    UnverifiedUnsigned(u64),
    UnverifiedNegative(i64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Add { pid: u32 },
    StopTracking { pid: u32, exit_code: Option<i32> },
    RemoveFromRunningList,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    pub source: SourceLine,
    pub time: LocalTimestamp,
    pub app: AppIdentity,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum LineClassification {
    Other,
    UnsupportedSyntax,
    InvalidEncoding,
    InvalidTimestamp,
    InvalidAppIdentity,
    InvalidPid,
    InvalidExitCode,
}

/// Parses a complete record after the caller removes the line ending and any file BOM.
/// Input bytes and unrecognized fields are never stored in the result.
pub fn parse_log_line(bytes: &[u8], source: SourceLine) -> Result<Observation, LineClassification> {
    use LineClassification as Class;

    let text = std::str::from_utf8(bytes).map_err(|_| Class::InvalidEncoding)?;
    let Some(record) = text.strip_prefix('[') else {
        return Err(Class::Other);
    };
    let (stamp, message) = record.split_once("] ").ok_or(Class::UnsupportedSyntax)?;
    let (app, action) = if let Some(fields) = message.strip_prefix("AppID ") {
        let (id, action) = fields.split_once(' ').ok_or(Class::UnsupportedSyntax)?;
        let action = parse_process_action(action)?;
        (id, action)
    } else if let Some(fields) = message.strip_prefix("Remove ") {
        let id = fields
            .strip_suffix(" from running list")
            .ok_or(Class::UnsupportedSyntax)?;
        (id, Action::RemoveFromRunningList)
    } else {
        return Err(Class::Other);
    };

    Ok(Observation {
        source,
        time: parse_timestamp(stamp).ok_or(Class::InvalidTimestamp)?,
        app: parse_app(app).ok_or(Class::InvalidAppIdentity)?,
        action,
    })
}

fn parse_process_action(fields: &str) -> Result<Action, LineClassification> {
    use LineClassification as Class;

    if let Some(fields) = fields.strip_prefix("adding PID ") {
        let pid = if let Some((pid, tail)) = fields.split_once(' ') {
            const EXPLANATION: &str = "as a tracked process";
            if tail != EXPLANATION {
                let command = tail
                    .strip_prefix(EXPLANATION)
                    .and_then(|suffix| suffix.strip_prefix(' '))
                    .ok_or(Class::UnsupportedSyntax)?;
                if command.trim().is_empty() || command.chars().any(|c| c.is_control() && c != '\t')
                {
                    return Err(Class::UnsupportedSyntax);
                }
            }
            pid
        } else {
            fields
        };
        let pid = parse_pid(pid).ok_or(Class::InvalidPid)?;
        return Ok(Action::Add { pid });
    }

    if let Some(fields) = fields.strip_prefix("no longer tracking PID ") {
        let (pid, exit_code) = if let Some((pid, tail)) = fields.split_once(',') {
            let code = tail
                .strip_prefix(" exit code ")
                .and_then(parse_exit_code)
                .ok_or(Class::InvalidExitCode)?;
            (pid, Some(code))
        } else {
            (fields, None)
        };
        let pid = parse_pid(pid).ok_or(Class::InvalidPid)?;
        return Ok(Action::StopTracking { pid, exit_code });
    }

    Err(Class::UnsupportedSyntax)
}

fn decimal<T: FromStr>(text: &str) -> Option<T> {
    is_decimal(text).then(|| text.parse().ok()).flatten()
}

fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_pid(text: &str) -> Option<u32> {
    decimal(text).filter(|pid| *pid != 0)
}

fn parse_exit_code(text: &str) -> Option<i32> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    is_decimal(digits).then(|| text.parse().ok()).flatten()
}

fn parse_app(text: &str) -> Option<AppIdentity> {
    if let Some(digits) = text.strip_prefix('-') {
        if !is_decimal(digits) {
            return None;
        }
        let id: i64 = text.parse().ok()?;
        return (id < 0).then_some(AppIdentity::UnverifiedNegative(id));
    }
    match decimal::<u64>(text)? {
        0 => None,
        id => {
            Some(u32::try_from(id).map_or(AppIdentity::UnverifiedUnsigned(id), AppIdentity::Steam))
        }
    }
}

fn parse_timestamp(text: &str) -> Option<LocalTimestamp> {
    let bytes = text.as_bytes();
    if bytes.len() != 19
        || !text.is_ascii()
        || [bytes[4], bytes[7], bytes[10], bytes[13], bytes[16]] != *b"-- ::"
    {
        return None;
    }
    let timestamp = LocalTimestamp {
        year: decimal(&text[..4])?,
        month: decimal(&text[5..7])?,
        day: decimal(&text[8..10])?,
        hour: decimal(&text[11..13])?,
        minute: decimal(&text[14..16])?,
        second: decimal(&text[17..])?,
    };
    timestamp.is_valid().then_some(timestamp)
}
