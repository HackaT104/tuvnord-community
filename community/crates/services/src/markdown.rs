//! Markdown → HTML an toàn (ADR-009): pulldown-cmark (không HTML thô, không ảnh ngoài) → ammonia allow-list.
//! Lưu cả nguồn Markdown và HTML đã sanitize; HTML chỉ được sinh tại đây.
use std::collections::{HashMap, HashSet};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
use uuid::Uuid;

const ALLOWED_TAGS: &[&str] = &[
    "p",
    "br",
    "strong",
    "em",
    "del",
    "code",
    "pre",
    "blockquote",
    "ul",
    "ol",
    "li",
    "a",
    "h2",
    "h3",
    "h4",
    "hr",
    "img",
];

/// Tệp đính kèm được tham chiếu trong Markdown: `![mô tả](attachment:<uuid>)` (ảnh) hoặc `[tên](attachment:<uuid>)`.
const SCHEME: &str = "attachment:";
pub const FILE_PATH: &str = "/api/attachments/";

fn file_id(dest: &str) -> Option<Uuid> {
    dest.strip_prefix(SCHEME)?.parse().ok()
}

fn options() -> Options {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts
}

/// Id các tệp được tham chiếu, theo thứ tự xuất hiện, không trùng. Cú pháp nằm trong khối mã không tính.
pub fn file_refs(md: &str) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for ev in Parser::new_ext(md, options()) {
        if let Event::Start(Tag::Image { dest_url, .. } | Tag::Link { dest_url, .. }) = ev
            && let Some(id) = file_id(&dest_url)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids
}

/// Đổi tham chiếu tệp thành chữ (dòng trích, kết quả tìm kiếm, hàng đợi duyệt). Kết quả vẫn là văn bản không tin cậy.
pub fn hide_file_refs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("](attachment:") {
        let (head, tail) = rest.split_at(i);
        // Không có `[` mở hoặc chưa có `)` đóng (văn bản bị cắt) ⇒ giữ nguyên phần tên, bỏ phần id.
        let (before, name) = head.rsplit_once('[').unwrap_or((head, ""));
        out.push_str(before.strip_suffix('!').unwrap_or(before));
        out.push_str("[Tệp: ");
        out.push_str(name);
        out.push(']');
        rest = tail.split_once(')').map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out
}

/// Bỏ các thẻ lồng quá sâu (giữ chữ bên trong). Thời gian làm sạch HTML tăng nhanh hơn bình phương theo độ lồng: một bài
/// toàn `* - * - …` dài 65.535 ký tự từng chiếm một nhân CPU hơn 20 giây.
fn shallow<'a>(events: impl Iterator<Item = Event<'a>>) -> impl Iterator<Item = Event<'a>> {
    const MAX_DEPTH: u32 = 20;
    let mut depth = 0u32;
    events.filter(move |ev| match ev {
        // Liên kết và ảnh không tự lồng nhau sâu được; bỏ chúng thì mất tệp đính kèm.
        Event::Start(Tag::Link { .. } | Tag::Image { .. })
        | Event::End(TagEnd::Link | TagEnd::Image) => true,
        Event::Start(_) => {
            depth += 1;
            depth <= MAX_DEPTH
        }
        Event::End(_) => {
            depth -= 1;
            depth < MAX_DEPTH
        }
        _ => true,
    })
}

pub fn render(md: &str) -> String {
    render_with(md, &[])
}

/// `files`: tệp đã được kiểm là thuộc về nội dung này. Tham chiếu tới tệp khác chỉ còn lại phần chữ.
pub fn render_with(md: &str, files: &[Attached]) -> String {
    // Đang ở trong một tham chiếu tệp: (tệp, có nằm trong liên kết khác, chữ mô tả, độ lồng).
    let mut open: Option<(&Attached, bool, String, u32)> = None;
    let mut links = 0u32;
    let mut events = Vec::new();
    for ev in shallow(Parser::new_ext(md, options())) {
        if let Some((_, _, text, depth)) = open.as_mut() {
            match &ev {
                Event::Text(t) | Event::Code(t) => text.push_str(t),
                Event::Start(_) => *depth += 1,
                Event::End(_) if *depth > 0 => *depth -= 1,
                Event::End(_) => {
                    if let Some((f, nested, text, _)) = open.take() {
                        events.push(Event::InlineHtml(f.html(&text, nested).into()));
                    }
                }
                _ => {}
            }
            continue;
        }
        match ev {
            // HTML thô trong Markdown bị biến thành văn bản (được escape khi render).
            Event::Html(t) | Event::InlineHtml(t) => events.push(Event::Text(t)),
            Event::Start(Tag::Image { ref dest_url, .. } | Tag::Link { ref dest_url, .. })
                if dest_url.starts_with(SCHEME) =>
            {
                let f = file_id(dest_url).and_then(|id| files.iter().find(|f| f.id == id));
                if let Some(f) = f {
                    open = Some((f, links > 0, String::new(), 0));
                } else if matches!(ev, Event::Start(Tag::Link { .. })) {
                    links += 1;
                    events.push(ev); // `attachment:` không nằm trong url_schemes ⇒ ammonia bỏ href.
                }
            }
            // Ảnh ngoài: bỏ thẻ, giữ mô tả (tải ảnh từ nơi khác làm lộ IP người đọc).
            Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => {}
            other => {
                match other {
                    Event::Start(Tag::Link { .. }) => links += 1,
                    Event::End(TagEnd::Link) => links = links.saturating_sub(1),
                    _ => {}
                }
                events.push(other);
            }
        }
    }
    let mut raw = String::new();
    html::push_html(&mut raw, events.into_iter());
    sanitize(&raw)
}

