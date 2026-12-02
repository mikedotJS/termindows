//! SVG icons, copied verbatim from the reference mock-up.

pub const WIN: &str = r##"<svg width="12" height="12" viewBox="0 0 12 12"><g fill="currentColor"><rect width="5.5" height="5.5" rx=".5"/><rect x="6.5" width="5.5" height="5.5" rx=".5"/><rect y="6.5" width="5.5" height="5.5" rx=".5"/><rect x="6.5" y="6.5" width="5.5" height="5.5" rx=".5"/></g></svg>"##;
pub const BR: &str = r##"<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><circle cx="3" cy="2.5" r="1.3"/><circle cx="3" cy="9.5" r="1.3"/><circle cx="9" cy="4" r="1.3"/><path d="M3 3.8v4.4M9 5.3c0 2-3 1.6-5.4 3.2"/></svg>"##;
pub const TABICO: &str = r##"<svg class="ico" viewBox="0 0 16 16"><rect x="1" y="2" width="14" height="12" rx="3" style="fill:var(--s0)"/><path d="M4.5 6l2 2-2 2" style="stroke:var(--mauve)" stroke-width="1.3" fill="none" stroke-linecap="round" stroke-linejoin="round"/><path d="M8 10h3.5" style="stroke:var(--text)" stroke-width="1.3" stroke-linecap="round"/></svg>"##;
pub const COPY: &str = r##"<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.1"><rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><path d="M8.5 2V1.5h0A1 1 0 0 0 7.5.5H2A1.5 1.5 0 0 0 .5 2v5.5a1 1 0 0 0 1 1H2"/></svg>"##;
pub const RERUN: &str = r##"<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"><path d="M10.5 6A4.5 4.5 0 1 1 9 2.6"/><path d="M9.5.8v2.4H7.1"/></svg>"##;
pub const CCICO: &str = r##"<svg class="ico" viewBox="0 0 16 16"><path d="M8 1.8v12.4M1.8 8h12.4M3.6 3.6l8.8 8.8M12.4 3.6l-8.8 8.8" style="stroke:var(--claude)" stroke-width="1.7" stroke-linecap="round"/></svg>"##;
pub const CHECK: &str = r##"<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8.5l3 3 7-7"/></svg>"##;
pub fn tico(k: &str) -> &'static str {
    match k {
        "system" => r##"<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.1"><rect x="1" y="1.5" width="10" height="7" rx="1.5"/><path d="M4 10.5h4M6 8.5v2" stroke-linecap="round"/></svg>"##,
        "light" => r##"<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"><circle cx="6" cy="6" r="2.2"/><path d="M6 .8v1.2M6 10v1.2M.8 6H2M10 6h1.2M2.3 2.3l.85.85M8.85 8.85l.85.85M2.3 9.7l.85-.85M8.85 3.15l.85-.85"/></svg>"##,
        _ => r##"<svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round"><path d="M10.5 7.3A4.6 4.6 0 0 1 4.7 1.5a4.6 4.6 0 1 0 5.8 5.8z"/></svg>"##,
    }
}
/// Path data of the 16px line icons (`P` in the mock-up).
pub fn p(k: &str) -> &'static str {
    match k {
        "power" => r##"<path d="M5 3.8a5.5 5.5 0 1 0 6 0M8 1.5v6"/>"##,
        "pointer" => r##"<path d="M4 2l8 6.5-3.6.6 2 4-1.6.8-2-4L4 12.5z"/>"##,
        "contrast" => r##"<circle cx="8" cy="8" r="6.5"/><path d="M8 1.5a6.5 6.5 0 0 1 0 13z" fill="currentColor"/>"##,
        "palette" => r##"<path d="M8 1.5a6.5 6.5 0 1 0 0 13c1 0 1.4-.8 1-1.6-.5-.9 0-1.9 1-1.9h1.5a3 3 0 0 0 3-3A6.5 6.5 0 0 0 8 1.5z"/><circle cx="5" cy="7" r=".8" fill="currentColor"/><circle cx="7.5" cy="4.5" r=".8" fill="currentColor"/><circle cx="10.8" cy="5.8" r=".8" fill="currentColor"/>"##,
        "chip" => r##"<rect x="4" y="4" width="8" height="8" rx="1.5"/><path d="M6.5 1.5v2.5M9.5 1.5v2.5M6.5 12v2.5M9.5 12v2.5M1.5 6.5H4M1.5 9.5H4M12 6.5h2.5M12 9.5h2.5"/>"##,
        "keyboard" => r##"<rect x="1.5" y="3.5" width="13" height="9" rx="1.5"/><path d="M4 6.5h.01M6.5 6.5h.01M9 6.5h.01M11.5 6.5h.01M4.5 9.5h7"/>"##,
        "braces" => r##"<path d="M6 2.5c-1.5 0-2 .5-2 2v1.5c0 1-.5 1.5-1.5 1.5 1 0 1.5.5 1.5 1.5v1.5c0 1.5.5 2 2 2M10 2.5c1.5 0 2 .5 2 2v1.5c0 1 .5 1.5 1.5 1.5-1 0-1.5.5-1.5 1.5v1.5c0 1.5-.5 2-2 2"/>"##,
        "gear" => r##"<circle cx="8" cy="8" r="2.2"/><path d="M8 1.5l1.2 1.6 2-.4.4 2 1.6 1.2-.9 1.8.9 1.8-1.6 1.2-.4 2-2-.4L8 14.5l-1.2-1.6-2 .4-.4-2-1.6-1.2.9-1.8-.9-1.8 1.6-1.2.4-2 2 .4z"/>"##,
        "search" => r##"<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>"##,
        "user" => r##"<circle cx="8" cy="5.5" r="3"/><path d="M2.5 14.5a5.5 5.5 0 0 1 11 0"/>"##,
        "window" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M1.5 5.5h13"/>"##,
        "restore" => r##"<path d="M2.5 8a5.5 5.5 0 1 0 1.6-3.9M2.5 2.5v2.5H5M8 5v3l2 1.5"/>"##,
        "max" => r##"<path d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4"/>"##,
        "stack" => r##"<rect x="4.5" y="4.5" width="10" height="9" rx="1.5"/><path d="M2 11V3a1 1 0 0 1 1-1h8"/>"##,
        "grid" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M6 2.5v11M10 2.5v11M1.5 8h13"/>"##,
        "center" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><rect x="5" y="5.5" width="6" height="5" rx="1"/>"##,
        "copy" => r##"<rect x="5" y="5" width="9" height="9" rx="1.5"/><path d="M11 3V2.5A1 1 0 0 0 10 1.5H3A1.5 1.5 0 0 0 1.5 3v7a1 1 0 0 0 1 1H3"/>"##,
        "doc" => r##"<path d="M4 1.5h5l3.5 3.5v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V2.5a1 1 0 0 1 1-1z"/><path d="M9 1.5V5h3.5M5.5 8.5h5M5.5 11h5"/>"##,
        "text" => r##"<path d="M2.5 4h11M2.5 8h11M2.5 12h6"/>"##,
        "alert" => r##"<path d="M8 1.8l6.5 11.5h-13z"/><path d="M8 6.5v3M8 11.5h.01"/>"##,
        "tabs" => r##"<path d="M1.5 13.5V5a1 1 0 0 1 1-1h4l1.5 2h5.5a1 1 0 0 1 1 1v6.5z"/>"##,
        "status" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M1.5 10.5h13M4 12h3"/>"##,
        "blur" => r##"<circle cx="8" cy="8" r="6.5" stroke-dasharray="1.5 2"/><circle cx="8" cy="8" r="3"/>"##,
        "motion" => r##"<path d="M1.5 8h3l2-4.5 3 9 2-4.5h3"/>"##,
        "film" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M4.5 2.5v11M11.5 2.5v11M1.5 6h3M1.5 10h3M11.5 6h3M11.5 10h3"/>"##,
        "monitor" => r##"<rect x="1.5" y="2" width="13" height="9" rx="1.5"/><path d="M5.5 14h5M8 11v3"/>"##,
        "tag" => r##"<path d="M2 8.5V3a1 1 0 0 1 1-1h5.5L14 7.5 8.5 13z"/><circle cx="5" cy="5" r=".8" fill="currentColor"/>"##,
        "term" => r##"<path d="M3 4l3.5 4L3 12M8 12h5"/>"##,
        "folder" => r##"<path d="M1.5 4.5a1 1 0 0 1 1-1h3.5L7.5 5h6a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z"/>"##,
        "hide" => r##"<path d="M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/><path d="M2.5 13.5l11-11"/>"##,
        "font" => r##"<path d="M2.5 13l4-10h1l4 10M4.2 9h5.6"/><path d="M12 7.5v5.5M10.5 9h3" stroke-width="1"/>"##,
        "size" => r##"<path d="M2 12.5L5 4h1l3 8.5M3 9.5h5M10.5 12.5l2-5.5h.5l2 5.5M11 11h3"/>"##,
        "ibeam" => r##"<path d="M5.5 2.5h5M5.5 13.5h5M8 2.5v11"/>"##,
        "spark" => r##"<path d="M8 2l1.3 3.7L13 7l-3.7 1.3L8 12l-1.3-3.7L3 7l3.7-1.3z"/>"##,
        "marker" => r##"<path d="M2.5 13.5h11M4.5 10.5l6-6 2 2-6 6h-2z"/>"##,
        "eye" => r##"<path d="M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>"##,
        _ => "",
    }
}
/// Context-menu icon paths (`MI`).
pub fn mi(k: &str) -> &'static str {
    match k {
        "copy" => p("copy"),
        "paste" => r##"<rect x="3.5" y="3" width="9" height="11.5" rx="1.5"/><path d="M6 3V2.5a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1V3M6 7.5h4M6 10h4"/>"##,
        "all" => r##"<rect x="2" y="2" width="12" height="12" rx="1.5" stroke-dasharray="2 2"/><rect x="5" y="5" width="6" height="6" rx=".5"/>"##,
        "right" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M8 2.5v11"/>"##,
        "down" => r##"<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M1.5 8h13"/>"##,
        "close" => r##"<path d="M4 4l8 8M12 4l-8 8"/>"##,
        "clear" => r##"<path d="M9.5 2.5l4 4-6.5 6.5H3.5V9.5z"/><path d="M7 5l4 4M3.5 13.5h10"/>"##,
        "rerun" => r##"<path d="M13 8a5 5 0 1 1-1.6-3.7"/><path d="M12 1.5v3h-3"/>"##,
        "term" => p("term"),
        "gear" => p("gear"),
        _ => "",
    }
}
/// `I(d,s)`: wraps path data into a stroked 16-unit icon of `s` pixels.
pub fn i(d: &str, s: u32) -> String {
    format!(r#"<svg width="{s}" height="{s}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.15" stroke-linecap="round" stroke-linejoin="round">{d}</svg>"#)
}
pub fn gear() -> String {
    i(p("gear"), 16)
}
pub fn prof_zsh(s: u32) -> String {
    format!(r##"<svg width="{s}" height="{s}" viewBox="0 0 16 16"><rect x="1" y="2" width="14" height="12" rx="3" style="fill:var(--s0)"/><path d="M4.5 6l2 2-2 2" style="stroke:var(--mauve)" stroke-width="1.3" fill="none" stroke-linecap="round" stroke-linejoin="round"/><path d="M8 10h3.5" style="stroke:var(--text)" stroke-width="1.3" stroke-linecap="round"/></svg>"##)
}
pub fn prof_ps(s: u32) -> String {
    format!(r##"<svg width="{s}" height="{s}" viewBox="0 0 16 16"><path d="M3.2 2h11.3a.8.8 0 0 1 .8 1l-2.1 10a1.3 1.3 0 0 1-1.2 1H.7a.8.8 0 0 1-.8-1L2 3a1.3 1.3 0 0 1 1.2-1z" fill="#2671be" transform="translate(.4 0)"/><path d="M4.5 5.5l3.5 2.5-4.5 3M8 11h3" stroke="#fff" stroke-width="1.2" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>"##)
}
pub fn prof_cmd(s: u32) -> String {
    format!(r##"<svg width="{s}" height="{s}" viewBox="0 0 16 16"><rect x="1" y="2" width="14" height="12" rx="2" fill="#1f1f1f" stroke="#6b6b6b" stroke-width=".8"/><path d="M3.5 4.5h9" stroke="#6b6b6b" stroke-width=".8"/><text x="3.5" y="11.2" font-family="Consolas,monospace" font-size="5.2" fill="#e6e6e6">C:\&gt;</text></svg>"##)
}
pub fn profico(k: &str, s: u32) -> String {
    match k {
        "zsh" => prof_zsh(s),
        "ps" => prof_ps(s),
        _ => prof_cmd(s),
    }
}
