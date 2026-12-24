//! Strings built from pieces that are all known: printf-style formatting (`%`), the format
//! string syntax (`str.format`, f-strings, `format()`), and the methods of `str` that make,
//! split or ask about a string, as the Python Library Reference defines them ("Text Sequence
//! Type — str", "printf-style String Formatting", "Format String Syntax"). These are literal
//! constants worked out as types: a string written out, formatted with values written out, is
//! a string that is known. Where a piece is not known, or a form is one not worked out here,
//! the answer is [`Folded::NotKnown`], and the caller gives what `str` declares.
//!
//! Formatting that certainly fails says so ([`Folded::Raises`]): too few or too many values,
//! `%d` given a string, a field numbered past the values given, a name not given, an item of a
//! `join` that is not a string. So does a format that is
//! none (an unknown format code, a `%` or `}` alone).

use diagnostics::Rule;

/// A value a format can show: what `str()` and `repr()` of it give.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
  Str(String),
  Int(i64),
  Bool(bool),
  None,
}

/// What a string operation on known pieces gives.
#[derive(Debug, PartialEq)]
pub(crate) enum Folded {
  Text(String),
  Int(i64),
  Bool(bool),
  /// A list of strings (`split`).
  List(Vec<String>),
  /// A tuple of strings (`partition`).
  Tuple(Vec<String>),
  /// It raises: the diagnostic code that says which exception, and the message.
  Raises { rule: Rule, message: String },
  NotKnown,
}

/// The arguments `%` formats with.
pub(super) enum PrintfArgs {
  /// A tuple: one value for each conversion.
  Tuple(Vec<Option<Piece>>),
  /// A value that is not a tuple or a mapping: the one value.
  One(Option<Piece>),
  /// A dict, for conversions that name a key: its entries, or `None` where they are not all
  /// known.
  Mapping(Option<Vec<(String, Option<Piece>)>>),
}

/// The longest string worked out; past it, a string is just a string.
const MAX_TEXT: usize = 4096;

const TYPE_ERROR: Rule = Rule::BadFormat;
const INDEX_ERROR: Rule = Rule::IndexOutOfRange;
const KEY_ERROR: Rule = Rule::MissingKey;
const VALUE_ERROR: Rule = Rule::BadValue;
const NO_SEPARATOR: &str = "an empty string cannot separate the parts of another";

fn raises(rule: Rule, message: impl Into<String>) -> Folded {
  Folded::Raises {
    rule,
    message: message.into(),
  }
}

fn text(text: String) -> Folded {
  match text.len() <= MAX_TEXT {
    true => Folded::Text(text),
    false => Folded::NotKnown,
  }
}

/// `str(piece)`.
pub(crate) fn str_of(piece: &Piece) -> String {
  match piece {
    Piece::Str(text) => text.clone(),
    Piece::Int(value) => value.to_string(),
    Piece::Bool(true) => "True".to_string(),
    Piece::Bool(false) => "False".to_string(),
    Piece::None => "None".to_string(),
  }
}

/// `repr(piece)`. Not worked out for a string with characters outside ASCII, which Python
/// shows or escapes by whether each is printable.
pub(crate) fn repr_of(piece: &Piece) -> Option<String> {
  match piece {
    Piece::Str(text) => repr_str(text),
    piece => Some(str_of(piece)),
  }
}

/// `repr()` of a string: in single quotes, unless it holds one and no double quote; the quote
/// used, backslashes, and control characters escaped.
fn repr_str(text: &str) -> Option<String> {
  if !text.is_ascii() {
    return None;
  }
  let quote = if text.contains('\'') && !text.contains('"') {
    '"'
  } else {
    '\''
  };
  let mut out = String::with_capacity(text.len() + 2);
  out.push(quote);
  for c in text.chars() {
    match c {
      '\\' => out.push_str("\\\\"),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      c if c == quote => {
        out.push('\\');
        out.push(c);
      }
      c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
      c => out.push(c),
    }
  }
  out.push(quote);
  Some(out)
}

/// The name Python gives the type of `piece` in a message.
fn type_name(piece: &Piece) -> &'static str {
  match piece {
    Piece::Str(_) => "str",
    Piece::Int(_) => "int",
    Piece::Bool(_) => "bool",
    Piece::None => "NoneType",
  }
}

/// `text` padded to `width` characters with `fill`, aligned `<`, `>` or `^`.
fn pad(text: &str, width: usize, fill: char, align: char) -> String {
  let length = text.chars().count();
  if width <= length {
    return text.to_string();
  }
  let margin = width - length;
  let fills = |n: usize| std::iter::repeat_n(fill, n).collect::<String>();
  match align {
    '<' => format!("{text}{}", fills(margin)),
    '^' => format!("{}{text}{}", fills(margin / 2), fills(margin - margin / 2)),
    _ => format!("{}{text}", fills(margin)),
  }
}

/// The digits of `value` in `radix`, without a sign.
fn digits(value: i64, radix: u32, upper: bool) -> String {
  let magnitude = value.unsigned_abs();
  match radix {
    16 if upper => format!("{magnitude:X}"),
    16 => format!("{magnitude:x}"),
    8 => format!("{magnitude:o}"),
    2 => format!("{magnitude:b}"),
    _ => magnitude.to_string(),
  }
}

