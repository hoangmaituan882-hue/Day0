use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 小米天气城市搜索候选条目。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeatherCity {
    pub name: String,
    pub affiliation: String,
    pub location_key: String,
    pub latitude: String,
    pub longitude: String,
}

impl WeatherCity {
    /// 中国大陆以外城市（如 `accu:...`）需传 `isGlobal=true`。
    pub fn is_global(&self) -> bool {
        !self.location_key.starts_with("weathercn:")
    }
}

/// 精简语义天气分类（用于映射矢量天气图标与柔和色彩）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherKind {
    Sunny,
    PartlyCloudy,
    Cloudy,
    Rain,
    Storm,
    Snow,
    Fog,
    Wind,
}

impl WeatherKind {
    /// 将小米天气 v3 现象编码映射为精简矢量天气分类。
    pub fn from_xiaomi_code(code: i32) -> Self {
        match code {
            0 => Self::Sunny,
            1 => Self::PartlyCloudy,
            2 => Self::Cloudy,
            4 | 5 => Self::Storm,
            6 | 13..=17 | 19 | 26..=28 => Self::Snow,
            3 | 7..=12 | 21..=25 => Self::Rain,
            18 | 32 | 53 => Self::Fog,
            20 | 29..=31 => Self::Wind,
            _ => Self::Cloudy,
        }
    }
}

/// 单日天气预报摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyWeather {
    pub date: NaiveDate,
    pub code: i32,
    pub kind: WeatherKind,
    pub temp_high: i32,
    pub temp_low: i32,
}

impl DailyWeather {
    /// 紧凑温度文案（优先展示日间高温，如 `18°`）。
    pub fn short_temp(&self) -> String {
        format!("{}°", self.temp_high)
    }

    /// 宽列高低温区间文案（如 `18°/9°`）。
    pub fn range_temp(&self) -> String {
        format!("{}°/{}°", self.temp_high, self.temp_low)
    }
}

/// 仅对今日及未来共 7 天（`today..=today+6`）显示天气，过去日期与更远未来一律不显示。
#[inline]
pub fn is_within_seven_day_forecast(day: NaiveDate, today: NaiveDate) -> bool {
    day >= today && day <= today + Duration::days(6)
}

