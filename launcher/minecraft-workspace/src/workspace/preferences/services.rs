mod tools;

use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px};
use url::Url;

use super::{Edits, Field, Group, PageSpec, Preferences, color, editor, shell, translate};

pub(super) use tools::{TOOLS_PAGE, WorldTools};

const PASTE_SERVICES: &[(&str, &str)] = &[
    ("3", "mclo.gs"),
    ("0", "0x0.st"),
    ("2", "paste.gg"),
    ("1", "hastebin"),
];

const PROXY_TYPES: &[(&str, &str)] = &[
    ("Default", "Use system settings"),
    ("None", "None"),
    ("SOCKS5", "SOCKS5"),
    ("HTTP", "HTTP"),
];

const SERVER_KEYS: [(&str, &str); 3] = [
    ("MetaURLOverride", "Metadata server URL"),
    ("ResourceURLOverride", "Assets server URL"),
    (
        "LegacyFMLLibsURLOverride",
        "Legacy FML libraries server URL",
    ),
];

pub(super) static SERVICES_PAGE: PageSpec = PageSpec {
    label: "Services",
    icon: "servers",
    sections: &[
        Group {
            label: "Pastebin Service",
            fields: &[
                Field::Choice("PastebinType", "Paste service type", "3", PASTE_SERVICES),
                Field::Text("PastebinCustomAPIBase", "Base URL", ""),
            ],
        },
        Group {
            label: "Servers",
            fields: &[
                Field::Text(SERVER_KEYS[0].0, SERVER_KEYS[0].1, ""),
                Field::Text(SERVER_KEYS[1].0, SERVER_KEYS[1].1, ""),
                Field::Text(SERVER_KEYS[2].0, SERVER_KEYS[2].1, ""),
            ],
        },
        Group {
            label: "User Agent",
            fields: &[
                Field::Text("UserAgentOverride", "Custom user agent", ""),
                Field::Custom("$LAUNCHER_VER is replaced with the launcher version."),
            ],
        },
        Group {
            label: "API Keys",
            fields: &[
                Field::Text(
                    "MSAClientIDOverride",
                    "Microsoft Authentication client ID",
                    "",
                ),
                Field::Custom("Restart SheepLauncher after changing the Microsoft client ID."),
                Field::Secret("ModrinthToken", "Modrinth token", ""),
                Field::Custom("Modrinth authentication documentation"),
                Field::Secret("FlameKeyOverride", "CurseForge API key", ""),
                Field::Toggle(
                    "FallbackMRBlockedMods",
                    "Enable fallback to Modrinth for blocked mods",
                    true,
                ),
                Field::Text("TechnicClientID", "Technic client ID", ""),
            ],
        },
    ],
};

const PROXY_FIELDS: [(&str, &str); 4] = [
    ("ProxyAddr", "Address"),
    ("ProxyPort", "Port"),
    ("ProxyUser", "Username"),
    ("ProxyPass", "Password"),
];

pub(super) static PROXY_PAGE: PageSpec = PageSpec {
    label: "Proxy",
    icon: "proxy",
    sections: &[
        Group {
            label: "Type",
            fields: &[
                Field::Choice("ProxyType", "Proxy type", "None", PROXY_TYPES),
                Field::Custom("Proxy settings apply to the launcher only."),
            ],
        },
        Group {
            label: "Address and Port",
            fields: &[
                Field::Text(PROXY_FIELDS[0].0, PROXY_FIELDS[0].1, "127.0.0.1"),
                Field::Number(PROXY_FIELDS[1].0, PROXY_FIELDS[1].1, "8080"),
            ],
        },
        Group {
            label: "Authentication",
            fields: &[
                Field::Text(PROXY_FIELDS[2].0, PROXY_FIELDS[2].1, ""),
                Field::Secret(PROXY_FIELDS[3].0, PROXY_FIELDS[3].1, ""),
                Field::Custom(
                    "Proxy credentials are stored in plain text in the launcher configuration.",
                ),
            ],
        },
    ],
};