/// Thông tin tệp cần để sinh HTML.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Attached {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub size_bytes: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

impl Attached {
    fn html(&self, text: &str, nested: bool) -> String {
        let esc = |s: &str| ammonia::clean_text(s);
        let url = format!("{FILE_PATH}{}", self.id);
        if self.kind != "image" {
            let mb = f64::from(self.size_bytes) / 1_048_576.0;
            let size = if mb >= 1.0 {
                format!("{mb:.1} MB").replace('.', ",")
            } else {
                format!("{} KB", (self.size_bytes / 1024).max(1))
            };
            let label = format!("{} (PDF, {size}, chưa quét virus)", esc(&self.name));
            return if nested {
                label
            } else {
                format!("<a href=\"{url}\">{label}</a>")
            };
        }
        let alt = if text.trim().is_empty() {
            &self.name
        } else {
            text
        };
        // Ghi sẵn kích thước hiển thị (nằm gọn trong 640×420) để trang không nhảy khi ảnh tải xong; bấm vào để xem cỡ đầy đủ.
        let (w, h) = (
            self.width.unwrap_or(1).max(1),
            self.height.unwrap_or(1).max(1),
        );
        let k = (640.0 / f64::from(w)).min(420.0 / f64::from(h)).min(1.0);
        let shown = |v: i32| ((f64::from(v) * k).round() as i32).max(1);
        let img = format!(
            "<img src=\"{url}\" alt=\"{}\" width=\"{}\" height=\"{}\" loading=\"lazy\">",
            esc(alt),
            shown(w),
            shown(h)
        );
        if nested {
            img
        } else {
            format!("<a href=\"{url}\" target=\"_blank\">{img}</a>")
        }
    }
}

