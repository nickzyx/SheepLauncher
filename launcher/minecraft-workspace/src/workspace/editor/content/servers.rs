use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{Image, ImageFormat};

use super::*;

#[derive(Default)]
pub(super) struct ServerView {
    pub(super) pending: bool,
    notice: Option<String>,
    listing: StatusListing,
}

#[derive(Default, Deserialize)]
struct StatusListing {
    statuses: BTreeMap<String, ServerStatus>,
    #[serde(default)]
    limited: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerStatus {
    online: bool,
    players: Option<u32>,
    maximum: Option<u32>,
    response_milliseconds: Option<u64>,
    #[serde(default, deserialize_with = "server_icon")]
    server_icon: Option<Arc<Image>>,
}

pub(super) fn server_icon<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Arc<Image>>, D::Error> {
    let encoded = Option::<String>::deserialize(deserializer)?;
    Ok(encoded
        .filter(|encoded| encoded.len() <= 32 * 1024)
        .and_then(|encoded| STANDARD.decode(encoded).ok())
        .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes))))
}

impl ServerView {
    pub(super) fn icon(&self, item: &Item) -> Option<Arc<Image>> {
        self.listing
            .statuses
            .get(&item.id)
            .and_then(|status| status.server_icon.clone())
            .or_else(|| item.server_icon.clone())
    }

    pub(super) fn status(&self, item: &Item, index: usize) -> Option<Stateful<Div>> {
        let status = self.listing.statuses.get(&item.id)?;
        let message = if status.online {
            let mut parts = vec!["Online".to_owned()];
            match (status.players, status.maximum) {
                (Some(players), Some(maximum)) => {
                    parts.push(format!("{players}/{maximum} players"))
                }
                (Some(players), None) => parts.push(format!("{players} players")),
                _ => {}
            }
            parts.join(" · ")
        } else {
            "Unreachable".to_owned()
        };
        let id = format!("instance-server-status/{index}");
        Some(
            div()
                .id(("server-status", index))
                .accessibility_id(id)
                .role(Role::Status)
                .aria_label(message.clone())
                .flex()
                .items_center()
                .gap_2()
                .child(muted(message))
                .when_some(status.response_milliseconds, |status, response| {
                    status.child(
                        muted(format!("{response} ms"))
                            .id(("server-latency", index))
                            .accessibility_id(format!("instance-server-latency/{index}"))
                            .role(Role::Label)
                            .aria_label(format!("Status response time: {response} milliseconds")),
                    )
                }),
        )
    }

    pub(super) fn summary(&self) -> Option<Stateful<Div>> {
        let (message, role) = if let Some(error) = &self.notice {
            (error.clone(), Role::Alert)
        } else if self.pending {
            ("Checking server status…".to_owned(), Role::Status)
        } else if self.listing.limited {
            (
                "Status shown for the first 64 saved servers.".to_owned(),
                Role::Status,
            )
        } else {
            return None;
        };
        Some(
            muted(message.clone())
                .id("server-status-summary")
                .accessibility_id("instance-servers-status")
                .role(role)
                .aria_label(message),
        )
    }
}

impl Editor {
    pub(super) fn load_server_status(&mut self, generation: u64, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let instance_id = self.instance.id.clone();
        self.content.servers.pending = true;
        cx.spawn(async move |view, cx| {
            let result = backend
                .request(
                    "instances.servers.status",
                    json!({ "instanceId": instance_id }),
                )
                .await
                .and_then(|value| serde_json::from_value(value).map_err(|error| error.to_string()));
            let _ = view.update(cx, |editor, cx| {
                if editor.content.generation != generation {
                    return;
                }
                let servers = &mut editor.content.servers;
                servers.pending = false;
                match result {
                    Ok(listing) => servers.listing = listing,
                    Err(error) => servers.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
