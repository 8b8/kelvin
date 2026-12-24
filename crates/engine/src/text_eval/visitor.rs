// Port of KiCad 10.0.8 common/text_eval/text_eval_parser.cpp (EVAL_VISITOR, EVAL_VISITOR::evaluateFunction,
// DOC_PROCESSOR::Process).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::Path;

use super::date;
use super::parser::{Doc, Node};
use super::value::{Op, Value, arithmetic_op, concat_strings, to_char, to_double, to_string};
use super::vcs;

pub type VariableCallback<'a> = dyn Fn(&str) -> Result<Value, String> + 'a;

pub struct EvalVisitor<'a> {
    pub callback: Option<&'a VariableCallback<'a>>,
    pub vcs_context: &'a Path,
}

fn random_unit() -> f64 {
    let bits = RandomState::new().build_hasher().finish();
    (bits >> 11) as f64 / (1u64 << 53) as f64
}

fn fixed(value: f64, decimals: i32) -> Result<String, String> {
    let decimals = usize::try_from(decimals).map_err(|_| "negative precision".to_string())?;
    Ok(format!("{value:.decimals$}"))
}

fn split_at_char(text: &str, separator: char, last: bool, before: bool) -> String {
    let found = if last { text.rfind(separator) } else { text.find(separator) };
    match found {
        Some(index) if before => text[..index].to_string(),
        Some(index) => text[index + separator.len_utf8()..].to_string(),
        None if before == last => String::new(),
        None => text.to_string(),
    }
}

fn binary_op(left: Value, op: Op, right: Value) -> Result<Value, String> {
    if op == Op::Add && (matches!(left, Value::Text(_)) || matches!(right, Value::Text(_))) {
        return Ok(concat_strings(&left, &right));
    }
    if let (Op::Eq | Op::Ne, Value::Text(l), Value::Text(r)) = (op, &left, &right) {
        let equal = l == r;
        return Ok(Value::Number(if equal == (op == Op::Eq) { 1.0 } else { 0.0 }));
    }
    arithmetic_op(&left, &right, op)
}

