const CUSTOM_PREFIX: &str = "custom/";

pub(super) const SIDE: u32 = 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Selection<'a> {
    Automatic,
    Grass,
    Custom(&'a str),
}

impl<'a> Selection<'a> {
    pub(super) fn from_saved(
        saved: Option<&'a str>,
        custom_exists: impl FnOnce(&str) -> bool,
    ) -> Self {
        match saved {
            Some("grass") => Self::Grass,
            Some(value) => value
                .strip_prefix(CUSTOM_PREFIX)
                .filter(|key| custom_exists(key))
                .map_or(Self::Automatic, Self::Custom),
            None => Self::Automatic,
        }
    }

    pub(super) fn saved_key(self) -> Option<String> {
        match self {
            Self::Automatic => None,
            Self::Grass => Some("grass".to_owned()),
            Self::Custom(key) => Some(format!("{CUSTOM_PREFIX}{key}")),
        }
    }

    pub(super) fn icon_key(self, instance_icon: &'a str) -> &'a str {
        match self {
            Self::Automatic => instance_icon,
            Self::Grass => "grass",
            Self::Custom(key) => key,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Selection;

    #[test]
    fn only_explicit_grass_and_installed_custom_overrides_are_retained() {
        let custom_exists = |key: &str| matches!(key, "fabric" | "Island");
        for saved in [None, Some("fabric"), Some("noir"), Some("custom/Missing")] {
            let selection = Selection::from_saved(saved, custom_exists);
            assert_eq!(selection, Selection::Automatic);
            assert_eq!(selection.icon_key("Instance art"), "Instance art");
        }
        let grass = Selection::from_saved(Some("grass"), custom_exists);
        assert_eq!(grass, Selection::Grass);
        assert_eq!(grass.icon_key("Instance art"), "grass");

        let custom = Selection::Custom("Island");
        let key = custom.saved_key();
        assert_eq!(Selection::from_saved(key.as_deref(), custom_exists), custom);
        assert_eq!(custom.icon_key("Instance art"), "Island");
    }
}
