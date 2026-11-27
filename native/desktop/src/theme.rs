//! GitHub's colours, light and dark: the app's palette, as the web app's default.
use gpui::{rgb, rgba, Hsla, WindowAppearance};

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Hsla,
    pub panel: Hsla,
    pub hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub add: Hsla,
    pub add_gutter: Hsla,
    pub add_text: Hsla,
    pub del: Hsla,
    pub del_gutter: Hsla,
    pub del_text: Hsla,
    pub hunk: Hsla,
    /// Keyword, string, comment, function, constant, type, property, punctuation: `highlight` names them by place.
    pub syntax: [Hsla; 8],
}

impl Theme {
    pub fn of(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            _ => Self::light(),
        }
    }

    fn light() -> Self {
        let (text, muted) = (rgb(0x1f2328).into(), rgb(0x59636e).into());
        Self {
            bg: rgb(0xffffff).into(),
            panel: rgb(0xf6f8fa).into(),
            hover: rgba(0x818b981f).into(),
            border: rgb(0xd1d9e0).into(),
            text,
            muted,
            accent: rgb(0x0969da).into(),
            add: rgb(0xdafbe1).into(),
            add_gutter: rgb(0xaceebb).into(),
            add_text: rgb(0x1a7f37).into(),
            del: rgb(0xffebe9).into(),
            del_gutter: rgb(0xffcecb).into(),
            del_text: rgb(0xd1242f).into(),
            hunk: rgb(0xddf4ff).into(),
            syntax: [
                rgb(0xcf222e).into(), // keyword
                rgb(0x0a3069).into(), // string
                muted,                // comment
                rgb(0x8250df).into(), // function
                rgb(0x0550ae).into(), // constant, number
                rgb(0x953800).into(), // type
                rgb(0x0550ae).into(), // property
                text,                 // punctuation, operator
            ],
        }
    }

    fn dark() -> Self {
        let (text, muted) = (rgb(0xf0f6fc).into(), rgb(0x9198a1).into());
        Self {
            bg: rgb(0x0d1117).into(),
            panel: rgb(0x010409).into(),
            hover: rgba(0x656c7633).into(),
            border: rgb(0x3d444d).into(),
            text,
            muted,
            accent: rgb(0x4493f8).into(),
            add: rgba(0x2ea04326).into(),
            add_gutter: rgba(0x3fb9504d).into(),
            add_text: rgb(0x3fb950).into(),
            del: rgba(0xf8514926).into(),
            del_gutter: rgba(0xf851494d).into(),
            del_text: rgb(0xf85149).into(),
            hunk: rgba(0x388bfd1a).into(),
            syntax: [
                rgb(0xff7b72).into(),
                rgb(0xa5d6ff).into(),
                muted,
                rgb(0xd2a8ff).into(),
                rgb(0x79c0ff).into(),
                rgb(0xffa657).into(),
                rgb(0x79c0ff).into(),
                text,
            ],
        }
    }
}
