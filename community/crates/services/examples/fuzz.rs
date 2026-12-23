//! Thử đầu vào hỏng cho hai chỗ xử lý dữ liệu không tin cậy: bộ giải mã tệp và Markdown (Phase 4 T8).
//! Biến dị ngẫu nhiên có hạt giống cố định; KHÔNG có dẫn đường theo độ phủ như cargo-fuzz.
//!   cargo run --release -p services --example fuzz -- <giây> <hạt giống> <thư mục tệp mẫu>
#![allow(clippy::unwrap_used)]
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};

use services::{markdown, media};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    for _ in 0..=r.below(8) {
        let n = b.len();
        // Một nửa số lần nhắm vào phần đầu, nơi khai báo kích thước và cấu trúc.
        let i = if r.below(2) == 0 {
            r.below(n.min(200))
        } else {
            r.below(n)
        };
        match r.below(6) {
            0 => b[i] ^= 1 << r.below(8),
            1 => b[i] = [0, 0xFF, 0x7F, 0x80][r.below(4)],
            2 => b.truncate(i.max(12)),
            3 => {
                let part = b[i..(i + r.below(64)).min(n)].to_vec();
                b.splice(i..i, part);
            }
            4 => {
                b.drain(i..(i + r.below(32)).min(n));
            }
            _ => {
                for x in &mut b[i..(i + 4).min(n)] {
                    *x = r.next() as u8;
                }
            }
        }
        if b.is_empty() {
            return src.to_vec();
        }
    }
    b
}