/// What `fmt % args` starts and ends with whatever it is given: the text written out before its
/// first conversion and after its last, `%%` read as `%`. `None` for a format with no
/// conversion, or one that is not well formed.
pub(super) fn printf_ends(fmt: &str) -> Option<(String, String)> {
  let chars: Vec<char> = fmt.chars().collect();
  let mut texts = vec![String::new()];
  let mut at = 0;
  while at < chars.len() {
    let c = chars[at];
    at += 1;
    if c != '%' {
      texts.last_mut()?.push(c);
      continue;
    }
    match chars.get(at)? {
      '%' => {
        texts.last_mut()?.push('%');
        at += 1;
        continue;
      }
      '(' => {
        let mut depth = 0;
        loop {
          match chars.get(at)? {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
          }
          at += 1;
          if depth == 0 {
            break;
          }
        }
      }
      _ => {}
    }
    // Flags, width, precision and length, then the conversion.
    while matches!(chars.get(at)?, '#' | '0' | '-' | ' ' | '+' | '*' | '.' | 'h' | 'l' | 'L' | '1'..='9') {
      at += 1;
    }
    if !"diouxXeEfFgGcrsa".contains(*chars.get(at)?) {
      return None;
    }
    at += 1;
    texts.push(String::new());
  }
  (texts.len() > 1).then(|| (texts[0].clone(), texts[texts.len() - 1].clone()))
}

/// What `fmt.format(...)` starts and ends with whatever it is given: the text written out
/// before its first field and after its last, `{{` and `}}` read as `{` and `}`. `None` for a
/// format with no field, or one that is not well formed.
pub(super) fn format_ends(fmt: &str) -> Option<(String, String)> {
  let chars: Vec<char> = fmt.chars().collect();
  let mut texts = vec![String::new()];
  let mut at = 0;
  while at < chars.len() {
    let c = chars[at];
    at += 1;
    match c {
      '{' if chars.get(at) == Some(&'{') => {
        texts.last_mut()?.push('{');
        at += 1;
      }
      '}' if chars.get(at) == Some(&'}') => {
        texts.last_mut()?.push('}');
        at += 1;
      }
      '{' => {
        let mut depth = 1;
        while depth > 0 {
          match chars.get(at)? {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
          }
          at += 1;
        }
        texts.push(String::new());
      }
      '}' => return None,
      other => texts.last_mut()?.push(other),
    }
  }
  (texts.len() > 1).then(|| (texts[0].clone(), texts[texts.len() - 1].clone()))
}

