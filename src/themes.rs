use egui::Color32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub rosewater: Color32,
    pub flamingo: Color32,
    pub pink: Color32,
    pub mauve: Color32,
    pub red: Color32,
    pub maroon: Color32,
    pub peach: Color32,
    pub yellow: Color32,
    pub green: Color32,
    pub teal: Color32,
    pub sky: Color32,
    pub sapphire: Color32,
    pub blue: Color32,
    pub lavender: Color32,
    pub text: Color32,
    pub subtext1: Color32,
    pub subtext0: Color32,
    pub overlay2: Color32,
    pub overlay1: Color32,
    pub overlay0: Color32,
    pub surface2: Color32,
    pub surface1: Color32,
    pub surface0: Color32,
    pub base: Color32,
    pub mantle: Color32,
    pub crust: Color32,
}

impl Theme {
    const fn from_palette(flavor: catppuccin::FlavorName) -> Self {
        let palette = &catppuccin::PALETTE.get_flavor(flavor).colors;
        const fn color(c: catppuccin::Color) -> Color32 {
            Color32::from_rgb(c.rgb.r, c.rgb.g, c.rgb.b)
        }
        Self {
            rosewater: color(palette.rosewater),
            flamingo: color(palette.flamingo),
            pink: color(palette.pink),
            mauve: color(palette.mauve),
            red: color(palette.red),
            maroon: color(palette.maroon),
            peach: color(palette.peach),
            yellow: color(palette.yellow),
            green: color(palette.green),
            teal: color(palette.teal),
            sky: color(palette.sky),
            sapphire: color(palette.sapphire),
            blue: color(palette.blue),
            lavender: color(palette.lavender),
            text: color(palette.text),
            subtext1: color(palette.subtext1),
            subtext0: color(palette.subtext0),
            overlay2: color(palette.overlay2),
            overlay1: color(palette.overlay1),
            overlay0: color(palette.overlay0),
            surface2: color(palette.surface2),
            surface1: color(palette.surface1),
            surface0: color(palette.surface0),
            base: color(palette.base),
            mantle: color(palette.mantle),
            crust: color(palette.crust),
        }
    }
}
pub const LATTE: Theme = Theme::from_palette(catppuccin::FlavorName::Latte);
pub const FRAPPE: Theme = Theme::from_palette(catppuccin::FlavorName::Frappe);
pub const MACCHIATO: Theme = Theme::from_palette(catppuccin::FlavorName::Macchiato);
pub const MOCHA: Theme = Theme::from_palette(catppuccin::FlavorName::Mocha);

/// Apply the palette while retaining the layout and sizing of the current style.
pub fn set_theme(ctx: &egui::Context, theme: Theme) {
    let mut visuals = ctx.global_style().visuals.clone();
    let is_latte = theme == LATTE;
    visuals.dark_mode = !is_latte;
    visuals.hyperlink_color = theme.rosewater;
    visuals.faint_bg_color = theme.surface0;
    visuals.extreme_bg_color = theme.crust;
    visuals.code_bg_color = theme.mantle;
    visuals.warn_fg_color = theme.peach;
    visuals.error_fg_color = theme.maroon;
    visuals.window_fill = theme.base;
    visuals.panel_fill = theme.base;
    visuals.window_stroke.color = theme.overlay1;
    let widgets = &mut visuals.widgets;
    for (widget, fill) in [
        (&mut widgets.noninteractive, theme.base),
        (&mut widgets.inactive, theme.surface0),
        (&mut widgets.hovered, theme.surface2),
        (&mut widgets.active, theme.surface1),
        (&mut widgets.open, theme.surface0),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke.color = theme.overlay1;
        widget.fg_stroke.color = theme.text;
    }
    visuals.selection.bg_fill = theme.blue.linear_multiply(if is_latte { 0.4 } else { 0.2 });
    visuals.selection.stroke.color = theme.text;
    let shadow = Color32::from_black_alpha(if is_latte { 25 } else { 96 });
    visuals.window_shadow.color = shadow;
    visuals.popup_shadow.color = shadow;
    ctx.set_visuals(visuals);
}

