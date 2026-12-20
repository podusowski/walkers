//! Evaluate MapLibre style expressions.
//! <https://maplibre.org/maplibre-style-spec/expressions/>

use color::{AlphaColor, HueDirection, Srgb};
use serde_json::{Number, Value};
use std::collections::HashMap;

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("Invalid expression: {0:?}")]
    InvalidExpression(Value),
    #[error("Expected a property name or an expression, got: {0:?}")]
    ExpectedKeyOrExpression(Value),
    #[error("Interpolate stop not found for input value: {0}. Expression: {1}")]
    InterpolateStopNotFound(Value, Value),
    #[error("Cannot interpolate between values: {0} and {1}")]
    CannotInterpolate(Value, Value),
    #[error("Single string expected, got: {0:?}")]
    SingleStringExpected(Vec<Value>),
    #[error("Single array expected, got: {0:?}")]
    SingleArrayExpected(Vec<Value>),
    #[error("Single value expected, got: {0:?}")]
    SingleValueExpected(Vec<Value>),
    #[error("Exactly two elemented expected, got: {0:?}")]
    TwoElementsExpected(Vec<Value>),
    #[error("At least two elemented expected, got: {0:?}")]
    AtLeastTwoElementsExpected(Vec<Value>),
    #[error("At least one number expected, got: {0:?}")]
    NumbersExpected(Vec<Value>),
    #[error("Property '{0}' missing in {1:?}")]
    PropertyMissing(String, HashMap<String, Value>),
    #[error("Value must be a number, got: {0}")]
    ExpectedNumber(Value),
    #[error("Value must be a string, got: {0}")]
    ExpectedString(Value),
    #[error("Number must be a float, got: {0}")]
    ExpectedFloat(Number),
    #[error("Could not serialize a float. Is it NaN?")]
    CouldNotSerializeFloat,
    #[error(transparent)]
    ColorParse(color::ParseError),
    #[error("No case or match arm was matched. Expression: {0}")]
    UnmatchedCaseOrMatch(Value),
}

/// Context in which style expressions are evaluated.
pub struct Context {
    geometry_type: String,
    properties: HashMap<String, Value>,
    zoom: u8,
}

impl Context {
    pub fn new(geometry_type: String, properties: HashMap<String, Value>, zoom: u8) -> Self {
        Self {
            geometry_type,
            properties,
            zoom,
        }
    }

    pub(crate) fn zoom(&self) -> u8 {
        self.zoom
    }

    pub(crate) fn properties(&self) -> &HashMap<String, Value> {
        &self.properties
    }

