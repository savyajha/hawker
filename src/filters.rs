use tera::{Kwargs, State, TeraResult, Value};

#[expect(
    clippy::needless_pass_by_value,
    reason = "Tera passes filter arguments by value"
)]
pub fn date(value: &str, kwargs: Kwargs, _: &State) -> TeraResult<String> {
    let format = kwargs.must_get::<&str>("format")?;
    let date: jiff::civil::Date = value
        .parse()
        .map_err(|error| tera::Error::message(format!("{value} is not a date: {error}")))?;
    jiff::fmt::strtime::format(format, date)
        .map_err(|error| tera::Error::message(format!("bad date format {format}: {error}")))
}

pub fn json_encode(value: &Value, _: Kwargs, _: &State) -> TeraResult<String> {
    let json = serde_json::to_string(&value).map_err(tera::Error::message)?;
    Ok(json.replace("</", "<\\/"))
}
