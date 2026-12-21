#![windows_subsystem = "windows"]
//! Weather plugin with ASCII icons. Data: open-meteo.com, free and without an account.
//! Click it to choose a city: city.txt opens, and its first line is used.
use plugin::deg;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(15 * 60);
/// Right after Windows starts, the network is often a few seconds late.
fn again(rows: &[Value]) -> Duration {
    Duration::from_secs(if rows.is_empty() { 15 } else { 60 })
}
const DAYS_AHEAD: usize = 4;
const WIDTH: usize = 13; // characters kept for the big icon
const HINT: &str = "# Write your city on the first line, for example: Gdynia\n";

const BIG: [(&str, [&str; 5]); 10] = [
    ("sun", ["    \\ | /", "     .-.", "  --(   )--", "     `-'", "    / | \\"]),
    ("moon", ["      _..", "    .' /  *", "   (  (", "    `._\\_,", "  *    '"]),
    ("partly", ["   \\ | /", "  -- .--.", "    (    )_", "   (____(__)", ""]),
    ("cloud", ["", "     .--.", "   _(    )_", "  (____(___)", ""]),
    ("fog", ["", "  _ - _ - _", "   - _ - _ -", "  _ - _ - _", "   - _ - _ -"]),
    ("drizzle", ["     .--.", "   _(    )_", "  (____(___)", "    '  '  '", "      '  '"]),
    ("rain", ["     .--.", "   _(    )_", "  (____(___)", "   / / / / /", "  / / / / /"]),
    ("sleet", ["     .--.", "   _(    )_", "  (____(___)", "   / * / * /", "  * / * / *"]),
    ("snow", ["     .--.", "   _(    )_", "  (____(___)", "    *  *  *", "   *  *  *"]),
    ("storm", ["     .--.", "   _(    )_", "  (____(___)", "   / /_ / /", "  /  /_/ /"]),
];
fn small(icon: &str) -> &'static str {
    match icon {
        "sun" => " \\o/ ",
        "moon" => "  C  ",
        "partly" => "\\(_) ",
        "cloud" => "(__) ",
        "fog" => "=-=- ",
        "drizzle" => "' ' '",
        "rain" => "/////",
        "sleet" => "/*/*/",
        "snow" => "* * *",
        _ => "/_/_ ",
    }
}
/// Icon and words for a WMO weather code.
fn kind(code: i64, day: bool) -> (&'static str, String) {
    let (icon, words) = match code {
        0 | 1 => (if day { "sun" } else { "moon" }, if code == 0 { "clear" } else { "mostly clear" }),
        2 => (if day { "partly" } else { "cloud" }, "partly cloudy"),
        3 => ("cloud", "overcast"),
        45 | 48 => ("fog", "fog"),
        51 | 53 | 55 => ("drizzle", "drizzle"),
        56 | 57 | 66 | 67 => ("sleet", "freezing rain"),
        61 | 80 => ("rain", "light rain"),
        63 | 81 => ("rain", "rain"),
        65 | 82 => ("rain", "heavy rain"),
        71 | 85 => ("snow", "light snow"),
        73 | 77 => ("snow", "snow"),
        75 | 86 => ("snow", "heavy snow"),
        95 | 96 | 99 => ("storm", "storm"),
        _ => return ("cloud", format!("code {code}")),
    };
    (icon, words.into())
}

fn row(text: &str, right: &str, color: &str, right_color: &str, tight: bool) -> Value {
    json!({"text": text, "right": right, "color": color, "right_color": right_color, "tight": tight, "id": "city"})
}
fn say(text: &str, color: &str) -> Value {
    row(text, "", color, "accent", false)
}
/// Windows' own curl, so nothing else needs to be installed.
fn get(url: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
    let out = std::process::Command::new("C:\\Windows\\System32\\curl.exe")
        .args(["-fsS", "--max-time", "20", "-A", "DUCKDOCK weather", &format!("{url}?{}", q.join("&"))])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}
fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.,".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

struct Place {
    name: String,
    lat: String,
    lon: String,
}
fn find(city: &str) -> Result<Option<Place>, String> {
    let v = get("https://geocoding-api.open-meteo.com/v1/search", &[("name", city), ("count", "1")])?;
    Ok(v["results"].get(0).map(|r| Place { name: r["name"].as_str().unwrap_or(city).into(), lat: r["latitude"].to_string(), lon: r["longitude"].to_string() }))
}
fn draw(name: &str, d: &Value) -> Option<Vec<Value>> {
    let (now, days) = (&d["current"], &d["daily"]);
    let (icon, words) = kind(now["weather_code"].as_i64()?, now["is_day"].as_i64() != Some(0));
    let side = [
        name.to_uppercase(),
        format!("{}°C", deg(now["temperature_2m"].as_f64()?)),
        words,
        format!("feels like {}°C", deg(now["apparent_temperature"].as_f64()?)),
        format!("wind {:.0} km/h  hum {:.0}%", now["wind_speed_10m"].as_f64()?, now["relative_humidity_2m"].as_f64()?),
    ];
    let color = if icon == "sun" || icon == "storm" { "warn" } else { "accent" };
    let art = BIG.iter().find(|b| b.0 == icon)?.1;
    let mut rows: Vec<Value> = art
        .iter()
        .zip(&side)
        .zip(["muted", "accent", "accent", "muted", "muted"])
        .map(|((a, s), c)| row(&format!("{a:WIDTH$}"), s, color, c, true))
        .collect();
    rows.push(json!({"fill": "-", "tight": true}));
    const NAMES: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
    for i in 1..days["time"].as_array()?.len() {
        let date = days["time"][i].as_str()?;
        let (y, m, dd) = (date[..4].parse::<i64>().ok()?, date[5..7].parse::<i64>().ok()?, date[8..10].parse::<i64>().ok()?);
        let (icon, words) = kind(days["weather_code"][i].as_i64()?, true);
        let wet = days["precipitation_probability_max"][i].as_f64().map_or(String::new(), |w| format!("{w:.0}%"));
        let (low, high) = (days["temperature_2m_min"][i].as_f64()?, days["temperature_2m_max"][i].as_f64()?);
        let mut r = row(&format!("{}  {}  {words}", NAMES[weekday(y, m, dd)], small(icon)), &format!("{wet} {:>4} /{:>3}°C", deg(low), deg(high)), "muted", "accent", false);
        r["fill"] = ".".into();
        rows.push(r);
    }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    rows.push(plugin::head("// open-meteo.com", &format!("{:02}:{:02}", t.wHour, t.wMinute)));
    Some(rows)
}
/// Monday is 0.
fn weekday(y: i64, m: i64, d: i64) -> usize {
    let (y, m) = if m < 3 { (y - 1, m + 12) } else { (y, m) };
    ((d + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400 + 5) % 7) as usize
}

