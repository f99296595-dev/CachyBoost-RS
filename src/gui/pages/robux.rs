//! Web pack comparison using the last complete price and exchange rate snapshot.
//! Store amounts as minor currency units, round once after conversion to USD.

use crate::config::Lang;
use crate::gui::actions::Action;
use crate::gui::canvas::{ButtonStyle, UiCanvas, UiRect};
use crate::gui::state::RenderCtx;
use crate::robux::{now_secs, Feed, Snapshot, CURRENCIES, PERIOD};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pack {
    #[default]
    Small,
    Medium,
    Large,
}

impl Pack {
    fn amount(self) -> i32 {
        match self {
            Self::Small => 500,
            Self::Medium => 1000,
            Self::Large => 2000,
        }
    }
}

pub struct Comparison {
    pub pack: Pack,
    pub feed: Feed,
    reference_cents: i32,
}

impl Default for Comparison {
    fn default() -> Self {
        Self {
            pack: Pack::Small,
            feed: Feed::default(),
            reference_cents: 650,
        }
    }
}

impl Comparison {
    pub fn adjust(&mut self, cents: i32) {
        self.reference_cents = self.reference_cents.saturating_add(cents).clamp(5, 9995);
    }

    fn reference_total(&self) -> i32 {
        self.reference_cents * (self.pack.amount() / 500)
    }
}

#[derive(Clone, Copy)]
struct Offer {
    region: &'static str,
    currency: &'static str,
    cents: i32,
    usd_cents: i32,
}

fn offers(pack: Pack, lang: Lang, data: &Snapshot) -> [Offer; 4] {
    let regions = [
        lang.tr("United States", "США"),
        lang.tr("Canada", "Канада"),
        lang.tr("United Kingdom", "Великобритания"),
        lang.tr("Germany", "Германия"),
    ];
    let mut rows: [Offer; 4] = std::array::from_fn(|i| {
        let cents = data.prices[pack as usize][i];
        let rate = data.rates[i];
        let usd_cents = ((i64::from(cents) * data.rates[0] + rate / 2) / rate) as i32;
        Offer {
            region: regions[i],
            currency: CURRENCIES[i],
            cents,
            usd_cents,
        }
    });
    rows.sort_unstable_by_key(|r| r.usd_cents);
    rows
}

fn usd(cents: i32) -> String {
    format!("${:.2}", f64::from(cents) / 100.0)
}