    /// Evaluate a style expression.
    /// <https://maplibre.org/maplibre-style-spec/expressions/>
    pub fn evaluate(&self, value: &Value) -> Result<Value, Error> {
        match value {
            Value::Array(values) => {
                let Some((Value::String(operator), arguments)) = values.split_first() else {
                    return Err(Error::InvalidExpression(value.clone()));
                };

                match operator.as_str() {
                    "zoom" => Ok(Value::Number((self.zoom as i64).into())),
                    "geometry-type" => Ok(Value::String(self.geometry_type.clone())),
                    "literal" => single_array(arguments),
                    "!" => match self.evaluate(&single_value(arguments)?)? {
                        Value::Bool(b) => Ok(Value::Bool(!b)),
                        _ => Err(Error::InvalidExpression(value.clone())),
                    },
                    "get" => {
                        let key = single_string(arguments)?;
                        Ok(self.properties.get(key).cloned().unwrap_or(Value::Null))
                    }
                    "has" => Ok(Value::Bool(
                        self.properties.contains_key(single_string(arguments)?),
                    )),
                    "!has" => Ok(Value::Bool(
                        !self.properties.contains_key(single_string(arguments)?),
                    )),
                    "match" => {
                        let (value, arms) = first_and_rest(arguments)?;
                        let evaluated_value = self.evaluate(value)?;
                        for arm in arms.chunks(2) {
                            match arm.iter().as_slice() {
                                [arm_value, arm_result] => {
                                    if match_arm(&evaluated_value, arm_value) {
                                        return self.evaluate(arm_result);
                                    }
                                }
                                [default] => {
                                    return self.evaluate(default);
                                }
                                _ => unreachable!(),
                            }
                        }
                        Err(Error::UnmatchedCaseOrMatch(value.clone()))
                    }
                    "case" => {
                        for arm in arguments.chunks(2) {
                            match arm.iter().as_slice() {
                                [condition, arm_result] => {
                                    let evaluated_condition = self.evaluate(condition)?;
                                    if let Value::Bool(true) = evaluated_condition {
                                        return self.evaluate(arm_result);
                                    }
                                }
                                [default] => {
                                    return self.evaluate(default);
                                }
                                _ => unreachable!(),
                            }
                        }
                        Err(Error::UnmatchedCaseOrMatch(value.clone()))
                    }
                    "coalesce" => {
                        for argument in arguments {
                            match self.evaluate(argument)? {
                                Value::Null => continue,
                                non_null => return Ok(non_null),
                            }
                        }
                        Ok(Value::Null)
                    }
                    "concat" => {
                        let mut result = String::new();
                        for argument in arguments {
                            result.push_str(&to_string(self.evaluate(argument)?));
                        }
                        Ok(Value::String(result))
                    }
                    "to-string" => Ok(Value::String(to_string(
                        self.evaluate(&single_value(arguments)?)?,
                    ))),
                    "in" => {
                        let (value, list) = first_and_rest(arguments)?;
                        let value = self.property_or_expression(value)?;

                        for item in list {
                            if value == self.evaluate(item)? {
                                return Ok(Value::Bool(true));
                            }
                        }

                        Ok(Value::Bool(false))
                    }
                    "==" => {
                        let (left, right) = two_elements(arguments)?;
                        Ok(Value::Bool(
                            self.property_or_expression(left)?
                                == self.property_or_expression(right)?,
                        ))
                    }
                    "!=" => {
                        let (left, right) = two_elements(arguments)?;
                        let left = self.property_or_expression(left)?;
                        Ok(Value::Bool(left != *right))
                    }
                    "<" => {
                        let (left, right) = two_elements(arguments)?;
                        let left = self.property_or_expression(left)?;
                        Ok(Value::Bool(lt(&left, right)))
                    }
                    ">" => {
                        let (left, right) = two_elements(arguments)?;
                        let left = self.property_or_expression(left)?;
                        Ok(Value::Bool(lt(right, &left)))
                    }
                    "<=" => {
                        let (left, right) = two_elements(arguments)?;
                        let left = self.property_or_expression(left)?;
                        Ok(Value::Bool(lte(&left, right)))
                    }
                    ">=" => {
                        let (left, right) = two_elements(arguments)?;
                        let left = self.property_or_expression(left)?;
                        Ok(Value::Bool(lte(right, &left)))
                    }
                    "any" => Ok(arguments
                        .iter()
                        .try_fold(false, |acc, value| {
                            Ok(acc || self.evaluate(value)? == Value::Bool(true))
                        })?
                        .into()),
                    "all" => Ok(arguments
                        .iter()
                        .try_fold(true, |acc, value| {
                            Ok(acc && self.evaluate(value)? == Value::Bool(true))
                        })?
                        .into()),
                    "+" => number(self.numbers(arguments)?.into_iter().sum()),
                    "*" => number(self.numbers(arguments)?.into_iter().product()),
                    "-" => match self.numbers(arguments)?[..] {
                        [value] => number(-value),
                        [left, right] => number(left - right),
                        _ => Err(Error::TwoElementsExpected(arguments.to_vec())),
                    },
                    "/" => match self.numbers(arguments)?[..] {
                        [left, right] => number(left / right),
                        _ => Err(Error::TwoElementsExpected(arguments.to_vec())),
                    },
                    "min" => number(
                        self.numbers(arguments)?
                            .into_iter()
                            .fold(f64::INFINITY, f64::min),
                    ),
                    "max" => number(
                        self.numbers(arguments)?
                            .into_iter()
                            .fold(f64::NEG_INFINITY, f64::max),
                    ),
                    "step" => {
                        let (input, rest) = first_and_rest(arguments)?;
                        let input = self.evaluate(input)?;
                        let (mut output, stops) = first_and_rest(rest)?;

                        // Stops are pairs of [input, output], in increasing order of input.
                        for stop in stops.chunks(2) {
                            match stop {
                                [threshold, stop_output] if lte(threshold, &input) => {
                                    output = stop_output;
                                }
                                _ => break,
                            }
                        }
                        self.evaluate(output)
                    }
                    "interpolate" => {
                        let (interpolation_type, args) = first_and_rest(arguments)?;
                        let base = interpolation_base(interpolation_type);
                        let (input, stops) = first_and_rest(args)?;
                        let input = self.evaluate(input)?;

                        // Stops are pairs of [input, output].
                        let stops = stops
                            .chunks(2)
                            .map(|chunk| (chunk[0].clone(), chunk[1].clone()))
                            .collect::<Vec<_>>();

                        // Find the two stops surrounding the input value.
                        let stop_pair = stops.windows(2).find(|pair| {
                            let left_stop = &pair[0].0;
                            let right_stop = &pair[1].0;
                            lte(left_stop, &input) && lte(&input, right_stop)
                        });

                        if let Some(stop_pair) = stop_pair {
                            let input_delta = numeric_difference(&stop_pair[1].0, &stop_pair[0].0)?;

                            // Position of the input value between the two stops (0.0 to 1.0).
                            let input_position = exponential_position(
                                base,
                                numeric_difference(&input, &stop_pair[0].0)?,
                                input_delta,
                            );

                            let result = lerp(
                                &self.evaluate(&stop_pair[0].1)?,
                                &self.evaluate(&stop_pair[1].1)?,
                                input_position,
                            )?;
                            Ok(result)
                        } else if lt(&input, &stops[0].0) {
                            Ok(stops[0].1.clone())
                        } else if lt(&stops[stops.len() - 1].0, &input) {
                            Ok(stops[stops.len() - 1].1.clone())
                        } else {
                            Err(Error::InterpolateStopNotFound(input, value.clone()))
                        }
                    }
                    "format" => {
                        let mut result = String::new();
                        for argument in arguments.chunks(2) {
                            let (input, _style_override) = two_elements(argument)?;
                            result.push_str(&string(&self.evaluate(input)?)?);
                        }
                        Ok(Value::String(result))
                    }
                    _ => Err(Error::InvalidExpression(value.clone())),
                }
            }
            primitive => Ok(primitive.clone()),
        }
    }

