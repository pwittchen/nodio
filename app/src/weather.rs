//! Current weather for the home screen's Weather widget (SPEC §7.1). Only called while that
//! widget is shown: the approximate location comes from the public IP address (ipwho.is), the
//! conditions from Open-Meteo. Neither needs an account or a key; a generic User-Agent is sent.
//! Results are cached so the widget never asks more than every `TTL`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const LOCATE: &str = "https://ipwho.is/?fields=success,city,latitude,longitude";
const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";

/// How long fetched conditions are reused.
const TTL: Duration = Duration::from_mins(20);
/// How long a located place is reused (the Mac may move between networks).
const LOCATION_TTL: Duration = Duration::from_hours(3);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weather {
    /// Nearest city of the IP location; empty when unknown.
    pub city: String,
    /// Degrees Celsius.
    pub temperature: f64,
    pub high: f64,
    pub low: f64,
    /// WMO weather interpretation code.
    pub code: u32,
    pub is_day: bool,
}

#[derive(Clone)]
struct Place {
    city: String,
    lat: f64,
    lon: f64,
}

static PLACE: Mutex<Option<(Instant, Place)>> = Mutex::new(None);
static CURRENT: Mutex<Option<(Instant, Weather)>> = Mutex::new(None);

#[derive(Deserialize)]
struct Located {
    success: bool,
    #[serde(default)]
    city: String,
    #[serde(default)]
    latitude: f64,
    #[serde(default)]
    longitude: f64,
}

#[derive(Deserialize)]
struct Forecast {
    current: Current,
    daily: Daily,
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f64,
    weather_code: u32,
    is_day: u8,
}

#[derive(Deserialize)]
struct Daily {
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("nodio")
        .https_only(true)
        .build()
        .into()
}

fn get<T: for<'de> Deserialize<'de>>(agent: &ureq::Agent, url: &str) -> Result<T, String> {
    agent
        .get(url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json::<T>()
        .map_err(|e| e.to_string())
}

fn cached<T: Clone>(slot: &Mutex<Option<(Instant, T)>>, ttl: Duration) -> Option<T> {
    let guard = slot.lock().ok()?;
    guard
        .as_ref()
        .filter(|(at, _)| at.elapsed() < ttl)
        .map(|(_, v)| v.clone())
}

fn store<T>(slot: &Mutex<Option<(Instant, T)>>, value: T) {
    if let Ok(mut guard) = slot.lock() {
        *guard = Some((Instant::now(), value));
    }
}

fn locate(agent: &ureq::Agent) -> Result<Place, String> {
    if let Some(place) = cached(&PLACE, LOCATION_TTL) {
        return Ok(place);
    }
    let found: Located = get(agent, LOCATE)?;
    if !found.success {
        return Err("Location unavailable".into());
    }
    let place = Place {
        city: found.city,
        lat: found.latitude,
        lon: found.longitude,
    };
    store(&PLACE, place.clone());
    Ok(place)
}

fn forecast_url(lat: f64, lon: f64) -> String {
    format!(
        "{FORECAST}?latitude={lat:.3}&longitude={lon:.3}&current=temperature_2m,weather_code,is_day\
         &daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=1"
    )
}

fn parse(city: String, f: &Forecast) -> Weather {
    Weather {
        city,
        temperature: f.current.temperature_2m,
        high: f
            .daily
            .temperature_2m_max
            .first()
            .copied()
            .unwrap_or(f.current.temperature_2m),
        low: f
            .daily
            .temperature_2m_min
            .first()
            .copied()
            .unwrap_or(f.current.temperature_2m),
        code: f.current.weather_code,
        is_day: f.current.is_day != 0,
    }
}

/// The current weather where this Mac appears to be (blocking; call off the main thread).
pub fn current() -> Result<Weather, String> {
    if let Some(w) = cached(&CURRENT, TTL) {
        return Ok(w);
    }
    let agent = agent();
    let place = locate(&agent)?;
    let forecast: Forecast =
        get(&agent, &forecast_url(place.lat, place.lon)).inspect_err(|_| {
            // A stale location may be the cause; locate again next time.
            if let Ok(mut p) = PLACE.lock() {
                *p = None;
            }
        })?;
    let weather = parse(place.city, &forecast);
    store(&CURRENT, weather.clone());
    Ok(weather)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo_response() {
        let json = r#"{"current":{"time":"2026-12-08T10:00","temperature_2m":3.4,"weather_code":61,"is_day":1},
            "daily":{"time":["2026-12-08"],"temperature_2m_max":[5.1],"temperature_2m_min":[-0.7]}}"#;
        let f: Forecast = serde_json::from_str(json).unwrap();
        let w = parse("Warsaw".into(), &f);
        assert_eq!(
            w,
            Weather {
                city: "Warsaw".into(),
                temperature: 3.4,
                high: 5.1,
                low: -0.7,
                code: 61,
                is_day: true
            }
        );
    }

    #[test]
    fn parses_ipwhois_response() {
        let ok: Located = serde_json::from_str(
            r#"{"success":true,"city":"Kraków","latitude":50.06,"longitude":19.94}"#,
        )
        .unwrap();
        assert!(ok.success);
        assert_eq!(ok.city, "Kraków");
        let failed: Located =
            serde_json::from_str(r#"{"success":false,"message":"Reserved range"}"#).unwrap();
        assert!(!failed.success);
    }

    #[test]
    fn forecast_url_has_rounded_coordinates() {
        let url = forecast_url(52.229_676, 21.012_229);
        assert!(url.contains("latitude=52.230&longitude=21.012"));
        assert!(url.contains("current=temperature_2m,weather_code,is_day"));
    }
}
