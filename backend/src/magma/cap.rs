use quick_xml::Reader;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesCData, BytesStart, BytesText, Event};

use crate::core::error::{AppError, AppResult};
use crate::models::magma::{CapAlertDetail, CapCircle, CapFeedEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FeedField {
    Id,
    Title,
    Updated,
    Summary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LinkPriority {
    None,
    Fallback,
    Alternate,
    AlternateXml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlertTag {
    Alert,
    Identifier,
    Sent,
    Info,
    Expires,
    Event,
    Severity,
    Headline,
    Description,
    Instruction,
    Parameter,
    Area,
    Circle,
    ValueName,
    Value,
    Other,
}

impl AlertTag {
    fn from_local_name(name: &[u8]) -> Self {
        match name {
            b"alert" => Self::Alert,
            b"identifier" => Self::Identifier,
            b"sent" => Self::Sent,
            b"info" => Self::Info,
            b"expires" => Self::Expires,
            b"event" => Self::Event,
            b"severity" => Self::Severity,
            b"headline" => Self::Headline,
            b"description" => Self::Description,
            b"instruction" => Self::Instruction,
            b"parameter" => Self::Parameter,
            b"area" => Self::Area,
            b"circle" => Self::Circle,
            b"valueName" => Self::ValueName,
            b"value" => Self::Value,
            _ => Self::Other,
        }
    }
}

pub fn parse_cap_feed(xml: &str) -> AppResult<Vec<CapFeedEntry>> {
    let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut entries = Vec::new();
    let mut seen_root = false;
    let mut seen_feed = false;
    let mut depth: usize = 0;
    let mut current_entry: Option<CapFeedEntry> = None;
    let mut current_link_priority = LinkPriority::None;
    let mut entry_depth: usize = 0;
    let mut active_field: Option<FeedField> = None;
    let mut text_buf = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                if depth == 0 {
                    if seen_root {
                        return Err(AppError::Upstream(
                            "unexpected second root element in CAP Atom XML".to_owned(),
                        ));
                    }
                    seen_root = true;
                    if name != b"feed" {
                        return Err(AppError::Upstream(
                            "missing <feed> root element in CAP Atom XML".to_owned(),
                        ));
                    }
                    seen_feed = true;
                    depth = 1;
                } else {
                    depth += 1;
                    if seen_feed && depth == 2 && current_entry.is_none() && name == b"entry" {
                        current_entry = Some(CapFeedEntry::default());
                        current_link_priority = LinkPriority::None;
                        entry_depth = 0;
                        active_field = None;
                        text_buf.clear();
                    } else if let Some(entry) = current_entry.as_mut() {
                        entry_depth += 1;
                        if entry_depth == 1 {
                            text_buf.clear();
                            active_field = match name {
                                b"id" => Some(FeedField::Id),
                                b"title" => Some(FeedField::Title),
                                b"updated" => Some(FeedField::Updated),
                                b"summary" => Some(FeedField::Summary),
                                b"link" => {
                                    apply_link_attributes(entry, &mut current_link_priority, &e)?;
                                    None
                                }
                                _ => None,
                            };
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                if depth == 0 {
                    if seen_root {
                        return Err(AppError::Upstream(
                            "unexpected second root element in CAP Atom XML".to_owned(),
                        ));
                    }
                    seen_root = true;
                    if name != b"feed" {
                        return Err(AppError::Upstream(
                            "missing <feed> root element in CAP Atom XML".to_owned(),
                        ));
                    }
                    seen_feed = true;
                } else if entry_depth == 0
                    && name == b"link"
                    && let Some(entry) = current_entry.as_mut()
                {
                    apply_link_attributes(entry, &mut current_link_priority, &e)?;
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if depth == 0 {
                    return Err(AppError::Upstream("reference outside CAP root".into()));
                }
                if current_entry.is_some() && entry_depth == 1 && active_field.is_some() {
                    let name = e
                        .decode()
                        .map_err(|err| AppError::Upstream(err.to_string()))?;
                    text_buf.push_str(&html_escape::decode_html_entities(&format!("&{name};")));
                }
            }
            Ok(Event::Text(e)) => {
                if depth == 0 {
                    let text = decode_text(&e)?;
                    if !text.trim().is_empty() {
                        return Err(AppError::Upstream(
                            "unexpected non-whitespace text outside root element in CAP Atom XML"
                                .to_owned(),
                        ));
                    }
                } else if current_entry.is_some() && entry_depth == 1 && active_field.is_some() {
                    text_buf.push_str(&decode_text(&e)?);
                }
            }
            Ok(Event::CData(e)) => {
                if depth == 0 {
                    return Err(AppError::Upstream(
                        "unexpected CDATA outside root element in CAP Atom XML".to_owned(),
                    ));
                }
                if current_entry.is_some() && entry_depth == 1 && active_field.is_some() {
                    text_buf.push_str(&decode_cdata(&e)?);
                }
            }
            Ok(Event::End(e)) => {
                depth = depth.saturating_sub(1);
                if current_entry.is_some() {
                    if entry_depth == 0 {
                        if local_name(e.name().as_ref()) == b"entry"
                            && let Some(entry) = current_entry.take()
                        {
                            entries.push(entry);
                        }
                    } else {
                        if entry_depth == 1
                            && let (Some(entry), Some(field)) =
                                (current_entry.as_mut(), active_field.take())
                        {
                            commit_feed_field(entry, field, &text_buf);
                            text_buf.clear();
                        }
                        entry_depth -= 1;
                    }
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(AppError::Upstream(format!(
                    "failed to parse CAP Atom feed XML at position {}: {err}",
                    reader.error_position()
                )));
            }
        }
        buf.clear();
    }

    if depth != 0 || current_entry.is_some() {
        return Err(AppError::Upstream(
            "unexpected EOF: unclosed element in CAP Atom feed XML".to_owned(),
        ));
    }

    if !seen_feed {
        return Err(AppError::Upstream(
            "missing <feed> root element in CAP Atom XML".to_owned(),
        ));
    }

    Ok(entries)
}

pub fn parse_cap_alert(xml: &str) -> AppResult<CapAlertDetail> {
    let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    let mut reader = Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut detail = CapAlertDetail::default();
    let mut seen_root = false;
    let mut seen_alert = false;
    let mut stack: Vec<AlertTag> = Vec::new();
    let mut text_buf = String::new();
    let mut param_name: Option<String> = None;
    let mut param_value: Option<String> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = AlertTag::from_local_name(local_name(e.name().as_ref()));
                if stack.is_empty() {
                    if seen_root {
                        return Err(AppError::Upstream(
                            "unexpected second root element in CAP alert XML".to_owned(),
                        ));
                    }
                    seen_root = true;
                    if tag != AlertTag::Alert {
                        return Err(AppError::Upstream(
                            "missing <alert> root element in CAP XML".to_owned(),
                        ));
                    }
                    seen_alert = true;
                }
                stack.push(tag);
                if is_alert_text_path(&stack) {
                    text_buf.clear();
                } else if matches!(
                    stack.as_slice(),
                    [AlertTag::Alert, AlertTag::Info, AlertTag::Parameter]
                ) {
                    param_name = None;
                    param_value = None;
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = AlertTag::from_local_name(local_name(e.name().as_ref()));
                if stack.is_empty() {
                    if seen_root {
                        return Err(AppError::Upstream(
                            "unexpected second root element in CAP alert XML".to_owned(),
                        ));
                    }
                    seen_root = true;
                    if tag != AlertTag::Alert {
                        return Err(AppError::Upstream(
                            "missing <alert> root element in CAP XML".to_owned(),
                        ));
                    }
                    seen_alert = true;
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if stack.is_empty() {
                    return Err(AppError::Upstream("reference outside CAP root".into()));
                }
                if is_alert_text_path(&stack) {
                    let name = e
                        .decode()
                        .map_err(|err| AppError::Upstream(err.to_string()))?;
                    text_buf.push_str(&html_escape::decode_html_entities(&format!("&{name};")));
                }
            }
            Ok(Event::Text(e)) => {
                if stack.is_empty() {
                    let text = decode_text(&e)?;
                    if !text.trim().is_empty() {
                        return Err(AppError::Upstream(
                            "unexpected non-whitespace text outside root element in CAP alert XML"
                                .to_owned(),
                        ));
                    }
                } else if is_alert_text_path(&stack) {
                    text_buf.push_str(&decode_text(&e)?);
                }
            }
            Ok(Event::CData(e)) => {
                if stack.is_empty() {
                    return Err(AppError::Upstream(
                        "unexpected CDATA outside root element in CAP alert XML".to_owned(),
                    ));
                }
                if is_alert_text_path(&stack) {
                    text_buf.push_str(&decode_cdata(&e)?);
                }
            }
            Ok(Event::End(_)) => {
                commit_alert_element(
                    &stack,
                    &text_buf,
                    &mut param_name,
                    &mut param_value,
                    &mut detail,
                );
                if is_alert_text_path(&stack) {
                    text_buf.clear();
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(AppError::Upstream(format!(
                    "failed to parse CAP alert XML at position {}: {err}",
                    reader.error_position()
                )));
            }
        }
        buf.clear();
    }

    if !stack.is_empty() {
        return Err(AppError::Upstream(
            "unexpected EOF: unclosed element in CAP alert XML".to_owned(),
        ));
    }

    if !seen_alert {
        return Err(AppError::Upstream(
            "missing <alert> root element in CAP XML".to_owned(),
        ));
    }

    Ok(detail)
}

fn local_name(raw: &[u8]) -> &[u8] {
    match raw.iter().rposition(|&b| b == b':') {
        Some(idx) => &raw[idx + 1..],
        None => raw,
    }
}

fn decode_text(text: &BytesText<'_>) -> AppResult<String> {
    text.decode()
        .map(|s| s.into_owned())
        .map_err(|err| AppError::Upstream(err.to_string()))
}

fn decode_cdata(cdata: &BytesCData<'_>) -> AppResult<String> {
    std::str::from_utf8(cdata.as_ref())
        .map(str::to_owned)
        .map_err(|err| AppError::Upstream(format!("invalid UTF-8 in CAP XML CDATA: {err}")))
}

fn decode_attr_value(attr: &Attribute<'_>) -> AppResult<String> {
    match attr.normalized_value(quick_xml::XmlVersion::Implicit1_0) {
        Ok(decoded) => Ok(decoded.into_owned()),
        Err(_) => {
            let raw = std::str::from_utf8(attr.value.as_ref()).map_err(|err| {
                AppError::Upstream(format!("invalid UTF-8 in CAP XML attribute: {err}"))
            })?;
            Ok(html_escape::decode_html_entities(raw).into_owned())
        }
    }
}

fn non_empty_trimmed(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn set_if_none(target: &mut Option<String>, value: Option<String>) {
    if target.is_none() {
        *target = value;
    }
}

fn is_xml_mime_type(mime: &str) -> bool {
    let media_type = mime.split(';').next().unwrap_or("").trim();
    let lower = media_type.to_ascii_lowercase();
    lower == "application/xml"
        || lower == "text/xml"
        || lower
            .split_once('/')
            .is_some_and(|(ty, sub)| !ty.is_empty() && sub.len() > 4 && sub.ends_with("+xml"))
}

fn apply_link_attributes(
    entry: &mut CapFeedEntry,
    current_priority: &mut LinkPriority,
    element: &BytesStart<'_>,
) -> AppResult<()> {
    let mut href: Option<String> = None;
    let mut rel: Option<String> = None;
    let mut mime_type: Option<String> = None;

    for attr_result in element.attributes() {
        let attr = attr_result.map_err(|err| {
            AppError::Upstream(format!("failed to parse CAP link attribute: {err}"))
        })?;
        match attr.key.as_ref() {
            b"href" => href = non_empty_trimmed(&decode_attr_value(&attr)?),
            b"rel" => rel = non_empty_trimmed(&decode_attr_value(&attr)?),
            b"type" => mime_type = non_empty_trimmed(&decode_attr_value(&attr)?),
            _ => {}
        }
    }

    if let Some(url) = href {
        // Per RFC 4287 section 4.2.7.2, omitted rel defaults to "alternate".
        let is_alternate = rel
            .as_deref()
            .is_none_or(|value| value.eq_ignore_ascii_case("alternate"));
        let is_xml = mime_type.as_deref().is_some_and(is_xml_mime_type);
        let priority = match (is_alternate, is_xml) {
            (true, true) => LinkPriority::AlternateXml,
            (true, false) => LinkPriority::Alternate,
            (false, _) => LinkPriority::Fallback,
        };
        if priority > *current_priority {
            entry.link = Some(url);
            *current_priority = priority;
        }
    }

    Ok(())
}

fn commit_feed_field(entry: &mut CapFeedEntry, field: FeedField, raw: &str) {
    match field {
        FeedField::Id => entry.id = raw.trim().to_owned(),
        FeedField::Title => entry.title = raw.trim().to_owned(),
        FeedField::Updated => entry.updated = raw.trim().to_owned(),
        FeedField::Summary => entry.summary = non_empty_trimmed(raw),
    }
}

fn is_alert_text_path(stack: &[AlertTag]) -> bool {
    matches!(
        stack,
        [AlertTag::Alert, AlertTag::Identifier | AlertTag::Sent]
            | [
                AlertTag::Alert,
                AlertTag::Info,
                AlertTag::Expires
                    | AlertTag::Event
                    | AlertTag::Severity
                    | AlertTag::Headline
                    | AlertTag::Description
                    | AlertTag::Instruction
            ]
            | [
                AlertTag::Alert,
                AlertTag::Info,
                AlertTag::Parameter,
                AlertTag::ValueName | AlertTag::Value
            ]
            | [
                AlertTag::Alert,
                AlertTag::Info,
                AlertTag::Area,
                AlertTag::Circle
            ]
    )
}

fn commit_alert_element(
    stack: &[AlertTag],
    text_buf: &str,
    param_name: &mut Option<String>,
    param_value: &mut Option<String>,
    detail: &mut CapAlertDetail,
) {
    match stack {
        [AlertTag::Alert, AlertTag::Identifier] => {
            detail.identifier = text_buf.trim().to_owned();
        }
        [AlertTag::Alert, AlertTag::Sent] => {
            set_if_none(&mut detail.sent, non_empty_trimmed(text_buf));
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Expires] => {
            set_if_none(&mut detail.expires, non_empty_trimmed(text_buf));
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Event] => {
            set_if_none(&mut detail.event, non_empty_trimmed(text_buf));
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Severity] => {
            set_if_none(&mut detail.severity, non_empty_trimmed(text_buf));
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Headline] => {
            set_if_none(&mut detail.headline, non_empty_trimmed(text_buf));
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Description] => {
            set_if_none(&mut detail.description, non_empty_trimmed(text_buf));
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Instruction] => {
            set_if_none(&mut detail.instruction, non_empty_trimmed(text_buf));
        }
        [
            AlertTag::Alert,
            AlertTag::Info,
            AlertTag::Parameter,
            AlertTag::ValueName,
        ] => {
            *param_name = non_empty_trimmed(text_buf);
        }
        [
            AlertTag::Alert,
            AlertTag::Info,
            AlertTag::Parameter,
            AlertTag::Value,
        ] => {
            *param_value = non_empty_trimmed(text_buf);
        }
        [AlertTag::Alert, AlertTag::Info, AlertTag::Parameter] => {
            apply_parameter(detail, param_name.take(), param_value.take());
        }
        [
            AlertTag::Alert,
            AlertTag::Info,
            AlertTag::Area,
            AlertTag::Circle,
        ] => {
            let raw_circle = text_buf.trim();
            if !raw_circle.is_empty() {
                match parse_cap_circle(raw_circle) {
                    Some(circle) => detail.circles.push(circle),
                    None => tracing::warn!(raw_circle, "ignoring invalid CAP circle"),
                }
            }
        }
        _ => {}
    }
}

fn apply_parameter(detail: &mut CapAlertDetail, name: Option<String>, value: Option<String>) {
    let (Some(name), Some(value)) = (name, value) else {
        return;
    };

    match name.as_str() {
        "ash_height_m" => match value.parse::<f64>() {
            Ok(height) if height.is_finite() && height >= 0.0 => {
                if detail.ash_height_m.is_none() {
                    detail.ash_height_m = Some(height);
                }
            }
            _ => {
                tracing::warn!(value = %value, "ignoring invalid ash_height_m CAP parameter");
            }
        },
        "aviation_color_code" => {
            set_if_none(&mut detail.aviation_color_code, Some(value));
        }
        _ => {}
    }
}

fn parse_cap_circle(raw: &str) -> Option<CapCircle> {
    let (lat_str, rest) = raw.trim().split_once(',')?;
    let lat: f64 = lat_str.trim().parse().ok()?;

    let mut parts = rest.split_whitespace();
    let lng: f64 = parts.next()?.parse().ok()?;
    let radius_km: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }

    if !lat.is_finite()
        || !lng.is_finite()
        || !radius_km.is_finite()
        || !(-90.0..=90.0).contains(&lat)
        || !(-180.0..=180.0).contains(&lng)
        || radius_km < 0.0
    {
        return None;
    }

    Some(CapCircle {
        lat,
        lng,
        radius_km,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_atom_feed_with_multiple_entries_and_self_closing_links() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <id>urn:magma:cap:feed</id>
  <title>MAGMA Indonesia - Volcano Alerts (CAP)</title>
  <updated>2026-07-15T13:14:41+07:00</updated>
  <entry>
    <id>urn:magma:vona:2026SMR1417</id>
    <title>Semeru &amp; Lumajang - Volcanic Ash - ORANGE</title>
    <updated>2026-07-15T08:40:03+07:00</updated>
    <link rel="alternate" type="application/xml" href="https://vsi.esdm.go.id/data/api/public/cap/vona/2026SMR1417?fmt=cap&amp;v=1"/>
    <summary>Eruption with volcanic ash cloud &lt;500 m&gt; above summit.</summary>
  </entry>
  <entry>
    <id>urn:magma:ven:674a33b1-f192-46cf-b477-3c91eeed1d74</id>
    <title>Ibu - Volcanic Eruption - Level II (Waspada)</title>
    <updated>2026-07-15T13:32:00+09:00</updated>
    <link rel="alternate" type="application/xml" href="https://vsi.esdm.go.id/data/api/public/cap/ven/674a33b1-f192-46cf-b477-3c91eeed1d74"></link>
    <summary><![CDATA[Recorded on seismograph with amplitude 28.0 mm & duration 41.0 s.]]></summary>
  </entry>
</feed>"#;

        let entries = parse_cap_feed(xml).expect("valid Atom CAP feed");
        assert_eq!(entries.len(), 2);

        assert_eq!(entries[0].id, "urn:magma:vona:2026SMR1417");
        assert_eq!(
            entries[0].title,
            "Semeru & Lumajang - Volcanic Ash - ORANGE"
        );
        assert_eq!(entries[0].updated, "2026-07-15T08:40:03+07:00");
        assert_eq!(
            entries[0].link.as_deref(),
            Some("https://vsi.esdm.go.id/data/api/public/cap/vona/2026SMR1417?fmt=cap&v=1")
        );
        assert_eq!(
            entries[0].summary.as_deref(),
            Some("Eruption with volcanic ash cloud <500 m> above summit.")
        );

        assert_eq!(
            entries[1].id,
            "urn:magma:ven:674a33b1-f192-46cf-b477-3c91eeed1d74"
        );
        assert_eq!(
            entries[1].title,
            "Ibu - Volcanic Eruption - Level II (Waspada)"
        );
        assert_eq!(entries[1].updated, "2026-07-15T13:32:00+09:00");
        assert_eq!(
            entries[1].link.as_deref(),
            Some(
                "https://vsi.esdm.go.id/data/api/public/cap/ven/674a33b1-f192-46cf-b477-3c91eeed1d74"
            )
        );
        assert_eq!(
            entries[1].summary.as_deref(),
            Some("Recorded on seismograph with amplitude 28.0 mm & duration 41.0 s.")
        );
    }

    #[test]
    fn parses_cap_vona_alert_parameters_and_circles() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2026SMR1417</identifier>
  <sender>magma.esdm.go.id</sender>
  <sent>2026-07-15T08:40:03+07:00</sent>
  <status>Actual</status>
  <msgType>Alert</msgType>
  <scope>Public</scope>
  <info>
    <language>en-US</language>
    <category>Geo</category>
    <event>Volcanic Ash</event>
    <severity>Severe</severity>
    <expires>2026-07-15T14:40:03+07:00</expires>
    <headline>Semeru - Volcanic Ash - ORANGE</headline>
    <description>Best estimate of ash-cloud top is 500 M above summit. Moving northeast to east.</description>
    <parameter>
      <valueName>aviation_color_code</valueName>
      <value>ORANGE</value>
    </parameter>
    <parameter>
      <valueName>ash_height_m</valueName>
      <value>500</value>
    </parameter>
    <area>
      <areaDesc>Semeru (Lumajang, Malang, Jawa Timur)</areaDesc>
      <circle>-8.108,112.92 5.0</circle>
      <circle>-8.108, 112.92 10</circle>
      <circle>invalid-circle</circle>
      <geocode>
        <valueName>smithsonian</valueName>
        <value>263300</value>
      </geocode>
    </area>
  </info>
</alert>"#;

        let detail = parse_cap_alert(xml).expect("valid CAP VONA XML");
        assert_eq!(detail.identifier, "2026SMR1417");
        assert_eq!(detail.sent.as_deref(), Some("2026-07-15T08:40:03+07:00"));
        assert_eq!(detail.expires.as_deref(), Some("2026-07-15T14:40:03+07:00"));
        assert_eq!(detail.event.as_deref(), Some("Volcanic Ash"));
        assert_eq!(detail.severity.as_deref(), Some("Severe"));
        assert_eq!(
            detail.headline.as_deref(),
            Some("Semeru - Volcanic Ash - ORANGE")
        );
        assert_eq!(
            detail.description.as_deref(),
            Some("Best estimate of ash-cloud top is 500 M above summit. Moving northeast to east.")
        );
        assert_eq!(detail.instruction, None);
        assert_eq!(detail.ash_height_m, Some(500.0));
        assert_eq!(detail.aviation_color_code.as_deref(), Some("ORANGE"));

        assert_eq!(detail.circles.len(), 2);
        assert!((detail.circles[0].lat - (-8.108)).abs() < 1e-6);
        assert!((detail.circles[0].lng - 112.92).abs() < 1e-6);
        assert!((detail.circles[0].radius_km - 5.0).abs() < 1e-6);
        assert!((detail.circles[1].lat - (-8.108)).abs() < 1e-6);
        assert!((detail.circles[1].lng - 112.92).abs() < 1e-6);
        assert!((detail.circles[1].radius_km - 10.0).abs() < 1e-6);
    }

    #[test]
    fn parses_cap_ven_alert_with_multiline_instruction_and_circle() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<cap:alert xmlns:cap="urn:oasis:names:tc:emergency:cap:1.2">
  <cap:identifier>674a33b1-f192-46cf-b477-3c91eeed1d74</cap:identifier>
  <cap:sent>2026-07-15T13:32:00+09:00</cap:sent>
  <cap:info>
    <cap:event>Volcanic Eruption</cap:event>
    <cap:severity>Severe</cap:severity>
    <cap:expires>2026-07-15T19:32:00+09:00</cap:expires>
    <cap:headline>Ibu - Volcanic Eruption - Level II (Waspada)</cap:headline>
    <cap:description>Eruption recorded on seismograph with max amplitude 28.0 mm.</cap:description>
    <cap:instruction>1. Stay outside 2 km radius and 3.5 km northern sector.
2. Wear masks &amp; eye protection during ashfall.
3. Follow local disaster agency instructions.</cap:instruction>
    <cap:parameter>
      <cap:valueName>ash_height_m</cap:valueName>
      <cap:value>0</cap:value>
    </cap:parameter>
    <cap:area>
      <cap:circle>1.488, 127.630 3.5</cap:circle>
    </cap:area>
  </cap:info>
</cap:alert>"#;

        let detail = parse_cap_alert(xml).expect("valid CAP VEN XML");
        assert_eq!(detail.identifier, "674a33b1-f192-46cf-b477-3c91eeed1d74");
        assert_eq!(detail.sent.as_deref(), Some("2026-07-15T13:32:00+09:00"));
        assert_eq!(detail.expires.as_deref(), Some("2026-07-15T19:32:00+09:00"));
        assert_eq!(detail.event.as_deref(), Some("Volcanic Eruption"));
        assert_eq!(detail.severity.as_deref(), Some("Severe"));
        assert_eq!(detail.ash_height_m, Some(0.0));
        assert_eq!(detail.aviation_color_code, None);

        let instruction = detail.instruction.expect("instruction present");
        let lines: Vec<&str> = instruction.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            "1. Stay outside 2 km radius and 3.5 km northern sector."
        );
        assert_eq!(lines[1], "2. Wear masks & eye protection during ashfall.");
        assert_eq!(lines[2], "3. Follow local disaster agency instructions.");

        assert_eq!(detail.circles.len(), 1);
        assert!((detail.circles[0].lat - 1.488).abs() < 1e-6);
        assert!((detail.circles[0].lng - 127.630).abs() < 1e-6);
        assert!((detail.circles[0].radius_km - 3.5).abs() < 1e-6);
    }

    #[test]
    fn rejects_malformed_or_non_cap_xml() {
        let bad_feed = parse_cap_feed("<not-a-feed/>");
        assert!(matches!(bad_feed, Err(AppError::Upstream(_))));

        let unclosed_alert = parse_cap_alert("<alert><identifier>123</alert>");
        assert!(matches!(unclosed_alert, Err(AppError::Upstream(_))));
    }

    #[test]
    fn rejects_nested_feed_multi_root_and_outside_root_garbage() {
        let nested_feed = r#"<wrapper><feed><entry><id>1</id></entry></feed></wrapper>"#;
        assert!(matches!(
            parse_cap_feed(nested_feed),
            Err(AppError::Upstream(_))
        ));

        let multi_root_feed = r#"<feed></feed><feed></feed>"#;
        assert!(matches!(
            parse_cap_feed(multi_root_feed),
            Err(AppError::Upstream(_))
        ));

        let garbage_before_feed = r#"junk<feed></feed>"#;
        assert!(matches!(
            parse_cap_feed(garbage_before_feed),
            Err(AppError::Upstream(_))
        ));

        let multi_root_alert =
            r#"<alert><identifier>A</identifier></alert><alert><identifier>B</identifier></alert>"#;
        assert!(matches!(
            parse_cap_alert(multi_root_alert),
            Err(AppError::Upstream(_))
        ));

        let garbage_after_alert = r#"<alert><identifier>A</identifier></alert>trailing"#;
        assert!(matches!(
            parse_cap_alert(garbage_after_alert),
            Err(AppError::Upstream(_))
        ));

        let nested_entry_feed = r#"<feed><wrapper><entry><id>nested</id></entry></wrapper></feed>"#;
        let entries = parse_cap_feed(nested_entry_feed).expect("valid feed ignoring nested entry");
        assert!(entries.is_empty());

        let bom_feed = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><feed><entry><id>bom-1</id></entry></feed>";
        let bom_entries = parse_cap_feed(bom_feed).expect("feed with UTF-8 BOM");
        assert_eq!(bom_entries.len(), 1);
        assert_eq!(bom_entries[0].id, "bom-1");

        let bom_alert = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><alert><identifier>bom-alert</identifier></alert>";
        let detail = parse_cap_alert(bom_alert).expect("alert with UTF-8 BOM");
        assert_eq!(detail.identifier, "bom-alert");
    }

    #[test]
    fn ranks_atom_entry_links_preferring_alternate_xml_over_html_and_fallback() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>xml-before-html</id>
    <link rel="alternate" type="application/xml" href="https://example.org/cap/1.xml"/>
    <link rel="alternate" type="text/html" href="https://example.org/cap/1.html"/>
  </entry>
  <entry>
    <id>html-before-cap-xml</id>
    <link rel="self" href="https://example.org/cap/2.self"/>
    <link rel="alternate" type="text/html" href="https://example.org/cap/2.html"/>
    <link rel="alternate" type="application/cap+xml; charset=utf-8" href="https://example.org/cap/2.cap"/>
  </entry>
  <entry>
    <id>omitted-rel-defaults-to-alternate</id>
    <link rel="self" href="https://example.org/cap/3.self"/>
    <link href="https://example.org/cap/3.default-alt"/>
    <link rel="alternate" type="text/html" href="https://example.org/cap/3.html"/>
  </entry>
  <entry>
    <id>ignores-prefixed-href-and-keeps-first-fallback</id>
    <link rel="self" href="https://example.org/cap/4.first" xmlns:href="https://example.org/ignored"/>
    <link rel="via" xmlns:rel="alternate" href="https://example.org/cap/4.second"/>
  </entry>
</feed>"#;

        let entries = parse_cap_feed(xml).expect("valid Atom feed with multiple link variants");
        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries[0].link.as_deref(),
            Some("https://example.org/cap/1.xml")
        );
        assert_eq!(
            entries[1].link.as_deref(),
            Some("https://example.org/cap/2.cap")
        );
        assert_eq!(
            entries[2].link.as_deref(),
            Some("https://example.org/cap/3.default-alt")
        );
        assert_eq!(
            entries[3].link.as_deref(),
            Some("https://example.org/cap/4.first")
        );
    }
}