pub const DRACULA: Theme = Theme {
    rosewater: Color32::from_rgb(248, 248, 242),
    flamingo: Color32::from_rgb(255, 121, 198),
    pink: Color32::from_rgb(255, 121, 198),
    mauve: Color32::from_rgb(189, 147, 249),
    red: Color32::from_rgb(255, 85, 85),
    maroon: Color32::from_rgb(255, 110, 110),
    peach: Color32::from_rgb(255, 184, 108),
    yellow: Color32::from_rgb(241, 250, 140),
    green: Color32::from_rgb(80, 250, 123),
    teal: Color32::from_rgb(139, 233, 253),
    sky: Color32::from_rgb(164, 255, 255),
    sapphire: Color32::from_rgb(139, 233, 253),
    blue: Color32::from_rgb(189, 147, 249),
    lavender: Color32::from_rgb(214, 172, 255),
    text: Color32::from_rgb(248, 248, 242),
    subtext1: Color32::from_rgb(220, 220, 216),
    subtext0: Color32::from_rgb(190, 190, 188),
    overlay2: Color32::from_rgb(98, 114, 164),
    overlay1: Color32::from_rgb(82, 94, 130),
    overlay0: Color32::from_rgb(68, 71, 90),
    surface2: Color32::from_rgb(66, 68, 80),
    surface1: Color32::from_rgb(52, 55, 70),
    surface0: Color32::from_rgb(48, 50, 65),
    base: Color32::from_rgb(40, 42, 54),
    mantle: Color32::from_rgb(33, 34, 44),
    crust: Color32::from_rgb(25, 26, 33),
};

pub const NORD: Theme = Theme {
    rosewater: Color32::from_rgb(216, 222, 233),
    flamingo: Color32::from_rgb(191, 97, 106),
    pink: Color32::from_rgb(180, 142, 173),
    mauve: Color32::from_rgb(180, 142, 173),
    red: Color32::from_rgb(191, 97, 106),
    maroon: Color32::from_rgb(191, 97, 106),
    peach: Color32::from_rgb(208, 135, 112),
    yellow: Color32::from_rgb(235, 203, 139),
    green: Color32::from_rgb(163, 190, 140),
    teal: Color32::from_rgb(143, 188, 187),
    sky: Color32::from_rgb(136, 192, 208),
    sapphire: Color32::from_rgb(129, 161, 193),
    blue: Color32::from_rgb(136, 192, 208),
    lavender: Color32::from_rgb(180, 142, 173),
    text: Color32::from_rgb(236, 239, 244),
    subtext1: Color32::from_rgb(229, 233, 240),
    subtext0: Color32::from_rgb(216, 222, 233),
    overlay2: Color32::from_rgb(126, 140, 166),
    overlay1: Color32::from_rgb(94, 108, 135),
    overlay0: Color32::from_rgb(76, 86, 106),
    surface2: Color32::from_rgb(67, 76, 94),
    surface1: Color32::from_rgb(59, 66, 82),
    surface0: Color32::from_rgb(53, 60, 75),
    base: Color32::from_rgb(46, 52, 64),
    mantle: Color32::from_rgb(40, 46, 57),
    crust: Color32::from_rgb(35, 40, 50),
};

pub const TOKYO_NIGHT: Theme = Theme {
    rosewater: Color32::from_rgb(207, 201, 194),
    flamingo: Color32::from_rgb(247, 118, 142),
    pink: Color32::from_rgb(187, 154, 247),
    mauve: Color32::from_rgb(187, 154, 247),
    red: Color32::from_rgb(247, 118, 142),
    maroon: Color32::from_rgb(219, 75, 75),
    peach: Color32::from_rgb(255, 158, 100),
    yellow: Color32::from_rgb(224, 175, 104),
    green: Color32::from_rgb(158, 206, 106),
    teal: Color32::from_rgb(115, 218, 202),
    sky: Color32::from_rgb(125, 207, 255),
    sapphire: Color32::from_rgb(42, 195, 222),
    blue: Color32::from_rgb(122, 162, 247),
    lavender: Color32::from_rgb(187, 154, 247),
    text: Color32::from_rgb(192, 202, 245),
    subtext1: Color32::from_rgb(169, 177, 214),
    subtext0: Color32::from_rgb(154, 165, 206),
    overlay2: Color32::from_rgb(86, 95, 137),
    overlay1: Color32::from_rgb(65, 72, 104),
    overlay0: Color32::from_rgb(52, 59, 88),
    surface2: Color32::from_rgb(65, 72, 104),
    surface1: Color32::from_rgb(41, 46, 66),
    surface0: Color32::from_rgb(36, 40, 59),
    base: Color32::from_rgb(26, 27, 38),
    mantle: Color32::from_rgb(22, 22, 30),
    crust: Color32::from_rgb(18, 18, 24),
};