fn city_file() -> PathBuf {
    std::env::current_dir().unwrap_or_default().join("city.txt")
}
fn city() -> String {
    let text = std::fs::read_to_string(city_file()).unwrap_or_default();
    text.trim_start_matches('\u{feff}').lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or_default().into()
}

fn main() {
    plugin::events(|v| {
        if plugin::clicked(&v).is_some() {
            let f = city_file();
            if !f.exists() {
                let _ = std::fs::write(&f, format!("\n{HINT}"));
            }
            plugin::open(&f.to_string_lossy());
        }
    });
    let (mut last, mut due, mut place, mut rows): (Option<String>, Instant, Option<Place>, Vec<Value>) = (None, Instant::now(), None, vec![]);
    loop {
        let want = city();
        if last.as_ref() != Some(&want) {
            (due, place) = (Instant::now(), None);
            rows.clear();
            if want.is_empty() {
                plugin::show(&[say("No city yet.", "accent"), say("Click here, write your city, then save the file.", "muted")]);
            }
            last = Some(want.clone());
        }
        if !want.is_empty() && Instant::now() >= due {
            let found = match place.take() {
                Some(p) => Ok(Some(p)),
                None => find(&want),
            };
            match found {
                Ok(None) => {
                    plugin::show(&[say(&format!("Can't find \"{want}\"."), "warn"), say("Click here to change the city.", "muted")]);
                    due = Instant::now() + Duration::from_secs(86400 * 365);
                }
                Ok(Some(p)) => {
                    let ask = [
                        ("latitude", p.lat.as_str()),
                        ("longitude", p.lon.as_str()),
                        ("timezone", "auto"),
                        ("current", "temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day"),
                        ("daily", "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max"),
                        ("forecast_days", &(DAYS_AHEAD + 1).to_string()),
                    ];
                    match get("https://api.open-meteo.com/v1/forecast", &ask).ok().and_then(|d| draw(&p.name, &d)) {
                        Some(r) => {
                            rows = r;
                            plugin::show(&rows);
                            due = Instant::now() + EVERY;
                        }
                        None => {
                            let mut r = rows.clone();
                            r.push(say(if rows.is_empty() { "No connection yet. Trying again." } else { "No connection. Trying again in a minute." }, "warn"));
                            plugin::show(&r);
                            due = Instant::now() + again(&rows);
                        }
                    }
                    place = Some(p);
                }
                Err(_) => {
                    let mut r = rows.clone();
                    r.push(say(if rows.is_empty() { "No connection yet. Trying again." } else { "No connection. Trying again in a minute." }, "warn"));
                    plugin::show(&r);
                    due = Instant::now() + again(&rows);
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_words_and_days() {
        for c in [0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82, 85, 86, 95, 96, 99] {
            let (icon, words) = kind(c, true);
            assert!(!words.starts_with("code") && BIG.iter().any(|b| b.0 == icon));
        }
        assert!(BIG.iter().all(|b| b.1.iter().all(|l| l.chars().count() <= WIDTH)));
        assert_eq!([weekday(2026, 12, 20), weekday(2026, 12, 21), weekday(2027, 1, 1), weekday(2024, 2, 29)], [6, 0, 4, 3]);
        assert_eq!(encode("Łódź Kaliska"), "%C5%81%C3%B3d%C5%BA%20Kaliska");
        let d: Value = serde_json::from_str(r#"{"current":{"temperature_2m":-0.3,"apparent_temperature":-4,"relative_humidity_2m":80,"weather_code":2,"wind_speed_10m":12,"is_day":0},
            "daily":{"time":["2026-12-20","2026-12-21"],"weather_code":[3,71],"temperature_2m_min":[-1,-2.6],"temperature_2m_max":[2,1],"precipitation_probability_max":[10,null]}}"#).unwrap();
        let rows = draw("Kraków", &d).unwrap();
        assert_eq!(rows[0]["right"], "KRAKÓW");
        assert_eq!(rows[1]["right"], "0°C");
        assert!(rows[6]["text"].as_str().unwrap().starts_with("MON  * * *  light snow"));
        assert_eq!(rows[6]["right"], "   -3 /  1°C");
    }
}
