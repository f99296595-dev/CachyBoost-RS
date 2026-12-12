//! Public web-pack estimates and daily ECB rates, fetched as a single snapshot.
//! Column order is USD, CAD, GBP, EUR. Prices use cents, rates use 1/100000 EUR quotes.

use std::fmt::Write;
use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use roxmltree::{Document, ParsingOptions};

use crate::config::Lang;
use crate::security::{
    resolve_trusted_bin, run_cmd_timeout, secure_cache_dir, write_private_file_atomic,
};

const PRICES: &str = "https://robloxden.com/guides/most-expensive-roblox-items";
const RATES: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
const CACHE: &str = "robux-v1.txt";
pub const PERIOD: u64 = 5 * 60 * 60;
pub const CURRENCIES: [&str; 4] = ["USD", "CAD", "GBP", "EUR"];
type Prices = [[i32; 4]; 3];
type Rates = [i64; 4];

#[derive(Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub prices: Prices,
    pub rates: Rates,
    pub fx_date: String,
    pub checked: u64,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            prices: [
                [499, 699, 499, 599],
                [999, 1399, 999, 1199],
                [1999, 2799, 1999, 2399],
            ],
            rates: [108_200, 155_240, 83_505, 100_000],
            fx_date: "2026-12-11".into(),
            checked: 0,
        }
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Snapshot {
    fn valid(&self) -> bool {
        let d = self.fx_date.as_bytes();
        d.len() == 10
            && d.iter().enumerate().all(|(i, b)| {
                if matches!(i, 4 | 7) {
                    *b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
            && self.rates[3] == 100_000
            && self.rates.iter().all(|r| (10_000..=1_000_000).contains(r))
            && self
                .prices
                .iter()
                .flatten()
                .all(|p| (1..=100_000).contains(p))
            && self
                .prices
                .windows(2)
                .all(|pair| (0..4).all(|i| pair[0][i] < pair[1][i]))
    }

    fn encode(&self) -> String {
        let mut data = format!("{} {}", self.checked, self.fx_date);
        for v in self.rates {
            let _ = write!(data, " {v}");
        }
        for v in self.prices.iter().flatten() {
            let _ = write!(data, " {v}");
        }
        data
    }

    fn decode(text: &str, now: u64) -> Option<Self> {
        let mut fields = text.split_whitespace();
        let checked = fields.next()?.parse().ok()?;
        if checked == 0 || checked > now {
            return None;
        }
        let mut data = Self {
            checked,
            fx_date: fields.next()?.to_owned(),
            rates: [0; 4],
            prices: [[0; 4]; 3],
        };
        for v in &mut data.rates {
            *v = fields.next()?.parse().ok()?;
        }
        for v in data.prices.iter_mut().flatten() {
            *v = fields.next()?.parse().ok()?;
        }
        (fields.next().is_none() && data.valid()).then_some(data)
    }

    pub fn cached() -> Option<Self> {
        let path = secure_cache_dir().ok()?.join(CACHE);
        let info = fs::symlink_metadata(&path).ok()?;
        if !info.is_file() || info.len() > 512 {
            return None;
        }
        Self::decode(&fs::read_to_string(path).ok()?, now_secs())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Curl,
    Network,
    Prices,
    Rates,
    Invalid,
    Cache,
}

impl Failure {
    pub fn message(self, lang: Lang) -> &'static str {
        match self {
            Self::Curl => lang.tr("curl not found", "Не найден curl"),
            Self::Network => lang.tr("Download failed", "Ошибка загрузки"),
            Self::Prices => lang.tr("Price table unavailable", "Таблица цен недоступна"),
            Self::Rates => lang.tr("ECB rates unavailable", "Нет курсов ЕЦБ"),
            Self::Invalid => lang.tr("Invalid market data", "Некорректные данные"),
            Self::Cache => lang.tr("Could not save prices", "Не удалось сохранить цены"),
        }
    }
}

fn download(url: &'static str) -> Result<String, Failure> {
    let bin = resolve_trusted_bin(if cfg!(windows) { "curl.exe" } else { "curl" })
        .ok_or(Failure::Curl)?;
    // -q must be first: ignore local curl configuration, cookies and custom destinations.
    let response = run_cmd_timeout(
        &bin,
        &[
            "-q",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            "12",
            "--max-filesize",
            "1048576",
            url,
        ],
        Duration::from_secs(14),
    )
    .map_err(|_| Failure::Network)?;
    if !response.status.success() || response.stdout.len() > 1_048_576 {
        return Err(Failure::Network);
    }
    String::from_utf8(response.stdout).map_err(|_| Failure::Invalid)
}

fn document(xml: &str) -> Option<Document<'_>> {
    Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: 4096,
            ..Default::default()
        },
    )
    .ok()
}

