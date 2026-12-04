//! Saving the list: text, CSV, tab, HTML, XML and JSON.

use crate::store::{Col, Device};

pub const KINDS: [(&str, &str); 6] = [
    ("Text file", "txt"),
    ("Comma separated file", "csv"),
    ("Tab separated file", "tsv"),
    ("HTML page", "html"),
    ("XML file", "xml"),
    ("JSON file", "json"),
];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Device names come from the network, so a spreadsheet must not run them.
fn csv(s: &str) -> String {
    let guard = if s.starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    if s.contains([',', '"', '\n']) || !guard.is_empty() {
        format!("\"{guard}{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn element(c: Col) -> String {
    c.title().to_lowercase().replace(' ', "_")
}

pub fn render(kind: &str, list: &[Device], cols: &[Col]) -> String {
    let mut o = String::new();
    match kind {
        "csv" => {
            o += &cols
                .iter()
                .map(|c| csv(c.title()))
                .collect::<Vec<_>>()
                .join(",");
            o += "\r\n";
            for d in list {
                o += &cols
                    .iter()
                    .map(|c| csv(&d.cell(*c)))
                    .collect::<Vec<_>>()
                    .join(",");
                o += "\r\n";
            }
        }
        "tsv" => o = tabbed(list, cols, true),
        "html" => {
            o += "<!doctype html><html><head><meta charset=\"utf-8\"><title>Network devices</title><style>body{font:13px 'Segoe UI',sans-serif;margin:24px}table{border-collapse:collapse}th,td{border:1px solid #c8ccd2;padding:4px 8px;text-align:left}th{background:#eef1f5}tr.off td{color:#8a8f98}</style></head><body><h2>Network devices</h2>";
            o += &format!(
                "<p>{} devices, {}</p><table><tr>",
                list.len(),
                esc(&crate::win::format_time(crate::win::now()))
            );
            for c in cols {
                o += &format!("<th>{}</th>", c.title());
            }
            o += "</tr>\r\n";
            for d in list {
                o += if d.active {
                    "<tr>"
                } else {
                    "<tr class=\"off\">"
                };
                for c in cols {
                    o += &format!("<td>{}</td>", esc(&d.cell(*c)));
                }
                o += "</tr>\r\n";
            }
            o += "</table></body></html>\r\n";
        }
        "xml" => {
            o += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<network_devices_list>\r\n";
            for d in list {
                o += "<item>\r\n";
                for c in cols {
                    let e = element(*c);
                    o += &format!("<{e}>{}</{e}>\r\n", esc(&d.cell(*c)));
                }
                o += "</item>\r\n";
            }
            o += "</network_devices_list>\r\n";
        }
        "json" => {
            let v: Vec<serde_json::Map<String, serde_json::Value>> = list
                .iter()
                .map(|d| {
                    cols.iter()
                        .map(|c| (c.title().to_owned(), d.cell(*c).into()))
                        .collect()
                })
                .collect();
            o = serde_json::to_string_pretty(&v).unwrap_or_default();
        }
        _ => {
            for d in list {
                o += "==================================================\r\n";
                for c in cols {
                    o += &format!("{:<24}: {}\r\n", c.title(), d.cell(*c));
                }
                o += "==================================================\r\n\r\n";
            }
        }
    }
    o
}

pub fn tabbed(list: &[Device], cols: &[Col], header: bool) -> String {
    let mut o = String::new();
    if header {
        o += &cols
            .iter()
            .map(|c| c.title())
            .collect::<Vec<_>>()
            .join("\t");
        o += "\r\n";
    }
    for d in list {
        o += &cols
            .iter()
            .map(|c| d.cell(*c))
            .collect::<Vec<_>>()
            .join("\t");
        o += "\r\n";
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_names_are_harmless() {
        assert_eq!(csv("=cmd()"), "\"'=cmd()\"");
        assert_eq!(csv("a,b"), "\"a,b\"");
        assert_eq!(esc("<script>"), "&lt;script&gt;");
    }
}