/// `fmt % args`, printf-style.
pub(super) fn printf(fmt: &str, args: &PrintfArgs) -> Folded {
  let positional: Vec<Option<Piece>> = match args {
    PrintfArgs::Tuple(items) => items.clone(),
    PrintfArgs::One(piece) => vec![piece.clone()],
    // The mapping itself, as the one value, for a conversion that names no key.
    PrintfArgs::Mapping(_) => vec![None],
  };
  let chars: Vec<char> = fmt.chars().collect();
  let mut out = String::new();
  let mut at = 0;
  let mut next = 0;
  let mut known = true;
  let mut named = false;
  while at < chars.len() {
    let c = chars[at];
    at += 1;
    if c != '%' {
      out.push(c);
      continue;
    }
    let Some(&first) = chars.get(at) else {
      return raises(VALUE_ERROR, "the format ends at a `%`, with nothing it formats");
    };
    if first == '%' {
      out.push('%');
      at += 1;
      continue;
    }
    // `%(key)s`.
    let mut key = None;
    if first == '(' {
      let mut depth = 1;
      let start = at + 1;
      at += 1;
      while at < chars.len() && depth > 0 {
        match chars[at] {
          '(' => depth += 1,
          ')' => depth -= 1,
          _ => {}
        }
        at += 1;
      }
      if depth > 0 {
        return Folded::NotKnown;
      }
      key = Some(chars[start..at - 1].iter().collect::<String>());
    }
    let mut left = false;
    let mut zero = false;
    let mut sign = None;
    while let Some(&flag) = chars.get(at) {
      match flag {
        '-' => left = true,
        '0' => zero = true,
        '+' => sign = Some('+'),
        ' ' => sign = sign.or(Some(' ')),
        // The alternate form.
        '#' => return Folded::NotKnown,
        _ => break,
      }
      at += 1;
    }
    let mut width = 0usize;
    while let Some(digit) = chars.get(at).and_then(|c| c.to_digit(10)) {
      width = width * 10 + digit as usize;
      at += 1;
    }
    // `*`: the width (or the precision, after `.`) is the next value, which must be an int.
    let taken = |next: &mut usize, known: &mut bool| -> Result<Option<i64>, Folded> {
      if key.is_some() || matches!(args, PrintfArgs::Mapping(_)) {
        return Err(Folded::NotKnown);
      }
      let Some(value) = positional.get(*next) else {
        return Err(raises(TYPE_ERROR, "not enough arguments for format string"));
      };
      *next += 1;
      match value {
        Some(Piece::Int(number)) => Ok(Some(*number)),
        Some(Piece::Bool(flag)) => Ok(Some(i64::from(*flag))),
        Some(_) => Err(raises(TYPE_ERROR, "* wants int")),
        None => {
          *known = false;
          Ok(None)
        }
      }
    };
    if chars.get(at) == Some(&'*') {
      at += 1;
      match taken(&mut next, &mut known) {
        // A negative width aligns to the left.
        Ok(Some(number)) => {
          left |= number < 0;
          width = number.unsigned_abs() as usize;
        }
        Ok(None) => {}
        Err(folded) => return folded,
      }
    }
    let mut precision = None;
    if chars.get(at) == Some(&'.') {
      at += 1;
      if chars.get(at) == Some(&'*') {
        at += 1;
        match taken(&mut next, &mut known) {
          // A negative precision counts as none given.
          Ok(Some(number)) => precision = Some(number.max(0) as usize),
          Ok(None) => {}
          Err(folded) => return folded,
        }
      } else {
        let mut value = 0usize;
        while let Some(digit) = chars.get(at).and_then(|c| c.to_digit(10)) {
          value = value * 10 + digit as usize;
          at += 1;
        }
        precision = Some(value);
      }
    }
    while matches!(chars.get(at), Some('h' | 'l' | 'L')) {
      at += 1;
    }
    let Some(&conversion) = chars.get(at) else {
      return Folded::NotKnown;
    };
    at += 1;
    if !"srasdiuoxXeEfFgGc".contains(conversion) {
      return raises(VALUE_ERROR, format!("`%{conversion}` is no format"));
    }
    let value = match &key {
      Some(key) => {
        named = true;
        match args {
          PrintfArgs::Mapping(Some(entries)) => match entries.iter().find(|(name, _)| name == key) {
            Some((_, value)) => value.clone(),
            None => return raises(KEY_ERROR, format!("'{key}'")),
          },
          PrintfArgs::Mapping(None) => None,
          _ => return raises(TYPE_ERROR, "format requires a mapping"),
        }
      }
      None => {
        let Some(value) = positional.get(next) else {
          return raises(TYPE_ERROR, "not enough arguments for format string");
        };
        next += 1;
        value.clone()
      }
    };
    let Some(value) = value else {
      known = false;
      continue;
    };
    let shown = match conversion {
      's' => {
        let shown = str_of(&value);
        match precision {
          Some(precision) => shown.chars().take(precision).collect(),
          None => shown,
        }
      }
      'r' => match repr_of(&value) {
        Some(shown) => shown,
        None => {
          known = false;
          continue;
        }
      },
      'd' | 'i' | 'u' | 'x' | 'X' | 'o' => {
        let number = match value {
          Piece::Int(value) => value,
          Piece::Bool(value) => i64::from(value),
          other => {
            let what = match conversion {
              'd' | 'i' | 'u' => "a real number",
              _ => "an integer",
            };
            return raises(
              TYPE_ERROR,
              format!("%{conversion} format: {what} is required, not {}", type_name(&other)),
            );
          }
        };
        let radix = match conversion {
          'x' | 'X' => 16,
          'o' => 8,
          _ => 10,
        };
        let mut body = digits(number, radix, conversion == 'X');
        if let Some(precision) = precision
          && body.len() < precision
        {
          body = format!("{}{body}", "0".repeat(precision - body.len()));
        }
        let sign = if number < 0 {
          "-".to_string()
        } else {
          sign.map(String::from).unwrap_or_default()
        };
        if zero && !left && sign.len() + body.len() < width {
          let zeros = "0".repeat(width - sign.len() - body.len());
          format!("{sign}{zeros}{body}")
        } else {
          format!("{sign}{body}")
        }
      }
      // `%a`, floats, `%c`.
      _ => {
        known = false;
        continue;
      }
    };
    out.push_str(&pad(&shown, width, ' ', if left { '<' } else { '>' }));
  }
  match args {
    PrintfArgs::Tuple(items) if next < items.len() => {
      return raises(TYPE_ERROR, "not all arguments converted during string formatting");
    }
    PrintfArgs::One(_) if next == 0 && !named => {
      return raises(TYPE_ERROR, "not all arguments converted during string formatting");
    }
    // The mapping itself shown by a conversion that names no key: not worked out.
    PrintfArgs::Mapping(_) if next > 0 => return Folded::NotKnown,
    _ => {}
  }
  match known {
    true => text(out),
    false => Folded::NotKnown,
  }
}