    /// Evaluate each of `arguments`, all of which have to be numbers, and of which there has to
    /// be at least one.
    fn numbers(&self, arguments: &[Value]) -> Result<Vec<f64>, Error> {
        if arguments.is_empty() {
            return Err(Error::NumbersExpected(arguments.to_vec()));
        }

        arguments
            .iter()
            .map(|argument| float(&self.evaluate(argument)?))
            .collect()
    }

    /// Evaluate token as either a property key (String) or an expression (Array).
    fn property_or_expression(&self, value: &Value) -> Result<Value, Error> {
        match value {
            Value::String(key) if key == "$type" => Ok(Value::String(self.geometry_type.clone())),
            Value::String(key) if key == "geometry-type" => {
                Ok(Value::String(self.geometry_type.clone()))
            }
            Value::String(key) if self.properties.contains_key(key) => Ok(self
                .properties
                .get(key)
                .ok_or(Error::PropertyMissing(key.clone(), self.properties.clone()))?
                .clone()),
            Value::Array(_) => self.evaluate(value),
            literal => Ok(literal.clone()),
        }
    }
}

/// Match `input` value against a `match` operator arm value.
/// <https://maplibre.org/maplibre-style-spec/expressions/#match>
fn match_arm(input: &Value, arm_value: &Value) -> bool {
    if let Value::Array(arm_values) = arm_value {
        arm_values.iter().any(|arm_value| arm_value == input)
    } else {
        input == arm_value
    }
}

