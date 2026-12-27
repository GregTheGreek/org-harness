use serde::Deserialize;

pub fn optional<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<i64>, D::Error> {
    required(deserializer).map(Some)
}

pub fn required<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    let number = serde_json::Number::deserialize(deserializer)?;
    let value = number
        .as_f64()
        .ok_or_else(|| serde::de::Error::custom("task time must be a number"))?;
    const JAVASCRIPT_INTEGER_MAX: f64 = 9_007_199_254_740_991.0;
    if !value.is_finite()
        || !(0.0..=JAVASCRIPT_INTEGER_MAX).contains(&value)
        || value.fract() != 0.0
    {
        return Err(serde::de::Error::custom(
            "task time must be a nonnegative safe JavaScript integer",
        ));
    }
    value.to_string().parse().map_err(serde::de::Error::custom)
}
