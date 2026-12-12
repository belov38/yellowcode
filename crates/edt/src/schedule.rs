use crate::Fail;
use crate::xml::{El, esc_attr, kids, local};

const ATTRS: [(&str, &str, &str); 12] = [
    ("BeginDate", "beginDate", "0001-01-01"),
    ("EndDate", "endDate", "0001-01-01"),
    ("BeginTime", "beginTime", "00:00:00"),
    ("EndTime", "endTime", "00:00:00"),
    ("CompletionTime", "completionTime", "00:00:00"),
    ("CompletionInterval", "completionInterval", "0"),
    ("RepeatPeriodInDay", "repeatPeriodInDay", "0"),
    ("RepeatPause", "repeatPause", "0"),
    ("WeekDayInMonth", "weekDayInMonth", "0"),
    ("DayInMonth", "dayInMonth", "0"),
    ("WeeksPeriod", "weeksPeriod", "1"),
    ("DaysRepeatPeriod", "daysRepeatPeriod", "0"),
];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn attrs(e: El) -> Result<String, Fail> {
    for a in e.attributes() {
        if a.namespace().is_none() && !ATTRS.iter().any(|(_, n, _)| *n == a.name()) {
            return Err(Fail::rule(format!("schedule attribute {}", a.name())));
        }
    }
    Ok(ATTRS
        .iter()
        .map(|(x, n, d)| format!(" {x}=\"{}\"", esc_attr(e.attribute(*n).unwrap_or(d))))
        .collect())
}

fn numbers(e: El, tag: &str, names: &[&str], out_tag: &str) -> Result<String, Fail> {
    let mut v = Vec::new();
    for c in kids(e).filter(|c| local(*c) == tag) {
        let t = c.text().unwrap_or_default();
        let n = names
            .iter()
            .position(|x| *x == t)
            .ok_or_else(|| Fail::rule(format!("schedule {tag} {t}")))?;
        v.push((n + 1).to_string());
    }
    Ok(if v.is_empty() {
        format!("<{out_tag}/>")
    } else {
        format!("<{out_tag}>{}</{out_tag}>", v.join(" "))
    })
}

pub(crate) fn schedule(root: El) -> Result<Vec<u8>, Fail> {
    if local(root) != "Schedule" {
        return Err(Fail::rule("schedule root"));
    }
    for c in kids(root) {
        if !matches!(local(c), "weekDays" | "months" | "dailySchedules") {
            return Err(Fail::rule(format!("schedule element {}", local(c))));
        }
    }
    let mut s = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<JobSchedule xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">\r\n",
    );
    s.push_str(&format!("\t<Schedule{}>\r\n", attrs(root)?));
    s.push_str(&format!(
        "\t\t{}\r\n",
        numbers(root, "weekDays", &DAYS, "ent:WeekDays")?
    ));
    s.push_str(&format!(
        "\t\t{}\r\n",
        numbers(root, "months", &MONTHS, "ent:Months")?
    ));
    for d in kids(root).filter(|c| local(*c) == "dailySchedules") {
        if kids(d).next().is_some() {
            return Err(Fail::rule("daily schedule with elements"));
        }
        s.push_str(&format!(
            "\t\t<ent:DetailedDailySchedules{}>\r\n",
            attrs(d)?
        ));
        s.push_str(
            "\t\t\t<ent:WeekDays/>\r\n\t\t\t<ent:Months/>\r\n\t\t</ent:DetailedDailySchedules>\r\n",
        );
    }
    s.push_str("\t</Schedule>\r\n</JobSchedule>");
    Ok(s.into_bytes())
}