/// 解析小米天气 `/wtr-v3/location/city/search` 返回的城市 JSON 数组。
pub fn parse_xiaomi_city_search(raw: &str) -> Result<Vec<WeatherCity>, String> {
    let val: Value = serde_json::from_str(raw).map_err(|e| format!("解析城市结果失败：{e}"))?;
    let Some(arr) = val.as_array() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len().min(8));
    for item in arr.iter().take(8) {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let location_key = item
            .get("locationKey")
            .or_else(|| item.get("key"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() || location_key.is_empty() {
            continue;
        }
        let affiliation = item
            .get("affiliation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let latitude = item
            .get("latitude")
            .and_then(Value::as_str)
            .unwrap_or("0")
            .trim()
            .to_string();
        let longitude = item
            .get("longitude")
            .and_then(Value::as_str)
            .unwrap_or("0")
            .trim()
            .to_string();
        out.push(WeatherCity {
            name: name.to_string(),
            affiliation,
            location_key: location_key.to_string(),
            latitude,
            longitude,
        });
    }
    Ok(out)
}

fn parse_i32_field(v: &Value) -> Option<i32> {
    if let Some(n) = v.as_i64() {
        return Some(n as i32);
    }
    if let Some(f) = v.as_f64() {
        return Some(f.round() as i32);
    }
    v.as_str()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .map(|f| f.round() as i32)
}

/// 解析小米天气 `/wtr-v3/weather/all` 响应中的未来 7 天逐日预报。
pub fn parse_xiaomi_forecast(raw: &str, fallback_today: NaiveDate) -> Result<Vec<DailyWeather>, String> {
    let val: Value = serde_json::from_str(raw).map_err(|e| format!("解析天气数据失败：{e}"))?;
    let Some(daily) = val.get("forecastDaily") else {
        return Err("天气数据缺少 forecastDaily 字段".to_string());
    };

    let base_date = daily
        .get("pubTime")
        .and_then(Value::as_str)
        .and_then(|s| s.get(0..10))
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .unwrap_or(fallback_today);

    let temps = daily
        .get("temperature")
        .and_then(|t| t.get("value"))
        .and_then(Value::as_array)
        .ok_or_else(|| "天气数据缺少温度序列".to_string())?;

    let weathers = daily
        .get("weather")
        .and_then(|w| w.get("value"))
        .and_then(Value::as_array);

    let cur_weather_code = val
        .get("current")
        .and_then(|c| c.get("weather"))
        .and_then(parse_i32_field);

    let mut out = Vec::with_capacity(7);
    for (idx, t_item) in temps.iter().take(7).enumerate() {
        let from_t = t_item.get("from").and_then(parse_i32_field);
        let to_t = t_item.get("to").and_then(parse_i32_field);
        let (Some(a), Some(b)) = (from_t, to_t) else {
            continue;
        };
        let temp_high = a.max(b);
        let temp_low = a.min(b);

        let daily_code = weathers
            .and_then(|arr| arr.get(idx))
            .and_then(|w| w.get("from").or_else(|| w.get("to")))
            .and_then(parse_i32_field);
        let code = if idx == 0 {
            cur_weather_code.or(daily_code).unwrap_or(2)
        } else {
            daily_code.unwrap_or(2)
        };
        let date = base_date + Duration::days(idx as i64);
        out.push(DailyWeather {
            date,
            code,
            kind: WeatherKind::from_xiaomi_code(code),
            temp_high,
            temp_low,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xiaomi_city_search_and_7day_forecast() {
        let city_json = r#"[
            {"name":"北京市","affiliation":"中国","locationKey":"weathercn:101010100","latitude":"39.904","longitude":"116.408"},
            {"name":"东京","affiliation":"东京都, 日本","locationKey":"accu:226396","latitude":"35.683","longitude":"139.809"}
        ]"#;
        let cities = parse_xiaomi_city_search(city_json).expect("cities");
        assert_eq!(cities.len(), 2);
        assert!(!cities[0].is_global());
        assert!(cities[1].is_global());

        let forecast_json = r#"{
            "current": { "weather": "0" },
            "forecastDaily": {
                "pubTime": "2026-12-24T09:00:00+08:00",
                "temperature": { "value": [
                    {"from":"1","to":"-4"},
                    {"from":"-2","to":"-11"},
                    {"from":"3","to":"-7"},
                    {"from":"4","to":"-5"},
                    {"from":"5","to":"-3"},
                    {"from":"6","to":"-2"},
                    {"from":"7","to":"-1"},
                    {"from":"8","to":"0"}
                ]},
                "weather": { "value": [
                    {"from":"2","to":"1"},
                    {"from":"1","to":"0"},
                    {"from":"7","to":"2"},
                    {"from":"14","to":"2"},
                    {"from":"4","to":"1"},
                    {"from":"18","to":"1"},
                    {"from":"20","to":"0"},
                    {"from":"0","to":"0"}
                ]}
            }
        }"#;
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let days = parse_xiaomi_forecast(forecast_json, today).expect("forecast");
        assert_eq!(days.len(), 7);
        assert_eq!(days[0].date, today);
        assert_eq!(days[0].kind, WeatherKind::Sunny);
        assert_eq!(days[0].temp_high, 1);
        assert_eq!(days[0].temp_low, -4);
        assert_eq!(days[2].kind, WeatherKind::Rain);
        assert_eq!(days[3].kind, WeatherKind::Snow);
        assert_eq!(days[4].kind, WeatherKind::Storm);
        assert_eq!(days[5].kind, WeatherKind::Fog);
        assert_eq!(days[6].kind, WeatherKind::Wind);

        assert!(!is_within_seven_day_forecast(today - Duration::days(1), today));
        assert!(is_within_seven_day_forecast(today, today));
        assert!(is_within_seven_day_forecast(today + Duration::days(6), today));
        assert!(!is_within_seven_day_forecast(today + Duration::days(7), today));
    }
}