fn manual_proxy(proxy_type: &str) -> bool {
    matches!(proxy_type, "HTTP" | "SOCKS5")
}

fn parse_http_url(value: &str) -> Option<Url> {
    let (scheme, rest) = value.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || rest.starts_with(['/', '\\'])
        || value.chars().any(char::is_whitespace)
    {
        return None;
    }
    Url::parse(value).ok().filter(Url::has_host)
}

fn normalize_server_url(value: &str) -> Option<String> {
    let mut url = parse_http_url(value)?;
    if url.scheme() == "http"
        && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    {
        // The URL parser removes an explicitly configured default port.
        let port = value
            .split_once("://")?
            .1
            .split(['/', '?', '#'])
            .next()?
            .rsplit_once(':')
            .and_then(|(_, port)| port.parse().ok());
        url.set_scheme("https").ok()?;
        url.set_port(port.or(url.port())).ok()?;
    }
    if !url.path().ends_with('/') {
        url.path_segments_mut().ok()?.push("");
    }
    Some(url.to_string())
}

fn microsoft_client_id(value: &str) -> bool {
    let value = value.as_bytes();
    value.len() == 36
        && value.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            14 => *byte == b'4',
            19 => matches!(*byte, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
            _ => byte.is_ascii_hexdigit(),
        })
}

pub(super) fn validate(group: &Edits, values: &Edits) -> Result<(), String> {
    if group
        .get("JProfilerPort")
        .is_some_and(|port| !port.trim().parse::<u16>().is_ok_and(|v| v > 0))
    {
        return Err("Enter a JProfiler port between 1 and 65535.".into());
    }
    for (key, label) in SERVER_KEYS
        .into_iter()
        .chain([("PastebinCustomAPIBase", "Base URL")])
    {
        if let Some(value) = group.get(key)
            && !value.is_empty()
            && parse_http_url(value).is_none()
        {
            return Err(format!(
                "{} must be an HTTP or HTTPS URL.",
                translate(label)
            ));
        }
    }
    if let Some(value) = group.get("MSAClientIDOverride")
        && !value.is_empty()
        && !microsoft_client_id(value)
    {
        return Err("Microsoft Authentication client ID must be a version 4 UUID.".into());
    }
    if group.keys().any(|key| key.starts_with("Proxy"))
        && values
            .get("ProxyType")
            .is_some_and(|value| manual_proxy(value))
    {
        if values
            .get("ProxyAddr")
            .is_none_or(|address| address.trim().is_empty())
        {
            return Err("Enter an address for the proxy.".into());
        }
        if values
            .get("ProxyPort")
            .is_none_or(|port| port.parse::<u16>().is_err())
        {
            return Err("Proxy port must be a whole number from 0 to 65535.".into());
        }
    }
    Ok(())
}

pub(super) fn normalize(changes: &mut Edits) {
    for (key, _) in SERVER_KEYS {
        if let Some(value) = changes.get_mut(key)
            && let Some(normalized) = normalize_server_url(value)
        {
            *value = normalized;
        }
    }
    if let Some(value) = changes.get_mut("JsonEditor")
        && let Some(path) = tools::resolve_editor(value)
    {
        *value = path;
    }
}

fn detail(label: &'static str) -> Div {
    div()
        .py_1()
        .text_size(px(12.))
        .text_color(color("controls.secondary"))
        .child(translate(label))
}