/// `format(piece, spec)`: the format specification mini-language, for strings and integers.
/// Fill, alignment, sign, zero padding, width, a precision for strings, and the types `s`, `d`,
/// `x`, `X`, `o` and `b`.
pub(crate) fn format_spec(piece: &Piece, spec: &str) -> Folded {
  if spec.is_empty() {
    return text(str_of(piece));
  }
  let chars: Vec<char> = spec.chars().collect();
  let mut at = 0;
  let mut fill = ' ';
  let mut align = None;
  if chars.len() >= 2 && "<>=^".contains(chars[1]) {
    fill = chars[0];
    align = Some(chars[1]);
    at = 2;
  } else if "<>=^".contains(chars[0]) {
    align = Some(chars[0]);
    at = 1;
  }
  let mut sign = None;
  if let Some(&c) = chars.get(at)
    && "+- ".contains(c)
  {
    sign = Some(c);
    at += 1;
  }
  // `z` and the alternate form.
  if matches!(chars.get(at), Some('z' | '#')) {
    return Folded::NotKnown;
  }
  let mut zero = false;
  if chars.get(at) == Some(&'0') {
    zero = true;
    at += 1;
  }
  let mut width = 0usize;
  while let Some(digit) = chars.get(at).and_then(|c| c.to_digit(10)) {
    width = width * 10 + digit as usize;
    at += 1;
  }
  // Grouping.
  if matches!(chars.get(at), Some(',' | '_')) {
    return Folded::NotKnown;
  }
  let mut precision = None;
  if chars.get(at) == Some(&'.') {
    at += 1;
    let mut value = 0usize;
    let mut any = false;
    while let Some(digit) = chars.get(at).and_then(|c| c.to_digit(10)) {
      value = value * 10 + digit as usize;
      at += 1;
      any = true;
    }
    if !any {
      return Folded::NotKnown;
    }
    precision = Some(value);
  }
  let kind: String = chars[at..].iter().collect();
  if kind.chars().count() > 1 {
    return Folded::NotKnown;
  }
  let kind = kind.chars().next();
  match piece {
    Piece::Str(value) => {
      if let Some(kind) = kind.filter(|kind| *kind != 's') {
        return raises(VALUE_ERROR, format!("a string cannot be formatted with `{kind}`"));
      }
      if sign.is_some() || align == Some('=') {
        return raises(VALUE_ERROR, "a string cannot be formatted with a sign");
      }
      // Zero padding of a string is read differently by Python versions.
      if zero && align.is_none() {
        return Folded::NotKnown;
      }
      let shown: String = match precision {
        Some(precision) => value.chars().take(precision).collect(),
        None => value.clone(),
      };
      text(pad(&shown, width, fill, align.unwrap_or('<')))
    }
    Piece::Int(_) | Piece::Bool(_) => {
      let number = match piece {
        Piece::Int(value) => *value,
        Piece::Bool(value) => i64::from(*value),
        _ => unreachable!(),
      };
      if precision.is_some() {
        return Folded::NotKnown;
      }
      let (radix, upper) = match kind {
        None | Some('d') => (10, false),
        Some('x') => (16, false),
        Some('X') => (16, true),
        Some('o') => (8, false),
        Some('b') => (2, false),
        _ => return Folded::NotKnown,
      };
      let body = digits(number, radix, upper);
      let sign = if number < 0 {
        "-".to_string()
      } else {
        match sign {
          Some('+') => "+".to_string(),
          Some(' ') => " ".to_string(),
          _ => String::new(),
        }
      };
      let (fill, align) = match (zero, align) {
        (true, None) => ('0', '='),
        (_, align) => (fill, align.unwrap_or('>')),
      };
      match align {
        '=' => {
          let used = sign.chars().count() + body.chars().count();
          let fills = width.saturating_sub(used);
          text(format!("{sign}{}{body}", std::iter::repeat_n(fill, fills).collect::<String>()))
        }
        align => text(pad(&format!("{sign}{body}"), width, fill, align)),
      }
    }
    Piece::None => raises(TYPE_ERROR, "unsupported format string passed to NoneType.__format__"),
  }
}

/// `fmt.format(*positional, **keywords)`: the format string syntax.
pub(super) fn format_string(
  fmt: &str,
  positional: &[Option<Piece>],
  keywords: &[(String, Option<Piece>)],
) -> Folded {
  let chars: Vec<char> = fmt.chars().collect();
  let mut out = String::new();
  let mut at = 0;
  let mut automatic = 0usize;
  let mut numbered = (false, false);
  let mut known = true;
  while at < chars.len() {
    let c = chars[at];
    at += 1;
    match c {
      '{' if chars.get(at) == Some(&'{') => {
        out.push('{');
        at += 1;
      }
      '}' if chars.get(at) == Some(&'}') => {
        out.push('}');
        at += 1;
      }
      '}' => return raises(VALUE_ERROR, "the format has a `}` that closes nothing: `}}` writes one"),
      '{' => {
        // Up to the `}` that closes it: a field in its spec, one level deep, is closed first.
        let start = at;
        let mut depth = 0;
        while at < chars.len() && (chars[at] != '}' || depth > 0) {
          match chars[at] {
            '{' if depth > 0 => return Folded::NotKnown,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
          }
          at += 1;
        }
        if at >= chars.len() {
          return raises(VALUE_ERROR, "the format has a `{` that nothing closes: `{{` writes one");
        }
        let field: String = chars[start..at].iter().collect();
        at += 1;
        let (head, spec) = match field.split_once(':') {
          Some((head, spec)) => (head, spec),
          None => (field.as_str(), ""),
        };
        let (name, conversion) = match head.split_once('!') {
          Some((name, conversion)) => (name, Some(conversion)),
          None => (head, None),
        };
        if name.contains('{') || conversion.is_some_and(|conversion| conversion.contains('{')) {
          return Folded::NotKnown;
        }
        let value = match field_value(name, positional, keywords, &mut automatic, &mut numbered) {
          Ok(value) => value,
          Err(folded) => return folded,
        };
        // The fields in the spec, in turn after the field's own value (Format String Syntax).
        let mut rendered = String::new();
        let mut spec_known = true;
        let spec_chars: Vec<char> = spec.chars().collect();
        let mut k = 0;
        while k < spec_chars.len() {
          if spec_chars[k] != '{' {
            rendered.push(spec_chars[k]);
            k += 1;
            continue;
          }
          let Some(end) = spec_chars[k..].iter().position(|c| *c == '}') else {
            return Folded::NotKnown;
          };
          let inner: String = spec_chars[k + 1..k + end].iter().collect();
          k += end + 1;
          if inner.contains(':') || inner.contains('!') {
            return Folded::NotKnown;
          }
          match field_value(&inner, positional, keywords, &mut automatic, &mut numbered) {
            Ok(Some(piece)) => rendered.push_str(&str_of(&piece)),
            Ok(None) => spec_known = false,
            Err(folded) => return folded,
          }
        }
        if !spec_known {
          known = false;
          continue;
        }
        let spec = rendered.as_str();
        let Some(value) = value else {
          known = false;
          continue;
        };
        let value = match conversion {
          None => value,
          Some("s") => Piece::Str(str_of(&value)),
          Some("r") => match repr_of(&value) {
            Some(shown) => Piece::Str(shown),
            None => {
              known = false;
              continue;
            }
          },
          _ => return Folded::NotKnown,
        };
        match format_spec(&value, spec) {
          Folded::Text(shown) => out.push_str(&shown),
          Folded::NotKnown => known = false,
          raised => return raised,
        }
      }
      c => out.push(c),
    }
  }
  match known {
    true => text(out),
    false => Folded::NotKnown,
  }
}