pub fn render(c: &mut UiCanvas<'_>, area: UiRect, comparison: &Comparison, ctx: &RenderCtx<'_>) {
    let p = c.palette;
    let lang = ctx.lang();
    let x = area.x + 18.0;
    let right = area.x + area.w - 18.0;
    let width = right - x;
    let pack = comparison.pack;
    let rows = offers(pack, lang, &comparison.feed.data);
    let controls = UiRect::new(area.x, area.y, area.w, 108.0);
    c.draw_card(controls, false);
    c.draw_text(
        ctx.tr("Web pack", "Пакет Robux"),
        x,
        area.y + 16.0,
        13.0,
        true,
        p.text_primary,
    );
    for (i, option) in [Pack::Small, Pack::Medium, Pack::Large]
        .into_iter()
        .enumerate()
    {
        c.draw_button(
            UiRect::new(x + i as f32 * 76.0, area.y + 43.0, 68.0, 33.0),
            &option.amount().to_string(),
            ButtonStyle::toggle(option == pack),
            Some(Action::RobuxPack(option)),
        );
    }
    let base_x = right - 360.0;
    c.draw_text(
        ctx.tr(
            "Your price per 500 Robux (USD)",
            "Ваша цена за 500 Robux (USD)",
        ),
        base_x,
        area.y + 16.0,
        13.0,
        true,
        p.text_primary,
    );
    let price = usd(comparison.reference_cents);
    let price_w = c.measure(&price, 19.0, true);
    c.draw_text(
        &price,
        base_x + 180.0 - price_w / 2.0,
        area.y + 49.0,
        19.0,
        true,
        p.text_primary,
    );
    for (offset, delta, label) in [
        (0.0, -50, "−0.50"),
        (66.0, -5, "−0.05"),
        (234.0, 5, "+0.05"),
        (300.0, 50, "+0.50"),
    ] {
        c.draw_button(
            UiRect::new(base_x + offset, area.y + 43.0, 60.0, 33.0),
            label,
            ButtonStyle::normal_if((5..=9995).contains(&(comparison.reference_cents + delta))),
            Some(Action::AdjustRobuxPrice(delta)),
        );
    }
    let total = comparison.reference_total();
    let reference = format!(
        "{} Robux  ·  {} {}",
        pack.amount(),
        ctx.tr("your total", "по вашей цене"),
        usd(total)
    );
    c.draw_text(
        &reference,
        base_x,
        area.y + 83.0,
        11.5,
        false,
        p.text_secondary,
    );

    let table = UiRect::new(area.x, area.y + 120.0, area.w, (area.h - 263.0).min(435.0));
    c.draw_card(table, false);
    let heading = format!(
        "{} Robux  ·  {}",
        pack.amount(),
        ctx.tr("Lowest USD price first", "От меньшей цены к большей")
    );
    c.draw_text(&heading, x, table.y + 16.0, 15.0, true, p.text_primary);
    let columns = [
        (0.0, ctx.tr("Region", "Регион")),
        (0.26, ctx.tr("Local price", "Цена в регионе")),
        (0.49, ctx.tr("In USD", "В долларах")),
        (
            0.71,
            ctx.tr("Compared with your total", "Разница с вашей ценой"),
        ),
    ];
    for (pos, title) in columns {
        c.draw_text(
            title,
            x + width * pos,
            table.y + 53.0,
            11.5,
            true,
            p.text_secondary,
        );
    }
    let row_h = (table.h - 90.0) / rows.len() as f32;
    for (i, row) in rows.iter().enumerate() {
        let top = table.y + 77.0 + i as f32 * row_h;
        let y = top + row_h * 0.5 - 8.0;
        if i == 0 {
            c.fill_rounded_rect(
                UiRect::new(x - 8.0, top, width + 16.0, row_h),
                7.0,
                p.accent_secondary.with_alpha(26),
            );
        } else {
            c.draw_line(x, top, right, top, p.border, 1.0);
        }
        let diff = row.usd_cents - total;
        let color = match diff.cmp(&0) {
            std::cmp::Ordering::Less => p.accent_secondary,
            std::cmp::Ordering::Equal => p.text_secondary,
            std::cmp::Ordering::Greater => p.status_warn,
        };
        let delta = if diff == 0 {
            ctx.tr("Same price", "Та же цена").to_owned()
        } else {
            format!(
                "{}{}  ({:+.1}%)",
                if diff < 0 { "−" } else { "+" },
                usd(diff.abs()),
                100.0 * f64::from(diff) / f64::from(total)
            )
        };
        let local = format!("{:.2} {}", f64::from(row.cents) / 100.0, row.currency);
        c.draw_text(row.region, x, y, 13.5, true, p.text_primary);
        c.draw_text(
            &local,
            x + width * columns[1].0,
            y,
            13.5,
            false,
            p.text_primary,
        );
        c.draw_text(
            &usd(row.usd_cents),
            x + width * columns[2].0,
            y,
            14.0,
            true,
            p.text_primary,
        );
        c.draw_text(&delta, x + width * columns[3].0, y, 13.0, true, color);
    }

    let y = table.y + table.h + 12.0;
    c.draw_card(UiRect::new(area.x, y, area.w, 131.0), false);
    let feed = &comparison.feed;
    let age = now_secs().saturating_sub(feed.data.checked);
    let status = if feed.busy {
        ctx.tr(
            "Checking prices and exchange rates…",
            "Проверяю цены и курсы…",
        )
    } else if let Some(error) = feed.failure {
        error.message(lang)
    } else if feed.data.checked == 0 {
        ctx.tr("Built-in estimates", "Встроенные цены")
    } else if age >= PERIOD {
        ctx.tr(
            "Cached estimates · refresh due",
            "Сохранённые цены · пора обновить",
        )
    } else {
        ctx.tr("Estimated web prices", "Справочные цены на сайте")
    };
    let warn = !feed.busy && (feed.failure.is_some() || age >= PERIOD);
    c.draw_text_clipped(
        status,
        (x, y + 16.0),
        14.0,
        true,
        if warn { p.status_warn } else { p.text_primary },
        width - 300.0,
    );
    let auto = match ctx.cfg.robux_auto {
        true => ctx.tr("Auto · every 5 h", "Авто · каждые 5 ч"),
        false => ctx.tr("Auto · off", "Авто · выкл"),
    };
    c.draw_button(
        UiRect::new(right - 290.0, y + 9.0, 158.0, 29.0),
        auto,
        ButtonStyle::toggle(ctx.cfg.robux_auto),
        Some(Action::ToggleRobuxAuto),
    );
    c.draw_button(
        UiRect::new(right - 124.0, y + 9.0, 124.0, 29.0),
        ctx.tr("Refresh now", "Обновить"),
        ButtonStyle::normal_if(!feed.busy),
        Some(Action::RefreshRobux),
    );
    let source = if feed.data.checked == 0 {
        ctx.tr("Built-in · 12 Dec 2026", "Встроенные данные · 12.12.2026")
            .to_owned()
    } else {
        let elapsed = if age < 60 {
            ctx.tr("just now", "только что").to_owned()
        } else {
            let hours = if age >= 3600 {
                format!("{} {} ", age / 3600, ctx.tr("h", "ч"))
            } else {
                String::new()
            };
            format!(
                "{hours}{} {}",
                (age / 60) % 60,
                ctx.tr("min ago", "мин назад")
            )
        };
        format!("Roblox Den · {} {elapsed}", ctx.tr("checked", "проверено"))
    };
    let detail = format!(
        "{}   ·   {} {}",
        source,
        ctx.tr("ECB rates", "Курсы ЕЦБ"),
        feed.data.fx_date
    );
    let notes = [
        &detail,
        ctx.tr("One-time web purchases. Mobile and console bundles can include fewer Robux.", "Разовая покупка на сайте. В приложении и на консоли пакет может содержать меньше Robux."),
        ctx.tr("Availability depends on your region. Check the final price, tax and bank fees at checkout.", "Доступность зависит от региона. Перед оплатой проверьте итоговую цену, налог и комиссию банка."),
    ];
    for (i, note) in notes.iter().enumerate() {
        c.draw_text_clipped(
            note,
            (x, y + 43.0 + 26.0 * i as f32),
            12.0,
            false,
            p.text_secondary,
            width,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_prices_compare_the_same_web_pack() {
        let rows = offers(Pack::Small, Lang::Ru, &Snapshot::default());
        assert_eq!(rows.map(|o| o.currency), ["CAD", "USD", "GBP", "EUR"]);
        assert_eq!(rows.map(|o| o.usd_cents), [487, 499, 647, 648]);
        assert_eq!(
            Comparison::default().reference_total() - rows[1].usd_cents,
            151
        );
        for (pack, us_price) in [(Pack::Medium, 999), (Pack::Large, 1999)] {
            let prices = offers(pack, Lang::En, &Snapshot::default());
            assert!(prices.windows(2).all(|p| p[0].usd_cents <= p[1].usd_cents));
            assert_eq!(
                prices
                    .iter()
                    .find(|p| p.currency == "USD")
                    .unwrap()
                    .usd_cents,
                us_price
            );
        }
    }

    #[test]
    fn comparison_scales_the_reference_and_bounds_adjustments() {
        let mut comparison = Comparison::default();
        comparison.adjust(-50);
        comparison.pack = Pack::Large;
        assert_eq!(comparison.reference_total(), 2400);
        comparison.adjust(i32::MIN);
        assert_eq!(comparison.reference_total(), 20);
        comparison.adjust(i32::MAX);
        assert_eq!(comparison.reference_total(), 39980);
    }
}