fn website(label: &'static str, url: &'static str, cx: &Context<Preferences>) -> impl IntoElement {
    editor::button(label, translate(label), true)
        .on_click(cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

impl Preferences {
    pub(super) fn prepare_proxy_type(&mut self, value: &str, cx: &mut Context<Self>) {
        if !manual_proxy(value) && self.get("ProxyPort", cx).parse::<u16>().is_err() {
            let port = self.initial["ProxyPort"].clone();
            self.update_value("ProxyPort", &port, cx);
        }
    }

    pub(super) fn services_control(
        &mut self,
        label: &'static str,
        _: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !matches!(self.page.label, "Services" | "Proxy") {
            return self.tools_control(label, cx);
        }
        let control = match label {
            "Proxy settings apply to the launcher only."
            | "Proxy credentials are stored in plain text in the launcher configuration."
            | "Restart SheepLauncher after changing the Microsoft client ID."
            | "$LAUNCHER_VER is replaced with the launcher version." => {
                detail(label).into_any_element()
            }
            "Modrinth authentication documentation" => {
                website(label, "https://docs.modrinth.com/api/#authentication", cx)
                    .into_any_element()
            }
            "Base URL" => {
                let value = self.get("PastebinCustomAPIBase", cx);
                let default = match self.values.get("PastebinType").map(String::as_str) {
                    Some("0") => "https://0x0.st",
                    Some("1") => "https://hst.sh",
                    Some("2") => "https://paste.gg",
                    _ => "https://api.mclo.gs",
                };
                div()
                    .child(self.service_override("PastebinCustomAPIBase", label, cx))
                    .when(value.is_empty(), |row| {
                        row.child(
                            detail("Default URL")
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(default),
                        )
                    })
                    .when(!value.is_empty(), |row| {
                        row.child(detail(
                            "Check the base URL after changing the paste service type.",
                        ))
                    })
                    .into_any_element()
            }
            label if SERVER_KEYS.iter().any(|&(_, title)| title == label) => {
                let &(key, _) = SERVER_KEYS.iter().find(|&&(_, title)| title == label)?;
                self.service_override(key, label, cx).into_any_element()
            }
            label
                if self.page.label == PROXY_PAGE.label
                    && !manual_proxy(&self.get("ProxyType", cx)) =>
            {
                let &(key, _) = PROXY_FIELDS.iter().find(|&&(_, title)| title == label)?;
                let mut value = self.get(key, cx);
                if key == "ProxyPass" && !value.is_empty() {
                    value = "••••••••".into();
                }
                shell::setting_row()
                    .opacity(0.55)
                    .child(translate(label))
                    .child(div().w(gpui::relative(0.60)).truncate().child(value))
                    .into_any_element()
            }
            _ => return None,
        };
        Some(control)
    }

    fn service_override(&self, key: &'static str, label: &'static str, cx: &Context<Self>) -> Div {
        let modified = !self.get(key, cx).is_empty();
        shell::setting_row().child(translate(label)).child(
            div()
                .w(gpui::relative(0.65))
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().child(self.inputs[key].clone()))
                .child(
                    editor::button((key, 0u32), "Use Default", modified).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if modified {
                                this.set(key, "", cx);
                            }
                        },
                    )),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_url_keeps_query_and_fragment_after_normalized_path() {
        assert_eq!(
            normalize_server_url("http://example.com/meta%20data?custom=1#section").as_deref(),
            Some("https://example.com/meta%20data/?custom=1#section")
        );
        assert_eq!(
            normalize_server_url("http://[::1]:8080/cache").as_deref(),
            Some("http://[::1]:8080/cache/")
        );
        assert_eq!(
            normalize_server_url("http://example.com:80/cache").as_deref(),
            Some("https://example.com:80/cache/")
        );
        assert!(normalize_server_url("https:///example.com").is_none());
    }

    #[test]
    fn manual_proxy_validation_allows_disabling_with_an_unfinished_port() {
        let mut values = Edits::from([
            ("ProxyType", "HTTP".into()),
            ("ProxyAddr", "127.0.0.1".into()),
            ("ProxyPort", "65536".into()),
        ]);
        assert!(validate(&values, &values).is_err());
        values.insert("ProxyType", "None".into());
        assert!(validate(&Edits::from([("ProxyType", "None".into())]), &values).is_ok());
    }
}
