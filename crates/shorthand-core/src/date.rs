//! Dates and times as the user's region writes them.

use icu_calendar::Date;
use icu_datetime::DateTimeFormatter;
use icu_datetime::fieldsets::{M, MD, MDE, T, YMD};
use icu_datetime::input::Time;
use icu_datetime::options::YearStyle;
use icu_locale_core::Locale;
use icu_locale_core::extensions::unicode::{key, value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DateFormat {
    /// December 27, 2026
    #[default]
    Automatic,
    /// Sunday, December 27
    Weekday,
    /// 12/27/2026
    Numeric,
    /// Dec 27
    Short,
    /// 27 December 2026
    DayFirst,
    /// 2026-12-27
    Iso,
}

impl DateFormat {
    pub const ALL: [DateFormat; 6] = [
        DateFormat::Automatic,
        DateFormat::Weekday,
        DateFormat::Numeric,
        DateFormat::Short,
        DateFormat::DayFirst,
        DateFormat::Iso,
    ];
}

/// What a shifted date counts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Days,
    Weeks,
    Months,
}

impl Unit {
    pub const ALL: [Unit; 3] = [Unit::Days, Unit::Weeks, Unit::Months];
}

/// How far from today a date is. `add` is negative for an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    pub add: i32,
    pub unit: Unit,
}

/// A date in a snippet: how it is written, and which day it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Dated {
    pub format: DateFormat,
    /// None: today.
    pub shift: Option<Shift>,
}

impl From<DateFormat> for Dated {
    fn from(format: DateFormat) -> Dated {
        Dated {
            format,
            shift: None,
        }
    }
}

/// Today's date is kept as the format's name alone, another day with its distance.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Stored {
    Today(DateFormat),
    Shifted(Shifted),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shifted {
    format: DateFormat,
    add: i32,
    unit: Unit,
}

impl From<Stored> for Dated {
    fn from(s: Stored) -> Dated {
        match s {
            Stored::Today(format) => format.into(),
            Stored::Shifted(Shifted { format, add, unit }) => Dated {
                format,
                shift: Some(Shift { add, unit }),
            },
        }
    }
}

impl From<Dated> for Stored {
    fn from(d: Dated) -> Stored {
        match d.shift {
            None => Stored::Today(d.format),
            Some(Shift { add, unit }) => Stored::Shifted(Shifted {
                format: d.format,
                add,
                unit,
            }),
        }
    }
}

/// The moment and the region to write it for.
#[derive(Clone, Debug)]
pub struct Dates {
    pub day: jiff::civil::Date,
    pub time: jiff::civil::Time,
    pub locale: Locale,
    /// Whether the panel's clock counts to 24. `None`: as the region does.
    pub to_24: Option<bool>,
}

impl Dates {
    pub fn now() -> Dates {
        let now = jiff::Zoned::now();
        Dates {
            day: now.date(),
            time: now.time(),
            to_24: panel_to_24(),
            locale: locale_from(|name| std::env::var(name).ok()),
        }
    }

    /// 3:07 PM or 15:07
    pub fn time(&self) -> String {
        let (h, m) = (self.time.hour() as u8, self.time.minute() as u8);
        let plain = || format!("{h:02}:{m:02}");
        let Ok(time) = Time::try_new(h, m, 0, 0) else {
            return plain();
        };
        let mut locale = self.locale.clone();
        if let Some(to_24) = self.to_24 {
            let cycle = if to_24 { value!("h23") } else { value!("h12") };
            locale.extensions.unicode.keywords.set(key!("hc"), cycle);
        }
        DateTimeFormatter::try_new((&locale).into(), T::hm())
            // A narrow space before PM looks wrong, or is a box, in many programs.
            .map(|f| f.format(&time).to_string().replace('\u{202f}', " "))
            .unwrap_or_else(|_| plain())
    }

    /// The same moment on the day `shift` away. A month too short for the day gives its last one.
    pub fn shifted(&self, shift: Option<Shift>) -> Dates {
        let mut out = self.clone();
        if let Some(Shift { add, unit }) = shift {
            let add = i64::from(add);
            let span = match unit {
                Unit::Days => jiff::Span::new().try_days(add),
                Unit::Weeks => jiff::Span::new().try_weeks(add),
                Unit::Months => jiff::Span::new().try_months(add),
            };
            // A day past the calendar's end stays today.
            if let Ok(day) = span.and_then(|s| self.day.checked_add(s)) {
                out.day = day;
            }
        }
        out
    }

    pub fn write(&self, date: Dated) -> String {
        self.shifted(date.shift).format(date.format)
    }