pub const GRUVBOX_DARK: Theme = Theme {
    rosewater: Color32::from_rgb(235, 219, 178),
    flamingo: Color32::from_rgb(251, 73, 52),
    pink: Color32::from_rgb(211, 134, 155),
    mauve: Color32::from_rgb(177, 98, 134),
    red: Color32::from_rgb(251, 73, 52),
    maroon: Color32::from_rgb(204, 36, 29),
    peach: Color32::from_rgb(254, 128, 25),
    yellow: Color32::from_rgb(250, 189, 47),
    green: Color32::from_rgb(184, 187, 38),
    teal: Color32::from_rgb(142, 192, 124),
    sky: Color32::from_rgb(131, 165, 152),
    sapphire: Color32::from_rgb(69, 133, 136),
    blue: Color32::from_rgb(131, 165, 152),
    lavender: Color32::from_rgb(211, 134, 155),
    text: Color32::from_rgb(235, 219, 178),
    subtext1: Color32::from_rgb(213, 196, 161),
    subtext0: Color32::from_rgb(189, 174, 147),
    overlay2: Color32::from_rgb(168, 153, 132),
    overlay1: Color32::from_rgb(146, 131, 116),
    overlay0: Color32::from_rgb(124, 111, 100),
    surface2: Color32::from_rgb(80, 73, 69),
    surface1: Color32::from_rgb(60, 56, 54),
    surface0: Color32::from_rgb(50, 48, 47),
    base: Color32::from_rgb(40, 40, 40),
    mantle: Color32::from_rgb(29, 32, 33),
    crust: Color32::from_rgb(24, 26, 27),
};

pub const GRAPHITE: Theme = Theme {
    rosewater: Color32::from_rgb(238, 238, 238),
    flamingo: Color32::from_rgb(218, 218, 218),
    pink: Color32::from_rgb(204, 204, 204),
    mauve: Color32::from_rgb(190, 190, 190),
    red: Color32::from_rgb(230, 230, 230),
    maroon: Color32::from_rgb(194, 194, 194),
    peach: Color32::from_rgb(210, 210, 210),
    yellow: Color32::from_rgb(224, 224, 224),
    green: Color32::from_rgb(200, 200, 200),
    teal: Color32::from_rgb(184, 184, 184),
    sky: Color32::from_rgb(214, 214, 214),
    sapphire: Color32::from_rgb(172, 172, 172),
    blue: Color32::from_rgb(224, 224, 224),
    lavender: Color32::from_rgb(198, 198, 198),
    text: Color32::from_rgb(232, 232, 232),
    subtext1: Color32::from_rgb(196, 196, 196),
    subtext0: Color32::from_rgb(164, 164, 164),
    overlay2: Color32::from_rgb(132, 132, 132),
    overlay1: Color32::from_rgb(108, 108, 108),
    overlay0: Color32::from_rgb(86, 86, 86),
    surface2: Color32::from_rgb(66, 66, 66),
    surface1: Color32::from_rgb(52, 52, 52),
    surface0: Color32::from_rgb(40, 40, 40),
    base: Color32::from_rgb(26, 26, 26),
    mantle: Color32::from_rgb(20, 20, 20),
    crust: Color32::from_rgb(14, 14, 14),
};