/// Expect a float value.
fn float(v: &Value) -> Result<f64, Error> {
    if let Value::Number(n) = v {
        n.as_f64().ok_or(Error::ExpectedFloat(n.clone()))
    } else {
        Err(Error::ExpectedNumber(v.clone()))
    }
}

/// A number, kept an integer when it is whole, so that it equals the ones a style writes.
fn number(value: f64) -> Result<Value, Error> {
    if value.fract() == 0.0 && value.abs() < 2f64.powi(53) {
        Ok(Value::Number((value as i64).into()))
    } else {
        Number::from_f64(value)
            .map(Value::Number)
            .ok_or(Error::CouldNotSerializeFloat)
    }
}

/// Expect a string value.
fn string(v: &Value) -> Result<String, Error> {
    if let Value::String(s) = v {
        Ok(s.clone())
    } else {
        Err(Error::ExpectedString(v.clone()))
    }
}

/// Convert a value to a string the way `to-string` does.
/// <https://maplibre.org/maplibre-style-spec/expressions/#to-string>
fn to_string(v: Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s,
        // MapLibre's numbers are doubles, written as JavaScript's `String` writes them,
        // which `f64`'s `Display` matches but for exponents and -0.
        // `Number`'s own `Display` would write 3.0 as "3.0", to keep it a float.
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), |f| f.to_string()),
        other => other.to_string(),
    }
}

/// Linear interpolation between two Values (Numbers or Strings representing colors).
fn lerp(a: &Value, b: &Value, t: f64) -> Result<Value, Error> {
    match (a, b) {
        (Value::String(a), Value::String(b)) => {
            let a: AlphaColor<Srgb> = a.parse().map_err(Error::ColorParse)?;
            let b: AlphaColor<Srgb> = b.parse().map_err(Error::ColorParse)?;
            let color = a.lerp(b, t as f32, HueDirection::default());
            Ok(Value::String(color.to_rgba8().to_string()))
        }
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().ok_or(Error::ExpectedFloat(a.clone()))?;
            let b = b.as_f64().ok_or(Error::ExpectedFloat(b.clone()))?;
            Ok(Value::Number(
                Number::from_f64(a + (b - a) * t).ok_or(Error::CouldNotSerializeFloat)?,
            ))
        }
        _ => Err(Error::CannotInterpolate(a.clone(), b.clone())),
    }
}

fn numeric_difference(left: &Value, right: &Value) -> Result<f64, Error> {
    Ok(float(left)? - float(right)?)
}

/// Less than comparison for Numbers and Strings.
fn lt(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(l), Value::Number(r)) => l.as_f64() < r.as_f64(),
        (Value::String(l), Value::String(r)) => l < r,
        _ => false,
    }
}

/// Less than or equal comparison for Numbers and Strings.
fn lte(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(l), Value::Number(r)) => l.as_f64() <= r.as_f64(),
        (Value::String(l), Value::String(r)) => l <= r,
        _ => false,
    }
}

/// Expect exactly one string element.
fn single_string(values: &[Value]) -> Result<&str, Error> {
    if let [Value::String(s)] = values {
        Ok(s)
    } else {
        Err(Error::SingleStringExpected(values.to_vec()))
    }
}

/// Expect exactly one array element.
fn single_array(values: &[Value]) -> Result<Value, Error> {
    match values {
        [arr] if arr.is_array() => Ok(arr.clone()),
        _ => Err(Error::SingleArrayExpected(values.to_vec())),
    }
}