    pub fn format(&self, how: DateFormat) -> String {
        let (y, m, d) = (
            i32::from(self.day.year()),
            self.day.month() as u8,
            self.day.day() as u8,
        );
        let iso = || format!("{y:04}-{m:02}-{d:02}");
        if how == DateFormat::Iso {
            return iso();
        }
        let Ok(date) = Date::try_new_iso(y, m, d) else {
            return iso();
        };
        let prefs = || (&self.locale).into();
        let written = match how {
            DateFormat::Automatic => DateTimeFormatter::try_new(prefs(), YMD::long())
                .map(|f| f.format(&date).to_string()),
            DateFormat::Weekday => DateTimeFormatter::try_new(prefs(), MDE::long())
                .map(|f| f.format(&date).to_string()),
            DateFormat::Numeric => {
                DateTimeFormatter::try_new(prefs(), YMD::short().with_year_style(YearStyle::Full))
                    .map(|f| f.format(&date).to_string())
            }
            DateFormat::Short => DateTimeFormatter::try_new(prefs(), MD::medium())
                .map(|f| f.format(&date).to_string()),
            DateFormat::DayFirst => DateTimeFormatter::try_new(prefs(), M::long())
                .map(|f| format!("{d} {} {y}", f.format(&date))),
            DateFormat::Iso => return iso(),
        };
        written.unwrap_or_else(|_| iso())
    }
}

/// The choice in COSMIC Settings for the panel's clock.
fn panel_to_24() -> Option<bool> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    let file = config.join("cosmic/com.system76.CosmicAppletTime/v1/military_time");
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

/// The region of dates, from `LC_ALL`, `LC_TIME` or `LANG`, in that order.
pub fn locale_from(var: impl Fn(&str) -> Option<String>) -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|name| var(name).filter(|v| !v.is_empty()))
        .and_then(|v| {
            // `de_DE.UTF-8@euro` names the region de-DE.
            let tag = v.split(['.', '@']).next()?.replace('_', "-");
            Locale::try_from_str(&tag).ok()
        })
        .filter(|l| !matches!(l.id.language.as_str(), "c" | "posix"))
        .unwrap_or(icu_locale_core::locale!("en-US"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(locale: &str) -> Dates {
        Dates {
            day: jiff::civil::date(2026, 12, 27),
            time: jiff::civil::time(15, 7, 0, 0),
            to_24: None,
            locale: locale.parse().unwrap(),
        }
    }

    #[test]
    fn each_format_reads_as_the_list_of_formats_shows_it() {
        let got: Vec<String> = DateFormat::ALL
            .iter()
            .map(|f| on("en-US").format(*f))
            .collect();
        assert_eq!(
            got,
            [
                "December 27, 2026",
                "Sunday, December 27",
                "12/27/2026",
                "Dec 27",
                "27 December 2026",
                "2026-12-27",
            ]
        );
    }

    #[test]
    fn a_date_later_or_earlier_is_counted_as_a_calendar_does() {
        let from = |day: &str, add, unit| {
            let dates = Dates {
                day: day.parse().unwrap(),
                ..on("en-US")
            };
            dates.write(Dated {
                format: DateFormat::Iso,
                shift: Some(Shift { add, unit }),
            })
        };
        assert_eq!(from("2026-12-27", 14, Unit::Days), "2027-01-10");
        assert_eq!(from("2026-12-27", -2, Unit::Weeks), "2026-12-13");
        assert_eq!(from("2027-01-31", 1, Unit::Months), "2027-02-28");
    }

    #[test]
    fn another_region_writes_its_own_way() {
        assert_eq!(
            on("de-DE").format(DateFormat::Automatic),
            "27. Dezember 2026"
        );
        assert_eq!(on("de-DE").format(DateFormat::Numeric), "27.12.2026");
        assert_eq!(on("de-DE").time(), "15:07");
        assert_eq!(on("en-US").time(), "3:07 PM");
        let panel = Dates {
            to_24: Some(true),
            ..on("en-US")
        };
        assert_eq!(panel.time(), "15:07", "the panel's clock wins");
    }

    #[test]
    fn the_region_comes_from_the_date_setting_before_the_language() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |name: &str| pairs.iter().find(|p| p.0 == name).map(|p| p.1.to_string())
        };
        let of = |pairs| locale_from(env(pairs)).to_string();
        assert_eq!(
            of(&[("LANG", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8")]),
            "de-DE"
        );
        assert_eq!(of(&[("LANG", "fr_FR.UTF-8@euro"), ("LC_ALL", "")]), "fr-FR");
        assert_eq!(of(&[("LANG", "C.UTF-8")]), "en-US");
        assert_eq!(of(&[]), "en-US");
    }
}