// Avoid floating point rounding when converting decimal prices or ECB rates.
fn decimal(s: &str, places: u32) -> Option<i64> {
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || fraction.len() > places as usize
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let base = whole.parse::<i64>().ok()?.checked_mul(10i64.pow(places))?;
    let tail = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().ok()?
    };
    base.checked_add(tail * 10i64.pow(places - fraction.len() as u32))
}

fn parse_prices(html: &str) -> Option<Prices> {
    // Only the web table is XML-compatible. Reject layout changes instead of mixing up
    // console quantities or interpreting Canadian dollars as US dollars.
    let marker = html.find("Robux (Web/PC)")?;
    let start = html[..marker].rfind("<table")?;
    let end = marker + html[marker..].find("</table>")? + "</table>".len();
    let doc = document(&html[start..end])?;
    let mut rows = doc
        .descendants()
        .filter(|n| n.has_tag_name("tr"))
        .map(|row| {
            row.children()
                .filter(|n| n.is_element())
                .map(|cell| {
                    cell.descendants()
                        .filter(|n| n.is_text())
                        .filter_map(|n| n.text())
                        .collect::<String>()
                        .trim()
                        .to_owned()
                })
                .collect::<Vec<_>>()
        });
    let header = rows.next()?;
    if header.len() != 6 || header[0] != "Robux (Web/PC)" || header[2..] != CURRENCIES {
        return None;
    }
    let mut prices = [[0; 4]; 3];
    for cells in rows {
        let index = match cells.first()?.as_str() {
            "500" => 0,
            "1,000" | "1000" => 1,
            "2,000" | "2000" => 2,
            _ => continue,
        };
        if cells.len() != 6 || prices[index][0] != 0 {
            return None;
        }
        for (i, symbol) in ['$', '$', '£', '€'].into_iter().enumerate() {
            let value = cells[i + 2].strip_prefix(symbol)?.trim();
            prices[index][i] = decimal(value, 2)?.try_into().ok()?;
        }
    }
    prices.iter().flatten().all(|v| *v > 0).then_some(prices)
}

fn parse_rates(xml: &str) -> Option<(String, Rates)> {
    let doc = document(xml)?;
    let daily = doc
        .descendants()
        .find(|n| n.has_tag_name("Cube") && n.has_attribute("time"))?;
    let mut rates = [0, 0, 0, 100_000];
    for (i, code) in CURRENCIES[..3].iter().enumerate() {
        let rate = daily
            .children()
            .find(|n| n.attribute("currency") == Some(*code))?;
        rates[i] = decimal(rate.attribute("rate")?, 5)?;
    }
    Some((daily.attribute("time")?.to_owned(), rates))
}

pub fn refresh() -> Result<Snapshot, Failure> {
    let prices = parse_prices(&download(PRICES)?).ok_or(Failure::Prices)?;
    let (fx_date, rates) = parse_rates(&download(RATES)?).ok_or(Failure::Rates)?;
    let data = Snapshot {
        checked: now_secs(),
        prices,
        rates,
        fx_date,
    };
    if !data.valid() {
        return Err(Failure::Invalid);
    }
    let path = secure_cache_dir().map_err(|_| Failure::Cache)?.join(CACHE);
    write_private_file_atomic(&path, data.encode().as_bytes()).map_err(|_| Failure::Cache)?;
    Ok(data)
}