/// The value a field of `str.format` names: the next positional one for `{}`, one by number, or a
/// keyword one. Automatic and manual numbering may not be mixed. `Err` where Python raises, or what
/// the field asks for is not followed (an attribute or item of the value, `{0.name}`).
fn field_value(
  name: &str,
  positional: &[Option<Piece>],
  keywords: &[(String, Option<Piece>)],
  automatic: &mut usize,
  numbered: &mut (bool, bool),
) -> Result<Option<Piece>, Folded> {
  if name.is_empty() {
    if numbered.1 {
      return Err(Folded::NotKnown);
    }
    numbered.0 = true;
    *automatic += 1;
    return match positional.get(*automatic - 1) {
      Some(value) => Ok(value.clone()),
      None => Err(raises(
        INDEX_ERROR,
        format!("Replacement index {} out of range for positional args tuple", *automatic - 1),
      )),
    };
  }
  if name.chars().all(|c| c.is_ascii_digit()) {
    if numbered.0 {
      return Err(Folded::NotKnown);
    }
    numbered.1 = true;
    let Ok(index) = name.parse::<usize>() else {
      return Err(Folded::NotKnown);
    };
    return match positional.get(index) {
      Some(value) => Ok(value.clone()),
      None => Err(raises(
        INDEX_ERROR,
        format!("Replacement index {index} out of range for positional args tuple"),
      )),
    };
  }
  let identifier = name.chars().next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
  if !identifier {
    return Err(Folded::NotKnown);
  }
  match keywords.iter().find(|(keyword, _)| keyword == name) {
    Some((_, value)) => Ok(value.clone()),
    None => Err(raises(KEY_ERROR, format!("'{name}'"))),
  }
}

/// `sep.join(items)`.
pub(super) fn join(sep: &str, items: &[Option<Piece>]) -> Folded {
  let mut out = String::new();
  let mut known = true;
  for (index, item) in items.iter().enumerate() {
    match item {
      Some(Piece::Str(item)) => {
        if index > 0 {
          out.push_str(sep);
        }
        out.push_str(item);
      }
      Some(other) => {
        return raises(
          TYPE_ERROR,
          format!("sequence item {index}: expected str instance, {} found", type_name(other)),
        );
      }
      None => known = false,
    }
  }
  match known {
    true => text(out),
    false => Folded::NotKnown,
  }
}

/// `text * count`.
pub(super) fn repeat(value: &str, count: i64) -> Folded {
  let count = usize::try_from(count).unwrap_or(0);
  match value.len().checked_mul(count) {
    Some(length) if length <= MAX_TEXT => Folded::Text(value.repeat(count)),
    _ => Folded::NotKnown,
  }
}

/// `split()` with no separator: runs of whitespace separate, and none is at either end.
fn split_whitespace(value: &str, limit: Option<usize>, from_right: bool) -> Vec<String> {
  let words: Vec<&str> = value.split_whitespace().collect();
  match limit {
    Some(limit) if words.len() > limit + 1 => {
      if from_right {
        // What is left of the string before the last `limit` words, stripped at its start.
        let mut rest = value.trim_end();
        let mut tail = Vec::new();
        for _ in 0..limit {
          let cut = rest.rfind(char::is_whitespace).unwrap_or(0);
          tail.push(rest[cut..].trim_start().to_string());
          rest = rest[..cut].trim_end();
        }
        let mut parts = vec![rest.to_string()];
        parts.extend(tail.into_iter().rev());
        parts
      } else {
        let mut rest = value.trim_start();
        let mut parts = Vec::new();
        for _ in 0..limit {
          let cut = rest.find(char::is_whitespace).unwrap_or(rest.len());
          parts.push(rest[..cut].to_string());
          rest = rest[cut..].trim_start();
        }
        parts.push(rest.to_string());
        parts
      }
    }
    _ => words.into_iter().map(String::from).collect(),
  }
}

