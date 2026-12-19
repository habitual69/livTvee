//! XMLTV guide parsing shared by Samsung TV+ and custom IPTV playlists.

use crate::models::EpgProgram;
use chrono::DateTime;
use std::collections::HashMap;

pub fn parse_xmltv_time(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y%m%d%H%M%S %z") {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y%m%d%H%M%S%z") {
        return Some(dt.timestamp_millis());
    }
    None
}

/// Parse every `<programme>` in an XMLTV document.
///
/// `map_channel` turns the XMLTV `channel` attribute into the app channel ids that should get
/// the programme (none to skip it, several when one guide channel feeds several app channels).
/// Each channel's list comes back sorted by start time.
pub fn parse_programmes(
    xml: &str,
    map_channel: impl Fn(&str) -> Vec<String>,
) -> Result<HashMap<String, Vec<EpgProgram>>, String> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| format!("XMLTV parse error: {e}"))?;

    let mut by_channel: HashMap<String, Vec<EpgProgram>> = HashMap::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("programme")) {
        let Some(ch_raw) = node.attribute("channel") else {
            continue;
        };
        let targets = map_channel(ch_raw);
        if targets.is_empty() {
            continue;
        }
        let Some(start_ms) = node.attribute("start").and_then(parse_xmltv_time) else {
            continue;
        };
        let Some(stop_ms) = node.attribute("stop").and_then(parse_xmltv_time) else {
            continue;
        };
        let title = node
            .children()
            .find(|c| c.has_tag_name("title"))
            .and_then(|c| c.text())
            .unwrap_or("Live Broadcast")
            .to_string();
        let description = node
            .children()
            .find(|c| c.has_tag_name("desc"))
            .and_then(|c| c.text())
            .unwrap_or("")
            .to_string();

        for channel_id in targets {
            by_channel
                .entry(channel_id.clone())
                .or_default()
                .push(EpgProgram {
                    srno: None,
                    channel_id,
                    title: title.clone(),
                    description: description.clone(),
                    showtime: String::new(),
                    start_ms,
                    end_ms: stop_ms,
                    is_catchup_available: false,
                });
        }
    }

    for list in by_channel.values_mut() {
        list.sort_by_key(|p| p.start_ms);
    }
    Ok(by_channel)
}

/// Like [`parse_programmes`], but the mapping also sees each guide channel's display names
/// (from its `<channel>` element), so guides with foreign ids can be matched by name.
/// Programmes outside `[keep_from_ms, keep_to_ms)` are dropped to save memory.
pub fn parse_programmes_matching(
    xml: &str,
    resolve: impl Fn(&str, &[String]) -> Vec<String>,
    keep_from_ms: i64,
    keep_to_ms: i64,
) -> Result<HashMap<String, Vec<EpgProgram>>, String> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| format!("XMLTV parse error: {e}"))?;

    let mut targets: HashMap<String, Vec<String>> = HashMap::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("channel")) {
        let Some(id) = node.attribute("id") else {
            continue;
        };
        let names: Vec<String> = node
            .children()
            .filter(|c| c.has_tag_name("display-name"))
            .filter_map(|c| c.text())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let ids = resolve(id, &names);
        if !ids.is_empty() {
            targets.insert(id.to_string(), ids);
        }
    }
    if targets.is_empty() {
        return Ok(HashMap::new());
    }
    drop(doc);
    let mut out = parse_programmes(xml, |c| targets.get(c).cloned().unwrap_or_default())?;
    for list in out.values_mut() {
        list.retain(|p| p.end_ms > keep_from_ms && p.start_ms < keep_to_ms);
    }
    out.retain(|_, v| !v.is_empty());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmltv_time_parses_utc_offset() {
        assert!(parse_xmltv_time("20261218143000 +0000").is_some());
        assert!(parse_xmltv_time("20261218143000+0530").is_some());
        assert!(parse_xmltv_time("garbage").is_none());
    }

    #[test]
    fn programmes_map_to_app_channels_and_sort() {
        let xml = r#"<?xml version="1.0"?>
<tv>
  <programme channel="a.in" start="20261218150000 +0000" stop="20261218160000 +0000"><title>Later</title></programme>
  <programme channel="a.in" start="20261218140000 +0000" stop="20261218150000 +0000"><title>First</title><desc>D</desc></programme>
  <programme channel="skip.me" start="20261218140000 +0000" stop="20261218150000 +0000"><title>X</title></programme>
</tv>"#;
        let out = parse_programmes(xml, |c| {
            if c == "a.in" {
                vec!["m3u:x:a.in".to_string()]
            } else {
                Vec::new()
            }
        })
        .unwrap();
        assert_eq!(out.len(), 1);
        let list = &out["m3u:x:a.in"];
        assert_eq!(list[0].title, "First");
        assert_eq!(list[0].description, "D");
        assert_eq!(list[1].title, "Later");
    }

    #[test]
    fn matching_sees_display_names_and_trims_window() {
        let xml = r#"<tv>
  <channel id="9"><display-name>Zee News HD</display-name></channel>
  <channel id="10"><display-name>Unknown</display-name></channel>
  <programme channel="9" start="20261218140000 +0000" stop="20261218150000 +0000"><title>In</title></programme>
  <programme channel="9" start="20200101000000 +0000" stop="20200101010000 +0000"><title>Old</title></programme>
  <programme channel="10" start="20261218140000 +0000" stop="20261218150000 +0000"><title>X</title></programme>
</tv>"#;
        let from = parse_xmltv_time("20261201000000 +0000").unwrap();
        let to = parse_xmltv_time("20270101000000 +0000").unwrap();
        let out = parse_programmes_matching(
            xml,
            |_, names| {
                if names.iter().any(|n| n == "Zee News HD") {
                    vec!["iptv:ZeeNews.in".to_string()]
                } else {
                    Vec::new()
                }
            },
            from,
            to,
        )
        .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out["iptv:ZeeNews.in"].len(), 1);
        assert_eq!(out["iptv:ZeeNews.in"][0].title, "In");
    }
}
