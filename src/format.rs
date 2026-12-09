//! Color, hex, RGB gradient, and MiniMessage formatting utilities.

use serde::{Deserialize, Serialize};

const LEGACY_PALETTE: [(char, RgbColor); 16] = [
    ('0', RgbColor::new(0x00, 0x00, 0x00)),
    ('1', RgbColor::new(0x00, 0x00, 0xAA)),
    ('2', RgbColor::new(0x00, 0xAA, 0x00)),
    ('3', RgbColor::new(0x00, 0xAA, 0xAA)),
    ('4', RgbColor::new(0xAA, 0x00, 0x00)),
    ('5', RgbColor::new(0xAA, 0x00, 0xAA)),
    ('6', RgbColor::new(0xFF, 0xAA, 0x00)),
    ('7', RgbColor::new(0xAA, 0xAA, 0xAA)),
    ('8', RgbColor::new(0x55, 0x55, 0x55)),
    ('9', RgbColor::new(0x55, 0x55, 0xFF)),
    ('a', RgbColor::new(0x55, 0xFF, 0x55)),
    ('b', RgbColor::new(0x55, 0xFF, 0xFF)),
    ('c', RgbColor::new(0xFF, 0x55, 0x55)),
    ('d', RgbColor::new(0xFF, 0x55, 0xFF)),
    ('e', RgbColor::new(0xFF, 0xFF, 0x55)),
    ('f', RgbColor::new(0xFF, 0xFF, 0xFF)),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(input: &str) -> Option<Self> {
        let hex = input.strip_prefix('#').unwrap_or(input);
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn to_legacy_hex(self) -> String {
        let hex = format!("{:02x}{:02x}{:02x}", self.r, self.g, self.b);
        let mut out = String::with_capacity(14);
        out.push_str("§x");
        for ch in hex.chars() {
            out.push('§');
            out.push(ch);
        }
        out
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8
        };
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
        }
    }

    pub fn nearest_legacy_code(self) -> char {
        let mut best_code = 'f';
        let mut best_dist = u32::MAX;
        for (code, color) in LEGACY_PALETTE {
            let dr = i32::from(self.r) - i32::from(color.r);
            let dg = i32::from(self.g) - i32::from(color.g);
            let db = i32::from(self.b) - i32::from(color.b);
            let dist = (dr * dr + dg * dg + db * db) as u32;
            if dist < best_dist {
                best_dist = dist;
                best_code = code;
            }
        }
        best_code
    }

    pub fn from_legacy_code(code: char) -> Option<Self> {
        let lower = code.to_ascii_lowercase();
        LEGACY_PALETTE
            .iter()
            .find_map(|(c, rgb)| (*c == lower).then_some(*rgb))
    }

    pub fn from_named_color(name: &str) -> Option<Self> {
        named_color_to_legacy(name).and_then(Self::from_legacy_code)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decorations {
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
    pub strikethrough: bool,
    pub obfuscated: bool,
}

impl Decorations {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn apply_code(&mut self, code: char) -> bool {
        match code.to_ascii_lowercase() {
            'k' => self.obfuscated = true,
            'l' => self.bold = true,
            'm' => self.strikethrough = true,
            'n' => self.underlined = true,
            'o' => self.italic = true,
            _ => return false,
        }
        true
    }

    pub fn push_legacy(&self, out: &mut String) {
        if self.obfuscated {
            out.push_str("§k");
        }
        if self.bold {
            out.push_str("§l");
        }
        if self.strikethrough {
            out.push_str("§m");
        }
        if self.underlined {
            out.push_str("§n");
        }
        if self.italic {
            out.push_str("§o");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    pub minimessage: bool,
    pub rgb_support: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            minimessage: true,
            rgb_support: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveColor {
    Legacy(char),
    Rgb(RgbColor),
}

impl ActiveColor {
    fn push_formatted(self, out: &mut String, rgb_support: bool) {
        match self {
            Self::Legacy(c) => {
                out.push('§');
                out.push(c);
            }
            Self::Rgb(rgb) => {
                if rgb_support {
                    out.push_str(&rgb.to_legacy_hex());
                } else {
                    out.push('§');
                    out.push(rgb.nearest_legacy_code());
                }
            }
        }
    }

    fn as_legacy_char(self) -> char {
        match self {
            Self::Legacy(c) => c,
            Self::Rgb(rgb) => rgb.nearest_legacy_code(),
        }
    }
}

pub fn is_legacy_color_code(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), '0'..='9' | 'a'..='f')
}

pub fn is_legacy_format_code(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'k' | 'l' | 'm' | 'n' | 'o' | 'r')
}

pub fn named_color_to_legacy(name: &str) -> Option<char> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some('0'),
        "dark_blue" => Some('1'),
        "dark_green" => Some('2'),
        "dark_aqua" => Some('3'),
        "dark_red" => Some('4'),
        "dark_purple" => Some('5'),
        "gold" => Some('6'),
        "gray" | "grey" => Some('7'),
        "dark_gray" | "dark_grey" => Some('8'),
        "blue" => Some('9'),
        "green" => Some('a'),
        "aqua" => Some('b'),
        "red" => Some('c'),
        "light_purple" => Some('d'),
        "yellow" => Some('e'),
        "white" => Some('f'),
        _ => None,
    }
}

