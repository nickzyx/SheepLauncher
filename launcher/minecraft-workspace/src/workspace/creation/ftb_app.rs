use super::{Dialog, TextInput, Workspace};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{AppContext, Context, Entity, PathPromptOptions, RenderImage, ScrollHandle};
use serde::{Deserialize, Deserializer};
use serde_json::json;
use std::{cmp::Ordering, io::Cursor, path::PathBuf, sync::Arc};

pub(in crate::workspace) const SOURCE: &str = "ftb-app";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::workspace) enum Sort {
    #[default]
    Version,
    Name,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Version => "Game version",
            Self::Name => "Name",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::workspace) struct FtbAppInstance {
    pub path: String,
    pub name: String,
    pub mc_version: String,
    pub version: String,
    pub loader: String,
    #[serde(default, rename = "iconPng", deserialize_with = "decode_logo")]
    pub icon: Option<Arc<RenderImage>>,
}

fn decode_logo<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Arc<RenderImage>>, D::Error> {
    let image = Option::<String>::deserialize(input)?;
    Ok(image.and_then(|image| {
        if image.len() > 1024 * 1024 {
            return None;
        }
        let bytes = STANDARD.decode(image).ok()?;
        let mut reader =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(8 * 1024 * 1024);
        reader.limits(limits);
        let mut pixels = reader.decode().ok()?.thumbnail(128, 128).into_rgba8();
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
    }))
}

#[derive(Deserialize)]
pub(in crate::workspace) struct FtbAppCatalog {
    pub directory: String,
    pub items: Vec<FtbAppInstance>,
}

pub(in crate::workspace) struct FtbApp {
    pub search: Entity<TextInput>,
    pub catalog: Option<Entity<FtbAppCatalog>>,
    pub error: Option<String>,
    pub loading: bool,
    pub browsing: bool,
    pub choosing_sort: bool,
    pub sort: Sort,
    pub selected: Option<usize>,
    pub scroll: ScrollHandle,
}