impl EvalVisitor<'_> {
    pub fn evaluate(&self, node: &Node) -> Result<Value, String> {
        match node {
            Node::Number(value) => Ok(Value::Number(*value)),
            Node::Str(text) => Ok(Value::Text(text.clone())),
            Node::Var(name) => match self.callback {
                Some(callback) => callback(name),
                None => Err(format!("No variable resolver configured for: {name}")),
            },
            Node::BinOp(..) => {
                let mut spine = Vec::new();
                let mut leftmost = node;
                while let Node::BinOp(left, op, right) = leftmost {
                    spine.push((*op, right.as_ref()));
                    leftmost = left;
                }
                let mut value = self.evaluate(leftmost)?;
                for (op, right) in spine.into_iter().rev() {
                    let right = self.evaluate(right)?;
                    value = binary_op(value, op, right)?;
                }
                Ok(value)
            }
            Node::Function(name, args) => self.evaluate_function(name, args),
            Node::Text(_) | Node::Calc(_) => Err("Cannot evaluate this node type".to_string()),
        }
    }

    fn evaluate_function(&self, name: &str, args: &[Node]) -> Result<Value, String> {
        if args.is_empty() {
            match name {
                "today" => return Ok(Value::Number(f64::from(date::current_days()))),
                "now" => return Ok(Value::Number(date::current_timestamp())),
                "random" => return Ok(Value::Number(random_unit())),
                _ => {}
            }
        }

        let values = args.iter().map(|arg| self.evaluate(arg)).collect::<Result<Vec<Value>, String>>()?;
        let argc = values.len();
        let number_or = |index: usize, default: f64| -> f64 {
            values.get(index).and_then(|value| to_double(value).ok()).unwrap_or(default)
        };
        let string_or = |index: usize, default: &str| -> String { values.get(index).map(to_string).unwrap_or(default.to_string()) };
        let text = |value: String| Ok(Value::Text(value));
        let vcs_result = |value: String| Ok(Value::Text(if value.is_empty() { "<unknown>".to_string() } else { value }));
        let context = self.vcs_context;

        match name {
            "format" | "fixed" if argc >= 1 => return text(fixed(to_double(&values[0])?, number_or(1, 2.0) as i32)?),
            "currency" if argc >= 1 => {
                let amount = to_double(&values[0])?;
                return text(format!("{}{}", string_or(1, "$"), fixed(amount, 2)?));
            }
            "dateformat" if argc >= 1 => {
                let days = to_double(&values[0])? as i32;
                return text(date::format_date(days, &string_or(1, "ISO")));
            }
            "datestring" if argc == 1 => {
                let date_text = to_string(&values[0]);
                return match date::parse_date(&date_text) {
                    Some(days) => Ok(Value::Number(f64::from(days))),
                    None => Err(format!("Invalid date format: {date_text}")),
                };
            }
            "weekdayname" if argc == 1 => return text(date::weekday_name(to_double(&values[0])? as i32)),
            "timeformat" if argc >= 1 => {
                let timestamp = to_double(&values[0])?;
                return text(date::format_time(timestamp, &string_or(1, "ISO")));
            }
            "vcsidentifier" if argc <= 1 => return vcs_result(vcs::commit_hash(context, ".", number_or(0, 40.0) as i32)),
            "vcsnearestlabel" if argc <= 2 => {
                return vcs_result(vcs::nearest_tag(context, &string_or(0, ""), number_or(1, 0.0) != 0.0));
            }
            "vcslabeldistance" if argc <= 2 => {
                return text(vcs::distance_from_tag(context, &string_or(0, ""), number_or(1, 0.0) != 0.0).to_string());
            }
            "vcsdirty" if argc <= 1 => return text(if vcs::is_dirty(context, number_or(0, 0.0) != 0.0) { "1" } else { "0" }.to_string()),
            "vcsdirtysuffix" if argc <= 2 => {
                let dirty = vcs::is_dirty(context, number_or(1, 0.0) != 0.0);
                return text(if dirty { string_or(0, "-dirty") } else { String::new() });
            }
            "vcsauthor" if argc == 0 => return vcs_result(vcs::signature(context, ".", false, false)),
            "vcsauthoremail" if argc == 0 => return vcs_result(vcs::signature(context, ".", false, true)),
            "vcscommitter" if argc == 0 => return vcs_result(vcs::signature(context, ".", true, false)),
            "vcscommitteremail" if argc == 0 => return vcs_result(vcs::signature(context, ".", true, true)),
            "vcsbranch" if argc == 0 => return vcs_result(vcs::branch(context)),
            "vcscommitdate" if argc <= 1 => return vcs_date(context, ".", &string_or(0, "ISO")),
            "vcsfileidentifier" if (1..=2).contains(&argc) => {
                return vcs_result(vcs::commit_hash(context, &to_string(&values[0]), number_or(1, 40.0) as i32));
            }
            "vcsfileauthor" if argc == 1 => return vcs_result(vcs::signature(context, &to_string(&values[0]), false, false)),
            "vcsfileauthoremail" if argc == 1 => return vcs_result(vcs::signature(context, &to_string(&values[0]), false, true)),
            "vcsfilecommitter" if argc == 1 => return vcs_result(vcs::signature(context, &to_string(&values[0]), true, false)),
            "vcsfilecommitteremail" if argc == 1 => return vcs_result(vcs::signature(context, &to_string(&values[0]), true, true)),
            "vcsfilecommitdate" if (1..=2).contains(&argc) => return vcs_date(context, &to_string(&values[0]), &string_or(1, "ISO")),
            "upper" if argc == 1 => return text(to_string(&values[0]).to_ascii_uppercase()),
            "lower" if argc == 1 => return text(to_string(&values[0]).to_ascii_lowercase()),
            "concat" if argc >= 2 => return text(values.iter().map(to_string).collect()),
            "beforefirst" if argc == 2 => return text(split_at_char(&to_string(&values[0]), to_char(&values[1]), false, true)),
            "beforelast" if argc == 2 => return text(split_at_char(&to_string(&values[0]), to_char(&values[1]), true, true)),
            "afterfirst" if argc == 2 => return text(split_at_char(&to_string(&values[0]), to_char(&values[1]), false, false)),
            "afterlast" if argc == 2 => return text(split_at_char(&to_string(&values[0]), to_char(&values[1]), true, false)),
            "if" if argc == 3 => return Ok(if to_double(&values[0])? != 0.0 { values[1].clone() } else { values[2].clone() }),
            "enearest" | "eup" | "edown" if (1..=2).contains(&argc) => {
                let value = to_double(&values[0])?;
                let series = string_or(1, "E24");
                let found = match name {
                    "enearest" => date::find_nearest(value, &series),
                    "eup" => date::find_up(value, &series),
                    _ => date::find_down(value, &series),
                };
                return found.map(Value::Number).ok_or_else(|| format!("Invalid E-series: {series}"));
            }
            _ => {}
        }

        let numbers = values.iter().map(to_double).collect::<Result<Vec<f64>, String>>()?;
        let number = |value: f64| Ok(Value::Number(value));
        match name {
            "abs" if argc == 1 => number(numbers[0].abs()),
            "sum" if argc >= 1 => number(numbers.iter().fold(0.0, |sum, n| sum + n)),
            "round" if argc >= 1 => {
                let precision = if argc > 1 { numbers[1] as i32 } else { 0 };
                let multiplier = 10f64.powf(f64::from(precision));
                number((numbers[0] * multiplier).round() / multiplier)
            }
            "sqrt" if argc == 1 && numbers[0] < 0.0 => Err("Square root of negative number".to_string()),
            "sqrt" if argc == 1 => number(numbers[0].sqrt()),
            "pow" if argc == 2 => number(numbers[0].powf(numbers[1])),
            "floor" if argc == 1 => number(numbers[0].floor()),
            "ceil" if argc == 1 => number(numbers[0].ceil()),
            "min" if argc >= 1 => number(numbers.iter().copied().fold(numbers[0], |min, n| if n < min { n } else { min })),
            "max" if argc >= 1 => number(numbers.iter().copied().fold(numbers[0], |max, n| if max < n { n } else { max })),
            "avg" if argc >= 1 => number(numbers.iter().fold(0.0, |sum, n| sum + n) / argc as f64),
            "shunt" if argc == 2 => {
                let sum = numbers[0] + numbers[1];
                number(if sum > 0.0 { numbers[0] * numbers[1] / sum } else { 0.0 })
            }
            "db" if argc == 1 && numbers[0] <= 0.0 => Err("db() argument must be positive".to_string()),
            "db" if argc == 1 => number(10.0 * numbers[0].log10()),
            "dbv" if argc == 1 && numbers[0] <= 0.0 => Err("dbv() argument must be positive".to_string()),
            "dbv" if argc == 1 => number(20.0 * numbers[0].log10()),
            "fromdb" if argc == 1 => number(10f64.powf(numbers[0] / 10.0)),
            "fromdbv" if argc == 1 => number(10f64.powf(numbers[0] / 20.0)),
            _ => Err(format!("Unknown function: {name} with {argc} arguments")),
        }
    }
}

fn vcs_date(context: &Path, path: &str, format: &str) -> Result<Value, String> {
    let timestamp = vcs::commit_timestamp(context, path);
    if timestamp == 0 {
        return Ok(Value::Text("<unknown>".to_string()));
    }
    Ok(Value::Text(date::format_date((timestamp / (24 * 3600)) as i32, format)))
}

pub fn process(doc: &Doc, visitor: &EvalVisitor) -> (String, bool) {
    let mut result = String::new();
    let mut had_errors = false;
    for node in &doc.nodes {
        match node {
            Node::Text(text) => result.push_str(text),
            Node::Calc(expression) => match visitor.evaluate(expression) {
                Ok(value) => result.push_str(&to_string(&value)),
                Err(_) => had_errors = true,
            },
            _ => {
                result.push_str("[Unknown node type]");
                had_errors = true;
            }
        }
    }
    (result, had_errors)
}