fn sanitize(html: &str) -> String {
    let tags: HashSet<&str> = ALLOWED_TAGS.iter().copied().collect();
    ammonia::Builder::default()
        .tags(tags)
        .generic_attributes(HashSet::new())
        .tag_attributes(HashMap::from([
            ("a", HashSet::from(["href", "target"])),
            (
                "img",
                HashSet::from(["src", "alt", "width", "height", "loading"]),
            ),
        ]))
        // Lớp thứ hai: ảnh chỉ được trỏ tới tệp của chính hệ thống.
        .attribute_filter(|el, attr, v| match (el, attr) {
            ("img", "src") => v
                .strip_prefix(FILE_PATH)
                .is_some_and(|id| id.parse::<Uuid>().is_ok())
                .then(|| v.into()),
            ("a", "target") => (v == "_blank").then(|| v.into()),
            _ => Some(v.into()),
        })
        .url_schemes(HashSet::from(["http", "https", "mailto"]))
        .link_rel(Some("noopener noreferrer nofollow"))
        .clean(html)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAYLOADS: &[&str] = &[
        "<script>alert(1)</script>",
        "<img src=x onerror=alert(1)>",
        "![x](javascript:alert(1))",
        "[click](javascript:alert(1))",
        "[click](JaVaScRiPt:alert(1))",
        "[click](&#106;avascript:alert(1))",
        "[click](data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==)",
        "[click](vbscript:msgbox(1))",
        "<javascript:alert(1)>",
        "<svg onload=alert(1)>",
        "<iframe src=\"https://evil.test\"></iframe>",
        "<a href=\"javascript:alert(1)\" onclick=\"alert(1)\">x</a>",
        "<details open ontoggle=alert(1)>x</details>",
        "<math><mi xlink:href=\"javascript:alert(1)\">x</mi></math>",
        "<form action=\"https://evil.test\"><input name=x></form>",
        "<base href=\"https://evil.test/\">",
        "<meta http-equiv=\"refresh\" content=\"0;url=https://evil.test\">",
        "<style>body{background:url(https://evil.test)}</style>",
        "<p style=\"background:url(javascript:alert(1))\">x</p>",
        "<object data=\"https://evil.test\"></object>",
        "<embed src=\"https://evil.test\">",
        "<link rel=stylesheet href=\"https://evil.test/x.css\">",
        "<<script>alert(1)//<</script>",
        "<scr<script>ipt>alert(1)</scr</script>ipt>",
        "`<script>alert(1)</script>`",
        "<div onmouseover=\"alert(1)\">hover</div>",
        // RUSTSEC-2026-0716: thẻ `set` trong SVG/MathML.
        "<svg><a><set attributeName=\"href\" to=\"javascript:alert(1)\"/><text>x</text></a></svg>",
        "<math><set attributeName=\"href\" to=\"javascript:alert(1)\"></set></math>",
    ];

    /// Tách các thẻ thật trong đầu ra: (tên thẻ, phần thuộc tính).
    fn tags(out: &str) -> Vec<(String, String)> {
        out.split('<')
            .skip(1)
            .filter_map(|part| part.split_once('>').map(|(inside, _)| inside))
            .map(|inside| {
                let inside = inside.trim_start_matches('/');
                let (name, attrs) = inside
                    .split_once(char::is_whitespace)
                    .unwrap_or((inside, ""));
                (name.trim_end_matches('/').to_string(), attrs.to_string())
            })
            .collect()
    }

    #[test]
    fn only_allowlisted_tags_and_only_safe_href_survive() {
        for p in PAYLOADS {
            let out = render(p);
            for (name, attrs) in tags(&out) {
                assert!(
                    ALLOWED_TAGS.contains(&name.as_str()),
                    "payload {p:?} → {out:?}: thẻ lạ {name:?}"
                );
                if name != "a" {
                    assert!(
                        attrs.is_empty(),
                        "payload {p:?} → {out:?}: thuộc tính trên <{name}>: {attrs:?}"
                    );
                }
            }
            // Mọi thuộc tính trên <a> chỉ gồm href và rel.
            for (name, attrs) in tags(&out) {
                if name == "a" {
                    for attr in attrs
                        .split("\" ")
                        .map(|x| x.trim())
                        .filter(|x| !x.is_empty())
                    {
                        assert!(
                            attr.starts_with("href=") || attr.starts_with("rel="),
                            "payload {p:?} → {out:?}: thuộc tính {attr:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn links_are_hardened() {
        let out = render("[ví dụ](https://example.com/a?b=1&c=2)");
        assert!(
            out.contains("href=\"https://example.com/a?b=1&amp;c=2\""),
            "{out}"
        );
        assert!(
            out.contains("rel=\"noopener noreferrer nofollow\""),
            "{out}"
        );
        assert!(render("[m](mailto:a@example.com)").contains("mailto:a@example.com"));
        assert!(!render("[x](javascript:alert(1))").contains("href"));
    }

    #[test]
    fn legit_content_preserved() {
        let out = render(
            "# Tiêu đề\n\n**Kiểm toán** nội bộ, đánh giá _chất lượng_.\n\n- một\n- hai\n\n```\nlet x = \"<script>\";\n```\n",
        );
        assert!(out.contains("<strong>Kiểm toán</strong>"), "{out}");
        assert!(out.contains("<em>chất lượng</em>"), "{out}");
        assert!(out.contains("<li>một</li>"), "{out}");
        assert!(
            out.contains("&lt;script&gt;"),
            "mã hiển thị dạng văn bản: {out}"
        );
        assert!(!out.contains("<script"), "{out}");
        assert!(out.contains("<h2>") || out.contains("Tiêu đề"), "{out}");
    }

    fn file(kind: &str, name: &str) -> Attached {
        Attached {
            id: Uuid::from_u128(7),
            kind: kind.into(),
            name: name.into(),
            size_bytes: 1_572_864,
            width: Some(40),
            height: Some(30),
        }
    }
    const ID: &str = "00000000-0000-0000-0000-000000000007";

    #[test]
    fn attachments_render_only_when_verified() {
        let img = file("image", "so-do.png");
        let out = render_with(
            &format!("Xem ![Sơ đồ \"A\"](attachment:{ID}) nhé"),
            std::slice::from_ref(&img),
        );
        assert!(
            out.contains(&format!(
                "<a href=\"/api/attachments/{ID}\" target=\"_blank\""
            )),
            "{out}"
        );
        assert!(
            out.contains(&format!("src=\"/api/attachments/{ID}\"")) && out.contains("width=\"40\""),
            "{out}"
        );
        assert!(out.contains("Sơ đồ &quot;A&quot;"), "{out}");
        // Không có mô tả ⇒ dùng tên tệp.
        assert!(
            render_with(&format!("![](attachment:{ID})"), std::slice::from_ref(&img))
                .contains("alt=\"so-do.png\"")
        );
        // Ảnh nằm trong liên kết của người viết: không lồng hai thẻ a.
        let out = render_with(
            &format!("[![x](attachment:{ID})](https://a.example)"),
            &[img],
        );
        assert_eq!(out.matches("<a ").count(), 1, "{out}");
        assert!(out.contains("<img"), "{out}");
        // Chưa kiểm ⇒ chỉ còn chữ, không có liên kết hay ảnh.
        for md in [
            format!("![x](attachment:{ID})"),
            format!("[x](attachment:{ID})"),
        ] {
            let out = render(&md);
            assert!(
                !out.contains(ID) && !out.contains("<img") && out.contains('x'),
                "{out}"
            );
        }
    }

    #[test]
    fn pdf_link_shows_the_stored_name_not_the_typed_one() {
        let out = render_with(
            &format!("[phan-mem.exe](attachment:{ID})"),
            &[file("pdf", "a<b>&.pdf")],
        );
        assert!(!out.contains("phan-mem") && !out.contains("<b>"), "{out}");
        assert!(out.contains("(PDF, 1,5 MB, chưa quét virus)"), "{out}");
    }

    #[test]
    fn alt_text_and_name_cannot_break_out() {
        let evil = "x\" onerror=\"alert(1)";
        for f in [file("image", evil), file("pdf", evil)] {
            for md in [
                format!("![](attachment:{ID})"),
                format!("![a\" onload=\"b\"><script>](attachment:{ID})"),
            ] {
                let out = render_with(&md, std::slice::from_ref(&f));
                for (name, attrs) in tags(&out) {
                    assert!(["p", "a", "img"].contains(&name.as_str()), "{out}");
                    assert!(
                        !attrs.contains(" onerror=\"") && !attrs.contains(" onload=\""),
                        "{out}"
                    );
                }
            }
        }
    }

    #[test]
    fn file_refs_ignore_code_and_duplicates() {
        let md = format!(
            "![a](attachment:{ID}) [b](attachment:{ID})\n\n`![c](attachment:{})` ![d](attachment:khong-phai-id)",
            Uuid::from_u128(8)
        );
        assert_eq!(file_refs(&md), vec![Uuid::from_u128(7)]);
    }

    #[test]
    fn plain_text_hides_ids() {
        let t = hide_file_refs(&format!(
            "a ![Sơ đồ](attachment:{ID}) b [x.pdf](attachment:{ID})\nc"
        ));
        assert_eq!(t, "a [Tệp: Sơ đồ] b [Tệp: x.pdf]\nc");
        assert_eq!(hide_file_refs("cắt ![a](attachment:0000"), "cắt [Tệp: a]");
        assert_eq!(hide_file_refs("không có gì"), "không có gì");
    }

    #[test]
    fn raw_html_becomes_text_and_images_drop() {
        let out = render("xin <b>chào</b> ![ảnh](https://evil.test/x.png)");
        assert!(!out.contains("<b>"), "{out}");
        assert!(!out.contains("<img"), "{out}");
        assert!(out.contains("chào"));
    }

    /// Mọi chuỗi lồng nhau ở độ dài tối đa phải xong nhanh (bản debug, máy đang bận vẫn dư nhiều).
    #[test]
    fn deep_nesting_is_flattened_and_stays_fast() {
        let n = 65_535;
        let mut cases: Vec<String> = [
            "* - ", "> ", "1) ", "- > ", "*_", "**~~", "[", "![", "[![", "- # ",
        ]
        .iter()
        .map(|p| p.repeat(n / p.len()))
        .collect();
        cases.push(format!("{}chữ{}", "*_".repeat(10_000), "_*".repeat(10_000)));
        cases.push(format!(
            "{}x{}",
            "[![".repeat(8_000),
            "](a)](b)".repeat(5_000)
        ));
        for md in cases {
            let t = std::time::Instant::now();
            let html = render(&md);
            assert!(
                t.elapsed().as_secs() < 3,
                "{:?} mất {:?}",
                &md[..8],
                t.elapsed()
            );
            assert!(
                html.matches("<blockquote>").count() <= 20 && html.matches("<li>").count() <= 20
            );
        }
        let deep = format!("{}trong cùng", "> ".repeat(500));
        assert!(render(&deep).contains("trong cùng"), "không mất chữ");
        let html = render("- a\n  - b\n    - c\n\n> d\n> > e");
        assert_eq!(
            html.matches("<ul>").count(),
            3,
            "lồng bình thường giữ nguyên: {html}"
        );
        assert_eq!(html.matches("<blockquote>").count(), 2);
    }
}
