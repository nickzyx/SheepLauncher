#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Model {
    Classic,
    Slim,
}

impl Model {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Slim => "Slim",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Skin {
    pub(super) name: &'static str,
    pub(super) model: Model,
    classic: &'static [u8],
    slim: &'static [u8],
}

impl Skin {
    pub(super) fn png(self, model: Model) -> &'static [u8] {
        match model {
            Model::Classic => self.classic,
            Model::Slim => self.slim,
        }
    }
}

macro_rules! skin {
    ($name:literal, $model:ident) => {
        Skin {
            name: $name,
            model: Model::$model,
            classic: include_bytes!(concat!(
                "../../../resources/skins/textures/",
                $name,
                "_Classic.png"
            )),
            slim: include_bytes!(concat!(
                "../../../resources/skins/textures/",
                $name,
                "_Slim.png"
            )),
        }
    };
}

pub(super) const BUNDLED: [Skin; 9] = [
    skin!("Steve", Classic),
    skin!("Alex", Slim),
    skin!("Ari", Slim),
    skin!("Efe", Slim),
    skin!("Kai", Classic),
    skin!("Makena", Slim),
    skin!("Noor", Classic),
    skin!("Sunny", Classic),
    skin!("Zuri", Classic),
];