/// `value.method(*args)`, for a method of `str` worked out here, where `value` and the
/// arguments are known. Not `format` and `join`, which take more than strings.
pub(super) fn method(value: &str, name: &str, args: &[Option<Piece>]) -> Folded {
  let strs: Option<Vec<&str>> = args
    .iter()
    .map(|arg| match arg {
      Some(Piece::Str(text)) => Some(text.as_str()),
      _ => None,
    })
    .collect();
  let int_at = |index: usize| match args.get(index) {
    Some(Some(Piece::Int(value))) => Some(*value),
    Some(Some(Piece::Bool(value))) => Some(i64::from(*value)),
    _ => None,
  };
  let ascii = value.is_ascii();
  match (name, args.len()) {
    ("lower", 0) => text(value.to_lowercase()),
    ("upper", 0) => text(value.to_uppercase()),
    ("strip", 0) => text(value.trim().to_string()),
    ("lstrip", 0) => text(value.trim_start().to_string()),
    ("rstrip", 0) => text(value.trim_end().to_string()),
    ("strip" | "lstrip" | "rstrip", 1) => match strs.as_deref() {
      Some([chars]) => {
        let set: Vec<char> = chars.chars().collect();
        let trimmed = match name {
          "strip" => value.trim_matches(set.as_slice()),
          "lstrip" => value.trim_start_matches(set.as_slice()),
          _ => value.trim_end_matches(set.as_slice()),
        };
        text(trimmed.to_string())
      }
      _ => Folded::NotKnown,
    },
    ("swapcase", 0) if ascii => text(
      value
        .chars()
        .map(|c| match c.is_ascii_uppercase() {
          true => c.to_ascii_lowercase(),
          false => c.to_ascii_uppercase(),
        })
        .collect(),
    ),
    ("capitalize", 0) if ascii => {
      let mut chars = value.chars();
      text(match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase(),
        None => String::new(),
      })
    }
    ("title", 0) if ascii => {
      let mut out = String::new();
      let mut after_letter = false;
      for c in value.chars() {
        out.push(match after_letter {
          true => c.to_ascii_lowercase(),
          false => c.to_ascii_uppercase(),
        });
        after_letter = c.is_ascii_alphabetic();
      }
      text(out)
    }
    ("startswith" | "endswith", 1) => match strs.as_deref() {
      Some([part]) => Folded::Bool(match name {
        "startswith" => value.starts_with(part),
        _ => value.ends_with(part),
      }),
      _ => Folded::NotKnown,
    },
    ("replace", 2) => match strs.as_deref() {
      Some([old, new]) => text(value.replace(old, new)),
      _ => Folded::NotKnown,
    },
    ("replace", 3) => match (strs, args.first(), args.get(1), int_at(2)) {
      (_, Some(Some(Piece::Str(old))), Some(Some(Piece::Str(new))), Some(count)) if count >= 0 => {
        text(value.replacen(old.as_str(), new, usize::try_from(count).unwrap_or(0)))
      }
      _ => Folded::NotKnown,
    },
    ("removeprefix", 1) => match strs.as_deref() {
      Some([prefix]) => text(value.strip_prefix(prefix).unwrap_or(value).to_string()),
      _ => Folded::NotKnown,
    },
    ("removesuffix", 1) => match strs.as_deref() {
      Some([suffix]) => text(value.strip_suffix(suffix).unwrap_or(value).to_string()),
      _ => Folded::NotKnown,
    },
    ("zfill", 1) => match int_at(0) {
      Some(width) => {
        let width = usize::try_from(width).unwrap_or(0);
        let length = value.chars().count();
        if width <= length {
          return text(value.to_string());
        }
        let zeros = "0".repeat(width - length);
        text(match value.chars().next() {
          Some(sign @ ('+' | '-')) => format!("{sign}{zeros}{}", &value[1..]),
          _ => format!("{zeros}{value}"),
        })
      }
      None => Folded::NotKnown,
    },
    ("ljust" | "rjust" | "center", 1 | 2) => {
      let Some(width) = int_at(0) else {
        return Folded::NotKnown;
      };
      let fill = match args.get(1) {
        None => ' ',
        Some(Some(Piece::Str(fill))) if fill.chars().count() == 1 => fill.chars().next().unwrap_or(' '),
        _ => return Folded::NotKnown,
      };
      let width = usize::try_from(width).unwrap_or(0);
      let length = value.chars().count();
      if width <= length {
        return text(value.to_string());
      }
      let margin = width - length;
      let fills = |n: usize| std::iter::repeat_n(fill, n).collect::<String>();
      text(match name {
        "ljust" => format!("{value}{}", fills(margin)),
        "rjust" => format!("{}{value}", fills(margin)),
        // As CPython splits an odd margin: by the width as well.
        _ => {
          let left = margin / 2 + (margin & width & 1);
          format!("{}{value}{}", fills(left), fills(margin - left))
        }
      })
    }
    ("partition" | "rpartition", 1) => match strs.as_deref() {
      Some([""]) => raises(VALUE_ERROR, NO_SEPARATOR),
      Some([sep]) => {
        let found = match name {
          "partition" => value.split_once(sep),
          _ => value.rsplit_once(sep),
        };
        Folded::Tuple(match (found, name) {
          (Some((head, tail)), _) => vec![head.to_string(), sep.to_string(), tail.to_string()],
          (None, "partition") => vec![value.to_string(), String::new(), String::new()],
          (None, _) => vec![String::new(), String::new(), value.to_string()],
        })
      }
      _ => Folded::NotKnown,
    },
    ("split" | "rsplit", 0..=2) => {
      let sep = match args.first() {
        None | Some(Some(Piece::None)) => None,
        Some(Some(Piece::Str(sep))) if sep.is_empty() => return raises(VALUE_ERROR, NO_SEPARATOR),
        Some(Some(Piece::Str(sep))) => Some(sep.as_str()),
        _ => return Folded::NotKnown,
      };
      let limit = match args.get(1) {
        None => None,
        Some(_) => match int_at(1) {
          Some(limit) if limit < 0 => None,
          Some(limit) => Some(usize::try_from(limit).unwrap_or(0)),
          None => return Folded::NotKnown,
        },
      };
      let from_right = name == "rsplit";
      Folded::List(match sep {
        None => split_whitespace(value, limit, from_right),
        Some(sep) => match (limit, from_right) {
          (None, _) => value.split(sep).map(String::from).collect(),
          (Some(limit), false) => value.splitn(limit + 1, sep).map(String::from).collect(),
          (Some(limit), true) => {
            let mut parts: Vec<String> = value.rsplitn(limit + 1, sep).map(String::from).collect();
            parts.reverse();
            parts
          }
        },
      })
    }
    ("count", 1) => match strs.as_deref() {
      Some([""]) => Folded::Int(i64::try_from(value.chars().count() + 1).unwrap_or(i64::MAX)),
      Some([part]) => Folded::Int(i64::try_from(value.matches(part).count()).unwrap_or(i64::MAX)),
      _ => Folded::NotKnown,
    },
    ("find" | "rfind", 1) if ascii => match strs.as_deref() {
      Some([part]) => {
        let found = match name {
          "find" => value.find(part),
          _ => value.rfind(part),
        };
        Folded::Int(found.map_or(-1, |at| i64::try_from(at).unwrap_or(i64::MAX)))
      }
      _ => Folded::NotKnown,
    },
    // As `find`, but `ValueError` where it is not found.
    ("index" | "rindex", 1) if ascii => match strs.as_deref() {
      Some([part]) => {
        let found = match name {
          "index" => value.find(part),
          _ => value.rfind(part),
        };
        match found {
          Some(at) => Folded::Int(i64::try_from(at).unwrap_or(i64::MAX)),
          None => raises(VALUE_ERROR, format!("`{part:?}` is not in `{value:?}`")),
        }
      }
      _ => Folded::NotKnown,
    },
    ("isdigit" | "isdecimal" | "isnumeric", 0) if ascii => {
      Folded::Bool(!value.is_empty() && value.chars().all(|c| c.is_ascii_digit()))
    }
    ("isalpha", 0) if ascii => Folded::Bool(!value.is_empty() && value.chars().all(|c| c.is_ascii_alphabetic())),
    ("isalnum", 0) if ascii => Folded::Bool(!value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric())),
    ("isspace", 0) if ascii => Folded::Bool(!value.is_empty() && value.chars().all(|c| c.is_ascii_whitespace() || c == '\x0b')),
    ("islower" | "isupper", 0) if ascii => {
      let cased: Vec<char> = value.chars().filter(char::is_ascii_alphabetic).collect();
      Folded::Bool(
        !cased.is_empty()
          && cased.iter().all(|c| match name {
            "islower" => c.is_ascii_lowercase(),
            _ => c.is_ascii_uppercase(),
          }),
      )
    }
    ("isidentifier", 0) if ascii => Folded::Bool(
      value
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
    ),
    _ => Folded::NotKnown,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn s(text: &str) -> Option<Piece> {
    Some(Piece::Str(text.to_string()))
  }

  fn known(folded: Folded) -> String {
    match folded {
      Folded::Text(text) => text,
      other => panic!("not text: {other:?}"),
    }
  }

  #[test]
  fn printf_forms() {
    let tuple = |items: Vec<Option<Piece>>| PrintfArgs::Tuple(items);
    assert_eq!(known(printf("%s.%s", &tuple(vec![s("pkg"), s("models")]))), "pkg.models");
    assert_eq!(known(printf("%5s|%-5s|%03d", &tuple(vec![s("a"), s("b"), Some(Piece::Int(7))]))), "    a|b    |007");
    assert_eq!(known(printf("%r", &PrintfArgs::One(s("pkg")))), "'pkg'");
    assert_eq!(known(printf("100%% %s", &PrintfArgs::One(s("x")))), "100% x");
    assert!(matches!(printf("%d", &PrintfArgs::One(s("x"))), Folded::Raises { .. }));
    assert!(matches!(printf("%s %s", &tuple(vec![s("a")])), Folded::Raises { .. }));
    assert!(matches!(printf("%s", &tuple(vec![s("a"), s("b")])), Folded::Raises { .. }));
    assert!(matches!(printf("abc", &PrintfArgs::One(Some(Piece::Int(5)))), Folded::Raises { .. }));
    let mapping = PrintfArgs::Mapping(Some(vec![("a".into(), Some(Piece::Int(1))), ("b".into(), s("x"))]));
    assert_eq!(known(printf("%(a)s-%(b)s", &mapping)), "1-x");
  }

  #[test]
  fn format_forms() {
    assert_eq!(known(format_string("{}.{}", &[s("pkg"), s("models")], &[])), "pkg.models");
    assert_eq!(known(format_string("{:>5}|{:<5}|{:^5}|{:*^5}", &[s("a"), s("b"), s("c"), s("d")], &[])), "    a|b    |  c  |**d**");
    assert_eq!(known(format_string("{:03d}", &[Some(Piece::Int(7))], &[])), "007");
    assert_eq!(known(format_string("{{}}{}", &[Some(Piece::Int(1))], &[])), "{}1");
    assert!(matches!(format_string("{1}", &[s("a")], &[]), Folded::Raises { .. }));
    assert_eq!(known(format_spec(&Piece::Int(-5), "05")), "-0005");
    assert_eq!(known(format_spec(&Piece::Int(5), "+")), "+5");
  }

  #[test]
  fn methods() {
    assert_eq!(method("a b  c", "split", &[]), Folded::List(vec!["a".into(), "b".into(), "c".into()]));
    assert_eq!(method("a.b.c", "rsplit", &[s("."), Some(Piece::Int(1))]), Folded::List(vec!["a.b".into(), "c".into()]));
    assert_eq!(method("  a b c ", "rsplit", &[Some(Piece::None), Some(Piece::Int(1))]), Folded::List(vec!["  a b".into(), "c".into()]));
    assert_eq!(method("  a b c ", "split", &[Some(Piece::None), Some(Piece::Int(1))]), Folded::List(vec!["a".into(), "b c ".into()]));
    assert_eq!(method("a", "center", &[Some(Piece::Int(4)), s("*")]), Folded::Text("*a**".into()));
    assert_eq!(method("-7", "zfill", &[Some(Piece::Int(4))]), Folded::Text("-007".into()));
    assert_eq!(repr_of(&Piece::Str("it's".into())).as_deref(), Some("\"it's\""));
  }
}