pub fn format_text(input: &str) -> String {
    format_text_with_options(input, FormatOptions::default())
}

pub fn format_text_with_options(input: &str, options: FormatOptions) -> String {
    let mut out = String::with_capacity(input.len());
    let mut active_color: Option<ActiveColor> = None;
    let mut decorations = Decorations::default();
    let mut i = 0;

    while i < input.len() {
        let rest = &input[i..];

        if rest.starts_with('<') {
            if let Some((consumed, last_color)) =
                try_parse_tab_gradient(rest, &mut out, &mut decorations, options)
            {
                if let Some(rgb) = last_color {
                    active_color = Some(ActiveColor::Rgb(rgb));
                }
                i += consumed;
                continue;
            }

            if options.minimessage {
                if let Some((consumed, last_color)) =
                    try_parse_minimessage_gradient(rest, &mut out, &mut decorations, options)
                {
                    if let Some(rgb) = last_color {
                        active_color = Some(ActiveColor::Rgb(rgb));
                    }
                    i += consumed;
                    continue;
                }

                if let Some(consumed) = try_parse_minimessage_tag(
                    rest,
                    &mut out,
                    &mut active_color,
                    &mut decorations,
                    options,
                ) {
                    i += consumed;
                    continue;
                }
            }
        }

        if let Some((rgb, consumed)) = try_parse_hex_prefix(rest) {
            decorations.clear();
            let color = ActiveColor::Rgb(rgb);
            active_color = Some(color);
            color.push_formatted(&mut out, options.rgb_support);
            i += consumed;
            continue;
        }

        if let Some((code, consumed)) = try_parse_legacy_code(rest) {
            if is_legacy_color_code(code) {
                decorations.clear();
                let color = ActiveColor::Legacy(code);
                active_color = Some(color);
                color.push_formatted(&mut out, options.rgb_support);
            } else if code == 'r' {
                active_color = None;
                decorations.clear();
                out.push_str("§r");
            } else if decorations.apply_code(code) {
                out.push('§');
                out.push(code);
            }
            i += consumed;
            continue;
        }

        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

pub fn apply_gradient(
    text: &str,
    stops: &[RgbColor],
    decorations: &Decorations,
    rgb_support: bool,
) -> String {
    let mut out = String::new();
    let mut active = *decorations;
    emit_gradient_segment(text, stops, &mut active, rgb_support, true, &mut out);
    out
}

pub fn strip_colors(input: &str) -> String {
    let formatted = format_text(input);
    let mut out = String::with_capacity(formatted.len());
    let mut i = 0;

    while i < formatted.len() {
        let rest = &formatted[i..];
        if let Some((_, consumed)) = try_parse_section_hex(rest) {
            i += consumed;
            continue;
        }
        if let Some((_, consumed)) = try_parse_legacy_code(rest) {
            i += consumed;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

pub fn extract_last_color(input: &str) -> Option<char> {
    let (color, _) = scan_last_style(input);
    color.map(ActiveColor::as_legacy_char)
}

pub fn extract_last_colors(input: &str) -> String {
    let (color, decorations) = scan_last_style(input);
    let mut out = String::new();
    if let Some(c) = color {
        c.push_formatted(&mut out, true);
    }
    decorations.push_legacy(&mut out);
    out
}

fn scan_last_style(input: &str) -> (Option<ActiveColor>, Decorations) {
    let formatted = format_text(input);
    let mut active_color: Option<ActiveColor> = None;
    let mut decorations = Decorations::default();
    let mut i = 0;

    while i < formatted.len() {
        let rest = &formatted[i..];
        if let Some((rgb, consumed)) = try_parse_section_hex(rest) {
            active_color = Some(ActiveColor::Rgb(rgb));
            decorations.clear();
            i += consumed;
            continue;
        }
        if let Some((code, consumed)) = try_parse_legacy_code(rest) {
            if is_legacy_color_code(code) {
                active_color = Some(ActiveColor::Legacy(code));
                decorations.clear();
            } else if code == 'r' {
                active_color = None;
                decorations.clear();
            } else {
                decorations.apply_code(code);
            }
            i += consumed;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        i += ch.len_utf8();
    }

    (active_color, decorations)
}

fn try_parse_hex_prefix(rest: &str) -> Option<(RgbColor, usize)> {
    if let Some((rgb, consumed)) = try_parse_section_hex(rest) {
        return Some((rgb, consumed));
    }
    if let Some(after) = rest.strip_prefix("&#")
        && after.len() >= 6
        && let Some(rgb) = RgbColor::from_hex(&after[..6])
    {
        return Some((rgb, 8));
    }
    if let Some(after) = rest.strip_prefix('#')
        && after.len() >= 6
        && let Some(rgb) = RgbColor::from_hex(&after[..6])
    {
        return Some((rgb, 7));
    }
    None
}

fn try_parse_section_hex(rest: &str) -> Option<(RgbColor, usize)> {
    let mut chars = rest.chars();
    let prefix = chars.next()?;
    if prefix != '§' && prefix != '&' {
        return None;
    }
    if !matches!(chars.next()?, 'x' | 'X') {
        return None;
    }
    let mut hex = String::with_capacity(6);
    let mut consumed = prefix.len_utf8() + 1;
    for _ in 0..6 {
        let sep = chars.next()?;
        if sep != '§' && sep != '&' {
            return None;
        }
        let digit = chars.next()?;
        if !digit.is_ascii_hexdigit() {
            return None;
        }
        hex.push(digit);
        consumed += sep.len_utf8() + 1;
    }
    RgbColor::from_hex(&hex).map(|rgb| (rgb, consumed))
}

fn try_parse_legacy_code(rest: &str) -> Option<(char, usize)> {
    let mut chars = rest.chars();
    let prefix = chars.next()?;
    if prefix != '&' && prefix != '§' {
        return None;
    }
    let code = chars.next()?;
    if is_legacy_color_code(code) || is_legacy_format_code(code) {
        Some((
            code.to_ascii_lowercase(),
            prefix.len_utf8() + code.len_utf8(),
        ))
    } else {
        None
    }
}

fn try_parse_tab_gradient(
    rest: &str,
    out: &mut String,
    decorations: &mut Decorations,
    options: FormatOptions,
) -> Option<(usize, Option<RgbColor>)> {
    let (start_rgb, start_len) = parse_open_hex_tag(rest)?;
    let body_start = start_len;

    let mut search = body_start;
    let mut segments: Vec<(&str, RgbColor, RgbColor)> = Vec::new();
    let mut seg_start_rgb = start_rgb;
    let mut seg_text_start = body_start;

    while search < rest.len() {
        let slice = &rest[search..];
        if let Some((end_rgb, close_len)) = parse_close_hex_tag(slice) {
            segments.push((&rest[seg_text_start..search], seg_start_rgb, end_rgb));
            let mut last_color = None;
            for (seg_text, from, to) in segments {
                if let Some(c) = emit_gradient_segment(
                    seg_text,
                    &[from, to],
                    decorations,
                    options.rgb_support,
                    options.minimessage,
                    out,
                ) {
                    last_color = Some(c);
                }
            }
            return Some((search + close_len, last_color.or(Some(end_rgb))));
        }
        if let Some((mid_rgb, mid_len)) = parse_open_hex_tag(slice) {
            segments.push((&rest[seg_text_start..search], seg_start_rgb, mid_rgb));
            seg_start_rgb = mid_rgb;
            search += mid_len;
            seg_text_start = search;
            continue;
        }
        let Some(ch) = slice.chars().next() else {
            break;
        };
        search += ch.len_utf8();
    }

    None
}

fn parse_open_hex_tag(s: &str) -> Option<(RgbColor, usize)> {
    let after = s.strip_prefix("<#")?;
    if after.len() < 7 || !after.as_bytes()[6].eq(&b'>') {
        return None;
    }
    let rgb = RgbColor::from_hex(&after[..6])?;
    Some((rgb, 9))
}

fn parse_close_hex_tag(s: &str) -> Option<(RgbColor, usize)> {
    let after = s.strip_prefix("</#")?;
    if after.len() < 7 || !after.as_bytes()[6].eq(&b'>') {
        return None;
    }
    let rgb = RgbColor::from_hex(&after[..6])?;
    Some((rgb, 10))
}

fn try_parse_minimessage_gradient(
    rest: &str,
    out: &mut String,
    decorations: &mut Decorations,
    options: FormatOptions,
) -> Option<(usize, Option<RgbColor>)> {
    let close_angle = rest.find('>')?;
    let tag_inner = &rest[1..close_angle];
    let lower = tag_inner.to_ascii_lowercase();
    let args = lower.strip_prefix("gradient:")?;

    let mut stops = Vec::new();
    for part in args.split(':') {
        if let Some(rgb) = RgbColor::from_hex(part).or_else(|| RgbColor::from_named_color(part)) {
            stops.push(rgb);
        } else if part.parse::<f32>().is_ok() {
            // Optional trailing phase parameter in MiniMessage gradient tags.
            continue;
        } else {
            return None;
        }
    }
    if stops.len() < 2 {
        return None;
    }

    let body_start = close_angle + 1;
    let close_tag = "</gradient>";
    let (body, consumed) =
        if let Some(rel_end) = find_ascii_case_insensitive(&rest[body_start..], close_tag) {
            (
                &rest[body_start..body_start + rel_end],
                body_start + rel_end + close_tag.len(),
            )
        } else {
            (&rest[body_start..], rest.len())
        };

    let last = emit_gradient_segment(
        body,
        &stops,
        decorations,
        options.rgb_support,
        options.minimessage,
        out,
    );
    Some((consumed, last.or_else(|| stops.last().copied())))
}

fn try_parse_minimessage_tag(
    rest: &str,
    out: &mut String,
    active_color: &mut Option<ActiveColor>,
    decorations: &mut Decorations,
    options: FormatOptions,
) -> Option<usize> {
    let close_angle = rest.find('>')?;
    let raw_tag = &rest[1..close_angle];
    if raw_tag.is_empty() || raw_tag.contains('<') {
        return None;
    }
    let tag = raw_tag.to_ascii_lowercase();
    let consumed = close_angle + 1;

    if let Some(closing) = tag.strip_prefix('/') {
        match closing {
            "bold" | "b" => {
                decorations.bold = false;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            "italic" | "i" | "em" => {
                decorations.italic = false;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            "underlined" | "u" => {
                decorations.underlined = false;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            "strikethrough" | "st" => {
                decorations.strikethrough = false;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            "obfuscated" | "obf" => {
                decorations.obfuscated = false;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            "reset" => {
                *active_color = None;
                decorations.clear();
                out.push_str("§r");
                return Some(consumed);
            }
            "color" | "c" => {
                *active_color = None;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            other
                if named_color_to_legacy(other).is_some()
                    || RgbColor::from_hex(other).is_some() =>
            {
                *active_color = None;
                reemit_state(out, *active_color, *decorations, options.rgb_support);
                return Some(consumed);
            }
            _ => return None,
        }
    }

    match tag.as_str() {
        "reset" => {
            *active_color = None;
            decorations.clear();
            out.push_str("§r");
            return Some(consumed);
        }
        "bold" | "b" => {
            decorations.bold = true;
            out.push_str("§l");
            return Some(consumed);
        }
        "italic" | "i" | "em" => {
            decorations.italic = true;
            out.push_str("§o");
            return Some(consumed);
        }
        "underlined" | "u" => {
            decorations.underlined = true;
            out.push_str("§n");
            return Some(consumed);
        }
        "strikethrough" | "st" => {
            decorations.strikethrough = true;
            out.push_str("§m");
            return Some(consumed);
        }
        "obfuscated" | "obf" => {
            decorations.obfuscated = true;
            out.push_str("§k");
            return Some(consumed);
        }
        _ => {}
    }

    if let Some(arg) = tag
        .strip_prefix("color:")
        .or_else(|| tag.strip_prefix("c:"))
    {
        if let Some(rgb) = RgbColor::from_hex(arg) {
            let color = ActiveColor::Rgb(rgb);
            *active_color = Some(color);
            color.push_formatted(out, options.rgb_support);
            decorations.push_legacy(out);
            return Some(consumed);
        }
        if let Some(code) = named_color_to_legacy(arg) {
            let color = ActiveColor::Legacy(code);
            *active_color = Some(color);
            color.push_formatted(out, options.rgb_support);
            decorations.push_legacy(out);
            return Some(consumed);
        }
        return None;
    }

    if let Some(rgb) = RgbColor::from_hex(&tag) {
        let color = ActiveColor::Rgb(rgb);
        *active_color = Some(color);
        color.push_formatted(out, options.rgb_support);
        decorations.push_legacy(out);
        return Some(consumed);
    }

    if let Some(code) = named_color_to_legacy(&tag) {
        let color = ActiveColor::Legacy(code);
        *active_color = Some(color);
        color.push_formatted(out, options.rgb_support);
        decorations.push_legacy(out);
        return Some(consumed);
    }

    None
}

fn reemit_state(
    out: &mut String,
    active_color: Option<ActiveColor>,
    decorations: Decorations,
    rgb_support: bool,
) {
    out.push_str("§r");
    if let Some(color) = active_color {
        color.push_formatted(out, rgb_support);
    }
    decorations.push_legacy(out);
}

fn emit_gradient_segment(
    text: &str,
    stops: &[RgbColor],
    decorations: &mut Decorations,
    rgb_support: bool,
    minimessage: bool,
    out: &mut String,
) -> Option<RgbColor> {
    if stops.is_empty() {
        return None;
    }

    let mut tokens: Vec<GradientToken> = Vec::new();
    let mut visible_count = 0usize;
    let mut i = 0;

    while i < text.len() {
        let rest = &text[i..];
        if let Some((code, consumed)) = try_parse_legacy_code(rest) {
            if code == 'r' {
                tokens.push(GradientToken::ResetDecorations);
            } else if is_legacy_format_code(code) {
                tokens.push(GradientToken::SetDecoration(code));
            }
            i += consumed;
            continue;
        }
        if minimessage
            && rest.starts_with('<')
            && let Some((token, consumed)) = try_parse_gradient_inline_tag(rest)
        {
            tokens.push(token);
            i += consumed;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        tokens.push(GradientToken::Char(ch));
        visible_count += 1;
        i += ch.len_utf8();
    }

    let mut char_idx = 0usize;
    let mut last_color = None;

    for token in tokens {
        match token {
            GradientToken::ResetDecorations => decorations.clear(),
            GradientToken::SetDecoration(code) => {
                decorations.apply_code(code);
            }
            GradientToken::ClearDecoration(code) => match code {
                'k' => decorations.obfuscated = false,
                'l' => decorations.bold = false,
                'm' => decorations.strikethrough = false,
                'n' => decorations.underlined = false,
                'o' => decorations.italic = false,
                _ => {}
            },
            GradientToken::Char(ch) => {
                let t = if visible_count <= 1 {
                    0.0
                } else {
                    char_idx as f32 / (visible_count - 1) as f32
                };
                let rgb = sample_gradient(stops, t);
                ActiveColor::Rgb(rgb).push_formatted(out, rgb_support);
                decorations.push_legacy(out);
                out.push(ch);
                last_color = Some(rgb);
                char_idx += 1;
            }
        }
    }

    last_color
}

enum GradientToken {
    Char(char),
    SetDecoration(char),
    ClearDecoration(char),
    ResetDecorations,
}

fn try_parse_gradient_inline_tag(rest: &str) -> Option<(GradientToken, usize)> {
    let close_angle = rest.find('>')?;
    let tag = rest[1..close_angle].to_ascii_lowercase();
    let consumed = close_angle + 1;
    let token = match tag.as_str() {
        "bold" | "b" => GradientToken::SetDecoration('l'),
        "italic" | "i" | "em" => GradientToken::SetDecoration('o'),
        "underlined" | "u" => GradientToken::SetDecoration('n'),
        "strikethrough" | "st" => GradientToken::SetDecoration('m'),
        "obfuscated" | "obf" => GradientToken::SetDecoration('k'),
        "/bold" | "/b" => GradientToken::ClearDecoration('l'),
        "/italic" | "/i" | "/em" => GradientToken::ClearDecoration('o'),
        "/underlined" | "/u" => GradientToken::ClearDecoration('n'),
        "/strikethrough" | "/st" => GradientToken::ClearDecoration('m'),
        "/obfuscated" | "/obf" => GradientToken::ClearDecoration('k'),
        "reset" | "/reset" => GradientToken::ResetDecorations,
        _ => return None,
    };
    Some((token, consumed))
}

fn sample_gradient(stops: &[RgbColor], t: f32) -> RgbColor {
    if stops.len() == 1 {
        return stops[0];
    }
    let t = t.clamp(0.0, 1.0);
    let scaled = t * (stops.len() - 1) as f32;
    let idx = (scaled.floor() as usize).min(stops.len() - 2);
    let local_t = scaled - idx as f32;
    stops[idx].lerp(stops[idx + 1], local_t)
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    for i in 0..=h.len() - n.len() {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_ampersand_and_section_codes() {
        assert_eq!(format_text("&aHello &lWorld&r!"), "§aHello §lWorld§r!");
        assert_eq!(format_text("§CUpper §KCode"), "§cUpper §kCode");
        assert_eq!(format_text("&zNotACode &1Blue"), "&zNotACode §1Blue");
    }

    #[test]
    fn hex_rrggbb_and_ampersand_hex() {
        assert_eq!(format_text("&#FF00AAHello"), "§x§f§f§0§0§a§aHello");
        assert_eq!(format_text("#00ff88World"), "§x§0§0§f§f§8§8World");
        assert_eq!(format_text("&x&1&2&3&4&5&6Ok"), "§x§1§2§3§4§5§6Ok");
        assert_eq!(format_text("#123 short"), "#123 short");
    }

    #[test]
    fn hex_downsamples_when_rgb_disabled() {
        let opts = FormatOptions {
            minimessage: true,
            rgb_support: false,
        };
        assert_eq!(format_text_with_options("&#FF5555Hi", opts), "§cHi");
        assert_eq!(format_text_with_options("#00AA00Go", opts), "§2Go");
    }

    #[test]
    fn tab_rgb_gradient_interpolates_and_preserves_decorations() {
        let out = format_text("&l<#FF0000>ABC</#0000FF>");
        assert_eq!(out, "§l§x§f§f§0§0§0§0§lA§x§8§0§0§0§8§0§lB§x§0§0§0§0§f§f§lC");
    }

    #[test]
    fn tab_multi_stop_gradient() {
        let out = format_text("<#FF0000>AB<#00FF00>CD</#0000FF>");
        assert_eq!(
            out,
            "§x§f§f§0§0§0§0A§x§0§0§f§f§0§0B§x§0§0§f§f§0§0C§x§0§0§0§0§f§fD"
        );
    }

    #[test]
    fn gradient_single_char_and_inline_decorations() {
        assert_eq!(format_text("<#112233>X</#445566>"), "§x§1§1§2§2§3§3X");
        assert_eq!(
            format_text("<#FF0000>&oA&mB</#0000FF>"),
            "§x§f§f§0§0§0§0§oA§x§0§0§0§0§f§f§m§oB"
        );
    }

    #[test]
    fn minimessage_named_colors_decorations_and_hex() {
        assert_eq!(
            format_text("<red><bold>Alert</bold> <gold>Now</gold>"),
            "§c§lAlert§r§c §6Now§r"
        );
        assert_eq!(
            format_text("<#123456>Hex <color:#ABCDEF>Tag"),
            "§x§1§2§3§4§5§6Hex §x§a§b§c§d§e§fTag"
        );
    }

    #[test]
    fn minimessage_gradient_multi_stop() {
        let out = format_text("<gradient:#FF0000:#00FF00:#0000FF>ABC</gradient>");
        assert_eq!(out, "§x§f§f§0§0§0§0A§x§0§0§f§f§0§0B§x§0§0§0§0§f§fC");
    }

    #[test]
    fn minimessage_can_be_disabled() {
        let opts = FormatOptions {
            minimessage: false,
            rgb_support: true,
        };
        assert_eq!(
            format_text_with_options("<red>Hi</red> &aOk", opts),
            "<red>Hi</red> §aOk"
        );
    }

    #[test]
    fn trailing_color_extraction_for_team_colors() {
        assert_eq!(extract_last_color("&a[Admin] &c"), Some('c'));
        assert_eq!(extract_last_color("&6[VIP] &l"), Some('6'));
        assert_eq!(extract_last_color("&cRed &rPlain"), None);
        assert_eq!(extract_last_color("&#55FF55[Mod] "), Some('a'));
        assert_eq!(extract_last_color("<#FF0000>Hi</#5555FF>"), Some('9'));
        assert_eq!(extract_last_colors("&c&lPrefix "), "§c§l");
    }

    #[test]
    fn strip_colors_removes_legacy_hex_and_minimessage() {
        assert_eq!(
            strip_colors("&aHello <#FF0000>World</#0000FF> <bold>!</bold>"),
            "Hello World !"
        );
    }
}