/// Mọi thẻ trong HTML phải nằm trong danh sách cho phép và không mang thuộc tính chạy được mã.
fn check_html(html: &str) -> Result<(), String> {
    const OK: [&str; 17] = [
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
    for part in html.split('<').skip(1) {
        let tag = part.split('>').next().unwrap().to_lowercase();
        let name = tag
            .trim_start_matches('/')
            .split([' ', '/'])
            .next()
            .unwrap();
        // Tên thuộc tính = phần ngay trước `="`; giá trị đã được ammonia escape dấu nháy.
        let quoted: Vec<&str> = tag.split('"').collect();
        for kv in quoted.chunks(2).filter(|c| c.len() == 2) {
            let attr = kv[0]
                .trim()
                .trim_end_matches('=')
                .rsplit(' ')
                .next()
                .unwrap();
            let known = [
                "href", "rel", "src", "alt", "width", "height", "loading", "start", "class",
                "title", "target", "download",
            ];
            // Có scheme (RFC 3986) thì phải là scheme cho phép; còn lại là đường dẫn tương đối, vô hại.
            let scheme = kv[1].split_once(':').map(|s| s.0).filter(|s| {
                s.starts_with(|c: char| c.is_ascii_alphabetic())
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
            });
            let link = attr == "href" || attr == "src";
            if !known.contains(&attr)
                || link && scheme.is_some_and(|s| !["http", "https", "mailto"].contains(&s))
            {
                return Err(tag);
            }
        }
        if !OK.contains(&name) {
            return Err(tag);
        }
        if name == "img" && !tag.contains("src=\"/api/attachments/") {
            return Err(tag);
        }
    }
    Ok(())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (secs, seed) = (a[1].parse().unwrap(), a[2].parse::<u64>().unwrap() | 1);
    let mut r = Rng(seed);
    let files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&a[3])
        .unwrap()
        .map(|f| f.unwrap())
        .map(|f| {
            (
                f.file_name().into_string().unwrap(),
                std::fs::read(f.path()).unwrap(),
            )
        })
        .collect();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut n, mut ok, mut bad, mut worst) = (0u64, 0u64, 0u64, (Duration::ZERO, String::new()));
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let (name, src) = &files[r.below(files.len())];
        let b = mutate(&mut r, src);
        let t = Instant::now();
        let out = catch_unwind(AssertUnwindSafe(|| media::process(b.clone(), name)));
        let t = t.elapsed();
        if t > worst.0 {
            worst = (t, name.clone());
        }
        n += 1;
        match out {
            Ok(r) => ok += u64::from(r.is_ok()),
            Err(_) => {
                bad += 1;
                std::fs::write(format!("/tmp/fuzz_media_{seed}_{n}_{name}"), &b).unwrap();
            }
        }
    }
    println!("media: {n} lần, {ok} vẫn đọc được, {bad} panic, chậm nhất {worst:?}");

    const BITS: &[&str] = &[
        "[",
        "]",
        "(",
        ")",
        "![",
        "](",
        "javascript:alert(1)",
        "attachment:",
        "00000000-0000-7000-8000-000000000001",
        "<script>",
        "</p>",
        "<img src=x onerror=alert(1)>",
        "*",
        "**",
        "_",
        "`",
        "```\n",
        "\n",
        "\n\n",
        "> ",
        "- ",
        "1. ",
        "&lt;",
        "&#106;",
        "\\",
        "\"",
        "'",
        "<",
        ">",
        "a",
        " ",
        "ế",
        "\u{202e}",
        "\0",
        "http://x.y",
        "data:text/html,",
        "~~",
        "# ",
        "|",
        "<!--",
        "-->",
        "<![CDATA[",
        "\t",
        "user:",
    ];
    let file = markdown::Attached {
        id: "00000000-0000-7000-8000-000000000001".parse().unwrap(),
        kind: "image".into(),
        name: "\" onload=\"alert(1)".into(),
        size_bytes: 10,
        width: Some(1),
        height: Some(1),
    };
    let (mut n, mut bad, mut worst) = (0u64, 0u64, (Duration::ZERO, String::new()));
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let s: String = (0..=r.below(60))
            .map(|_| BITS[r.below(BITS.len())])
            .collect();
        let t = Instant::now();
        let out = catch_unwind(AssertUnwindSafe(|| {
            let _ = (markdown::file_refs(&s), markdown::hide_file_refs(&s));
            markdown::render_with(&s, std::slice::from_ref(&file))
        }));
        let t = t.elapsed();
        if t > worst.0 {
            worst = (t, s.clone());
        }
        n += 1;
        let err = match out {
            Ok(h) => check_html(&h).err(),
            Err(_) => Some("panic".into()),
        };
        if let Some(e) = err {
            bad += 1;
            if bad < 6 {
                println!("  ✘ {e:?} từ {s:?}");
            }
        }
    }
    println!("markdown: {n} lần, {bad} vi phạm, chậm nhất {:?}", worst.0);

    // Chuỗi lặp: đo ở 16.384 và 65.535 ký tự; dài gấp 4 mà lâu gấp ~16 là tăng theo bình phương.
    for p in [
        "[",
        "![",
        "[a](",
        "*a ",
        "**a",
        "_a*",
        "`",
        "> ",
        "- ",
        "<",
        "&",
        "[a](<b",
        "\\",
        "~~a",
        "<!--",
        "<a ",
        "[]()",
        "* - ",
        "\n> ",
        "1) ",
        "![a](attachment:",
        "a@b.c ",
        "*_",
        "**~~",
        "[![",
    ] {
        let t: Vec<[f64; 3]> = [16384, 65535]
            .iter()
            .map(|len| {
                let s: String = p.repeat(len / p.chars().count());
                let ms = |f: &dyn Fn()| {
                    let t = Instant::now();
                    f();
                    t.elapsed().as_secs_f64() * 1000.0
                };
                [
                    ms(&|| drop(markdown::render(&s))),
                    ms(&|| drop(markdown::file_refs(&s))),
                    ms(&|| drop(markdown::hide_file_refs(&s))),
                ]
            })
            .collect();
        if t[1].iter().any(|x| *x > 40.0) {
            println!(
                "  {p:?}: render/file_refs/hide ms = {:.1?} → {:.1?}",
                t[0], t[1]
            );
        }
    }
}