impl FtbApp {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| {
            TextInput::new("", "Search FTB App instances", cx)
                .accessible_id("ftb-app-search")
                .accessible_label("Search FTB App instances")
        });
        let mut previous = String::new();
        cx.observe(&search, move |workspace, input, cx| {
            let value = input.read(cx).value();
            if previous != value
                && let Some(Dialog::Add { creation, .. }) = workspace.creation_dialog_mut()
                && creation.source == SOURCE
                && creation.ftb_app.search == input
            {
                previous = value.to_owned();
                creation.ftb_app.scroll.set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();
        Self {
            search,
            catalog: None,
            error: None,
            loading: false,
            browsing: false,
            choosing_sort: false,
            sort: Sort::default(),
            selected: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn catalog<'a>(&'a self, cx: &'a Context<Workspace>) -> Option<&'a FtbAppCatalog> {
        self.catalog.as_ref().map(|catalog| catalog.read(cx))
    }

    pub fn selected<'a>(&'a self, cx: &'a Context<Workspace>) -> Option<&'a FtbAppInstance> {
        let item = self.catalog(cx)?.items.get(self.selected?)?;
        let query = self.search.read(cx).value().trim().to_lowercase();
        item.name.to_lowercase().contains(&query).then_some(item)
    }

    pub fn visible(&self, cx: &Context<Workspace>) -> Vec<usize> {
        let Some(catalog) = self.catalog(cx) else {
            return Vec::new();
        };
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut matches: Vec<_> = catalog
            .items
            .iter()
            .enumerate()
            .filter(|(_, pack)| pack.name.to_lowercase().contains(&query))
            .collect();
        matches.sort_by(|(_, left), (_, right)| {
            let name_order = || natural_order(&left.name, &right.name);
            match self.sort {
                Sort::Version => {
                    natural_order(&right.mc_version, &left.mc_version).then_with(name_order)
                }
                Sort::Name => name_order(),
            }
        });
        matches.into_iter().map(|(index, _)| index).collect()
    }
}

fn natural_order(mut left: &str, mut right: &str) -> Ordering {
    while let (Some(a), Some(b)) = (left.chars().next(), right.chars().next()) {
        if a.is_ascii_digit() && b.is_ascii_digit() {
            let (left_number, rest_left) =
                left.split_at(left.bytes().take_while(u8::is_ascii_digit).count());
            let (right_number, rest_right) =
                right.split_at(right.bytes().take_while(u8::is_ascii_digit).count());
            let left_number = left_number.trim_start_matches('0');
            let right_number = right_number.trim_start_matches('0');
            let order = left_number
                .len()
                .cmp(&right_number.len())
                .then_with(|| left_number.cmp(right_number));
            if !order.is_eq() {
                return order;
            }
            left = rest_left;
            right = rest_right;
        } else {
            let order = a.cmp(&b);
            if !order.is_eq() {
                return order;
            }
            left = &left[a.len_utf8()..];
            right = &right[b.len_utf8()..];
        }
    }
    left.cmp(right)
}

impl Workspace {
    pub(in crate::workspace) fn browse_ftb_app(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() else {
            return;
        };
        let state = &mut creation.ftb_app;
        if creation.source != SOURCE || state.loading || state.browsing {
            return;
        }
        state.browsing = true;
        state.choosing_sort = false;
        let search = state.search.clone();
        let reply = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(super::super::preferences::translate(
                "Select FTB App instances directory",
            )),
        });
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = reply.await;
            let _ = workspace.update(cx, |this, cx| {
                let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() else {
                    return;
                };
                if creation.ftb_app.search != search {
                    return;
                }
                creation.ftb_app.browsing = false;
                if creation.source == SOURCE {
                    match result {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.into_iter().next() {
                                this.load_ftb_app(Some(path), cx);
                            }
                        }
                        Ok(Ok(None)) => {}
                        _ => {
                            creation.ftb_app.error =
                                Some("Could not open the FTB App folder picker.".into());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_ftb_app(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        let backend = self.sheep_backend().cloned();
        let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() else {
            return;
        };
        let state = &mut creation.ftb_app;
        if state.loading
            || (directory.is_none() && (state.catalog.is_some() || state.error.is_some()))
        {
            return;
        }
        let Some(backend) = backend else {
            state.error = Some("The Sheep backend is unavailable.".into());
            cx.notify();
            return;
        };
        let params = match directory.as_ref() {
            Some(path) => match path.to_str() {
                Some(path) => json!({"directory": path}),
                None => {
                    state.error = Some(
                        "Choose a folder with a name that can be represented in UTF-8.".into(),
                    );
                    cx.notify();
                    return;
                }
            },
            None => json!({}),
        };
        state.loading = true;
        state.error = None;
        let search = state.search.clone();
        self.clear_creation_error();
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = match backend.request("instances.ftbAppList", params).await {
                Ok(value) => {
                    cx.background_executor()
                        .spawn(async move {
                            serde_json::from_value::<FtbAppCatalog>(value)
                                .map_err(|_| "Could not read the FTB App instances.".to_owned())
                        })
                        .await
                }
                Err(error) => Err(error),
            };
            let _ = workspace.update(cx, |this, cx| {
                let Some(Dialog::Add { creation, .. }) = this.creation_dialog_mut() else {
                    return;
                };
                let state = &mut creation.ftb_app;
                if state.search != search {
                    return;
                }
                state.loading = false;
                match result {
                    Ok(catalog) => {
                        state.catalog = Some(cx.new(|cx: &mut Context<FtbAppCatalog>| {
                            cx.on_release(|catalog, cx| {
                                for icon in
                                    catalog.items.iter().filter_map(|item| item.icon.as_ref())
                                {
                                    cx.drop_image(icon.clone(), None);
                                }
                            })
                            .detach();
                            catalog
                        }));
                        state.selected = None;
                        state.scroll.set_offset(Default::default());
                    }
                    Err(error) => state.error = Some(error),
                }
                if creation.source == SOURCE {
                    this.update_creation_name(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::workspace) fn select_ftb_app(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() else {
            return;
        };
        let state = &mut creation.ftb_app;
        if creation.source == SOURCE && !state.loading && !state.browsing {
            state.selected = Some(index);
            self.update_creation_name(cx);
            self.clear_creation_error();
            cx.notify();
        }
    }
}
