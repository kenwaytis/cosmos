use super::*;
use std::io::Write;
fn sample(k: &str, b: impl AsRef<[u8]>, q: Query) -> Result<Value> {
    let mut f = tempfile::tempfile()?;
    f.write_all(b.as_ref())?;
    let v = run(&mut f, k, &q)?;
    assert!(serde_json::to_vec(&v)?.len() <= 48000);
    Ok(v)
}
fn pkg(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (name, text) in parts {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(text.as_bytes()).unwrap()
    }
    z.finish().unwrap().into_inner()
}
fn find(s: &str) -> Query {
    Query {
        query: Some(s.into()),
        ..Default::default()
    }
}
fn select(name: &str) -> Query {
    Query {
        member: Some(name.into()),
        ..Default::default()
    }
}
fn first(k: &str, b: impl AsRef<[u8]>, q: Query) -> Value {
    let v = sample(k, b, q).unwrap();
    assert!(v["items"][0].is_object(), "{k} {v}");
    v["items"][0].clone()
}
#[test]
fn word_table_and_continuation() {
    let b = pkg(&[(
        "word/document.xml",
        "<w:document xmlns:w='urn:w'><w:body><w:p><w:r><w:t>first</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>中文&amp;</w:t><w:t>two</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>",
    )]);
    let a = sample(
        "docx",
        &b,
        Query {
            limit: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(a["next"], 1);
    assert!(!a.to_string().contains("中文"));
    let r = first(
        "docx",
        b,
        Query {
            offset: 1,
            ..find("中文&two")
        },
    );
    assert_eq!(r["column"], 1);
    assert_eq!(r["table"], 1)
}
#[test]
fn sheets_sparse_shared_strings_and_ranges() {
    let b = pkg(&[
        (
            "xl/workbook.xml",
            "<workbook><sheets><sheet name='数据' r:id='rId7'/></sheets></workbook>",
        ),
        (
            "xl/_rels/workbook.xml.rels",
            "<Relationships><Relationship Id='rId7' Target='/xl/worksheets/custom.xml'/></Relationships>",
        ),
        (
            "xl/sharedStrings.xml",
            "<sst><si><r><t>你好</t></r><r><t>世界</t></r></si></sst>",
        ),
        (
            "xl/worksheets/custom.xml",
            "<worksheet><sheetData><row r='8'><c r='B8' t='inlineStr'><is><t>left</t></is></c></row><row r='1048576'><c t='s' r='XFD1048576'><v>0</v></c></row></sheetData></worksheet>",
        ),
    ]);
    let q = Query {
        sheet: Some("数据".into()),
        unit: Some("C1:XFD1048576".into()),
        ..Default::default()
    };
    let r = first("xlsx", &b, q);
    assert_eq!(r["cell"], "XFD1048576");
    assert_eq!(r["text"], "你好世界");
    assert!(
        sample(
            "xlsx",
            b,
            Query {
                unit: Some("A0".into()),
                ..Default::default()
            }
        )
        .is_err()
    )
}
#[test]
fn slides_in_presentation_order() {
    let b = pkg(&[
        (
            "ppt/presentation.xml",
            "<p:presentation><p:sldIdLst><p:sldId id='900' r:id='first'/><p:sldId id='901' r:id='second'/></p:sldIdLst></p:presentation>",
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            "<Relationships><Relationship Id='first' Target='slides/slide10.xml'/><Relationship Id='second' Target='slides/slide1.xml'/></Relationships>",
        ),
        (
            "ppt/slides/slide10.xml",
            "<p:sld><a:p><a:t>one</a:t></a:p></p:sld>",
        ),
        (
            "ppt/slides/slide1.xml",
            "<p:sld><a:p><a:t>two</a:t></a:p></p:sld>",
        ),
    ]);
    assert_eq!(
        first(
            "pptx",
            b,
            Query {
                slide: Some(2),
                ..find("two")
            }
        )["slide"],
        2
    )
}
#[test]
fn odf_variants() {
    for (k, tag, body) in [
        ("odt", "text", "<text:p>正文</text:p>"),
        (
            "ods",
            "spreadsheet",
            "<table:table table:name='表'><table:table-row><table:table-cell table:number-columns-repeated='2'/><table:table-cell><text:p>正文</text:p></table:table-cell></table:table-row></table:table>",
        ),
        (
            "odp",
            "presentation",
            "<draw:page><text:p>正文</text:p></draw:page>",
        ),
    ] {
        let b = pkg(&[(
            "content.xml",
            &format!(
                "<office:document-content><office:body><office:{tag}>{body}</office:{tag}></office:body></office:document-content>"
            ),
        )]);
        let r = first(k, b, find("正文"));
        if k == "ods" {
            assert_eq!(r["cell"], "C1")
        } else {
            assert_eq!(r["text"], "正文")
        }
    }
}
#[test]
fn epub_spine() {
    let b = pkg(&[
        (
            "META-INF/container.xml",
            "<container><rootfiles><rootfile full-path='O/book.opf'/></rootfiles></container>",
        ),
        (
            "O/book.opf",
            "<package><manifest><item id='x' href='intro.xhtml'/></manifest><spine><itemref idref='x'/></spine></package>",
        ),
        ("O/intro.xhtml", "<html><body><p>第一章</p></body></html>"),
    ]);
    assert_eq!(first("epub", b, find("第一章"))["chapter"], 1)
}
#[test]
fn markup_and_mail() {
    let h = "<html><script>secret</script><style>secret</style><p>中&amp;文</p></html>";
    assert_eq!(first("html", h, Default::default())["text"], "中&文");
    assert_eq!(
        first(
            "svg",
            "<svg><script>secret</script><text>矢<tspan>量</tspan></text></svg>",
            Default::default()
        )["text"],
        "矢量"
    );
    assert_eq!(
        first(
            "rtf",
            r"{\rtf1\ansi{\fonttbl hidden}\uc1\u20013?\u25991?\par next}",
            find("中文")
        )["text"],
        "中文"
    );
    let m = "From: a@example.invalid\r\nSubject: test\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n5Lit5paH\r\n";
    assert_eq!(first("eml", m, find("中文"))["text"], "中文")
}
#[test]
fn malformed_and_hostile() {
    for k in [
        "pdf", "doc", "xls", "ppt", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "zip",
        "7z", "tar", "tgz", "html", "svg", "rtf", "png", "eml",
    ] {
        assert!(
            sample(k, b"not a document", Default::default()).is_err(),
            "{k}"
        )
    }
    for s in [
        "<!DOCTYPE svg [<!ENTITY xx SYSTEM 'file:///denied'>]><svg><text>&xx;</text></svg>".into(),
        format!("<svg>{}{}</svg>", "<g>".repeat(100), "</g>".repeat(100)),
        "<svg><text>unfinished".into(),
    ] {
        assert!(sample("svg", s, Default::default()).is_err())
    }
    for name in ["../x", "/root", "C:/x", "a\\..\\x"] {
        assert!(sample("zip", pkg(&[(name, "bad")]), Default::default()).is_err())
    }
    assert!(sample("zip", pkg(&[("bomb", &"A".repeat(M))]), select("bomb")).is_err());
    let mut sparse = tempfile::tempfile().unwrap();
    sparse.set_len(1 << 33).unwrap();
    assert!(run(&mut sparse, "pdf", &Query::default()).is_err());
    assert_eq!(sparse.stream_position().unwrap(), 16 * M as u64 + 1);
}
#[test]
fn long_node_literal_at_boundary_and_response_cap() {
    let b = format!(
        "<svg><text>{}中文{}</text></svg>",
        "a".repeat(4093),
        "\t".repeat(80000)
    );
    let r = first("svg", &b, find("中文"));
    assert!(r["text"].as_str().unwrap().ends_with("中文"));
    let r = sample("svg", b, Default::default()).unwrap();
    assert!(r["next"].as_u64().is_some())
}
fn crc(bytes: &[u8]) -> [u8; 4] {
    let mut c = flate2::Crc::new();
    c.update(bytes);
    c.sum().to_le_bytes()
}
fn seven_copy() -> Vec<u8> {
    let data = b"hello";
    // Plain 7z, one Copy coder, one stream and UTF-16LE file name.
    let header = [
        1u8, 4, 6, 0, 1, 9, 5, 0, 7, 11, 1, 0, 1, 1, 0, 12, 5, 0, 8, 0, 0, 5, 1, 17, 5, 0, b'x', 0,
        0, 0, 0, 0,
    ];
    let start = [
        &(data.len() as u64).to_le_bytes()[..],
        &(header.len() as u64).to_le_bytes(),
        &crc(&header),
    ]
    .concat();
    [
        &b"7z\xbc\xaf\x27\x1c\x00\x04"[..],
        &crc(&start),
        &start,
        data,
        &header,
    ]
    .concat()
}
#[test]
fn archives_list_and_member() {
    let mut tar = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_ustar();
    h.set_size(5);
    h.set_mode(0o600);
    tar.append_data(&mut h, "x", &b"hello"[..]).unwrap();
    let tar = tar.into_inner().unwrap();
    let mut gz = flate2::write::GzEncoder::new(vec![], Default::default());
    gz.write_all(&tar).unwrap();
    for (k, b) in [
        ("zip", pkg(&[("x", "hello")])),
        ("tgz", gz.finish().unwrap()),
        ("tar", tar),
        ("7z", seven_copy()),
    ] {
        assert_eq!(first(k, &b, find("x"))["member"], "x");
        assert_eq!(first(k, &b, select("x"))["text"], "hello");
        assert!(sample(k, b, select("missing")).is_err())
    }
}
#[test]
fn image_samples() {
    for k in ["png", "jpg", "webp", "gif", "bmp", "tiff"] {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            3,
            2,
            image::Rgb([23, 42, 7]),
        ));
        let mut data = Cursor::new(vec![]);
        img.write_to(&mut data, image::ImageFormat::from_extension(k).unwrap())
            .unwrap();
        assert_eq!(first(k, data.get_ref(), Default::default())["width"], 3);
        let r = first(
            k,
            data.get_ref(),
            Query {
                unit: Some("pixels".into()),
                ..Default::default()
            },
        );
        assert!(r["text"].as_str().unwrap().starts_with('#'));
        assert!(!r.to_string().contains("base64"))
    }
}
#[test]
fn pdf_pages_and_cmap() {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let cmap=doc.add_object(Stream::new(dictionary!{},b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n2 beginbfchar\n<41> <4E2D>\n<42> <6587>\nendbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n".to_vec()));
    let font = doc.add_object(
        dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Courier","ToUnicode"=>cmap},
    );
    let mut kids = Vec::<Object>::new();
    for text in ["A", "AB"] {
        let stream = doc.add_object(Stream::new(
            dictionary! {},
            format!("BT /F1 12 Tf ({text}) Tj ET").into_bytes(),
        ));
        kids.push(doc.add_object(dictionary!{"Type"=>"Page","Parent"=>root,"Contents"=>stream,"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}}}).into())
    }
    doc.objects.insert(
        root,
        dictionary! {"Type"=>"Pages","Kids"=>kids,"Count"=>2}.into(),
    );
    let cat = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>root});
    doc.trailer.set("Root", cat);
    let mut b = vec![];
    doc.save_to(&mut b).unwrap();
    let r = first(
        "pdf",
        &b,
        Query {
            page: Some(2),
            ..Default::default()
        },
    );
    assert_eq!(r["text"], "中文");
    assert_eq!(first("pdf", &b, find("中文"))["page"], 2);
    assert!(
        sample(
            "pdf",
            b,
            Query {
                page: Some(3),
                ..Default::default()
            }
        )
        .is_err()
    )
}
fn cfb_bytes(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut c = cfb::CompoundFile::create(Cursor::new(vec![])).unwrap();
    for (name, data) in parts {
        c.create_stream(name).unwrap().write_all(data).unwrap()
    }
    c.into_inner().into_inner()
}
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
#[test]
fn doc_piece_map() {
    let mut fib = vec![0u8; 512];
    fib[..4].copy_from_slice(&[0xec, 0xa5, 0xc1, 0]);
    fib[76] = 2;
    fib[422] = 21;
    fib.extend(utf16("中文"));
    let mut table = vec![0u8; 21];
    table[0] = 2;
    table[1] = 16;
    table[9] = 2;
    table[16] = 2;
    let b = cfb_bytes(&[("WordDocument", &fib), ("0Table", &table)]);
    assert_eq!(first("doc", &b, find("中文"))["paragraph"], 1);
    assert!(sample("ppt", &b, Default::default()).is_err());
    fib[11] = 1;
    assert!(
        sample(
            "doc",
            cfb_bytes(&[("WordDocument", &fib), ("0Table", &table)]),
            Default::default()
        )
        .is_err()
    )
}
#[test]
fn ppt_slide_records() {
    fn rec(ty: u16, flags: u16, b: &[u8]) -> Vec<u8> {
        [
            &flags.to_le_bytes()[..],
            &ty.to_le_bytes(),
            &(b.len() as u32).to_le_bytes(),
            b,
        ]
        .concat()
    }
    let mut data = rec(1006, 15, &rec(4008, 0, b"first"));
    data.extend(rec(1006, 15, &rec(4000, 0, &utf16("中文"))));
    let b = cfb_bytes(&[("PowerPoint Document", &data)]);
    assert_eq!(
        first(
            "ppt",
            b,
            Query {
                slide: Some(2),
                ..find("中文")
            }
        )["slide"],
        2
    )
}
#[test]
fn xls_sparse_continued_string() {
    fn rec(ty: u16, b: &[u8]) -> Vec<u8> {
        [&ty.to_le_bytes()[..], &(b.len() as u16).to_le_bytes(), b].concat()
    }
    let mut data = rec(0x809, &[0, 6, 5, 0]);
    let off = data.len() + 4;
    data.extend(rec(0x85, &[0, 0, 0, 0, 0, 0, 1, 0, b'S']));
    data.extend(rec(0xfc, &[1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 1, 0x2d, 0x4e]));
    data.extend(rec(0x3c, &[1, 0x87, 0x65]));
    data.extend(rec(10, &[]));
    let pos = data.len() as u32;
    data[off..off + 4].copy_from_slice(&pos.to_le_bytes());
    data.extend(rec(0x809, &[0, 6, 16, 0]));
    data.extend(rec(0xfd, &[255, 255, 255, 0, 0, 0, 0, 0, 0, 0]));
    data.extend(rec(10, &[]));
    let b = cfb_bytes(&[("Workbook", &data)]);
    assert_eq!(
        first(
            "xls",
            b,
            Query {
                sheet: Some("S".into()),
                ..find("中文")
            }
        )["cell"],
        "IV65536"
    )
}
#[test]
fn ppt_current_user_excludes_stale_slide() {
    fn rec(t: u16, f: u16, b: &[u8]) -> Vec<u8> {
        [
            &f.to_le_bytes()[..],
            &t.to_le_bytes(),
            &(b.len() as u32).to_le_bytes(),
            b,
        ]
        .concat()
    }
    let mut data = rec(1006, 15, &rec(4008, 0, b"STALE"));
    let page = data.len() as u32;
    data.extend(rec(1006, 15, &rec(4000, 0, &utf16("当前"))));
    let doc = data.len() as u32;
    data.extend(rec(
        1000,
        15,
        &rec(4080, 15, &rec(1011, 0, &2u32.to_le_bytes())),
    ));
    let dir = data.len() as u32;
    data.extend(rec(
        6002,
        0,
        &[0x200001u32, doc, page]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
    ));
    let edit = data.len() as u32;
    data.extend(rec(
        4085,
        0,
        &[0u32, 0, 0, dir, 1, 3, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
    ));
    let user = rec(
        4086,
        0,
        &[20u32, 0xe391c05f, edit, 0, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    let b = cfb_bytes(&[("PowerPoint Document", &data), ("Current User", &user)]);
    let v = sample("ppt", b, Query::default()).unwrap();
    assert_eq!(v["items"][0]["text"], "当前");
    assert!(!v.to_string().contains("STALE"))
}
#[test]
fn lzma2_dictionary_budget() {
    let make = |prop: u8, oversized: bool| {
        let data = b"\x01\x00\x04hello\x00";
        let mut header = vec![
            1u8, 4, 6, 0, 1, 9, 9, 0, 7, 11, 1, 0, 1, 33, 33, 1, prop, 12, 5, 0, 8, 0, 0, 5, 1, 17,
            5, 0, b'x', 0, 0, 0, 0, 0,
        ];
        if oversized {
            header.splice(18..19, [0xf0, 0, 0, 0x10, 0]);
        }
        let start = [
            &(data.len() as u64).to_le_bytes()[..],
            &(header.len() as u64).to_le_bytes(),
            &crc(&header),
        ]
        .concat();
        [
            &b"7z\xbc\xaf\x27\x1c\x00\x04"[..],
            &crc(&start),
            &start,
            data,
            &header,
        ]
        .concat()
    };
    assert_eq!(first("7z", make(0, false), select("x"))["text"], "hello");
    // The decoder clamps even property 40 to the actual output size.
    assert_eq!(first("7z", make(40, false), select("x"))["text"], "hello");
    assert!(sample("7z", make(41, false), select("x")).is_err());
    let e = sample("7z", make(40, true), select("x")).unwrap_err();
    assert!(e.to_string().contains("expansion"), "{e}");
}
#[test]
fn tar_link_and_zip_symlink() {
    let mut b = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_ustar();
    h.set_size(0);
    h.set_entry_type(tar::EntryType::Symlink);
    h.set_mode(0o777);
    b.append_link(&mut h, "x", "../outside").unwrap();
    assert!(sample("tar", b.into_inner().unwrap(), select("x")).is_err());
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    z.add_symlink("x", "../out", zip::write::SimpleFileOptions::default())
        .unwrap();
    assert!(sample("zip", z.finish().unwrap().into_inner(), select("x")).is_err());
}
#[test]
fn limits_and_empty_search_continuation() {
    let mut f = tempfile::tempfile().unwrap();
    f.set_len(1 << 32).unwrap();
    let mut source = Source::new(&mut f, Instant::now());
    source.remaining = 10;
    let mut b = [0; 20];
    assert_eq!(source.read(&mut b).unwrap(), 10);
    assert!(source.rewind().is_err());
    let mut source = Source::new(&mut f, Instant::now() - std::time::Duration::from_secs(11));
    assert!(source.read(&mut b).is_err());
    let xml = format!(
        "<svg>{}<text>found</text></svg>",
        "<text>x</text>".repeat(50001)
    );
    let page = sample("svg", &xml, find("found")).unwrap();
    assert_eq!(page["next"], 50000);
    assert_eq!(page["items"], json!([]));
    assert_eq!(
        first(
            "svg",
            xml,
            Query {
                offset: 50000,
                ..find("found")
            }
        )["offset"],
        50001
    )
}
// Exercise the actual core dispatch as well as the handle-only decoders.
#[test]
fn text_kinds_and_package_through_core() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in [
        "txt", "md", "csv", "tsv", "rs", "log", "json", "xml", "yaml", "toml", "docx",
    ] {
        let p = dir.path().join(format!("sample.{ext}"));
        let marker = "查找值";
        if ext == "docx" {
            std::fs::write(
                &p,
                pkg(&[(
                    "word/document.xml",
                    "<document><p><t>查找值</t></p></document>",
                )]),
            )?
        } else {
            std::fs::write(&p, "first\n查找值\nnext\n")?
        }
        let attachment = super::super::select(&p)?;
        let r = super::super::read(attachment, find(marker))?;
        let v: Value = serde_json::from_str(&r)?;
        assert_eq!(
            v["items"][0]["text"].as_str().unwrap().trim(),
            marker,
            "{ext}"
        );
        assert_eq!(v["items"].as_array().unwrap().len(), 1)
    }
    Ok(())
}
#[test]
fn workbook_directory_and_formula_without_cache() {
    let b = pkg(&[
        (
            "xl/workbook.xml",
            "<workbook><sheets><sheet name='A'/><sheet name='B'/></sheets></workbook>",
        ),
        (
            "xl/worksheets/sheet2.xml",
            "<worksheet><sheetData><row r='1'><c r='C1'><f>SUM(A1:B1)</f></c></row></sheetData></worksheet>",
        ),
    ]);
    let dir = sample(
        "xlsx",
        &b,
        Query {
            unit: Some("sheets".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(dir["items"][1]["sheet"], "B");
    let q = Query {
        sheet: Some("B".into()),
        unit: Some("C1".into()),
        ..Default::default()
    };
    assert_eq!(first("xlsx", b, q)["text"], "=SUM(A1:B1)");
}
#[test]
fn multipart_excludes_attachment() {
    let b = "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=XYZ\r\n\r\n--XYZ\r\nContent-Type: text/plain\r\n\r\npublic\r\n--XYZ\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=hidden.txt\r\n\r\nprivate\r\n--XYZ--\r\n";
    let r = sample("eml", b, Default::default()).unwrap().to_string();
    assert!(r.contains("public") && !r.contains("private"));
}
#[test]
fn pax_path_and_gzip_crc() -> Result<()> {
    let make = |name: &str| -> Result<Vec<u8>> {
        let mut b = tar::Builder::new(Vec::new());
        b.append_pax_extensions([("path", name.as_bytes())])?;
        let mut h = tar::Header::new_ustar();
        h.set_mode(0o600);
        h.set_size(1);
        b.append_data(&mut h, "placeholder", &b"X"[..])?;
        Ok(b.into_inner()?)
    };
    assert!(sample("tar", make("../bad")?, Default::default()).is_err());
    let data = make("a.txt")?;
    assert_eq!(first("tar", &data, select("a.txt"))["text"], "X");
    let mut gz = flate2::write::GzEncoder::new(vec![], Default::default());
    gz.write_all(&data)?;
    let mut bytes = gz.finish()?;
    let i = bytes.len() - 8;
    bytes[i] ^= 1;
    assert!(sample("gz", bytes, select("a.txt")).is_err());
    Ok(())
}
#[test]
fn tar_cancel_stops_before_second_member() -> Result<()> {
    use crate::attachments::{ACTIVE_READ, ReadControl};
    use tokio_util::sync::CancellationToken;
    struct Trigger(Cursor<Vec<u8>>, CancellationToken);
    impl Read for Trigger {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(b)?;
            if self.0.position() > 512 {
                self.1.cancel()
            }
            Ok(n)
        }
    }
    let mut ar = tar::Builder::new(vec![]);
    for name in ["first", "second"] {
        let mut h = tar::Header::new_ustar();
        h.set_mode(0o600);
        h.set_size(1);
        ar.append_data(&mut h, name, &b"x"[..])?
    }
    let cancel = CancellationToken::new();
    let mut input = Trigger(Cursor::new(ar.into_inner()?), cancel.clone());
    let q = select("first");
    let mut o = Out {
        q: &q,
        start: Instant::now(),
        pos: 0,
        work: 0,
        bytes: 0,
        items: vec![],
    };
    let result = ACTIVE_READ.sync_scope(
        ReadControl {
            cancel,
            deadline: Instant::now() + std::time::Duration::from_secs(5),
        },
        || archive::tar_stream(&mut input, TOTAL as u64, &mut o),
    );
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    assert_eq!(input.0.position(), 513);
    assert!(o.items.is_empty());
    Ok(())
}
#[test]
fn encoded_windows_text() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path().join("demo.txt");
    for (label, bom, enc) in [
        ("line", &b"\xef\xbb\xbf"[..], encoding_rs::UTF_8),
        ("line", b"\xff\xfe", encoding_rs::UTF_16LE),
        ("line", b"\xfe\xff", encoding_rs::UTF_16BE),
        ("gbk", b"", encoding_rs::GBK),
        ("gb18030", b"", encoding_rs::GB18030),
    ] {
        let s = if enc == encoding_rs::GBK {
            "中文\n找到"
        } else {
            "中文🌍\n找到"
        };
        let mut data = bom.to_vec();
        if enc == encoding_rs::UTF_16LE {
            data.extend(utf16(s))
        } else if enc == encoding_rs::UTF_16BE {
            data.extend(s.encode_utf16().flat_map(u16::to_be_bytes))
        } else {
            data.extend_from_slice(&enc.encode(s).0)
        }
        std::fs::write(&p, &data)?;
        let a = super::super::select(&p)?;
        let mut f = File::open(&p)?;
        let mut q = Query {
            unit: Some(label.into()),
            limit: 1,
            ..Default::default()
        };
        let v = encoded_text(&mut f, &a, &q)?.unwrap();
        assert_eq!(
            v["items"][0]["text"],
            s.split_inclusive('\n').next().unwrap()
        );
        q.offset = v["next"].as_u64().unwrap();
        q.query = Some("找到".into());
        assert_eq!(
            encoded_text(&mut f, &a, &q)?.unwrap()["items"][0]["text"],
            "找到"
        );
        drop(f);
        data.pop();
        std::fs::write(&p, data)?;
        let a = super::super::select(&p)?;
        assert!(encoded_text(&mut File::open(&p)?, &a, &q).is_err());
    }
    Ok(())
}
#[test]
fn zip64_large_offset_and_hostile_count() -> Result<()> {
    use std::io::SeekFrom;
    let data = pkg(&[("x", "ok")]);
    let mut e = data[data.len() - 22..].to_vec();
    let off = u32::from_le_bytes(e[16..20].try_into()?) as usize;
    let cd = &data[off..data.len() - 22];
    let large = 1u64 << 32;
    let mut f = tempfile::tempfile()?;
    f.write_all(&data[..off])?;
    f.seek(SeekFrom::Start(large))?;
    f.write_all(cd)?;
    let end = f.stream_position()?;
    let mut z = [0u8; 56];
    z[..4].copy_from_slice(b"PK\x06\x06");
    z[4] = 44;
    z[12] = 45;
    z[14] = 45;
    z[24] = 1;
    z[32] = 1;
    z[40..48].copy_from_slice(&(cd.len() as u64).to_le_bytes());
    z[48..].copy_from_slice(&large.to_le_bytes());
    f.write_all(&z)?;
    f.write_all(b"PK\x06\x07\0\0\0\0")?;
    f.write_all(&end.to_le_bytes())?;
    f.write_all(&1u32.to_le_bytes())?;
    e[8..20].fill(255);
    f.write_all(&e)?;
    assert_eq!(run(&mut f, "zip", &select("x"))?["items"][0]["text"], "ok");
    f.seek(SeekFrom::Start(end + 24))?;
    f.write_all(&[255; 16])?;
    assert!(run(&mut f, "zip", &select("x")).is_err());
    Ok(())
}

#[test]
fn html_keeps_hidden_content_out_across_tokenizer_chunks() {
    let html = format!(
        "{}<script>hidden</script><style>hidden</style><p>A&amp;B</p>",
        " ".repeat(8190)
    );
    assert_eq!(first("html", html, Default::default())["text"], "A&B");
}