/// Expect exactly one element.
fn single_value(values: &[Value]) -> Result<Value, Error> {
    match values {
        [value] => Ok(value.clone()),
        _ => Err(Error::SingleValueExpected(values.to_vec())),
    }
}

/// Expect exactly two elements.
fn two_elements(slice: &[Value]) -> Result<(&Value, &Value), Error> {
    if let [a, b] = slice {
        Ok((a, b))
    } else {
        Err(Error::TwoElementsExpected(slice.to_vec()))
    }
}

/// The base of `["exponential", base]`, and 1 for `["linear"]`. Other interpolations are drawn
/// as linear.
fn interpolation_base(interpolation_type: &Value) -> f64 {
    match interpolation_type.as_array().map(Vec::as_slice) {
        Some([name, base]) if name == "exponential" => base.as_f64().unwrap_or(1.0),
        _ => 1.0,
    }
}

/// How far `distance` is along a stretch of `length`, from 0 to 1, where a `base` above 1 makes
/// the output grow faster towards the end.
fn exponential_position(base: f64, distance: f64, length: f64) -> f64 {
    if length == 0.0 {
        0.0
    } else if (base - 1.0).abs() < f64::EPSILON {
        distance / length
    } else {
        (base.powf(distance) - 1.0) / (base.powf(length) - 1.0)
    }
}

