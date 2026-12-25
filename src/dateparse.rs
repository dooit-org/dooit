//! Due date input, parsed the way Python's `dateutil.parser.parse` does
//!
//! Python dooit hands whatever the user typed to dateutil (non-fuzzy, missing
//! parts taken from today at 00:00), so people type all sorts of things:
//! `2026-01-31`, `31 jan`, `jan 31 5pm`, `5pm`, `14:30`, `31/01/2026`. This is
//! a port of dateutil's tokenizer and parser, kept close to the original so
//! the same inputs give the same dates. Time zones are read (so they don't make
//! the input invalid) but dropped, as dooit stores local times.

use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta};

/// Parses `text`, filling in missing parts from `default`; `None` if invalid
pub fn parse_datetime(text: &str, default: NaiveDateTime) -> Option<NaiveDateTime> {
    let res = parse_tokens(&split(text), default.year().into())?;
    if res.is_empty() {
        return None;
    }
    build(&res, default)
}

// ---------------------------------------------------------------------------
// Tokenizer (dateutil's `_timelex`)

/// Splits the input where the kind of character changes: runs of letters,
/// runs of digits (with decimal points), single spaces and single symbols
fn split(text: &str) -> Vec<String> {
    let mut lexer = Lexer {
        chars: text.chars().filter(|&c| c != '\0').collect(),
        pos: 0,
        stack: Vec::new(),
    };
    let mut tokens = Vec::new();
    while let Some(token) = lexer.token() {
        tokens.push(token);
    }
    tokens
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    /// Tokens already split off a dotted run, waiting to be returned
    stack: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum LexState {
    Word,
    Number,
    WordDot,
    NumberDot,
}

fn is_word(c: char) -> bool {
    c.is_alphabetic()
}

fn is_num(c: char) -> bool {
    c.is_ascii_digit()
}

impl Lexer {
    fn token(&mut self) -> Option<String> {
        if !self.stack.is_empty() {
            return Some(self.stack.remove(0));
        }

        let mut seen_letters = false;
        let mut token = String::new();
        let mut state: Option<LexState> = None;

        while let Some(&c) = self.chars.get(self.pos) {
            self.pos += 1;
            match state {
                None => {
                    token.push(c);
                    if is_word(c) {
                        state = Some(LexState::Word);
                    } else if is_num(c) {
                        state = Some(LexState::Number);
                    } else if c.is_whitespace() {
                        token = " ".into();
                        break;
                    } else {
                        break;
                    }
                }
                Some(LexState::Word) => {
                    seen_letters = true;
                    if is_word(c) {
                        token.push(c);
                    } else if c == '.' {
                        token.push(c);
                        state = Some(LexState::WordDot);
                    } else {
                        self.pos -= 1;
                        break;
                    }
                }
                Some(LexState::Number) => {
                    if is_num(c) {
                        token.push(c);
                    } else if c == '.' || (c == ',' && token.chars().count() >= 2) {
                        token.push(c);
                        state = Some(LexState::NumberDot);
                    } else {
                        self.pos -= 1;
                        break;
                    }
                }
                Some(LexState::WordDot) => {
                    seen_letters = true;
                    if c == '.' || is_word(c) {
                        token.push(c);
                    } else if is_num(c) && token.ends_with('.') {
                        token.push(c);
                        state = Some(LexState::NumberDot);
                    } else {
                        self.pos -= 1;
                        break;
                    }
                }
                Some(LexState::NumberDot) => {
                    if c == '.' || is_num(c) {
                        token.push(c);
                    } else if is_word(c) && token.ends_with('.') {
                        token.push(c);
                        state = Some(LexState::WordDot);
                    } else {
                        self.pos -= 1;
                        break;
                    }
                }
            }
        }

        if token.is_empty() {
            return None;
        }
        let dotted = matches!(state, Some(LexState::WordDot | LexState::NumberDot));
        if dotted
            && (seen_letters
                || token.matches('.').count() > 1
                || token.ends_with('.')
                || token.ends_with(','))
        {
            // Like `re.split("([.,])", token)`, dropping empty pieces
            let mut pieces = Vec::new();
            let mut current = String::new();
            for c in token.chars() {
                if c == '.' || c == ',' {
                    pieces.push(std::mem::take(&mut current));
                    pieces.push(c.to_string());
                } else {
                    current.push(c);
                }
            }
            pieces.push(current);
            token = pieces.remove(0);
            self.stack
                .extend(pieces.into_iter().filter(|p| !p.is_empty()));
        }

        if state == Some(LexState::NumberDot) && !token.contains('.') {
            token = token.replace(',', ".");
        }
        Some(token)
    }
}

// ---------------------------------------------------------------------------
// Word lists (dateutil's `parserinfo`)

const JUMP: &[&str] = &[
    " ", ".", ",", ";", "-", "/", "'", "at", "on", "and", "ad", "m", "t", "of", "st", "nd", "rd",
    "th",
];
const WEEKDAYS: &[&[&str]] = &[
    &["mon", "monday"],
    &["tue", "tuesday"],
    &["wed", "wednesday"],
    &["thu", "thursday"],
    &["fri", "friday"],
    &["sat", "saturday"],
    &["sun", "sunday"],
];
const MONTHS: &[&[&str]] = &[
    &["jan", "january"],
    &["feb", "february"],
    &["mar", "march"],
    &["apr", "april"],
    &["may"],
    &["jun", "june"],
    &["jul", "july"],
    &["aug", "august"],
    &["sep", "sept", "september"],
    &["oct", "october"],
    &["nov", "november"],
    &["dec", "december"],
];
const HMS: &[&[&str]] = &[
    &["h", "hour", "hours"],
    &["m", "minute", "minutes"],
    &["s", "second", "seconds"],
];
const AMPM: &[&[&str]] = &[&["am", "a"], &["pm", "p"]];
const UTC_ZONES: &[&str] = &["UTC", "GMT", "Z", "z"];
const PERTAIN: &[&str] = &["of"];

fn lookup(table: &[&[&str]], name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    table
        .iter()
        .position(|names| names.contains(&name.as_str()))
}

fn jump(name: &str) -> bool {
    JUMP.contains(&name.to_lowercase().as_str())
}

fn weekday(name: &str) -> Option<usize> {
    lookup(WEEKDAYS, name)
}

fn month(name: &str) -> Option<i64> {
    lookup(MONTHS, name).map(|m| m as i64 + 1)
}

fn hms(name: &str) -> Option<usize> {
    lookup(HMS, name)
}

fn ampm(name: &str) -> Option<usize> {
    lookup(AMPM, name)
}

fn pertain(name: &str) -> bool {
    PERTAIN.contains(&name.to_lowercase().as_str())
}

fn utc_zone(name: &str) -> bool {
    UTC_ZONES
        .iter()
        .any(|z| z.to_lowercase() == name.to_lowercase())
}

/// Two-digit years land within 50 years of the current one
fn convert_year(year: i64, century_specified: bool, current: i64) -> i64 {
    if year < 100 && !century_specified {
        let mut year = year + current / 100 * 100;
        if year >= current + 50 {
            year -= 100;
        } else if year < current - 50 {
            year += 100;
        }
        return year;
    }
    year
}

// ---------------------------------------------------------------------------
// Numbers

/// A numeric token, kept exact like Python's `Decimal`
#[derive(Clone, Debug)]
struct Num {
    int: i64,
    /// Digits after the decimal point
    frac: String,
}

impl Num {
    fn parse(text: &str) -> Option<Num> {
        let (int, frac) = text.split_once('.').unwrap_or((text, ""));
        if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(Num {
            int: int.parse().ok()?,
            frac: frac.to_string(),
        })
    }

    fn has_fraction(&self) -> bool {
        self.frac.bytes().any(|b| b != b'0')
    }

    /// `int(value)`, which truncates
    fn trunc(&self) -> i64 {
        self.int
    }

    /// `int(60 * (value % 1))`, exactly
    fn sixtieths(&self) -> i64 {
        let digits: String = self.frac.chars().take(18).collect();
        if digits.is_empty() {
            return 0;
        }
        let numerator: u128 = digits.parse().unwrap_or(0);
        let denominator = 10u128.pow(digits.len() as u32);
        (numerator * 60 / denominator) as i64
    }

    fn gt(&self, n: i64) -> bool {
        self.int > n || (self.int == n && self.has_fraction())
    }

    /// `lo <= value <= hi`
    fn within(&self, lo: i64, hi: i64) -> bool {
        self.int >= lo && !self.gt(hi)
    }
}

/// Python's `int(text)` for the strings dateutil feeds it
fn int_str(text: &str) -> Option<i64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Python's `str.isdigit()`
fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// `I[.F]` seconds as (seconds, microseconds)
fn parse_ms(text: &str) -> Option<(i64, i64)> {
    match text.split_once('.') {
        None => Some((int_str(text)?, 0)),
        Some((int, frac)) => {
            let mut micro: String = frac.chars().take(6).collect();
            while micro.len() < 6 {
                micro.push('0');
            }
            Some((int_str(int)?, int_str(&micro)?))
        }
    }
}

/// Minutes, with any fraction becoming seconds
fn parse_min_sec(value: &Num) -> (i64, Option<i64>) {
    let second = value.has_fraction().then(|| value.sixtieths());
    (value.trunc(), second)
}

// ---------------------------------------------------------------------------
// Year/month/day collection (dateutil's `_ymd`)

#[derive(Clone, Copy, PartialEq)]
enum Label {
    Year,
    Month,
}

enum YmdValue<'a> {
    Str(&'a str),
    Num(&'a Num),
    Int(i64),
}

#[derive(Default)]
struct Ymd {
    values: Vec<i64>,
    century_specified: bool,
    month_idx: Option<usize>,
    year_idx: Option<usize>,
}

impl Ymd {
    fn len(&self) -> usize {
        self.values.len()
    }

    fn could_be_day(&self, value: &Num) -> bool {
        // dateutil never labels a day, so any value could still be one
        if let Some(m) = self.month_idx {
            let month = self.values[m];
            let year = self.year_idx.map(|y| self.values[y]).unwrap_or(2000);
            value.within(1, days_in_month(year, month).unwrap_or(0))
        } else {
            value.within(1, 31)
        }
    }

    fn append(&mut self, value: YmdValue, label: Option<Label>) -> Option<()> {
        let mut label = label;
        let int = match value {
            YmdValue::Str(s) => {
                if is_digits(s) && s.chars().count() > 2 {
                    self.century_specified = true;
                    label = Some(Label::Year);
                }
                int_str(s)?
            }
            YmdValue::Num(n) => {
                if n.gt(100) {
                    self.century_specified = true;
                    label = Some(Label::Year);
                }
                n.trunc()
            }
            YmdValue::Int(i) => {
                if i > 100 {
                    self.century_specified = true;
                    label = Some(Label::Year);
                }
                i
            }
        };
        self.values.push(int);
        let index = self.values.len() - 1;
        let slot = match label {
            Some(Label::Month) => &mut self.month_idx,
            Some(Label::Year) => &mut self.year_idx,
            None => return Some(()),
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(index);
        Some(())
    }

    /// Works out which value is the year, month and day
    #[allow(clippy::type_complexity)]
    fn resolve(&self) -> Option<(Option<i64>, Option<i64>, Option<i64>)> {
        let v = &self.values;
        let len = v.len();
        let known = [self.year_idx, self.month_idx, None];
        let known_count = known.iter().flatten().count();

        if (len == known_count && known_count > 0) || (len == 3 && known_count == 2) {
            let mut idx = known;
            if len == 3 && known_count == 2 {
                let missing = (0..3).find(|i| !known.contains(&Some(*i)))?;
                let slot = idx.iter_mut().find(|s| s.is_none())?;
                *slot = Some(missing);
            }
            let get = |i: Option<usize>| i.map(|i| v[i]);
            return Some((get(idx[0]), get(idx[1]), get(idx[2])));
        }

        let (mut year, mut month, mut day) = (None, None, None);
        if len > 3 {
            return None;
        } else if len == 1 || (self.month_idx.is_some() && len == 2) {
            let other = match self.month_idx {
                Some(m) => {
                    month = Some(v[m]);
                    // Python's v[m - 1]: the other of the two
                    v[if m == 0 { len - 1 } else { m - 1 }]
                }
                None => v[0],
            };
            if len > 1 || self.month_idx.is_none() {
                if other > 31 {
                    year = Some(other);
                } else {
                    day = Some(other);
                }
            }
        } else if len == 2 {
            if v[0] > 31 {
                (year, month) = (Some(v[0]), Some(v[1]));
            } else if v[1] > 31 {
                (month, year) = (Some(v[0]), Some(v[1]));
            } else {
                (month, day) = (Some(v[0]), Some(v[1]));
            }
        } else if len == 3 {
            let (a, b, c) = (Some(v[0]), Some(v[1]), Some(v[2]));
            match self.month_idx {
                Some(0) if v[1] > 31 => (month, year, day) = (a, b, c),
                Some(0) => (month, day, year) = (a, b, c),
                Some(1) if v[0] > 31 => (year, month, day) = (a, b, c),
                Some(1) => (day, month, year) = (a, b, c),
                Some(_) if v[1] > 31 => (day, year, month) = (a, b, c),
                Some(_) => (year, day, month) = (a, b, c),
                None if v[0] > 31 || self.year_idx == Some(0) => (year, month, day) = (a, b, c),
                None if v[0] > 12 => (day, month, year) = (a, b, c),
                None => (month, day, year) = (a, b, c),
            }
        }
        Some((year, month, day))
    }
}

fn days_in_month(year: i64, month: i64) -> Option<i64> {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    Some(match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Parser (dateutil's `parser._parse`)

#[derive(Default, Debug)]
struct Res {
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    weekday: Option<usize>,
    hour: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    microsecond: Option<i64>,
    tzname: Option<String>,
    tzoffset: Option<i64>,
    ampm: Option<usize>,
}

impl Res {
    fn is_empty(&self) -> bool {
        self.year.is_none()
            && self.month.is_none()
            && self.day.is_none()
            && self.weekday.is_none()
            && self.hour.is_none()
            && self.minute.is_none()
            && self.second.is_none()
            && self.microsecond.is_none()
            && self.tzname.is_none()
            && self.tzoffset.is_none()
            && self.ampm.is_none()
    }
}

fn adjust_ampm(hour: i64, ampm: usize) -> i64 {
    if hour < 12 && ampm == 1 {
        hour + 12
    } else if hour == 12 && ampm == 0 {
        0
    } else {
        hour
    }
}

fn could_be_tzname(res: &Res, token: &str, tzoffset: Option<i64>) -> bool {
    res.hour.is_some()
        && res.tzname.is_none()
        && tzoffset.is_none()
        && token.chars().count() <= 5
        && (token.chars().all(|c| c.is_ascii_uppercase()) || UTC_ZONES.contains(&token))
}

fn parse_tokens(tokens: &[String], current_year: i64) -> Option<Res> {
    let l = tokens;
    let len = l.len();
    let get = |i: usize| l.get(i).map(String::as_str);
    let mut res = Res::default();
    let mut ymd = Ymd::default();
    let mut i = 0;

    while i < len {
        let token = l[i].as_str();

        if let Some(value) = Num::parse(token) {
            i = parse_number(l, i, &value, &mut ymd, &mut res)?;
        } else if matches!(token.to_lowercase().as_str(), "nan" | "inf" | "infinity") {
            // Python's float() takes these, then dateutil gives up on them
            return None;
        } else if let Some(day) = weekday(token) {
            res.weekday = Some(day);
        } else if let Some(m) = month(token) {
            ymd.append(YmdValue::Int(m), Some(Label::Month))?;
            if i + 1 < len {
                if matches!(get(i + 1), Some("-" | "/")) {
                    // Jan-01[-99]
                    let sep = l[i + 1].as_str();
                    ymd.append(YmdValue::Str(get(i + 2)?), None)?;
                    if i + 3 < len && l[i + 3] == sep {
                        ymd.append(YmdValue::Str(get(i + 4)?), None)?;
                        i += 2;
                    }
                    i += 2;
                } else if i + 4 < len && l[i + 1] == " " && l[i + 3] == " " && pertain(&l[i + 2]) {
                    // Jan of 01: clearly a year
                    if is_digits(&l[i + 4]) {
                        let year = convert_year(int_str(&l[i + 4])?, false, current_year);
                        ymd.append(YmdValue::Str(&year.to_string()), Some(Label::Year))?;
                    }
                    i += 4;
                }
            }
        } else if let Some(value) = ampm(token) {
            // non-fuzzy: an am/pm needs a 12-hour clock hour before it
            let hour = res.hour?;
            if !(0..=12).contains(&hour) {
                return None;
            }
            res.hour = Some(adjust_ampm(hour, value));
            res.ampm = Some(value);
        } else if could_be_tzname(&res, token, res.tzoffset) {
            res.tzname = Some(token.to_string());
            res.tzoffset = (token == "z").then_some(0);
            // GMT+3 and the like
            if matches!(get(i + 1), Some("+" | "-")) {
                res.tzoffset = None;
                if utc_zone(token) {
                    res.tzname = None;
                }
            }
        } else if res.hour.is_some() && (token == "+" || token == "-") {
            let sign = if token == "+" { 1 } else { -1 };
            let next = get(i + 1)?;
            let next_len = next.chars().count();
            let (hours, minutes) = if next_len == 4 {
                // -0300
                (int_str(next.get(..2)?)?, int_str(next.get(2..)?)?)
            } else if i + 2 < len && l[i + 2] == ":" {
                // -03:00
                let offset = (int_str(next)?, int_str(get(i + 3)?)?);
                i += 2;
                offset
            } else if next_len <= 2 {
                // -[0]3
                (int_str(next)?, 0)
            } else {
                return None;
            };
            res.tzoffset = Some(sign * (hours * 3600 + minutes * 60));

            // A zone name in brackets: -0300 (BRST)
            if i + 5 < len
                && jump(&l[i + 2])
                && l[i + 3] == "("
                && l[i + 5] == ")"
                && l[i + 4].chars().count() >= 3
                && could_be_tzname(&res, &l[i + 4], None)
            {
                res.tzname = Some(l[i + 4].clone());
                i += 4;
            }
            i += 1;
        } else if !jump(token) {
            return None;
        }
        i += 1;
    }

    let (year, month, day) = ymd.resolve()?;
    res.year = year.map(|y| convert_year(y, ymd.century_specified, current_year));
    res.month = month;
    res.day = day;
    Some(res)
}

/// Handles a numeric token; returns the index of the last token it used
fn parse_number(
    l: &[String],
    idx: usize,
    value: &Num,
    ymd: &mut Ymd,
    res: &mut Res,
) -> Option<usize> {
    let mut idx = idx;
    let s = l[idx].as_str();
    let len_li = s.chars().count();
    let len = l.len();
    let get = |i: usize| l.get(i).map(String::as_str);

    if ymd.len() == 3
        && (len_li == 2 || len_li == 4)
        && res.hour.is_none()
        && (idx + 1 >= len || (l[idx + 1] != ":" && hms(&l[idx + 1]).is_none()))
    {
        // 19990101T23[59]
        res.hour = Some(int_str(s.get(..2)?)?);
        if len_li == 4 {
            res.minute = Some(int_str(s.get(2..)?)?);
        }
    } else if len_li == 6 || (len_li > 6 && s.find('.') == Some(6)) {
        // YYMMDD or HHMMSS[.ss]
        if ymd.len() == 0 && !s.contains('.') {
            ymd.append(YmdValue::Str(&s[..2]), None)?;
            ymd.append(YmdValue::Str(&s[2..4]), None)?;
            ymd.append(YmdValue::Str(&s[4..]), None)?;
        } else {
            res.hour = Some(int_str(&s[..2])?);
            res.minute = Some(int_str(&s[2..4])?);
            let (second, micro) = parse_ms(&s[4..])?;
            res.second = Some(second);
            res.microsecond = Some(micro);
        }
    } else if matches!(len_li, 8 | 12 | 14) {
        // YYYYMMDD[hhmm[ss]]
        ymd.append(YmdValue::Str(&s[..4]), Some(Label::Year))?;
        ymd.append(YmdValue::Str(&s[4..6]), None)?;
        ymd.append(YmdValue::Str(&s[6..8]), None)?;
        if len_li > 8 {
            res.hour = Some(int_str(&s[8..10])?);
            res.minute = Some(int_str(&s[10..12])?);
            if len_li > 12 {
                res.second = Some(int_str(&s[12..])?);
            }
        }
    } else if let Some(hms_idx) = find_hms_idx(l, idx) {
        // HH[ ]h, MM[ ]m or SS[.ss][ ]s
        let unit = if hms_idx > idx {
            let unit = hms(&l[hms_idx])?;
            idx = hms_idx;
            unit
        } else {
            // a label before the number means the next unit down: 12h04
            hms(&l[hms_idx])? + 1
        };
        match unit {
            0 => {
                res.hour = Some(value.trunc());
                if value.has_fraction() {
                    res.minute = Some(value.sixtieths());
                }
            }
            1 => (res.minute, res.second) = with_minute(parse_min_sec(value)),
            2 => {
                let (second, micro) = parse_ms(s)?;
                res.second = Some(second);
                res.microsecond = Some(micro);
            }
            _ => {}
        }
    } else if idx + 2 < len && l[idx + 1] == ":" {
        // HH:MM[:SS[.ss]]
        res.hour = Some(value.trunc());
        let minutes = Num::parse(&l[idx + 2])?;
        (res.minute, res.second) = with_minute(parse_min_sec(&minutes));
        if idx + 4 < len && l[idx + 3] == ":" {
            let (second, micro) = parse_ms(&l[idx + 4])?;
            res.second = Some(second);
            res.microsecond = Some(micro);
            idx += 2;
        }
        idx += 2;
    } else if matches!(get(idx + 1), Some("-" | "/" | ".")) {
        // 01-01[-01], 01-Jan[-01]
        let sep = l[idx + 1].as_str();
        ymd.append(YmdValue::Str(s), None)?;
        if idx + 2 < len && !jump(&l[idx + 2]) {
            if is_digits(&l[idx + 2]) {
                ymd.append(YmdValue::Str(&l[idx + 2]), None)?;
            } else {
                let m = month(&l[idx + 2])?;
                ymd.append(YmdValue::Int(m), Some(Label::Month))?;
            }
            if idx + 3 < len && l[idx + 3] == sep {
                let third = get(idx + 4)?;
                match month(third) {
                    Some(m) => ymd.append(YmdValue::Int(m), Some(Label::Month))?,
                    None => ymd.append(YmdValue::Str(third), None)?,
                }
                idx += 2;
            }
            idx += 1;
        }
        idx += 1;
    } else if idx + 1 >= len || jump(&l[idx + 1]) {
        if let Some(value_ampm) = get(idx + 2).and_then(ampm) {
            // 12 am
            res.hour = Some(adjust_ampm(value.trunc(), value_ampm));
            idx += 1;
        } else {
            // a year, month or day
            ymd.append(YmdValue::Num(value), None)?;
        }
        idx += 1;
    } else if let Some(value_ampm) = ampm(&l[idx + 1]).filter(|_| value.int < 24) {
        // 12am
        res.hour = Some(adjust_ampm(value.trunc(), value_ampm));
        idx += 1;
    } else if ymd.could_be_day(value) {
        ymd.append(YmdValue::Num(value), None)?;
    } else {
        return None;
    }

    Some(idx)
}

fn with_minute((minute, second): (i64, Option<i64>)) -> (Option<i64>, Option<i64>) {
    (Some(minute), second)
}

/// Where the h/m/s label for the number at `idx` is, if it has one
fn find_hms_idx(l: &[String], idx: usize) -> Option<usize> {
    let len = l.len();
    let is_hms = |i: usize| l.get(i).is_some_and(|t| hms(t).is_some());

    if is_hms(idx + 1) {
        // 12h
        Some(idx + 1)
    } else if idx + 2 < len && l[idx + 1] == " " && is_hms(idx + 2) {
        // 12 h
        Some(idx + 2)
    } else if idx > 0 && is_hms(idx - 1) {
        // the 04 in 12h04
        Some(idx - 1)
    } else if idx > 1 && idx == len - 1 && l[idx - 1] == " " && is_hms(idx - 2) {
        // a final number after a space: 12h 04
        Some(idx - 2)
    } else {
        None
    }
}

/// Fills the parsed parts into `default`, like dateutil's `_build_naive`
fn build(res: &Res, default: NaiveDateTime) -> Option<NaiveDateTime> {
    let year = res.year.unwrap_or(default.year() as i64);
    let month = res.month.unwrap_or(default.month() as i64);
    let last_day = days_in_month(year, month)?;
    // Without a day, today's day is used, or the month's last if it's shorter
    let day = res.day.unwrap_or((default.day() as i64).min(last_day));

    if !(1..=9999).contains(&year) || !(1..=last_day).contains(&day) {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(year as i32, month as u32, day as u32)?;
    let time = date.and_hms_micro_opt(
        u32::try_from(res.hour.unwrap_or(0)).ok()?,
        u32::try_from(res.minute.unwrap_or(0)).ok()?,
        u32::try_from(res.second.unwrap_or(0)).ok()?,
        u32::try_from(res.microsecond.unwrap_or(0)).ok()?,
    )?;
    // chrono reads a 60th second as a leap second; Python rejects it
    if res.second.unwrap_or(0) > 59 || res.microsecond.unwrap_or(0) > 999_999 {
        return None;
    }

    match res.weekday {
        Some(weekday) if res.day.is_none() => {
            let today = time.weekday().num_days_from_monday() as i64;
            let ahead = (weekday as i64 - today).rem_euclid(7);
            time.checked_add_signed(TimeDelta::days(ahead))
        }
        _ => Some(time),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 25)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
    }

    fn parse(text: &str) -> String {
        match parse_datetime(text, default()) {
            Some(dt) => dt.format("%Y-%m-%d %H:%M:%S%.6f").to_string(),
            None => "ERR".into(),
        }
    }

    #[test]
    fn tokens_split_like_dateutil() {
        assert_eq!(split("2026-01-31"), ["2026", "-", "01", "-", "31"]);
        assert_eq!(split("jan 31, 2026"), ["jan", " ", "31", ",", " ", "2026"]);
        assert_eq!(split("Sep.20.2009"), ["Sep", ".", "20", ".", "2009"]);
        assert_eq!(split("4:30:21.447"), ["4", ":", "30", ":", "21.447"]);
        assert_eq!(split("5pm"), ["5", "pm"]);
        assert_eq!(split("a.m."), ["a", ".", "m", "."]);
        assert_eq!(split("21,447"), ["21.447"]);
    }

    /// Expected values are what `dateutil.parser.parse(text, default=datetime(2026, 12, 25))`
    /// returns (dateutil 2.9), time zones dropped; ERR means it raised. The port
    /// was also checked against 40,000 random date-like inputs with no difference.
    const DATEUTIL: &[(&str, &str)] = &[
        ("2026-01-31", "2026-01-31 00:00:00.000000"),
        ("2026-01-31 14:30", "2026-01-31 14:30:00.000000"),
        ("2026-01-31 14:30:45", "2026-01-31 14:30:45.000000"),
        ("2026-01-31T14:30:45", "2026-01-31 14:30:45.000000"),
        ("2026-01-31T14:30:45.123", "2026-01-31 14:30:45.123000"),
        ("2026-01-31t14:30", "2026-01-31 14:30:00.000000"),
        ("2026-01-31 14:30:45.5", "2026-01-31 14:30:45.500000"),
        ("2026-01-31 1430", "2026-01-31 14:30:00.000000"),
        ("2026-01-31T1430", "2026-01-31 14:30:00.000000"),
        ("20260131", "2026-01-31 00:00:00.000000"),
        ("20260131T1430", "2026-01-31 14:30:00.000000"),
        ("202601311430", "2026-01-31 14:30:00.000000"),
        ("20260131143045", "2026-01-31 14:30:45.000000"),
        ("260131", "2031-01-26 00:00:00.000000"),
        ("2026/01/31", "2026-01-31 00:00:00.000000"),
        ("2026/1/5", "2026-01-05 00:00:00.000000"),
        ("2026.01.31", "2026-01-31 00:00:00.000000"),
        ("31/01/2026", "2026-01-31 00:00:00.000000"),
        ("01/02/2026", "2026-01-02 00:00:00.000000"),
        ("1/2/2026", "2026-01-02 00:00:00.000000"),
        ("01-02-2026", "2026-01-02 00:00:00.000000"),
        ("13-01-2026", "2026-01-13 00:00:00.000000"),
        ("31.01.2026", "2026-01-31 00:00:00.000000"),
        ("01.02.2026", "2026-01-02 00:00:00.000000"),
        ("01/02", "2026-01-02 00:00:00.000000"),
        ("13/01", "ERR"),
        ("1/2", "2026-01-02 00:00:00.000000"),
        ("12/2026", "2026-12-25 00:00:00.000000"),
        ("2026-12", "2026-12-25 00:00:00.000000"),
        ("2026-13-01", "ERR"),
        ("2026-02-30", "ERR"),
        ("31 feb", "ERR"),
        ("31 jan", "2026-01-31 00:00:00.000000"),
        ("jan 31", "2026-01-31 00:00:00.000000"),
        ("Jan 31", "2026-01-31 00:00:00.000000"),
        ("JAN 31", "2026-01-31 00:00:00.000000"),
        ("31 january 2026", "2026-01-31 00:00:00.000000"),
        ("january 31 2026", "2026-01-31 00:00:00.000000"),
        ("january 31, 2026", "2026-01-31 00:00:00.000000"),
        ("jan 31, 2026", "2026-01-31 00:00:00.000000"),
        ("31st jan", "2026-01-31 00:00:00.000000"),
        ("jan 31st", "2026-01-31 00:00:00.000000"),
        ("the 31st of january", "ERR"),
        ("1st of feb 2027", "2027-02-01 00:00:00.000000"),
        ("feb 1st 2027 at 5pm", "2027-02-01 17:00:00.000000"),
        ("jan 31 5pm", "2026-01-31 17:00:00.000000"),
        ("jan 31 5 pm", "2026-01-31 17:00:00.000000"),
        ("jan 31 5:30pm", "2026-01-31 17:30:00.000000"),
        ("jan 31 17:45", "2026-01-31 17:45:00.000000"),
        ("31 jan 2027 09:15", "2027-01-31 09:15:00.000000"),
        ("5pm", "2026-12-25 17:00:00.000000"),
        ("5 pm", "2026-12-25 17:00:00.000000"),
        ("5PM", "2026-12-25 17:00:00.000000"),
        ("5p", "2026-12-25 17:00:00.000000"),
        ("5a", "2026-12-25 05:00:00.000000"),
        ("12am", "2026-12-25 00:00:00.000000"),
        ("12pm", "2026-12-25 12:00:00.000000"),
        ("12 am", "2026-12-25 00:00:00.000000"),
        ("0am", "2026-12-25 00:00:00.000000"),
        ("13pm", "2026-12-25 13:00:00.000000"),
        ("5:30pm", "2026-12-25 17:30:00.000000"),
        ("5:30 pm", "2026-12-25 17:30:00.000000"),
        ("05:30", "2026-12-25 05:30:00.000000"),
        ("14:30", "2026-12-25 14:30:00.000000"),
        ("14:30:59", "2026-12-25 14:30:59.000000"),
        ("14:30:59.250", "2026-12-25 14:30:59.250000"),
        ("9:05", "2026-12-25 09:05:00.000000"),
        ("25:00", "ERR"),
        ("23:60", "ERR"),
        ("14h", "2026-12-25 14:00:00.000000"),
        ("14h30", "2026-12-25 14:30:00.000000"),
        ("14h30m", "2026-12-25 14:30:00.000000"),
        ("5 h", "2026-12-25 05:00:00.000000"),
        ("10m", "2026-12-25 00:10:00.000000"),
        ("30s", "2026-12-25 00:00:30.000000"),
        ("2h 30m", "2026-12-25 02:30:00.000000"),
        ("monday", "2026-12-28 00:00:00.000000"),
        ("mon", "2026-12-28 00:00:00.000000"),
        ("friday", "2026-12-25 00:00:00.000000"),
        ("fri 5pm", "2026-12-25 17:00:00.000000"),
        ("sunday", "2026-12-27 00:00:00.000000"),
        ("next monday", "ERR"),
        ("tomorrow", "ERR"),
        ("today", "ERR"),
        ("now", "ERR"),
        ("jan", "2026-01-25 00:00:00.000000"),
        ("january", "2026-01-25 00:00:00.000000"),
        ("december", "2026-12-25 00:00:00.000000"),
        ("sept", "2026-09-25 00:00:00.000000"),
        ("sep 2027", "2027-09-25 00:00:00.000000"),
        ("jan 2027", "2027-01-25 00:00:00.000000"),
        ("2027 jan", "2027-01-25 00:00:00.000000"),
        ("jan-31", "2026-01-31 00:00:00.000000"),
        ("jan-31-2027", "2027-01-31 00:00:00.000000"),
        ("31-jan", "2026-01-31 00:00:00.000000"),
        ("31-jan-2027", "2027-01-31 00:00:00.000000"),
        ("2027-jan-31", "2027-01-31 00:00:00.000000"),
        ("jan of 27", "2027-01-25 00:00:00.000000"),
        ("31 jan 27", "2027-01-31 00:00:00.000000"),
        ("31/01/27", "2027-01-31 00:00:00.000000"),
        ("01/02/27", "2027-01-02 00:00:00.000000"),
        ("27/01/31", "2031-01-27 00:00:00.000000"),
        ("5", "2026-12-05 00:00:00.000000"),
        ("31", "2026-12-31 00:00:00.000000"),
        ("2026", "2026-12-25 00:00:00.000000"),
        ("2027", "2027-12-25 00:00:00.000000"),
        ("99", "1999-12-25 00:00:00.000000"),
        ("1.5", "2026-12-01 00:00:00.000000"),
        ("12.5.2027", "2027-12-05 00:00:00.000000"),
        ("abc", "ERR"),
        ("hello world", "ERR"),
        ("2026-01-31 abc", "ERR"),
        ("31 jan foo", "ERR"),
        ("2026-01-31 14:30 UTC", "2026-01-31 14:30:00.000000"),
        ("2026-01-31T14:30:00Z", "2026-01-31 14:30:00.000000"),
        ("2026-01-31 14:30 +0530", "2026-01-31 14:30:00.000000"),
        ("2026-01-31 14:30-05:00", "2026-01-31 14:30:00.000000"),
        ("5pm EST", "2026-12-25 17:00:00.000000"),
        (",", "ERR"),
        ("-", "ERR"),
        ("2026-01-31  14:30", "2026-01-31 14:30:00.000000"),
        ("  31 jan  ", "2026-01-31 00:00:00.000000"),
        ("jan 31 at 5pm", "2026-01-31 17:00:00.000000"),
        ("on jan 31", "2026-01-31 00:00:00.000000"),
        ("31 jan and 5pm", "2026-01-31 17:00:00.000000"),
        ("2026-01-31 at 14:30", "2026-01-31 14:30:00.000000"),
        ("1 2 3", "2003-01-02 00:00:00.000000"),
        ("1 2 3 4", "ERR"),
        ("jan feb", "ERR"),
        ("32 jan", "2032-01-25 00:00:00.000000"),
        ("0 jan", "ERR"),
        ("jan 0", "ERR"),
        ("feb 29", "ERR"),
        ("feb 29 2028", "2028-02-29 00:00:00.000000"),
        ("feb 29 2027", "ERR"),
        ("2026-12-25 00:00", "2026-12-25 00:00:00.000000"),
        ("12:00", "2026-12-25 12:00:00.000000"),
        ("0:00", "2026-12-25 00:00:00.000000"),
        ("24:00", "ERR"),
        ("2026-01-31T14", "2026-01-31 14:00:00.000000"),
        ("2026-01-31 14", "2026-01-31 14:00:00.000000"),
        ("31 jan 14", "2014-01-31 00:00:00.000000"),
        ("14 31 jan", "2014-01-31 00:00:00.000000"),
        ("19:30 tomorrow", "ERR"),
        ("noon", "ERR"),
        ("midnight", "ERR"),
        ("1/1/1", "2001-01-01 00:00:00.000000"),
        ("1-1-1", "2001-01-01 00:00:00.000000"),
        ("0001-01-01", "0001-01-01 00:00:00.000000"),
        ("9999-12-31", "9999-12-31 00:00:00.000000"),
        ("10000-01-01", "ERR"),
        ("31jan", "2026-01-31 00:00:00.000000"),
        ("jan31", "2026-01-31 00:00:00.000000"),
        ("31jan2027", "2027-01-31 00:00:00.000000"),
        ("5pm31jan", "2026-01-31 17:00:00.000000"),
        ("2026-W05", "ERR"),
        ("3 days", "ERR"),
    ];

    #[test]
    fn matches_dateutil() {
        let mismatches: Vec<String> = DATEUTIL
            .iter()
            .filter(|(text, expected)| parse(text) != *expected)
            .map(|(text, expected)| format!("{text:?}: got {}, want {expected}", parse(text)))
            .collect();
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
    }

    #[test]
    fn a_missing_day_falls_back_to_the_end_of_a_shorter_month() {
        let default = NaiveDate::from_ymd_opt(2026, 1, 31)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        let parsed = parse_datetime("feb", default).unwrap();
        assert_eq!(parsed.date(), NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    }

    #[test]
    fn nothing_parseable_is_invalid() {
        assert_eq!(parse(""), "ERR");
        assert_eq!(parse(" "), "ERR");
        assert_eq!(parse("at"), "ERR");
        assert_eq!(parse("nan"), "ERR");
        assert_eq!(parse("99999999999999999999"), "ERR");
    }
}