/// Near-black surfaces with oscilloscope-like green colors.
pub const GREEN: Theme = Theme {
    rosewater: Color32::from_rgb(195, 255, 218),
    flamingo: Color32::from_rgb(130, 255, 175),
    pink: Color32::from_rgb(80, 255, 155),
    mauve: Color32::from_rgb(45, 220, 125),
    red: Color32::from_rgb(255, 65, 85),
    maroon: Color32::from_rgb(210, 55, 75),
    peach: Color32::from_rgb(255, 165, 75),
    yellow: Color32::from_rgb(225, 255, 95),
    green: Color32::from_rgb(0, 255, 135),
    teal: Color32::from_rgb(0, 225, 115),
    sky: Color32::from_rgb(45, 255, 155),
    sapphire: Color32::from_rgb(0, 175, 90),
    blue: Color32::from_rgb(0, 255, 145),
    lavender: Color32::from_rgb(110, 235, 160),
    text: Color32::from_rgb(225, 245, 232),
    subtext1: Color32::from_rgb(175, 205, 185),
    subtext0: Color32::from_rgb(125, 165, 140),
    overlay2: Color32::from_rgb(85, 135, 105),
    overlay1: Color32::from_rgb(60, 105, 75),
    overlay0: Color32::from_rgb(40, 75, 55),
    surface2: Color32::from_rgb(30, 55, 42),
    surface1: Color32::from_rgb(20, 37, 29),
    surface0: Color32::from_rgb(13, 26, 20),
    base: Color32::from_rgb(7, 10, 9),
    mantle: Color32::from_rgb(5, 7, 6),
    crust: Color32::from_rgb(3, 4, 3),
};

pub const DEEP_BLUE: Theme = Theme {
    rosewater: Color32::from_rgb(195, 255, 218),
    flamingo: Color32::from_rgb(130, 255, 175),
    pink: Color32::from_rgb(80, 255, 155),
    mauve: Color32::from_rgb(45, 220, 125),
    red: Color32::from_rgb(255, 65, 85),
    maroon: Color32::from_rgb(210, 55, 75),
    peach: Color32::from_rgb(255, 165, 75),
    yellow: Color32::from_rgb(225, 255, 95),
    green: Color32::from_rgb(0, 255, 135),
    teal: Color32::from_rgb(0, 225, 115),
    sky: Color32::from_rgb(45, 255, 155),
    sapphire: Color32::from_rgb(0, 175, 90),
    blue: Color32::from_rgb(25, 45, 255),
    lavender: Color32::from_rgb(110, 235, 160),
    text: Color32::from_rgb(228, 228, 222),
    subtext1: Color32::from_rgb(200, 200, 196),
    subtext0: Color32::from_rgb(170, 170, 168),
    overlay2: Color32::from_rgb(78, 94, 144),
    overlay1: Color32::from_rgb(62, 74, 110),
    overlay0: Color32::from_rgb(48, 51, 70),
    surface2: Color32::from_rgb(46, 48, 60),
    surface1: Color32::from_rgb(32, 35, 50),
    surface0: Color32::from_rgb(28, 30, 45),
    base: Color32::from_rgb(20, 22, 34),
    mantle: Color32::from_rgb(13, 14, 24),
    crust: Color32::from_rgb(5, 6, 13),
};

pub const THEMES: [(&str, Theme); 11] = [
    ("Mocha", MOCHA),
    ("Frappe", FRAPPE),
    ("Macchiato", MACCHIATO),
    ("Latte", LATTE),
    ("Dracula", DRACULA),
    ("Nord", NORD),
    ("Tokyo Night", TOKYO_NIGHT),
    ("Gruvbox Dark", GRUVBOX_DARK),
    ("Graphite", GRAPHITE),
    ("Green", GREEN),
    ("Deep Blue", DEEP_BLUE),
];

pub fn theme_name(theme: Theme) -> &'static str {
    THEMES
        .iter()
        .find_map(|(name, candidate)| (*candidate == theme).then_some(*name))
        .unwrap_or("Mocha")
}

pub fn theme_from_name(name: &str) -> Theme {
    // Keep compatibility with the misspelling used by older saved settings.
    if name == "Machiato" {
        return MACCHIATO;
    }

    THEMES
        .iter()
        .find_map(|(candidate_name, theme)| (*candidate_name == name).then_some(*theme))
        .unwrap_or(MOCHA)
}

#[cfg(test)]
mod tests {
    use super::{MACCHIATO, THEMES, theme_from_name, theme_name};

    #[test]
    fn every_theme_round_trips_through_its_name() {
        for (name, theme) in THEMES {
            assert_eq!(theme_name(theme), name);
            assert_eq!(theme_from_name(name), theme);
        }
    }

    #[test]
    fn old_macchiato_spelling_still_loads() {
        assert_eq!(theme_from_name("Machiato"), MACCHIATO);
    }
}