#[derive(Default)]
pub struct Feed {
    pub data: Snapshot,
    pub busy: bool,
    pub failure: Option<Failure>,
    last_attempt: u64,
}

impl Feed {
    pub fn load(&mut self) {
        if let Some(data) = Snapshot::cached() {
            self.last_attempt = data.checked;
            self.data = data;
        }
    }

    pub fn due(&self, now: u64) -> bool {
        !self.busy
            && (self.last_attempt == 0
                || now < self.last_attempt
                || now - self.last_attempt >= PERIOD)
    }

    pub fn finish(&mut self, result: Result<Snapshot, Failure>, now: u64) {
        self.busy = false;
        match result {
            Ok(data) => {
                self.last_attempt = data.checked;
                self.failure = None;
                self.data = data;
            }
            Err(error) => {
                self.last_attempt = now;
                self.failure = Some(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_every_five_hours_without_overlap_or_retry_loops() {
        let mut feed = Feed::default();
        assert!(feed.due(100));
        feed.busy = true;
        assert!(!feed.due(100));
        feed.finish(
            Ok(Snapshot {
                checked: 100,
                ..Snapshot::default()
            }),
            100,
        );
        assert!(!feed.due(18_099));
        assert!(feed.due(18_100));
        let previous = feed.data.encode();
        feed.finish(Err(Failure::Network), 18_105);
        assert_eq!(feed.data.encode(), previous);
        assert_eq!(feed.failure, Some(Failure::Network));
        assert!(!feed.due(36_104));
        assert!(feed.due(36_105));
        assert!(feed.due(99)); // system clock moved backwards
    }

    #[test]
    fn cache_accepts_stale_data_but_rejects_bad_or_future_snapshots() {
        let mut data = Snapshot {
            checked: 123,
            ..Snapshot::default()
        };
        let text = data.encode();
        assert_eq!(Snapshot::decode(&text, 123 + PERIOD).as_ref(), Some(&data));
        assert!(Snapshot::decode(&text, 122).is_none());
        assert!(Snapshot::decode(text.rsplit_once(' ').unwrap().0, 123).is_none());
        data.rates[1] = 0;
        assert!(Snapshot::decode(&data.encode(), 123).is_none());
    }

    #[test]
    fn web_price_table_requires_all_packs_and_currency_order() {
        let table = "<table>
            <tr><th>Robux (Web/PC)</th><th>Other</th><th>USD</th><th>CAD</th><th>GBP</th><th>EUR</th></tr>
            <tr><td><p>500</p></td><td>400</td><td>$5.01</td><td>$6.89</td><td>£4.11</td><td>€5.05</td></tr>
            <tr><td>1,000</td><td>800</td><td>$10</td><td>$14</td><td>£8</td><td>€11</td></tr>
            <tr><td>2000</td><td>1700</td><td>$20</td><td>$27</td><td>£16</td><td>€21</td></tr>
        </table>";
        assert_eq!(parse_prices(table).unwrap()[0], [501, 689, 411, 505]);
        assert!(parse_prices(&table.replace("CAD", "USD")).is_none());
        assert!(parse_prices(&table.replace("500", "400")).is_none());
        assert!(parse_prices(&table.replace("$5.01", "$5.001")).is_none());
    }

    #[test]
    fn exchange_rates_are_matched_by_currency_and_scaled() {
        let xml = "<Cube time='2026-12-11'><Cube currency='GBP' rate='0.81234'/>
            <Cube currency='CAD' rate='1.5'/><Cube currency='USD' rate='1.09'/></Cube>";
        assert_eq!(
            parse_rates(xml),
            Some(("2026-12-11".into(), [109000, 150000, 81234, 100000]))
        );
        assert!(parse_rates(&xml.replace("GBP", "JPY")).is_none());
    }
}