use super::TyCheck;
use crate::ty::{Key, Ty};

impl TyCheck<'_> {
  /// What `ty` is, as a value a format can show, where it is known (and not only declared).
  pub(crate) fn piece(&self, ty: &Ty) -> Option<Piece> {
    if self.scope.heap.is_declared(ty) {
      return None;
    }
    match self.load(ty) {
      Ty::Str(Some(text)) => Some(Piece::Str(text.to_string())),
      Ty::Int(Some(value)) => Some(Piece::Int(value)),
      Ty::Bool(Some(value)) => Some(Piece::Bool(value)),
      Ty::None => Some(Piece::None),
      _ => None,
    }
  }

  /// The items of `ty`, one by one, where they are known: a tuple, a list of items known, or
  /// a string written out (its characters).
  fn pieces_of_items(&self, ty: &Ty) -> Option<Vec<Option<Piece>>> {
    if self.scope.heap.is_declared(ty) {
      return None;
    }
    let items = match self.load(ty) {
      Ty::Tuple(items) => items,
      Ty::List(_, Some(items)) => items.into_inner(),
      Ty::Str(Some(text)) => return Some(text.chars().map(|c| Some(Piece::Str(c.to_string()))).collect()),
      _ => return None,
    };
    Some(items.iter().map(|item| self.piece(item)).collect())
  }

  /// The value `folded` stands for, reporting it where it raises: `None` where it is not known.
  pub(crate) fn folded(&mut self, folded: Folded, span: diagnostics::TextRange) -> Option<Ty> {
    Some(match folded {
      Folded::Text(text) => Ty::Str(Some(text.into())),
      Folded::Int(value) => Ty::Int(Some(value)),
      Folded::Bool(value) => Ty::Bool(Some(value)),
      Folded::List(items) => {
        let items = items.into_iter().map(|item| Ty::Str(Some(item.into()))).collect();
        self.alloc(Ty::list_of(items))
      }
      Folded::Tuple(items) => Ty::Tuple(items.into_iter().map(|item| Ty::Str(Some(item.into()))).collect()),
      Folded::Raises { rule, message } => {
        self.error(rule, message, span);
        Ty::Error
      }
      Folded::NotKnown => return None,
    })
  }

  /// A method of `str` called on a string written out (`value`), with the arguments the call
  /// was given: what it gives, where every piece is known. `None` where it is not worked out
  /// here, for what `str` declares.
  pub(super) fn fold_str_method(
    &mut self,
    value: &str,
    name: &str,
    args: &[Ty],
    keywords: &[(String, Ty)],
    span: diagnostics::TextRange,
  ) -> Option<Ty> {
    let positional: Vec<Option<Piece>> = args.iter().map(|arg| self.piece(arg)).collect();
    let folded = match name {
      "format" => {
        let keywords: Vec<(String, Option<Piece>)> = keywords
          .iter()
          .map(|(keyword, value)| (keyword.clone(), self.piece(value)))
          .collect();
        format_string(value, &positional, &keywords)
      }
      "join" if keywords.is_empty() => match args {
        [items] => join(value, &self.pieces_of_items(items)?),
        _ => return None,
      },
      _ if keywords.is_empty() => method(value, name, &positional),
      _ => return None,
    };
    self.folded(folded, span)
  }

  /// `fmt % args`, `fmt` a string written out: what it gives, where every piece is known.
  pub(super) fn fold_printf(&mut self, fmt: &str, args: &Ty, span: diagnostics::TextRange) -> Option<Ty> {
    if self.scope.heap.is_declared(args) {
      return None;
    }
    let args = match self.load(args) {
      Ty::Tuple(items) => PrintfArgs::Tuple(items.iter().map(|item| self.piece(item)).collect()),
      Ty::Dict { entries, .. } => PrintfArgs::Mapping(entries.and_then(|entries| {
        entries
          .iter()
          .map(|(key, entry)| match (key, entry.present) {
            (Key::Str(key), true) => Some((key.to_string(), self.piece(&entry.value))),
            _ => None,
          })
          .collect()
      })),
      held @ (Ty::Str(_) | Ty::StrAround(_) | Ty::Int(_) | Ty::Bool(_) | Ty::None | Ty::Float(_)) => {
        PrintfArgs::One(self.piece(&held))
      }
      _ => return None,
    };
    let folded = printf(fmt, &args);
    self.folded(folded, span)
  }
}