/// Expect two or more elements.
fn first_and_rest(slice: &[Value]) -> Result<(&Value, &[Value]), Error> {
    slice
        .split_first()
        .ok_or(Error::AtLeastTwoElementsExpected(slice.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Color, Filter};
    use egui::Color32;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn test_lerp() {
        assert_eq!(5.0, lerp(&json!(0), &json!(10.0), 0.5).unwrap());

        assert_eq!(
            "rgb(128, 128, 128)",
            lerp(&json!("rgb(0, 0, 0)"), &json!("rgb(255, 255, 255)"), 0.5).unwrap()
        );
    }

    #[test]
    fn test_eq_filter_matching() {
        let park = HashMap::from([("type".to_string(), json!("park"))]);
        let park_context = Context::new("Point".to_string(), park, 1);

        let forest = HashMap::from([("type".to_string(), json!("forest"))]);
        let forest_context = Context::new("Point".to_string(), forest, 1);

        let filter = Filter(json!(["==", "type", "park"]));

        assert!(filter.matches(&park_context));
        assert!(!filter.matches(&forest_context));
    }

    /// `$type` seems to be legacy from old Mapbox GL JS, but is still supported in MapLibre
    /// and used in Protomap styles.
    #[test]
    fn test_eq_filter_matching_type() {
        let line_filter = Filter(json!(["==", "$type", "Line"]));
        let point_filter = Filter(json!(["==", "$type", "Point"]));

        let properties = HashMap::new();
        let point_context = Context::new("Point".to_string(), properties, 1);

        assert!(point_filter.matches(&point_context));
        assert!(!line_filter.matches(&point_context));
    }

    #[test]
    fn test_in_filter() {
        let park = HashMap::from([("type".to_string(), json!("park"))]);
        let park_context = Context::new("Point".to_string(), park, 1);

        let road = HashMap::from([("type".to_string(), json!("road"))]);
        let road_context = Context::new("Point".to_string(), road, 1);

        let filter = Filter(json!(["in", "type", "park", "forest"]));

        assert!(filter.matches(&park_context));
        assert!(!filter.matches(&road_context));
    }

    #[test]
    fn test_evaluate_color() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            Color(Value::String("#ffffff".to_string())).evaluate(&context),
            Color32::WHITE
        );

        assert_eq!(
            Color(Value::String("red".to_string())).evaluate(&context),
            Color32::RED
        );
    }

    #[test]
    fn test_literal_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context.evaluate(&json!(["literal", [1, 2, 3]])).unwrap(),
            json!([1, 2, 3])
        );
    }

    #[test]
    fn test_get_operator() {
        let properties = HashMap::from([("name".to_string(), json!("Polska"))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context.evaluate(&json!(["get", "name"]),).unwrap(),
            json!("Polska")
        );

        assert_eq!(
            context.evaluate(&json!(["get", "population"]),).unwrap(),
            Value::Null
        );
    }

    #[test]
    fn test_has_operator() {
        let properties = HashMap::from([("name".to_string(), json!("Polska"))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context.evaluate(&json!(["has", "name"])).unwrap(),
            json!(true)
        );
    }

    #[test]
    fn test_not_has_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context.evaluate(&json!(["!has", "name"])).unwrap(),
            json!(true)
        );
    }

    #[test]
    fn test_match_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!([
                    "match",
                    42,
                    1,
                    "Not this one",
                    2,
                    "Also not this one",
                    42,
                    "Got it!",
                ]),)
                .unwrap(),
            json!("Got it!")
        );
    }

    #[test]
    fn test_match_operator_reaching_default() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!([
                    "match",
                    42,
                    1,
                    "Not this one",
                    2,
                    "Also not this one",
                    "It's the default!",
                ]))
                .unwrap(),
            json!("It's the default!")
        );
    }

    #[test]
    fn test_match_when_arm_label_is_an_array() {
        let properties = HashMap::new();
        let context = Context::new("Polygon".to_string(), properties, 1);

        assert_eq!(
            json!(true),
            context
                .evaluate(&json!([
                    "match",
                    ["geometry-type"],
                    ["MultiPolygon", "Polygon"],
                    true,
                    false
                ]))
                .unwrap()
        );
    }

    #[test]
    fn test_case_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!([
                    "case",
                    false,
                    "Not this one",
                    false,
                    "Also not this one",
                    true,
                    "Got it!",
                ]))
                .unwrap(),
            json!("Got it!")
        );

        assert_eq!(
            context
                .evaluate(&json!(["case", false, "first", false, "second", "default"]))
                .unwrap(),
            json!("default")
        );
    }

    #[test]
    fn test_coalesce_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!(["coalesce", Value::Null, "Got it!"]))
                .unwrap(),
            json!("Got it!")
        );

        assert_eq!(
            context
                .evaluate(&json!(["coalesce", Value::Null, Value::Null]))
                .unwrap(),
            Value::Null
        );
    }

    #[test]
    fn test_eq_operator() {
        let properties = HashMap::from([("name".to_string(), json!("Polska"))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!(["==", ["get", "name"], "Polska"]))
                .unwrap(),
            json!(true)
        );

        assert_eq!(
            context
                .evaluate(&json!(["==", "Polska", ["get", "name"]]))
                .unwrap(),
            json!(true)
        );
    }

    #[test]
    fn test_in_operator() {
        let properties = HashMap::from([("name".to_string(), json!("Polska"))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!(["in", "name", "one", "two", "Polska", "three"]))
                .unwrap(),
            json!(true)
        );

        assert_eq!(
            context
                .evaluate(&json!(["in", "name", "one", "two", "three"]))
                .unwrap(),
            json!(false)
        );
    }

    #[test]
    fn test_any_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context.evaluate(&json!(["any", true, false])).unwrap(),
            json!(true)
        );

        assert_eq!(
            context.evaluate(&json!(["any", false, false])).unwrap(),
            json!(false)
        );
    }

    #[test]
    fn test_all_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context.evaluate(&json!(["all", true, false])).unwrap(),
            json!(false)
        );

        assert_eq!(
            context.evaluate(&json!(["all", true, true])).unwrap(),
            json!(true)
        );
    }

    #[test]
    fn test_interpolate_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        // https://maplibre.org/maplibre-style-spec/expressions/#interpolate
        assert_eq!(
            context
                .evaluate(&json!(["interpolate", ["linear"], 5, 0, 0, 10, 100]))
                .unwrap(),
            json!(50.0)
        );

        // Integers mixed with floats should be supported as well.
        assert_eq!(
            context
                .evaluate(&json!([
                    "interpolate",
                    ["linear"],
                    5,
                    0.0,
                    0.0,
                    10.0,
                    100.0
                ]))
                .unwrap(),
            json!(50.0)
        );

        // After stop values should be equal to last stop.
        assert_eq!(
            context
                .evaluate(&json!(["interpolate", ["linear"], 15, 0, 0, 10, 100]))
                .unwrap(),
            json!(100)
        );

        // Integers mixed with floats should be supported as well.
        assert_eq!(
            context
                .evaluate(&json!([
                    "interpolate",
                    ["linear"],
                    5,
                    0.0,
                    0.0,
                    10.0,
                    100.0
                ]))
                .unwrap(),
            json!(50.0)
        );

        // After stop values should be equal to last stop.
        assert_eq!(
            context
                .evaluate(&json!(["interpolate", ["linear"], 15, 0, 0, 10, 100]))
                .unwrap(),
            json!(100)
        );
    }

    /// https://maplibre.org/maplibre-style-spec/expressions/#step
    #[test]
    fn step_gives_the_output_of_the_last_stop_not_above_the_input() {
        let at_zoom = |zoom| Context::new("Point".to_string(), HashMap::new(), zoom);
        let step = json!(["step", ["zoom"], "far", 4, "mid", 14, "close"]);

        for (zoom, expected) in [
            (0, "far"),
            (3, "far"),
            (4, "mid"),
            (13, "mid"),
            (14, "close"),
        ] {
            assert_eq!(
                at_zoom(zoom).evaluate(&step).unwrap(),
                json!(expected),
                "{zoom}"
            );
        }

        let dashes = json!([
            "step",
            ["zoom"],
            ["literal", [8, 8]],
            14,
            ["literal", [4, 2]]
        ]);
        assert_eq!(at_zoom(12).evaluate(&dashes).unwrap(), json!([8, 8]));
    }

    #[test]
    fn test_interpolate_operator_with_evaluated_stop() {
        let properties = HashMap::from([("zoom".to_string(), json!(5))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!([
                    "interpolate",
                    ["linear"],
                    5,
                    0,
                    0,
                    10,
                    ["get", "zoom"]
                ]))
                .unwrap(),
            json!(2.5)
        );
    }

    #[test]
    fn test_negation_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(context.evaluate(&json!(["!", false])).unwrap(), json!(true));
    }

    /// Cases from maplibre-style-spec's test/integration/expression/tests/concat.
    #[test]
    fn test_concat_operator() {
        let properties = HashMap::from([
            ("a".to_string(), json!("a")),
            ("1".to_string(), json!(1)),
            ("true".to_string(), json!(true)),
        ]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(context.evaluate(&json!(["concat"])).unwrap(), json!(""));
        assert_eq!(
            context.evaluate(&json!(["concat", "foo"])).unwrap(),
            json!("foo")
        );
        assert_eq!(
            context.evaluate(&json!(["concat", "a", "b", "c"])).unwrap(),
            json!("abc")
        );
        assert_eq!(
            context
                .evaluate(&json!([
                    "concat",
                    ["get", "a"],
                    ["get", "1"],
                    ["get", "true"]
                ]))
                .unwrap(),
            json!("a1true")
        );
    }

    /// A missing property is null, which concatenates as an empty string rather than failing
    /// the whole expression.
    #[test]
    fn test_concat_operator_with_missing_property() {
        let properties = HashMap::from([("name:nonlatin".to_string(), json!("東京"))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!([
                    "concat",
                    ["get", "name:latin"],
                    "\n",
                    ["get", "name:nonlatin"]
                ]))
                .unwrap(),
            json!("\n東京")
        );
    }

    /// Vector tiles may hold an integer as a float. MapLibre writes it without a fraction,
    /// as JavaScript's `String(3)` does.
    #[test]
    fn test_concat_operator_with_float_property() {
        let properties = HashMap::from([
            ("integral".to_string(), json!(3.0)),
            ("fractional".to_string(), json!(1.5)),
        ]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!([
                    "concat",
                    ["get", "integral"],
                    " ",
                    ["get", "fractional"]
                ]))
                .unwrap(),
            json!("3 1.5")
        );
    }

    /// Cases from maplibre-style-spec's test/integration/expression/tests/to-string,
    /// except `color`, as Walkers has no `rgba` operator.
    #[test]
    fn test_to_string_operator() {
        for (property, expected) in [
            (json!(1), "1"),
            (json!(false), "false"),
            (json!(null), ""),
            (json!("string"), "string"),
            (json!([1, 2]), "[1,2]"),
            (json!({"y": 1}), r#"{"y":1}"#),
        ] {
            let properties = HashMap::from([("x".to_string(), property)]);
            let context = Context::new("Point".to_string(), properties, 1);

            assert_eq!(
                context
                    .evaluate(&json!(["to-string", ["get", "x"]]))
                    .unwrap(),
                json!(expected)
            );
        }

        let context = Context::new("Point".to_string(), HashMap::new(), 1);
        assert!(
            context
                .evaluate(&json!(["to-string", ["get", "x"], ["get", "y"]]))
                .is_err()
        );
    }

    /// MapLibre's numbers are doubles, so an integer beyond 2^53 loses precision there too.
    #[test]
    fn test_to_string_operator_with_large_integer() {
        let properties = HashMap::from([("x".to_string(), json!(9007199254740993u64))]);
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!(["to-string", ["get", "x"]]))
                .unwrap(),
            json!("9007199254740992")
        );
    }

    #[test]
    fn test_format_operator() {
        let properties = HashMap::new();
        let context = Context::new("Point".to_string(), properties, 1);

        assert_eq!(
            context
                .evaluate(&json!(["format", "Hello", {}, "World", {}]))
                .unwrap(),
            json!("HelloWorld")
        );
    }

    /// Evaluate `expression` at zoom 10, for a feature whose `width` is 1.
    fn evaluate_math(expression: Value) -> Result<Value, Error> {
        let properties = HashMap::from([("width".to_string(), json!(1))]);
        Context::new("LineString".to_string(), properties, 10).evaluate(&expression)
    }

    #[test]
    fn test_arithmetic_operators() {
        for (expression, expected) in [
            (json!(["+", 1, 2, 3.5]), json!(6.5)),
            (json!(["-", 10, 4]), json!(6)),
            (json!(["-", 3]), json!(-3)),
            (json!(["*", 2, 3, 0.5]), json!(3)),
            (json!(["/", 7, 2]), json!(3.5)),
            (json!(["min", 3, 1.5, 2]), json!(1.5)),
            (json!(["max", 3, 1.5, 2]), json!(3)),
        ] {
            assert_eq!(
                evaluate_math(expression.clone()).unwrap(),
                expected,
                "{expression}"
            );
        }
    }

    /// 1 + 2 is the 3 a style writes, rather than a 3.0 which does not equal it.
    #[test]
    fn test_whole_arithmetic_result_equals_an_integer() {
        assert_eq!(
            evaluate_math(json!(["==", ["+", 1, 2], 3])).unwrap(),
            json!(true)
        );
    }

    /// Such as a line which is a pixel wider than another one, whatever the zoom.
    #[test]
    fn test_arithmetic_operands_are_expressions() {
        let wider = json!([
            "+",
            ["interpolate", ["linear"], ["zoom"], 0, 0, 20, 20],
            ["get", "width"]
        ]);

        assert_eq!(evaluate_math(wider).unwrap(), json!(11));
    }

    #[test]
    fn test_arithmetic_errors() {
        for expression in [
            json!(["+"]),
            json!(["+", "one", 2]),
            json!(["-", 1, 2, 3]),
            json!(["/", 1, 0]),
        ] {
            assert!(evaluate_math(expression.clone()).is_err(), "{expression}");
        }
    }
}
