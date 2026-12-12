use crate::Fail;
use crate::xml::{El, kid, kids, local, quote};

fn command(name: &str, body: &[String]) -> Vec<String> {
    let mut out = vec![format!("\t\t<Command name=\"{}\">", quote(name))];
    out.extend(body.iter().map(|l| format!("\t\t\t{l}")));
    out.push("\t\t</Command>".into());
    out
}

type Placed = (String, Option<String>);

fn fragments(section: El, item: &str, extra: &[&str]) -> Result<Vec<(String, Vec<Placed>)>, Fail> {
    let mut out = Vec::new();
    for f in kids(section) {
        if local(f) != item {
            return Err(Fail::rule(format!("command interface {}", local(f))));
        }
        let group = kid(f, "group").unwrap_or_default();
        let mut cmds = Vec::new();
        for c in kids(f) {
            match local(c) {
                "group" => {}
                "commands" => cmds.push((crate::xml::esc(c.text().unwrap_or_default()), None)),
                x if extra.contains(&x) => {
                    if let Some(last) = cmds.last_mut() {
                        last.1 = Some(crate::xml::esc(c.text().unwrap_or_default()));
                    }
                }
                other => return Err(Fail::rule(format!("command interface fragment {other}"))),
            }
        }
        out.push((group, cmds));
    }
    Ok(out)
}

pub(crate) fn command_interface(root: El, main_section: bool) -> Result<Vec<u8>, Fail> {
    if local(root) != "CommandInterface" {
        return Err(Fail::rule("command interface root"));
    }
    let mut lines: Vec<String> = Vec::new();
    let mut groups_order: Vec<String> = Vec::new();
    for section in kids(root) {
        match local(section) {
            "commandsVisibility" => {
                lines.push("\t<CommandsVisibility>".into());
                for f in kids(section) {
                    if local(f) != "visibilityFragments"
                        || kids(f).any(|c| !matches!(local(c), "command" | "visible"))
                    {
                        return Err(Fail::rule("command visibility shape"));
                    }
                    let visible = kids(f)
                        .find(|c| local(*c) == "visible")
                        .ok_or_else(|| Fail::rule("visibility"))?;
                    let common = kid(visible, "common").unwrap_or_else(|| "false".into());
                    let mut body = vec![
                        "<Visibility>".to_string(),
                        format!("\t<xr:Common>{common}</xr:Common>"),
                    ];
                    for x in kids(visible) {
                        match local(x) {
                            "common" => {}
                            "for" => {
                                if kids(x).any(|r| !matches!(local(r), "role" | "value")) {
                                    return Err(Fail::rule(
                                        "visibility for something else than a role",
                                    ));
                                }
                                let value = kid(x, "value").unwrap_or_else(|| "false".into());
                                for r in kids(x).filter(|r| local(*r) == "role") {
                                    body.push(format!(
                                        "\t<xr:Value name=\"{}\">{value}</xr:Value>",
                                        quote(&crate::xml::esc(r.text().unwrap_or_default()))
                                    ));
                                }
                            }
                            other => return Err(Fail::rule(format!("visibility element {other}"))),
                        }
                    }
                    body.push("</Visibility>".into());
                    lines.extend(command(&kid(f, "command").unwrap_or_default(), &body));
                }
                lines.push("\t</CommandsVisibility>".into());
            }
            "commandsPlacement" => {
                lines.push("\t<CommandsPlacement>".into());
                for (g, cmds) in fragments(section, "placementFragments", &["placement"])? {
                    for (c, placement) in cmds {
                        let p = placement
                            .unwrap_or_else(|| if main_section { "Manual" } else { "Auto" }.into());
                        lines.extend(command(
                            &c,
                            &[
                                format!("<CommandGroup>{g}</CommandGroup>"),
                                format!("<Placement>{p}</Placement>"),
                            ],
                        ));
                    }
                }
                lines.push("\t</CommandsPlacement>".into());
            }
            "commandsOrder" => {
                lines.push("\t<CommandsOrder>".into());
                for (g, cmds) in fragments(section, "orderFragments", &[])? {
                    for (c, _) in cmds {
                        lines.extend(command(&c, &[format!("<CommandGroup>{g}</CommandGroup>")]));
                    }
                    if !groups_order.contains(&g) {
                        groups_order.push(g);
                    }
                }
                lines.push("\t</CommandsOrder>".into());
            }
            "subsystemsOrder" => {
                lines.push("\t<SubsystemsOrder>".into());
                for s in kids(section) {
                    if local(s) != "subsystems" {
                        return Err(Fail::rule("subsystems order shape"));
                    }
                    lines.push(format!(
                        "\t\t<Subsystem>{}</Subsystem>",
                        crate::xml::esc(s.text().unwrap_or_default())
                    ));
                }
                lines.push("\t</SubsystemsOrder>".into());
            }
            other => return Err(Fail::rule(format!("command interface section {other}"))),
        }
    }
    if !groups_order.is_empty() {
        lines.push("\t<GroupsOrder>".into());
        lines.extend(
            groups_order
                .iter()
                .map(|g| format!("\t\t<Group>{g}</Group>")),
        );
        lines.push("\t</GroupsOrder>".into());
    }
    let mut s = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<CommandInterface xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">\r\n",
    );
    for l in lines {
        s.push_str(&l);
        s.push_str("\r\n");
    }
    s.push_str("</CommandInterface>");
    Ok(s.into_bytes())
}

pub(crate) fn home_page(root: El) -> Result<Vec<u8>, Fail> {
    if local(root) != "HomePageWorkArea" {
        return Err(Fail::rule("home page root"));
    }
    let template =
        kid(root, "workingAreaTemplate").ok_or_else(|| Fail::rule("home page template"))?;
    let columns: Vec<El> = kids(root).filter(|c| local(*c) == "columns").collect();
    if kids(root).any(|c| !matches!(local(c), "workingAreaTemplate" | "columns"))
        || !template.starts_with("TwoColumns")
        || columns.len() > 2
    {
        return Err(Fail::rule("home page of an unobserved shape"));
    }
    let mut s = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<HomePageWorkArea xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">\r\n",
    );
    s.push_str(&format!(
        "\t<WorkingAreaTemplate>{template}</WorkingAreaTemplate>\r\n"
    ));
    for (col, tag) in columns.iter().zip(["LeftColumn", "RightColumn"]) {
        s.push_str(&format!("\t<{tag}>\r\n"));
        for it in kids(*col) {
            if local(it) != "items"
                || kids(it).any(|c| !matches!(local(c), "form" | "height" | "visibility"))
            {
                return Err(Fail::rule("home page item shape"));
            }
            let vis = kids(it).find(|c| local(*c) == "visibility");
            if vis.is_some_and(|v| kids(v).any(|c| local(c) != "common")) {
                return Err(Fail::rule("home page visibility by roles"));
            }
            let common = vis
                .and_then(|v| kid(v, "common"))
                .unwrap_or_else(|| "false".into());
            s.push_str(&format!(
                "\t\t<Item>\r\n\t\t\t<Form>{}</Form>\r\n\t\t\t<Height>{}</Height>\r\n\t\t\t<Visibility>\r\n\t\t\t\t<xr:Common>{common}</xr:Common>\r\n\t\t\t</Visibility>\r\n\t\t</Item>\r\n",
                kid(it, "form").unwrap_or_default(),
                kid(it, "height").unwrap_or_else(|| "10".into())
            ));
        }
        s.push_str(&format!("\t</{tag}>\r\n"));
    }
    s.push_str("</HomePageWorkArea>");
    Ok(s.into_bytes())
}
